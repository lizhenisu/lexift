//! Session-local adapter selection. The application never receives a device
//! or a platform callback. Switching adapters only affects *new* renderers.
use std::{
    cell::RefCell,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU8, Ordering},
    },
};

const REQUEST: u8 = 0;
const PANEL: u8 = 1;
const STANDARD_REQUEST: u8 = 2;
const CREATING: u8 = 3;
const STANDARD: u8 = 4;
const FALLBACK: u8 = 5;

/// One ticket for a windowing session. The UI issues at most one upgrade.
#[derive(Clone)]
pub struct Panel(Arc<AtomicU8>);

impl Panel {
    pub fn prefer_standard(&self) {
        let _ =
            self.0
                .compare_exchange(PANEL, STANDARD_REQUEST, Ordering::AcqRel, Ordering::Acquire);
    }

    pub fn transient(&self) -> bool {
        !matches!(self.0.load(Ordering::Acquire), REQUEST | STANDARD)
    }

    pub fn fallback(&self) -> bool {
        self.0.load(Ordering::Acquire) == FALLBACK
    }
}

thread_local! {
    static SCOPE: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

struct Restore(Option<Panel>);

impl Drop for Restore {
    fn drop(&mut self) {
        SCOPE.replace(self.0.take());
    }
}

/// The platform creates its device synchronously during request_windowing.
/// Neither later requests nor other threads can inherit this preference.
pub fn transient<T>(create: impl FnOnce() -> T) -> (T, Option<Panel>) {
    let ticket = Panel(Arc::new(AtomicU8::new(REQUEST)));
    let _restore = Restore(SCOPE.replace(Some(ticket.clone())));
    let result = create();
    (result, ticket.transient().then_some(ticket))
}

pub fn transient_requested() -> bool {
    SCOPE.with_borrow(|s| {
        s.as_ref()
            .is_some_and(|t| t.0.load(Ordering::Acquire) == REQUEST)
    })
}

/// Called only after a software device was successfully created.
pub fn accepted() {
    SCOPE.with_borrow(|s| {
        if let Some(t) = s {
            let _ =
                t.0.compare_exchange(REQUEST, PANEL, Ordering::AcqRel, Ordering::Acquire);
        }
    });
}

struct Devices<T> {
    current: Arc<T>,
    previous: Weak<T>,
}

/// The platform and recovery monitor share a pair of device identities.
/// Only a renderer still in use can keep the earlier adapter alive.
pub struct DeviceSet<T> {
    selection: Option<Panel>,
    devices: Arc<Mutex<Devices<T>>>,
}

impl<T> Clone for DeviceSet<T> {
    fn clone(&self) -> Self {
        Self {
            selection: self.selection.clone(),
            devices: self.devices.clone(),
        }
    }
}

impl<T> DeviceSet<T> {
    pub fn new(device: T) -> Self {
        Self {
            selection: SCOPE.with_borrow(|s| s.as_ref().filter(|t| t.transient()).cloned()),
            devices: Arc::new(Mutex::new(Devices {
                current: Arc::new(device),
                previous: Weak::new(),
            })),
        }
    }

    /// Called from the window creation path. No driver calls, waits for a
    /// frame, or resource destruction happen under the shared lock.
    pub fn acquire(&self, create: impl FnOnce() -> Option<T>) -> Arc<T> {
        if let Some(s) = &self.selection
            && s.0
                .compare_exchange(
                    STANDARD_REQUEST,
                    CREATING,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
        {
            if let Some(device) = create() {
                let next = Arc::new(device);
                let old = {
                    let mut guard = self.devices.lock().unwrap_or_else(|e| e.into_inner());
                    let old = std::mem::replace(&mut guard.current, next.clone());
                    guard.previous = Arc::downgrade(&old);
                    old
                };
                s.0.store(STANDARD, Ordering::Release);
                drop(old);
                return next;
            }
            // A working panel device remains usable when the normal adapter
            // is unavailable. A new session may try again after suspension.
            s.0.store(FALLBACK, Ordering::Release);
        }
        self.devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .current
            .clone()
    }

    /// Only the initial software panel may keep its current back buffer
    /// while filtering rows. No other window inherits this allowance.
    pub fn panel_only(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|p| p.0.load(Ordering::Acquire) == PANEL)
    }

    pub fn snapshot(&self) -> (Arc<T>, Option<Arc<T>>) {
        let guard = self.devices.lock().unwrap_or_else(|e| e.into_inner());
        (guard.current.clone(), guard.previous.upgrade())
    }

    /// Hardware failure is handled by GPUI's normal recovery broadcast.
    /// Never install a recovered device in the pool of a retired session.
    pub fn recovered(&self, device: T) -> Self {
        if let Some(s) = &self.selection {
            s.0.store(STANDARD, Ordering::Release);
        }
        Self {
            selection: None,
            devices: Arc::new(Mutex::new(Devices {
                current: Arc::new(device),
                previous: Weak::new(),
            })),
        }
    }
}

/// Restrict reuse to height changes on small panels. Larger surfaces or
/// a new physical width (typically a DPI transition) use normal resizing.
pub fn reuse_height(buffer: [u32; 2], requested: [u32; 2]) -> bool {
    let [w, h] = requested;
    w != 0
        && h != 0
        && w == buffer[0]
        && h <= buffer[1]
        && w.saturating_mul(buffer[1]) <= 2 * 1024 * 1024
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> (DeviceSet<u32>, Panel) {
        let (devices, ticket) = transient(|| {
            assert!(transient_requested());
            accepted();
            DeviceSet::new(1)
        });
        (devices, ticket.unwrap())
    }

    #[test]
    fn reuse_is_bounded_by_the_current_panel_device_and_buffer() {
        let (set, panel) = panel();
        assert!(set.panel_only());
        assert!(reuse_height([710, 700], [710, 220]));
        assert!(reuse_height([710, 700], [710, 700]));
        for req in [[710, 701], [0, 10], [710, 0], [568, 200]] {
            assert!(!reuse_height([710, 700], req));
        }
        assert!(!reuse_height([u32::MAX, 2], [u32::MAX, 1]));
        assert!(!reuse_height([3840, 2160], [3840, 900]));
        panel.prefer_standard();
        assert!(!set.panel_only());
        let _ = set.acquire(|| None);
        assert!(!set.panel_only());
        assert!(!set.recovered(2).panel_only());
        assert!(!DeviceSet::new(3).panel_only());
    }

    #[test]
    fn preference_is_local_and_cannot_survive_a_panic() {
        assert!(!transient_requested());
        let (n, accepted_ticket) = transient(|| {
            assert!(transient_requested());
            std::thread::spawn(|| {
                assert!(!transient_requested());
                accepted();
            })
            .join()
            .unwrap();
            let _ = std::panic::catch_unwind(|| transient(|| panic!("cancelled")));
            assert!(transient_requested());
            42
        });
        assert_eq!(n, 42);
        assert!(accepted_ticket.is_none());
        assert!(!transient_requested());
    }

    #[test]
    fn new_windows_promote_once_and_only_the_live_panel_keeps_the_prior_device() {
        let (devices, ticket) = panel();
        let monitor = devices.clone();
        let first = devices.acquire(|| panic!("unrequested"));
        let again = devices.acquire(|| panic!("unrequested"));
        assert!(Arc::ptr_eq(&first, &again));
        ticket.prefer_standard();
        let editor = devices.acquire(|| {
            // Monitoring is still possible while the driver opens.
            assert_eq!(*monitor.snapshot().0, 1);
            Some(2)
        });
        assert_eq!(*editor, 2);
        assert_eq!(*first, 1);
        assert!(!ticket.transient());
        assert!(Arc::ptr_eq(&first, &monitor.snapshot().1.unwrap()));
        drop(first);
        assert!(monitor.snapshot().1.is_some());
        drop(again);
        assert!(monitor.snapshot().1.is_none());
        ticket.prefer_standard();
        assert!(Arc::ptr_eq(
            &editor,
            &devices.acquire(|| panic!("duplicate"))
        ));
    }

    #[test]
    fn missing_preferred_device_does_not_start_a_retry_per_window() {
        let (devices, ticket) = panel();
        ticket.prefer_standard();
        assert_eq!(*devices.acquire(|| None), 1);
        assert!(ticket.fallback());
        assert!(ticket.transient());
        ticket.prefer_standard();
        assert_eq!(*devices.acquire(|| panic!("duplicate")), 1);
        let standard = devices.recovered(3);
        assert_eq!(*standard.acquire(|| panic!("stale preference")), 3);
        assert!(!ticket.transient());
        assert_eq!(*devices.snapshot().0, 1);
    }

    #[test]
    fn an_old_ticket_or_monitor_cannot_switch_another_session() {
        let (old, pending) = panel();
        let (new, next) = panel();
        pending.prefer_standard();
        let replacement = old.recovered(9);
        assert_eq!(*replacement.snapshot().0, 9);
        assert_eq!(*new.acquire(|| panic!("another session")), 1);
        assert!(next.transient());
        assert_eq!(*DeviceSet::new(7).acquire(|| panic!("default")), 7);
    }
}

//! Return notifications for one selected top-level window. The hook is
//! installed and released on the same UI thread. It receives no pointer or
//! keyboard events and the only queued data is a coalesced wake-up.
use super::Foreground;
use async_channel::{Receiver, Sender, bounded};
use std::{
    cell::RefCell,
    io::{Error, ErrorKind, Result},
    marker::PhantomData,
    ptr::null_mut,
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            EVENT_SYSTEM_FOREGROUND, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetWindowLongW, IsIconic,
            IsWindowVisible, WINEVENT_OUTOFCONTEXT, WS_EX_TOPMOST,
        },
    },
};

struct Registration {
    hook: HWINEVENTHOOK,
    target: Foreground,
    wake: Sender<()>,
}

impl Registration {
    fn observe(&self, hook: HWINEVENTHOOK, source: isize, event_thread: u32) {
        if self.hook == hook
            && source == self.target.hwnd.get()
            && event_thread == self.target.thread
        {
            let _ = self.wake.try_send(());
        }
    }
}

thread_local! {
    // The desktop owns at most one live scrolling session.
    static ACTIVE: RefCell<Option<Registration>> = const { RefCell::new(None) };
}

unsafe extern "system" fn foreground(
    hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    _: i32,
    _: i32,
    thread: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND && !window.is_null() {
        let _ = ACTIVE.try_with(|state| {
            if let Ok(slot) = state.try_borrow()
                && let Some(entry) = slot.as_ref()
            {
                entry.observe(hook, window as isize, thread);
            }
        });
    }
}

/// Observe a previously selected external window, not the whole desktop.
/// Requires a pumping UI thread. Drop before retiring the owning controls.
pub struct SourceFocus {
    hook: HWINEVENTHOOK,
    target: Foreground,
    ready: Receiver<()>,
    _owner: PhantomData<Rc<()>>,
}

impl SourceFocus {
    pub fn watch(source: isize) -> Result<Self> {
        let hwnd = source as HWND;
        let target = Foreground::read(hwnd).ok_or(ErrorKind::InvalidInput)?;
        // SAFETY: Only compare root identities. No window data is read.
        if target.process == std::process::id() || unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
            return Err(ErrorKind::InvalidInput.into());
        }
        #[cfg(feature = "native-tests")]
        if !super::super::fixture::permits(target.process, true) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        if ACTIVE.with(|state| state.borrow().is_some()) {
            return Err(ErrorKind::AlreadyExists.into());
        }
        let (wake, ready) = bounded(1);
        // SAFETY: Nonzero PID and TID filter the out-of-context callback to the
        // selected target's UI thread. This does not inject into that process.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground),
                target.process,
                target.thread,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_null() {
            return Err(Error::last_os_error());
        }
        ACTIVE.with(|state| state.replace(Some(Registration { hook, target, wake })));
        let watch = Self {
            hook,
            target,
            ready,
            _owner: PhantomData,
        };
        if Foreground::read(hwnd) != Some(target) {
            return Err(ErrorKind::NotFound.into());
        }
        Ok(watch)
    }

    pub fn events(&self) -> Receiver<()> {
        self.ready.clone()
    }

    /// A wake-up is advisory. Recheck owner, thread, foreground and z-band
    /// before reordering any controls. Never activate the observed window.
    pub fn returned_topmost(&self) -> bool {
        #[cfg(feature = "native-tests")]
        if !super::super::fixture::permits(self.target.process, true) {
            return false;
        }
        if Foreground::capture() != Some(self.target) {
            return false;
        }
        let hwnd = self.target.hwnd.get() as HWND;
        // SAFETY: Read-only state inquiries. If the handle has been destroyed
        // or its original process, thread or focus changed, ignore the event.
        let available = unsafe {
            IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
        };
        available && Foreground::capture() == Some(self.target)
    }
}

impl Drop for SourceFocus {
    fn drop(&mut self) {
        self.ready.close();
        let _ = self.ready.try_recv();
        let _ = ACTIVE.try_with(|state| {
            state.borrow_mut().take_if(|entry| entry.hook == self.hook);
        });
        // SAFETY: This non-Send owner installed the hook and unhooks it once.
        unsafe { UnhookWinEvent(self.hook) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{num::NonZeroIsize, ptr::without_provenance_mut};

    #[test]
    fn same_process_siblings_and_retired_hooks_do_not_wake_the_owner() {
        let (wake, ready) = bounded(1);
        let current = without_provenance_mut(101);
        let registration = Registration {
            hook: current,
            target: Foreground {
                hwnd: NonZeroIsize::new(80).unwrap(),
                process: 4,
                thread: 8,
            },
            wake,
        };
        registration.observe(current, 81, 8);
        registration.observe(current, 80, 9);
        registration.observe(without_provenance_mut(99), 80, 8);
        assert!(ready.is_empty());
        for _ in 0..5000 {
            registration.observe(current, 80, 8);
        }
        assert_eq!(ready.len(), 1);
        assert_eq!(ready.try_recv(), Ok(()));
        ready.close();
        registration.observe(current, 80, 8);
        assert!(ready.is_empty());
    }
}

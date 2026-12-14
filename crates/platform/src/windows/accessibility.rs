//! Retire UI Automation's per-window provider map with the native window.
//! AccessKit publishes providers on WM_GETOBJECT. Even after dropping the UI
//! model, UIAutomationCore can retain references via its raised-event map.
use super::check;
use accesskit_windows::RetiredProviders;
use async_channel::{Receiver, Sender};
use std::sync::OnceLock;
use std::{
    collections::BTreeSet,
    io::Result,
    ptr::null_mut,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Accessibility::{UiaDisconnectAllProviders, UiaReturnRawElementProvider},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{InSendMessageEx, WM_DESTROY, WM_GETOBJECT, WM_NCDESTROY},
    },
};

const CLEANUP: usize = 1;
static QUEUE: OnceLock<Sender<ProviderBatch>> = OnceLock::new();

/// Only the UI dispatcher consumes this queue. Once the process starts
/// shutting down, dropping the receiver also releases any unsent providers.
pub fn provider_retirements() -> Option<Receiver<ProviderBatch>> {
    let (send, receive) = async_channel::bounded(128);
    QUEUE.set(send).ok()?;
    accesskit_windows::set_retirement_handler(enqueue).then_some(receive)
}

fn enqueue(retired: RetiredProviders) {
    if let Some(sender) = QUEUE.get()
        && sender.try_send(ProviderBatch(retired)).is_err()
    {
        // Saturation never blocks the UIA callback. The process-wide final
        // cleanup also covers providers retired during an overflow.
        HAS_PROVIDERS.store(true, Ordering::Release);
    }
}

pub struct ProviderBatch(RetiredProviders);

impl ProviderBatch {
    #[cfg(feature = "native-tests")]
    pub fn stats() -> (usize, usize, i32) {
        RetiredProviders::stats()
    }
    /// Return the intact batch if a nested SendMessage precludes outbound COM.
    pub fn disconnect(self) -> std::result::Result<(), Self> {
        // SAFETY: The reserved argument must be null. No native pointer escapes.
        if unsafe { InSendMessageEx(std::ptr::null()) } != 0 {
            return Err(self);
        }
        if self.0.disconnect() != 0 {
            HAS_PROVIDERS.store(true, Ordering::Release);
        }
        Ok(())
    }
}

// Track opaque identity only. GetWindowSubclass is not exported by the
// default common controls library in a standalone Windows test process.
static NATIVE_WINDOWS: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());
fn live() -> std::sync::MutexGuard<'static, BTreeSet<usize>> {
    NATIVE_WINDOWS
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}
static HAS_PROVIDERS: AtomicBool = AtomicBool::new(false);

/// Call only on the application UI thread after all presentation windows have
/// closed. Never disconnect a provider on a live window, during SendMessage,
/// or while AccessKit might be serving WM_GETOBJECT.
pub fn retire_accessibility() {
    if !live().is_empty() {
        return;
    }
    // SAFETY: No user pointers. The caller owns the desktop event loop and
    // no UI window exists. The API retires only this process's providers.
    unsafe {
        if InSendMessageEx(std::ptr::null()) == 0
            && HAS_PROVIDERS.swap(false, Ordering::AcqRel)
            && UiaDisconnectAllProviders() < 0
        {
            HAS_PROVIDERS.store(true, Ordering::Release);
        }
    }
}

pub(super) fn install(hwnd: HWND) -> Result<()> {
    // SAFETY: The caller validated that this top-level HWND belongs to the
    // calling thread. No app pointer or Rust borrow crosses the callback.
    unsafe {
        check(SetWindowSubclass(hwnd, Some(retire), CLEANUP, 0))?;
        live().insert(hwnd as usize);
    }
    Ok(())
}

unsafe extern "system" fn retire(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    retiring: usize,
) -> LRESULT {
    // SAFETY: The subclass chain supplies all parameters. WM_DESTROY retires
    // only this HWND. Pass the documented null provider and zero arguments.
    // Unregister the callback on the final native message before forwarding.
    unsafe {
        match message {
            WM_GETOBJECT if retiring != 0 => return 0,
            WM_GETOBJECT => HAS_PROVIDERS.store(true, Ordering::Release),
            WM_DESTROY => {
                // Just like the Windows UIA clean-shutdown sample, sever the
                // providers while the HWND is still a valid runtime-ID host.
                // In synchronous SendMessage or if the reentry guard fails,
                // rely on the final session cleanup. Never queue a stale HWND.
                let guarded = SetWindowSubclass(hwnd, Some(retire), id, 1) != 0;
                if let Some(providers) = accesskit_windows::window_providers(hwnd as usize)
                    && (!guarded || ProviderBatch(providers).disconnect().is_err())
                {
                    HAS_PROVIDERS.store(true, Ordering::Release);
                }
                UiaReturnRawElementProvider(hwnd, 0, 0, null_mut());
                #[cfg(test)]
                let _ = RETIRED.try_with(|count| count.set(count.get().wrapping_add(1)));
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(retire), id);
                live().remove(&(hwnd as usize));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, w, l)
    }
}

#[cfg(test)]
thread_local! { pub(super) static RETIRED: std::cell::Cell<u32> = const {std::cell::Cell::new(0)}; }

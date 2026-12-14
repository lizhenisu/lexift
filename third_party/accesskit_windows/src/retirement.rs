// Local Lexift Next patch for accesskit_windows 0.35.3. See PATCH.md.
// Licensed under the MIT license (LICENSE-MIT).

use crate::{context::Context, node::PlatformNode};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock, Weak, atomic::Ordering},
};
use windows::{
    Win32::UI::Accessibility::{IRawElementProviderSimple, UiaDisconnectProvider},
    core::ComObject,
};

static HANDLER: OnceLock<fn(RetiredProviders)> = OnceLock::new();
static WINDOWS: Mutex<BTreeMap<usize, Weak<Context>>> = Mutex::new(BTreeMap::new());

fn windows() -> MutexGuard<'static, BTreeMap<usize, Weak<Context>>> {
    WINDOWS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Install once before the first presentation window. The sink must enqueue
/// only. UI Automation may be processing a synchronous call on the sender.
pub fn set_retirement_handler(handler: fn(RetiredProviders)) -> bool {
    HANDLER.set(handler).is_ok()
}

pub(crate) fn register(context: &Arc<Context>) {
    if HANDLER.get().is_some() {
        windows().insert(context.hwnd.0.0 as usize, Arc::downgrade(context));
    }
}

pub(crate) fn unregister(context: &Context) {
    let id = context.hwnd.0.0 as usize;
    let mut windows = windows();
    if windows
        .get(&id)
        .is_some_and(|entry| std::ptr::eq(entry.as_ptr(), context))
    {
        windows.remove(&id);
    }
}

/// Take the cached providers once, on the owner thread at WM_DESTROY, after
/// disabling new WM_GETOBJECT requests. Complete disconnection before the HWND
/// becomes invalid. The fragment's runtime ID needs its original host.
pub fn window_providers(hwnd: usize) -> Option<RetiredProviders> {
    let context = windows().remove(&hwnd)?.upgrade()?;
    context.retiring.store(true, Ordering::Release);
    let nodes = context.retiring_nodes();
    Some(RetiredProviders {
        nodes,
        window: Some(context),
    })
}

/// Providers retired from a tree update, or the final snapshot of a window.
/// The latter pins its Context through disconnection, never into a later task.
pub struct RetiredProviders {
    nodes: Vec<ComObject<PlatformNode>>,
    window: Option<Arc<Context>>,
}

static_assertions::assert_impl_all!(RetiredProviders: Send);

#[cfg(feature = "retirement-stats")]
mod stats {
    use std::sync::atomic::{AtomicI32, AtomicUsize};
    pub static TOTAL: AtomicUsize = AtomicUsize::new(0);
    pub static FAILED: AtomicUsize = AtomicUsize::new(0);
    pub static LAST: AtomicI32 = AtomicI32::new(0);
}

impl RetiredProviders {
    #[cfg(feature = "retirement-stats")]
    pub fn stats() -> (usize, usize, i32) {
        use Ordering::Relaxed;
        (
            stats::TOTAL.load(Relaxed),
            stats::FAILED.load(Relaxed),
            stats::LAST.load(Relaxed),
        )
    }

    /// On the owner thread outside SendMessage, application locks and
    /// provider callbacks. Return the number of failed disconnections.
    pub fn disconnect(self) -> usize {
        let mut failures = 0;
        for provider in self.nodes {
            // UIA resolves runtime IDs, not pointer equality. A subsequent
            // update may have put the same ID back in the live tree.
            if self.window.is_none() {
                let node = provider.get();
                let Some(owner) = node.context.upgrade() else {
                    continue;
                };
                if owner.retiring.load(Ordering::Acquire)
                    || node
                        .node_id
                        .is_some_and(|id| owner.read_tree().state().node_by_id(id).is_some())
                {
                    continue;
                }
            }
            let element: IRawElementProviderSimple = provider.into_interface();
            #[cfg(feature = "retirement-stats")]
            stats::TOTAL.fetch_add(1, Ordering::Relaxed);
            // SAFETY: We hold an owned COM reference. The caller guarantees
            // the thread and message constraints above. No map lock is held.
            if let Err(_err) = unsafe { UiaDisconnectProvider(&element) } {
                #[cfg(feature = "retirement-stats")]
                {
                    stats::FAILED.fetch_add(1, Ordering::Relaxed);
                    stats::LAST.store(_err.code().0, Ordering::Relaxed);
                }
                failures += 1;
            }
        }
        failures
    }
}

/// Keep removed elements through QueuedEvents::raise, even when a caller
/// discards a batch. Never call COM from Drop.
#[derive(Default)]
pub(crate) struct PendingRetirements(Vec<ComObject<PlatformNode>>);

impl PendingRetirements {
    pub(crate) fn push(&mut self, provider: ComObject<PlatformNode>) {
        self.0.push(provider);
    }
}

impl Drop for PendingRetirements {
    fn drop(&mut self) {
        if let Some(handler) = HANDLER.get()
            && !self.0.is_empty()
        {
            handler(RetiredProviders {
                nodes: std::mem::take(&mut self.0),
                window: None,
            });
        }
    }
}

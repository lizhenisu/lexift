//! A transfer belongs to one explicit row activation. The caller retains
//! the cancellation flag only for that window, row and request generation.
use crate::{Error, Result};
use lexift_history::clipboard::Entry;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Copy,
    Paste,
}

#[cfg(all(windows, feature = "native-tests"))]
mod controlled;
#[cfg(all(windows, any(not(test), feature = "native-tests")))]
mod focus;
#[cfg(any(test, feature = "native-tests"))]
mod simulated;
#[cfg(all(windows, feature = "native-tests"))]
pub use controlled::{EditorProbe, ProbeResult};
#[cfg(all(windows, not(any(test, feature = "native-tests"))))]
mod windows;

pub struct Transfer {
    #[cfg(all(windows, not(any(test, feature = "native-tests"))))]
    endpoint: windows::Target,
    #[cfg(any(test, feature = "native-tests"))]
    endpoint: simulated::Target,
    action: Action,
}

impl Transfer {
    #[cfg(any(test, feature = "native-tests"))]
    pub fn simulated_digest(self, item: &Entry, cancel: &AtomicBool) -> Result<[u8; 32]> {
        perform(&self.endpoint, self.action, item.text(), cancel)?;
        self.endpoint.digest(self.action)
    }
    /// Capture only scalar identities and the clipboard sequence on the
    /// activation turn. This does not access the clipboard payload.
    pub fn capture(action: Action) -> Result<Self> {
        #[cfg(all(windows, not(any(test, feature = "native-tests"))))]
        {
            Ok(Self {
                endpoint: windows::Target::capture(action)?,
                action,
            })
        }
        #[cfg(any(not(windows), test, feature = "native-tests"))]
        {
            let _ = action;
            Err(Error::Unavailable)
        }
    }
    #[cfg(any(test, feature = "native-tests"))]
    pub fn simulated(action: Action, writable: bool) -> Self {
        Self {
            action,
            endpoint: simulated::Target::new(writable),
        }
    }

    /// Consume the ticket. Never re-activate the application or retry an input.
    pub fn perform(self, item: &Entry, cancel: &AtomicBool) -> Result<()> {
        #[cfg(any(windows, test, feature = "native-tests"))]
        {
            perform(&self.endpoint, self.action, item.text(), cancel)
        }
        #[cfg(not(any(windows, test, feature = "native-tests")))]
        {
            let _ = (self.action, item, cancel);
            Err(Error::Unavailable)
        }
    }
}

#[cfg(any(windows, test, feature = "native-tests"))]
trait Endpoint {
    type Identity: Eq;
    fn active(&self) -> bool;
    fn current(&self) -> Option<u32>;
    fn captured(&self) -> u32;
    fn identity(&self) -> Result<Self::Identity>;
    fn publish(&self, text: &str, check: impl Fn() -> bool) -> Result<u32>;
    /// Run the one-shot guard *after* preparing input and immediately before
    /// committing it. This must not initiate a second publication or retry.
    fn paste(&self, check: impl FnOnce() -> Result<()>) -> Result<()>;
}

#[cfg(any(windows, test, feature = "native-tests"))]
fn publication_allowed(cancel: &AtomicBool, active: impl FnOnce() -> bool) -> bool {
    if cancel.load(Ordering::Acquire) {
        return false;
    }
    active() && !cancel.load(Ordering::Acquire)
}

#[cfg(any(windows, test, feature = "native-tests"))]
fn perform(
    endpoint: &impl Endpoint,
    action: Action,
    text: &str,
    cancel: &AtomicBool,
) -> Result<()> {
    let active = || publication_allowed(cancel, || endpoint.active());
    let verify = |expected| {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if !endpoint.active() {
            return Err(Error::UnsupportedTarget);
        }
        if !lexift_platform::clipboard::version_matches(expected, endpoint.current()) {
            return Err(Error::Changed);
        }
        // The passive history window can be closed during the native queries.
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(())
    };
    let initial = endpoint.captured();
    verify(initial)?;
    let identity = if action == Action::Paste {
        let first = endpoint.identity()?;
        verify(initial)?;
        if endpoint.identity()? != first {
            return Err(Error::UnsupportedTarget);
        }
        Some(first)
    } else {
        None
    };
    verify(initial)?;
    // The endpoint repeats active immediately before the irreversible clear
    // after its fallible backup and delayed-format work have completed.
    let stamp = endpoint.publish(text, active)?;
    let Some(first) = identity else { return Ok(()) };
    verify(stamp)?;
    if endpoint.identity()? != first {
        return Err(Error::UnsupportedTarget);
    }
    endpoint.paste(|| verify(stamp))
}

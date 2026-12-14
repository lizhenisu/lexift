//! Original-window selection. The normal path is read-only and never opens
//! the clipboard. All provider work must run off the UI thread.

use crate::{Foreground, NativeWindow};
use std::{fmt, io};

mod monitor;
mod placement;
pub use monitor::{SelectionGesture, SelectionMonitor};
pub use placement::{toolbar_bounds, toolbar_opacity};

/// A read-only UIA selection. Rectangles use physical desktop coordinates.
/// No Debug implementation: text and geometry may be private.
pub struct SelectionSnapshot {
    pub text: String,
    pub rects: Vec<crate::Rect>,
}

/// Opaque provider identity for comparing two explicit editability checks.
/// No text, pointer, control name or transferable system handle.
#[derive(Clone, Eq, PartialEq)]
pub struct EditableIdentity {
    target: SelectionTarget,
    runtime: Vec<i32>,
}

#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    Unsupported,
    Unavailable,
    Stale,
    Protected,
    TooLarge,
    Busy,
    Timeout,
    /// A transfer was attempted. Do not send again. Observe the clipboard
    /// owner and version before deciding whether restoration is necessary.
    CopyUnconfirmed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "selection unavailable on this platform",
            Self::Unavailable => "selection provider unavailable",
            Self::Stale => "selection target or clipboard changed",
            Self::Protected => "selection unavailable in protected input",
            Self::TooLarge => "selection size limit exceeded",
            Self::Busy => "selection reader busy",
            Self::Timeout => "selection provider timed out",
            Self::CopyUnconfirmed => "copy completion unconfirmed",
        })
    }
}

impl std::error::Error for Error {}

/// A borrowed identity only. Neither a provider nor selected text is retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SelectionTarget {
    root: isize,
    focus: isize,
    process: u32,
    thread: u32,
    focus_thread: u32,
}

/// A single explicit user action tied to its originating Lexift window.
pub struct CopyTarget {
    #[cfg(windows)]
    target: SelectionTarget,
    #[cfg(windows)]
    owner: Foreground,
    #[cfg(windows)]
    input_tick: u32,
}

/// Non-owning observation token. It cannot activate a window or send input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CopyReturn {
    #[cfg(windows)]
    target: SelectionTarget,
    #[cfg(windows)]
    owner: Foreground,
    #[cfg(windows)]
    input_tick: u32,
}

impl CopyReturn {
    /// The caller must also check its live panel/session and attempt at most
    /// one foreground handoff, immediately after this check.
    pub fn can_return(self) -> bool {
        #[cfg(windows)]
        return windows::can_return(self);
        #[cfg(not(windows))]
        false
    }
}

impl SelectionTarget {
    /// Recheck before presenting an asynchronous result or accepting an action.
    pub fn is_foreground(self) -> bool {
        Foreground::capture().and_then(Self::capture) == Some(self)
    }
    /// Sample only native identities before the panel takes focus.
    pub fn capture(source: Foreground) -> Option<Self> {
        #[cfg(windows)]
        return windows::capture(source);
        #[cfg(not(windows))]
        {
            let _ = source;
            None
        }
    }

    pub fn process_id(self) -> u32 {
        self.process
    }

    /// Background work only. Require this exact active, focused element to
    /// be editable and unprotected. Never read text or change focus.
    pub fn editable_identity(self) -> Result<EditableIdentity, Error> {
        #[cfg(windows)]
        {
            let runtime = windows::editable(self)?;
            Ok(EditableIdentity {
                target: self,
                runtime,
            })
        }
        #[cfg(not(windows))]
        Err(Error::Unsupported)
    }

    pub fn read(self) -> Result<Option<String>, Error> {
        #[cfg(windows)]
        return windows::read(self);
        #[cfg(not(windows))]
        Err(Error::Unsupported)
    }

    /// For a passive toolbar. Refuse stale foreground, missing geometry,
    /// password fields and invalid measurements. Never request a copy.
    pub fn read_with_bounds(self) -> Result<Option<SelectionSnapshot>, Error> {
        #[cfg(windows)]
        return windows::read_with_bounds(self);
        #[cfg(not(windows))]
        Err(Error::Unsupported)
    }

    /// Called on explicit user intent. This step neither changes focus nor
    /// sends input. The worker must still verify a complete clipboard backup.
    pub fn prepare_copy(self, panel: &NativeWindow<'_>) -> Result<CopyTarget, Error> {
        #[cfg(windows)]
        {
            let owner = Foreground::capture().ok_or(Error::Stale)?;
            if !panel.is_foreground() || !windows::is_current(self, owner) {
                return Err(Error::Stale);
            }
            Ok(CopyTarget {
                target: self,
                owner,
                input_tick: windows::last_input()?,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = panel;
            Err(Error::Unsupported)
        }
    }
}

impl CopyTarget {
    pub fn return_guard(&self) -> CopyReturn {
        CopyReturn {
            #[cfg(windows)]
            target: self.target,
            #[cfg(windows)]
            owner: self.owner,
            #[cfg(windows)]
            input_tick: self.input_tick,
        }
    }

    /// Consume this action once. A clipboard snapshot is not sufficient:
    /// only a complete backup of the original version authorizes a request.
    pub fn request(self, backup: &crate::clipboard::Backup, expected: u32) -> Result<(), Error> {
        if !backup.verify(expected) {
            return Err(Error::Stale);
        }
        #[cfg(windows)]
        return windows::request(self, backup, expected);
        #[cfg(not(windows))]
        Err(Error::Unsupported)
    }
}

/// Private process entry point. Never reports provider errors or data to a
/// terminal. The Windows implementation validates the parent before any work.
pub fn serve_worker() -> io::Result<()> {
    #[cfg(windows)]
    return windows::serve();
    #[cfg(not(windows))]
    Err(io::ErrorKind::Unsupported.into())
}

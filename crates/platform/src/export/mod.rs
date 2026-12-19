//! A native, cancellable save transaction. Paths never appear in diagnostics.
use crate::NativeWindow;
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

#[cfg(windows)]
mod native;

#[cfg(windows)]
pub use native::{Commit, FileIdentity, Staging, update_document};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    Unsupported,
    Unavailable,
    Stale,
    Cancelled,
    InvalidExtension,
    InvalidData,
    Conflict,
    Locked,
    Permission,
    Write,
}

impl std::error::Error for Error {}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "saving unavailable on this platform",
            Self::Unavailable => "save dialog unavailable",
            Self::Stale => "save window no longer available",
            Self::Cancelled => "save cancelled",
            Self::InvalidExtension => "invalid file extension",
            Self::InvalidData => "invalid export data",
            Self::Conflict => "destination changed",
            Self::Locked => "destination is in use",
            Self::Permission => "cannot write to this location",
            Self::Write => "could not save file",
        })
    }
}

const OPEN: u8 = 0;
const CANCELLED: u8 = 1;
#[cfg(any(windows, test))]
const PUBLISHING: u8 = 2;

#[derive(Default)]
struct State {
    phase: AtomicU8,
    #[cfg(windows)]
    dialog: native::Dialog,
}

#[derive(Clone, Default)]
pub struct Cancellation(Arc<State>);

impl Cancellation {
    pub fn cancel(&self) {
        if self
            .0
            .phase
            .compare_exchange(OPEN, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            #[cfg(windows)]
            self.0.dialog.close();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.phase.load(Ordering::Acquire) == CANCELLED
    }

    #[cfg(any(windows, test))]
    fn begin_commit(&self) -> Result<(), Error> {
        self.0
            .phase
            .compare_exchange(OPEN, PUBLISHING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|phase| {
                if phase == CANCELLED {
                    Error::Cancelled
                } else {
                    Error::Stale
                }
            })
    }
}

pub struct SaveOwner {
    #[cfg(windows)]
    panel: crate::Foreground,
    cancel: Cancellation,
    #[cfg(all(windows, feature = "native-tests"))]
    directory: Option<std::path::PathBuf>,
}

impl SaveOwner {
    pub fn capture(window: &NativeWindow<'_>) -> Result<Self, Error> {
        #[cfg(windows)]
        {
            let panel = crate::Foreground::capture().ok_or(Error::Stale)?;
            if !window.is_foreground() || crate::Foreground::capture() != Some(panel) {
                return Err(Error::Stale);
            }
            Ok(Self {
                panel,
                cancel: Cancellation::default(),
                #[cfg(feature = "native-tests")]
                directory: None,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            Err(Error::Unsupported)
        }
    }

    pub fn cancellation(&self) -> Cancellation {
        self.cancel.clone()
    }

    #[cfg(feature = "native-tests")]
    pub fn with_test_directory(self, id: &str) -> Result<Self, Error> {
        #[cfg(windows)]
        return native::restricted(self, id);
        #[cfg(not(windows))]
        {
            let _ = id;
            Err(Error::Unsupported)
        }
    }

    /// Call from a background task. A normal user cancellation is Ok(None).
    pub fn choose_png(self, chinese: bool) -> Result<Option<Destination>, Error> {
        #[cfg(windows)]
        return native::choose(self, chinese);
        #[cfg(not(windows))]
        {
            let _ = chinese;
            Err(Error::Unsupported)
        }
    }
}

/// Single-use authority over the path selected in the native dialog.
pub struct Destination {
    #[cfg(windows)]
    file: native::Selection,
}

impl Destination {
    pub fn write(self, bytes: &[u8]) -> Result<(), Error> {
        #[cfg(windows)]
        return self.file.write(bytes);
        #[cfg(not(windows))]
        {
            let _ = bytes;
            Err(Error::Unsupported)
        }
    }
}

#[cfg(any(windows, test))]
fn png_name(path: &std::path::Path, allow_missing: bool) -> bool {
    if !path.is_absolute() && path.as_os_str().to_string_lossy().contains(':') {
        return false;
    }
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy();
    if name.contains([':', '\0']) || name.ends_with(['.', ' ']) {
        return false;
    }
    match path.extension() {
        Some(ext) => ext.eq_ignore_ascii_case("png"),
        None => allow_missing && !name.starts_with('.'),
    }
}

#[cfg(any(windows, test))]
fn png_payload(bytes: &[u8]) -> bool {
    // The caller owns encoding. Check the container boundary without a
    // second allocation or a full decode on the hot path.
    bytes.len() >= 45
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && bytes.ends_with(b"\0\0\0\0IEND\xaeB`\x82")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn suffix_rules_reject_disguised_and_mismatched_names() {
        for name in ["示例 文件.PNG", "name.with.dots.png", "a.PnG"] {
            assert!(png_name(Path::new(name), false));
        }
        assert!(png_name(Path::new("Lexift"), true));
        assert!(!png_name(Path::new("Lexift"), false));
        for name in [
            "",
            ".png",
            "a.png.",
            "a.png ",
            "a.png.jpg",
            "a.jpg",
            "b:hidden.png",
            "a\0.png",
        ] {
            assert!(!png_name(Path::new(name), true));
        }
        assert!(!png_payload(b"not an image"));
    }

    #[test]
    fn cancellation_and_publication_are_mutually_exclusive() {
        let cancelled = Cancellation::default();
        cancelled.clone().cancel();
        cancelled.cancel();
        assert_eq!(cancelled.begin_commit(), Err(Error::Cancelled));
        let saved = Cancellation::default();
        assert_eq!(saved.begin_commit(), Ok(()));
        saved.cancel();
        assert!(!saved.is_cancelled());
        assert_eq!(saved.begin_commit(), Err(Error::Stale));
    }
}

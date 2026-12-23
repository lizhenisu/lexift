//! Versioned, one-shot clipboard operations. Call on a bounded background
//! worker. Neither the adapter nor its errors cache or log clipboard content.

use std::fmt;

mod image;
pub use image::Image;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    backup, copied_text, copied_version, destination_paste, history_text, image_for_pin,
    local_output_directory, snapshot, version, write_image_if_checked,
    write_private_text_if_checked, write_secret_if_checked, write_text_if_active,
    write_text_if_checked, write_text_if_current,
};

/// Maximum UTF-16 code units before the terminating NUL.
pub const MAX_TEXT_UNITS: usize = 2_097_152;

/// No Debug representation. A file list must contain exactly one path and
/// cannot be silently treated as ordinary text when malformed.
pub enum Paste {
    Text(String),
    File(String),
}

#[cfg(not(windows))]
pub fn destination_paste(_: u32) -> Result<Option<Paste>, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn local_output_directory(_: &std::path::Path) -> bool {
    false
}

/// Production builds never export an interactive test capability.
#[cfg(feature = "native-tests")]
pub fn authorize_live_for_test() -> Result<(), Error> {
    #[cfg(windows)]
    {
        windows::live::authorize()
    }
    #[cfg(not(windows))]
    {
        Err(Error::Unavailable)
    }
}

#[cfg(feature = "native-tests")]
pub fn live_copy_target_for_test(pid: u32, hwnd: isize) -> bool {
    #[cfg(windows)]
    {
        windows::live::copy_target(pid, hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, hwnd);
        false
    }
}

/// A complete, detached snapshot of the approved formats for one version.
/// No borrowed clipboard handle or lock escapes the capture call. The
/// replacement media are fully allocated before any copy is authorized.
pub struct Backup {
    sequence: u32,
    #[cfg(windows)]
    prepared: std::sync::Mutex<Option<Vec<windows::Prepared>>>,
}

impl Backup {
    /// Recheck immediately before the user-requested copy.
    pub fn verify(&self, expected: u32) -> bool {
        #[cfg(windows)]
        if !self.prepared.try_lock().is_ok_and(|items| items.is_some()) {
            return false;
        }
        current(self.sequence, expected, version())
    }

    /// Restore only the temporary copy produced by the intended process.
    pub fn restore_if_current(&self, copied: u32, source_pid: u32) -> Result<u32, Error> {
        #[cfg(windows)]
        {
            windows::restore(self, copied, source_pid)
        }
        #[cfg(not(windows))]
        {
            let _ = (copied, source_pid);
            Err(Error::Unavailable)
        }
    }
}

fn current(saved: u32, expected: u32, stamp: Option<u32>) -> bool {
    saved == expected && version_matches(expected, stamp)
}

/// Compare versions captured at a guard boundary without accessing USER32.
/// A missing or zero sequence never establishes ownership of the clipboard.
pub fn version_matches(expected: u32, observed: Option<u32>) -> bool {
    expected != 0 && observed == Some(expected)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    Busy,
    Changed,
    Unsupported,
    TooLarge,
    Invalid,
    Sensitive,
    Unavailable,
    WriteFailed,
    RestoreFailed,
}

impl std::error::Error for Error {}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "clipboard busy",
            Self::Changed => "clipboard changed",
            Self::Unsupported => "unsupported clipboard format",
            Self::TooLarge => "clipboard size limit exceeded",
            Self::Invalid => "invalid clipboard data",
            Self::Sensitive => "clipboard content excluded",
            Self::Unavailable => "clipboard unavailable",
            Self::WriteFailed => "clipboard write failed",
            Self::RestoreFailed => "clipboard restoration failed",
        })
    }
}

/// Full-resolution straight RGBA for an explicit pin request. No Debug impl
/// or retained encoded payload, and no clipboard handles survive the call.
pub struct PinImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(not(windows))]
pub fn image_for_pin(_: u32) -> Result<Option<PinImage>, Error> {
    Err(Error::Unavailable)
}

pub enum Snapshot {
    Text(String),
    Image(Image),
}

impl fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(_) => f.write_str("Text([redacted])"),
            Self::Image(_) => f.write_str("Image([redacted])"),
        }
    }
}

#[cfg(not(windows))]
pub fn version() -> Option<u32> {
    None
}

#[cfg(not(windows))]
pub fn write_secret_if_checked(
    _: u32,
    _: &str,
    _: crate::Foreground,
    _: impl Fn() -> bool,
) -> Result<u32, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn write_private_text_if_checked(_: u32, _: &str, _: impl Fn() -> bool) -> Result<u32, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn write_image_if_checked(
    _: u32,
    _: u32,
    _: u32,
    _: &[u8],
    _: &[u8],
    _: impl Fn() -> bool,
) -> Result<u32, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn write_text_if_checked(_: u32, _: &str, _: impl Fn() -> bool) -> Result<u32, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn write_text_if_current(_: u32, _: &str) -> Result<u32, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn write_text_if_active(_: u32, _: &str, _: crate::Foreground) -> Result<u32, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn history_text(_: u32, _: usize) -> Result<Option<String>, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn snapshot(_: u32) -> Result<Option<Snapshot>, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn backup(_: u32) -> Result<Backup, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn copied_version(_: u32, _: u32) -> Result<Option<u32>, Error> {
    Err(Error::Unavailable)
}

#[cfg(not(windows))]
pub fn copied_text(_: u32, _: u32) -> Result<Option<String>, Error> {
    Err(Error::Unavailable)
}

use super::{Backup, Error, Image, MAX_TEXT_UNITS, Paste, Snapshot, image};
use std::{
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, HANDLE, HWND, SetLastError},
    System::{DataExchange::*, Ole::*},
    UI::WindowsAndMessaging::GetWindowThreadProcessId,
};
use zeroize::Zeroizing;

mod destination;
#[cfg(feature = "native-tests")]
pub(super) mod live;
mod medium;
pub use destination::{destination_paste, local_output_directory};
#[cfg(all(test, feature = "native-tests"))]
mod native;
#[cfg(any(test, not(feature = "native-tests")))]
mod pin;
mod private;
mod publish_image;
mod restore;
#[cfg(test)]
mod tests;
pub(super) use medium::Prepared;
pub(super) use restore::restore;

/// A stamp for this window station. Zero is unusable for guarded work.
pub fn version() -> Option<u32> {
    #[cfg(feature = "native-tests")]
    {
        live::version()
    }
    #[cfg(not(feature = "native-tests"))]
    {
        raw_stamp()
    }
}

fn raw_stamp() -> Option<u32> {
    // SAFETY: Reads a scalar stamp only, retaining no foreign pointers.
    let current = unsafe { GetClipboardSequenceNumber() };
    (current != 0).then_some(current)
}

/// Operations available only while the clipboard is exclusively open.
/// A test fixture supplies the same interface without opening the clipboard.
trait Access {
    fn stamp(&self) -> Option<u32>;
    fn source(&self) -> Option<u32>;
    fn formats(&self) -> Result<Vec<(u32, Kind)>, Error>;
    fn bytes(&self, id: u32, max: usize) -> Result<Vec<u8>, Error>;
    #[cfg(any(not(feature = "native-tests"), test))]
    fn bounded_unicode(&self, id: u32, limit: usize) -> Result<Zeroizing<Vec<u8>>, Error> {
        self.bytes(id, (limit + 1) * 2).map(Zeroizing::new)
    }
    fn prepare(&self, id: u32, kind: Kind, max: usize) -> Result<Prepared, Error>;
    fn check(&self, expected: u32) -> Result<(), Error> {
        let stamp = self.stamp().ok_or(Error::Unavailable)?;
        if !super::version_matches(expected, Some(stamp)) {
            return Err(Error::Changed);
        }
        Ok(())
    }
    fn require_source(&self, pid: u32) -> Result<(), Error> {
        if pid == 0 || self.source() != Some(pid) {
            return Err(Error::Changed);
        }
        Ok(())
    }
    fn inspect(&self) -> Result<Vec<(u32, Kind)>, Error> {
        let formats = self.formats()?;
        if formats.len() > 64 {
            return Err(Error::TooLarge);
        }
        for &(id, kind) in &formats {
            match kind {
                Kind::Excluded => return Err(Error::Sensitive),
                Kind::Permission => {
                    let data = self.bytes(id, 64).map_err(|_| Error::Sensitive)?;
                    if data.get(..4) != Some(&1u32.to_le_bytes()) {
                        return Err(Error::Sensitive);
                    }
                }
                _ => {}
            }
        }
        Ok(formats)
    }
}

struct Open;
impl Open {
    fn acquire(owner: HWND) -> Result<Self, Error> {
        #[cfg(feature = "native-tests")]
        live::permit()?;
        let guard = Self::raw_acquire(owner)?;
        #[cfg(feature = "native-tests")]
        live::check_open(&guard)?;
        Ok(guard)
    }

    fn raw_acquire(owner: HWND) -> Result<Self, Error> {
        let deadline = Instant::now() + Duration::from_millis(80);
        loop {
            // SAFETY: Readers pass null. Writers pass a live window on this thread.
            if unsafe { OpenClipboard(owner) } != 0 {
                return Ok(Self);
            }
            if Instant::now() >= deadline {
                return Err(Error::Busy);
            }
            thread::sleep(Duration::from_millis(8));
        }
    }
    fn handle(&self, id: u32) -> Result<HANDLE, Error> {
        // SAFETY: Read on the thread holding the open clipboard. This borrowed
        // handle is only used for immediate, format-specific copies below.
        let raw = unsafe { GetClipboardData(id) };
        if raw.is_null() {
            Err(Error::Unavailable)
        } else {
            Ok(raw)
        }
    }
}
impl Access for Open {
    fn stamp(&self) -> Option<u32> {
        raw_stamp()
    }
    fn source(&self) -> Option<u32> {
        let mut pid = 0;
        // SAFETY: No foreign window data is read. An unknown owner cannot
        // authorize replacement, including when a previous owner has exited.
        unsafe {
            let owner = GetClipboardOwner();
            if owner.is_null() || GetWindowThreadProcessId(owner, &mut pid) == 0 || pid == 0 {
                return None;
            }
        }
        Some(pid)
    }
    fn formats(&self) -> Result<Vec<(u32, Kind)>, Error> {
        let mut list = Vec::new();
        let mut current = 0;
        loop {
            // SAFETY: This thread holds the clipboard open. A zero return
            // means end of enumeration only with ERROR_SUCCESS.
            unsafe {
                SetLastError(0);
                current = EnumClipboardFormats(current);
                if current == 0 {
                    if GetLastError() != 0 {
                        return Err(Error::Unavailable);
                    }
                    #[cfg(feature = "native-tests")]
                    live::adjust_formats(self, &mut list)?;
                    return Ok(list);
                }
            }
            if list.len() >= 64 {
                return Err(Error::TooLarge);
            }
            list.push((current, format_kind(current)?));
        }
    }
    fn bytes(&self, id: u32, max: usize) -> Result<Vec<u8>, Error> {
        medium::global_bytes(self.handle(id)?, max)
    }
    #[cfg(any(not(feature = "native-tests"), test))]
    fn bounded_unicode(&self, id: u32, limit: usize) -> Result<Zeroizing<Vec<u8>>, Error> {
        medium::unicode_prefix(self.handle(id)?, limit)
    }
    fn prepare(&self, id: u32, kind: Kind, max: usize) -> Result<Prepared, Error> {
        Prepared::capture(id, kind, self.handle(id)?, max)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: One successful open on this same thread.
        unsafe {
            CloseClipboard();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    Png,
    Dib,
    Global,
    Bitmap,
    Palette,
    Permission,
    Excluded,
    Unknown,
}

fn registered(name: &str) -> Kind {
    match name.to_ascii_lowercase().as_str() {
        "png" | "image/png" => Kind::Png,
        "html format" | "rich text format" | "rich text format without objects" | "text/html" => {
            Kind::Global
        }
        "excludeclipboardcontentfrommonitorprocessing" => Kind::Excluded,
        "canincludeinclipboardhistory" | "canuploadtocloudclipboard" => Kind::Permission,
        _ => Kind::Unknown,
    }
}

fn format_kind(id: u32) -> Result<Kind, Error> {
    Ok(match u16::try_from(id).map_err(|_| Error::Unsupported)? {
        CF_UNICODETEXT => Kind::Text,
        CF_DIB | CF_DIBV5 => Kind::Dib,
        CF_HDROP | CF_LOCALE | CF_TEXT | CF_OEMTEXT => Kind::Global,
        CF_BITMAP => Kind::Bitmap,
        CF_PALETTE => Kind::Palette,
        0xc000..=0xffff => {
            let mut buffer = [0u16; 256];
            // SAFETY: This fixed-size buffer covers a registered format name.
            let n =
                unsafe { GetClipboardFormatNameW(id, buffer.as_mut_ptr(), buffer.len() as i32) };
            if n <= 0 {
                return Err(Error::Unavailable);
            }
            registered(&String::from_utf16_lossy(&buffer[..n as usize]))
        }
        _ => Kind::Unknown,
    })
}

enum Raw {
    Text(Zeroizing<Vec<u8>>),
    Image(Vec<u8>, bool),
}

fn read(guard: &impl Access, expected: u32) -> Result<Option<Raw>, Error> {
    guard.check(expected)?;
    let formats = guard.inspect()?;
    let find = |kind| formats.iter().find(|(_, k)| *k == kind).map(|(id, _)| *id);
    let data = if let Some(id) = find(Kind::Png) {
        Some(Raw::Image(guard.bytes(id, image::MAX_BYTES)?, true))
    } else if let Some(id) = find(Kind::Dib) {
        Some(Raw::Image(guard.bytes(id, image::MAX_BYTES)?, false))
    } else if let Some(id) = find(Kind::Text) {
        Some(Raw::Text(text_bytes(guard, id)?))
    } else {
        None
    };
    guard.check(expected)?;
    Ok(data)
}

/// Explicitly requested image only. Never touch the system clipboard from
/// an application test. No fallback to text and no implicit copy gesture.
pub fn image_for_pin(expected: u32) -> Result<Option<super::PinImage>, Error> {
    #[cfg(feature = "native-tests")]
    {
        let _ = expected;
        Err(Error::Unavailable)
    }
    #[cfg(not(feature = "native-tests"))]
    pin::import(expected, || Open::acquire(null_mut()), raw_stamp)
}

/// Prefer the original PNG, then the first advertised DIB, then Unicode text.
/// Decode only after releasing the clipboard.
pub fn snapshot(expected: u32) -> Result<Option<Snapshot>, Error> {
    let data = read(&Open::acquire(null_mut())?, expected)?;
    decode(data)
}

fn decode(data: Option<Raw>) -> Result<Option<Snapshot>, Error> {
    match data {
        Some(Raw::Image(bytes, png)) => {
            Image::parse(bytes, png).map(|image| Some(Snapshot::Image(image)))
        }
        Some(Raw::Text(bytes)) => decode_text(&bytes).map(|value| value.map(Snapshot::Text)),
        None => Ok(None),
    }
}

fn text_bytes(guard: &impl Access, id: u32) -> Result<Zeroizing<Vec<u8>>, Error> {
    // A movable block can contain allocator padding after the terminator.
    guard
        .bytes(id, (MAX_TEXT_UNITS + 1) * 2 + 64)
        .map(Zeroizing::new)
}

/// For an explicitly enabled text-history service only. Never materialize
/// image data or request text until all exclusion formats have been checked.
/// UTF-8 length is bounded separately from the backing UTF-16 allocation.
pub fn history_text(expected: u32, limit: usize) -> Result<Option<String>, Error> {
    #[cfg(feature = "native-tests")]
    {
        let _ = (expected, limit);
        Err(Error::Unavailable)
    }
    #[cfg(not(feature = "native-tests"))]
    {
        let bytes = history_bytes(&Open::acquire(null_mut())?, expected, limit)?;
        history_decode(bytes, limit)
    }
}

#[cfg(any(not(feature = "native-tests"), test))]
fn history_bytes(
    guard: &impl Access,
    expected: u32,
    limit: usize,
) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
    if !(1..=MAX_TEXT_UNITS).contains(&limit) {
        return Err(Error::TooLarge);
    }
    guard.check(expected)?;
    let formats = guard.inspect()?;
    let text = formats
        .iter()
        .find(|(_, kind)| *kind == Kind::Text)
        .map(|(id, _)| guard.bounded_unicode(*id, limit))
        .transpose()?;
    guard.check(expected)?;
    Ok(text)
}

#[cfg(any(not(feature = "native-tests"), test))]
fn history_decode(data: Option<Zeroizing<Vec<u8>>>, limit: usize) -> Result<Option<String>, Error> {
    let Some(bytes) = data else { return Ok(None) };
    let text = decode_text(&bytes)?;
    if text.as_ref().is_some_and(|s| s.len() > limit) {
        let _discard = Zeroizing::new(text.unwrap_or_default());
        return Err(Error::TooLarge);
    }
    Ok(text)
}

fn decode_text(bytes: &[u8]) -> Result<Option<String>, Error> {
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes);
    let count = units.clone().position(|u| u == 0).ok_or(Error::Invalid)?;
    if count > MAX_TEXT_UNITS {
        return Err(Error::TooLarge);
    }
    let text = char::decode_utf16(units.take(count))
        .collect::<Result<String, _>>()
        .map_err(|_| Error::Invalid)?;
    Ok((!text.is_empty()).then_some(text))
}

/// Read only text from an explicitly requested copy. Rich applications
/// may advertise a PNG as well. Recheck attribution before and after any
/// delayed rendering, release the lock, then decode the owned bytes.
pub fn copied_text(expected: u32, source_pid: u32) -> Result<Option<String>, Error> {
    let data = selection_bytes(&Open::acquire(null_mut())?, expected, source_pid)?;
    match data {
        Some(bytes) => decode_text(&bytes),
        None => Ok(None),
    }
}

fn selection_bytes(
    guard: &impl Access,
    expected: u32,
    source_pid: u32,
) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
    guard.check(expected)?;
    guard.require_source(source_pid)?;
    let formats = guard.inspect()?;
    let data = formats
        .iter()
        .find(|(_, kind)| *kind == Kind::Text)
        .map(|(id, _)| text_bytes(guard, *id))
        .transpose()?;
    guard.require_source(source_pid)?;
    guard.check(expected)?;
    Ok(data)
}

/// Detect an attributable copy. A different or unknown owner is a conflict.
pub fn copied_version(previous: u32, source_pid: u32) -> Result<Option<u32>, Error> {
    let guard = Open::acquire(null_mut())?;
    let stamp = copied(&guard, previous, source_pid)?;
    #[cfg(feature = "native-tests")]
    if let Some(stamp) = stamp {
        live::observed_copy(stamp, source_pid)?;
    }
    Ok(stamp)
}

fn copied(guard: &impl Access, previous: u32, source_pid: u32) -> Result<Option<u32>, Error> {
    if previous == 0 || source_pid == 0 {
        return Err(Error::Unavailable);
    }
    let current = guard.stamp().ok_or(Error::Unavailable)?;
    if current == previous {
        return Ok(None);
    }
    guard.require_source(source_pid)?;
    guard.check(current)?;
    Ok(Some(current))
}

/// Fail closed on unrecognized, owner-rendered or unmaterializable formats.
pub fn backup(expected: u32) -> Result<Backup, Error> {
    capture(&Open::acquire(null_mut())?, expected)
}

/// Replace a known version by plain Unicode text, retaining exact line
/// endings, whitespace and valid surrogate pairs. Run off the UI thread.
pub fn write_text_if_current(expected: u32, text: &str) -> Result<u32, Error> {
    write_plain_text(expected, text, || true)
}

/// One explicit user action. A cheap check of focus, identity and cancellation
/// runs under the clipboard lock after rollback preparation, just before commit.
/// Use no COM, I/O, clipboard reads or waiting in check.
pub fn write_text_if_checked(
    expected: u32,
    text: &str,
    check: impl Fn() -> bool,
) -> Result<u32, Error> {
    #[cfg(feature = "native-tests")]
    {
        let _ = (expected, text, check);
        Err(Error::Unavailable)
    }
    #[cfg(not(feature = "native-tests"))]
    {
        if !check() {
            return Err(Error::Changed);
        }
        write_plain_text(expected, text, check)
    }
}

/// Publish a known version's straight RGBA and PNG only for the current
/// operation. Interactive test profiles have no image publication capability.
pub fn write_image_if_checked(
    expected: u32,
    width: u32,
    height: u32,
    rgba: &[u8],
    png: &[u8],
    check: impl Fn() -> bool,
) -> Result<u32, Error> {
    #[cfg(feature = "native-tests")]
    {
        let _ = (expected, width, height, rgba, png, check);
        Err(Error::Unavailable)
    }
    #[cfg(not(feature = "native-tests"))]
    {
        publish_image::write(expected, width, height, rgba, png, check)
    }
}

fn validate_secret(text: &str) -> Result<(), Error> {
    if text.is_empty() || text.len() > 2560 || text.contains('\0') {
        return Err(Error::Invalid);
    }
    Ok(())
}

/// The requester captures its own window and clipboard sequence on click.
/// Keep the smaller credential bound independent of the text pin limit.
pub fn write_secret_if_checked(
    expected: u32,
    text: &str,
    owner: crate::Foreground,
    check: impl Fn() -> bool,
) -> Result<u32, Error> {
    validate_secret(text)?;
    write_private_text_if_checked(expected, text, || {
        owner.identity().1 == std::process::id()
            && crate::Foreground::capture() == Some(owner)
            && check()
    })
}

/// Explicit private copy only. Exclusion formats must be committed before
/// text, even when our own history listener isn't running. A live operation
/// and the original destination are required again after delayed rendering.
pub fn write_private_text_if_checked(
    expected: u32,
    text: &str,
    check: impl Fn() -> bool,
) -> Result<u32, Error> {
    #[cfg(feature = "native-tests")]
    {
        let _ = (expected, text, check);
        Err(Error::Unavailable)
    }
    #[cfg(not(feature = "native-tests"))]
    {
        if !check() {
            return Err(Error::Changed);
        }
        let (receipt, mut items) = private::stage(text)?;
        let owner = restore::Owner::new()?;
        let mut guard = Open::acquire(owner.0)?;
        let result = private::publish(&mut guard, expected, receipt, &mut items, check);
        private::finish(guard, owner.0, result, Some(text))
    }
}

/// Revalidate the active window after any delayed clipboard rendering,
/// immediately before committing the prepared replacement.
pub fn write_text_if_active(
    expected: u32,
    text: &str,
    owner: crate::Foreground,
) -> Result<u32, Error> {
    write_plain_text(expected, text, || {
        crate::Foreground::capture() == Some(owner)
    })
}

fn write_plain_text(expected: u32, text: &str, check: impl FnOnce() -> bool) -> Result<u32, Error> {
    #[cfg(feature = "native-tests")]
    let mut items = live::write_prefix(expected, text)?;
    #[cfg(not(feature = "native-tests"))]
    let mut items = Vec::with_capacity(1);
    items.push(restore::unicode(text)?);
    let owner = restore::Owner::new()?;
    let mut guard = Open::acquire(owner.0)?;
    #[cfg(feature = "native-tests")]
    live::before_write(expected, text)?;
    let result = restore::write_if(&mut guard, expected, &mut items, check);
    #[cfg(feature = "native-tests")]
    live::after_write(&guard, owner.0, expected, &result)?;
    #[cfg(feature = "native-tests")]
    if let Ok(stamp) = result {
        return live::close_sample(guard, owner.0, stamp);
    }
    #[cfg(not(feature = "native-tests"))]
    let result = private::finish(guard, owner.0, result, Some(text));
    result
}

fn capture(guard: &impl Access, expected: u32) -> Result<Backup, Error> {
    guard.check(expected)?;
    let list = guard.inspect()?;
    if list.iter().any(|(_, kind)| *kind == Kind::Unknown) {
        return Err(Error::Unsupported);
    }
    detach(guard, expected, list)
}

fn detach(guard: &impl Access, expected: u32, list: Vec<(u32, Kind)>) -> Result<Backup, Error> {
    let mut entries = Vec::with_capacity(list.len());
    let mut remaining = 192 * 1024 * 1024;
    for (id, kind) in list {
        let block = guard.prepare(id, kind, remaining)?;
        remaining = remaining.checked_sub(block.size).ok_or(Error::TooLarge)?;
        entries.push(block);
    }
    guard.check(expected)?;
    Ok(Backup {
        sequence: expected,
        prepared: std::sync::Mutex::new(Some(entries)),
    })
}

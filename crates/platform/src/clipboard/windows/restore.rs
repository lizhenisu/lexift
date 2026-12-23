use super::{Access, Backup, Error, Open, Prepared};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::DataExchange::{EmptyClipboard, SetClipboardData},
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
    },
    core::w,
};

/// EmptyClipboard with a null owner cannot transfer new data. This private
/// message-only window exists just for the synchronous write operation.
pub(super) struct Owner(pub(super) HWND, bool);
impl Owner {
    pub(super) fn new() -> Result<Self, Error> {
        #[cfg(feature = "native-tests")]
        if let Some(hwnd) = super::live::writer_window()? {
            return Ok(Self(hwnd, false));
        }
        Self::local()
    }

    pub(super) fn local() -> Result<Self, Error> {
        // SAFETY: Built-in class with no external callbacks or retained state.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            Err(Error::Unavailable)
        } else {
            Ok(Self(hwnd, true))
        }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: The owner was created by this thread.
        if self.1 {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
}

pub(super) trait Writer: Access {
    fn private(&self) -> &super::private::Last;
    fn clear(&mut self) -> Result<(), Error>;
    fn put(&mut self, block: &mut Prepared) -> Result<(), Error>;
}

impl Writer for Open {
    fn private(&self) -> &super::private::Last {
        static LAST: super::private::Last = super::private::Last::empty();
        &LAST
    }
    fn clear(&mut self) -> Result<(), Error> {
        // SAFETY: A writer opens with a live, non-null message-only HWND.
        if unsafe { EmptyClipboard() } == 0 {
            Err(Error::WriteFailed)
        } else {
            Ok(())
        }
    }
    fn put(&mut self, block: &mut Prepared) -> Result<(), Error> {
        // SAFETY: The detached object is valid for the indicated format.
        // Disarm the RAII guard only when ownership has actually transferred.
        if unsafe { SetClipboardData(block.id, block.raw()) }.is_null() {
            return Err(Error::WriteFailed);
        }
        block.transferred();
        Ok(())
    }
}

pub(in crate::clipboard) fn restore(
    backup: &Backup,
    copied: u32,
    source_pid: u32,
) -> Result<u32, Error> {
    let owner = Owner::new()?;
    let mut lock = Open::acquire(owner.0)?;
    #[cfg(feature = "native-tests")]
    super::live::before_restore(&lock, copied, source_pid)?;
    let stamp = replace(&mut lock, backup, copied, source_pid)?;
    #[cfg(feature = "native-tests")]
    super::live::after_restore(&lock, owner.0, stamp)?;
    #[cfg(feature = "native-tests")]
    let stamp = super::live::close_sample(lock, owner.0, stamp)?;
    #[cfg(not(feature = "native-tests"))]
    let stamp = finish_restoration(lock, owner.0, stamp)?;
    Ok(stamp)
}

// Used only to attribute the sequence of a completed restoration to the
// temporary history scope. It never grants a right to write again.
#[cfg(not(feature = "native-tests"))]
fn finish_restoration(lock: Open, owner: HWND, stamp: u32) -> Result<u32, Error> {
    let original = lock.formats();
    drop(lock);
    let after = super::raw_stamp().ok_or(Error::Unavailable)?;
    if after == stamp {
        return Ok(after);
    }
    let reopened = Open::raw_acquire(null_mut())?;
    // SAFETY: The private message-only owner is alive on this thread.
    confirm_restoration(&reopened, after, &original?, || unsafe {
        windows_sys::Win32::System::DataExchange::GetClipboardOwner() == owner
    })?;
    drop(reopened);
    if super::raw_stamp() != Some(after) {
        return Err(Error::Changed);
    }
    Ok(after)
}

#[cfg(any(not(feature = "native-tests"), test))]
pub(super) fn confirm_restoration(
    current: &impl Access,
    after: u32,
    original: &[(u32, super::Kind)],
    owns: impl Fn() -> bool,
) -> Result<(), Error> {
    use windows_sys::Win32::System::Ole::{
        CF_BITMAP, CF_DIB, CF_DIBV5, CF_LOCALE, CF_OEMTEXT, CF_PALETTE, CF_TEXT, CF_UNICODETEXT,
    };
    if !owns() {
        return Err(Error::Changed);
    }
    current.check(after)?;
    let published = current.formats()?;
    let text = [CF_TEXT, CF_UNICODETEXT, CF_OEMTEXT].map(u32::from);
    let image = [CF_DIB, CF_DIBV5, CF_BITMAP].map(u32::from);
    let has_text = original.iter().any(|(id, _)| text.contains(id));
    let has_image = original.iter().any(|(id, _)| image.contains(id));
    let equivalent = |record: &(u32, super::Kind)| {
        let id = record.0;
        original.contains(record)
            || (has_text && (text.contains(&id) || id == u32::from(CF_LOCALE)))
            || (has_image && (image.contains(&id) || id == u32::from(CF_PALETTE)))
    };
    if !published.iter().all(equivalent)
        || !original.iter().all(|record| published.contains(record))
        || !owns()
    {
        return Err(Error::Changed);
    }
    current.check(after)
}

pub(super) fn replace(
    lock: &mut impl Writer,
    backup: &Backup,
    copied: u32,
    source_pid: u32,
) -> Result<u32, Error> {
    if copied == 0 || copied == backup.sequence || source_pid == 0 {
        return Err(Error::Changed);
    }
    // Validate after acquiring the lock. A failed open, stale version or
    // unknown owner never consumes the user's original backup.
    lock.require_source(source_pid)?;
    lock.check(copied)?;
    publish_saved(lock, backup)
}

pub(super) fn publish_saved(lock: &mut impl Writer, backup: &Backup) -> Result<u32, Error> {
    publish_saved_impl(lock, backup, None)
}

fn publish_saved_impl(
    lock: &mut impl Writer,
    backup: &Backup,
    protected: Option<super::private::Receipt>,
) -> Result<u32, Error> {
    let mut held = backup.prepared.try_lock().map_err(|_| Error::Busy)?;
    if held.is_none() {
        return Err(Error::Changed);
    }
    lock.clear().map_err(|_| Error::RestoreFailed)?;
    lock.private().replace(None);
    let prepared = held.take().ok_or(Error::RestoreFailed)?;
    drop(held);
    let mut failed = false;
    for mut block in prepared {
        // A failed SetClipboardData keeps ownership with us. One retry is
        // safe while still holding the same lock. Report even partial failure.
        if lock.put(&mut block).is_err() && lock.put(&mut block).is_err() {
            // Never continue to the text after losing a private marker.
            if protected.is_some() {
                return Err(Error::RestoreFailed);
            }
            failed = true;
        }
    }
    if failed {
        return Err(Error::RestoreFailed);
    }
    let version = lock.stamp().ok_or(Error::RestoreFailed)?;
    if let Some(mut receipt) = protected {
        receipt.version = version;
        lock.private().replace(Some(receipt));
    }
    Ok(version)
}

pub(super) fn unicode(text: &str) -> Result<Prepared, Error> {
    let units = text.encode_utf16().take(super::MAX_TEXT_UNITS + 1).count();
    if units > super::MAX_TEXT_UNITS {
        return Err(Error::TooLarge);
    }
    if text.contains('\0') {
        return Err(Error::Invalid);
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    bytes
        .try_reserve_exact(2 * (units + 1))
        .map_err(|_| Error::TooLarge)?;
    bytes.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    Prepared::global(
        windows_sys::Win32::System::Ole::CF_UNICODETEXT.into(),
        &bytes,
    )
}

#[cfg(test)]
pub(super) fn write(
    lock: &mut impl Writer,
    expected: u32,
    items: &mut [Prepared],
) -> Result<u32, Error> {
    write_if(lock, expected, items, || true)
}

pub(super) fn write_if(
    lock: &mut impl Writer,
    expected: u32,
    items: &mut [Prepared],
    still_active: impl FnOnce() -> bool,
) -> Result<u32, Error> {
    // Stage a complete rollback, including GDI media. Enumerating or
    // materializing delayed data may itself change the version.
    let (original, protected) = super::private::original(lock, expected)?;
    lock.check(expected)?;
    if !still_active() {
        return Err(Error::Changed);
    }
    lock.clear()?;
    lock.private().replace(None);
    for item in items {
        if lock.put(item).is_err() {
            // Never drop the lock and then attempt to roll back an unrelated
            // writer. Already transferred handles now belong to Windows.
            publish_saved_impl(lock, &original, protected)?;
            return Err(Error::WriteFailed);
        }
    }
    if let Some(stamp) = lock.stamp() {
        Ok(stamp)
    } else {
        publish_saved_impl(lock, &original, protected)?;
        Err(Error::WriteFailed)
    }
}

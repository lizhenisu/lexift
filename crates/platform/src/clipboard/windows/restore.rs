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
    fn clear(&mut self) -> Result<(), Error>;
    fn put(&mut self, block: &mut Prepared) -> Result<(), Error>;
}

impl Writer for Open {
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
    Ok(stamp)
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
    let mut held = backup.prepared.try_lock().map_err(|_| Error::Busy)?;
    if held.is_none() {
        return Err(Error::Changed);
    }
    lock.clear().map_err(|_| Error::RestoreFailed)?;
    let prepared = held.take().ok_or(Error::RestoreFailed)?;
    drop(held);
    let mut failed = false;
    for mut block in prepared {
        // A failed SetClipboardData keeps ownership with us. One retry is
        // safe while still holding the same lock. Report even partial failure.
        if lock.put(&mut block).is_err() && lock.put(&mut block).is_err() {
            failed = true;
        }
    }
    if failed {
        return Err(Error::RestoreFailed);
    }
    lock.stamp().ok_or(Error::RestoreFailed)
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
    let original = super::capture(lock, expected)?;
    lock.check(expected)?;
    if !still_active() {
        return Err(Error::Changed);
    }
    lock.clear()?;
    for item in items {
        if lock.put(item).is_err() {
            // Never drop the lock and then attempt to roll back an unrelated
            // writer. Already transferred handles now belong to Windows.
            publish_saved(lock, &original)?;
            return Err(Error::WriteFailed);
        }
    }
    if let Some(stamp) = lock.stamp() {
        Ok(stamp)
    } else {
        publish_saved(lock, &original)?;
        Err(Error::WriteFailed)
    }
}

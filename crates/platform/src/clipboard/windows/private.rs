//! Private clipboard writes carry three Windows exclusion formats. Only an
//! explicit replacement can back up this process's own marked publication.
//! Neither the history reader nor selection capture has this capability.
#[cfg(any(not(feature = "native-tests"), test))]
use super::Prepared;
use super::{Access, Backup, Error, Kind, restore::Writer};
use std::sync::Mutex;
use windows_sys::Win32::System::Ole::{CF_LOCALE, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT};

#[derive(Clone, Copy)]
pub(super) struct Receipt {
    pub(super) version: u32,
    formats: [u32; 3],
    pub(super) tag: [u8; 20],
}

/// At most one nonce and its identity, never the text or a user handle.
#[derive(Default)]
pub(super) struct Last(Mutex<Option<Receipt>>);

impl Last {
    pub(super) const fn empty() -> Self {
        Self(Mutex::new(None))
    }
    pub(super) fn get(&self, version: u32) -> Option<Receipt> {
        (*self.0.lock().unwrap_or_else(|e| e.into_inner()))
            .filter(|p| p.version != 0 && p.version == version)
    }
    pub(super) fn replace(&self, next: Option<Receipt>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = next;
    }
}

#[cfg(any(not(feature = "native-tests"), test))]
pub(super) fn stage(text: &str) -> Result<(Receipt, Vec<Prepared>), Error> {
    use windows_sys::{
        Win32::System::{Com::CoCreateGuid, DataExchange::RegisterClipboardFormatW},
        core::{GUID, w},
    };
    if text.is_empty() || text.contains('\0') {
        return Err(Error::Invalid);
    }
    let mut tag = [0u8; 20];
    tag[..4].copy_from_slice(&1u32.to_le_bytes());
    let mut unique = GUID::from_u128(0);
    // SAFETY: A single writable GUID, with no borrowed data. This is a
    // per-publication identity, not an authentication key.
    if unsafe { CoCreateGuid(&mut unique) } != 0 {
        return Err(Error::Unavailable);
    }
    tag[4..8].copy_from_slice(&unique.data1.to_le_bytes());
    tag[8..10].copy_from_slice(&unique.data2.to_le_bytes());
    tag[10..12].copy_from_slice(&unique.data3.to_le_bytes());
    tag[12..].copy_from_slice(&unique.data4);
    let mut formats = [0; 3];
    for (slot, name) in formats.iter_mut().zip([
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ]) {
        // SAFETY: Register a static NUL-terminated format name. Registration
        // does not access clipboard contents or change the current owner.
        *slot = unsafe { RegisterClipboardFormatW(name) };
        if *slot < 0xc000 {
            return Err(Error::Unavailable);
        }
    }
    let receipt = Receipt {
        version: 0,
        formats,
        tag,
    };
    Ok((
        receipt,
        vec![
            Prepared::global(formats[0], &tag)?,
            Prepared::global(formats[1], &0u32.to_le_bytes())?,
            Prepared::global(formats[2], &0u32.to_le_bytes())?,
            super::restore::unicode(text)?,
        ],
    ))
}

fn aliases(list: &[(u32, Kind)]) -> bool {
    list.len() <= 3
        && list.iter().enumerate().all(|(i, &(id, kind))| {
            kind == Kind::Global
                && [
                    u32::from(CF_LOCALE),
                    u32::from(CF_TEXT),
                    u32::from(CF_OEMTEXT),
                ]
                .contains(&id)
                && !list[..i].iter().any(|p| p.0 == id)
        })
}

impl Receipt {
    fn verify(self, lock: &impl Access, list: &[(u32, Kind)]) -> Result<(), Error> {
        let [exclude, history, cloud] = self.formats;
        let suffix = list
            .strip_prefix(&[
                (exclude, Kind::Excluded),
                (history, Kind::Permission),
                (cloud, Kind::Permission),
                (u32::from(CF_UNICODETEXT), Kind::Text),
            ])
            .ok_or(Error::Sensitive)?;
        if !aliases(suffix) {
            return Err(Error::Sensitive);
        }
        for (format, expected) in [
            (exclude, &self.tag[..]),
            (history, &[0u8; 4][..]),
            (cloud, &[0u8; 4][..]),
        ] {
            let data = lock.bytes(format, 64).map_err(|_| Error::Sensitive)?;
            if !data.starts_with(expected) || data[expected.len()..].iter().any(|&v| v != 0) {
                return Err(Error::Sensitive);
            }
        }
        Ok(())
    }
}

pub(super) fn original(
    lock: &impl Writer,
    version: u32,
) -> Result<(Backup, Option<Receipt>), Error> {
    let Some(receipt) = lock.private().get(version) else {
        return Ok((super::capture(lock, version)?, None));
    };
    lock.check(version)?;
    let mut formats = lock.formats()?;
    receipt.verify(lock, &formats)?;
    lock.check(version)?;
    // The tag has been verified as a private HGLOBAL. Never authorize
    // Kind::Excluded in the general clipboard reader or its capture path.
    formats[0].1 = Kind::Global;
    Ok((super::detach(lock, version, formats)?, Some(receipt)))
}

#[cfg(any(not(feature = "native-tests"), test))]
pub(super) fn publish(
    lock: &mut impl Writer,
    version: u32,
    receipt: Receipt,
    items: &mut [Prepared],
    check: impl FnOnce() -> bool,
) -> Result<u32, Error> {
    let stamp = super::restore::write_if(lock, version, items, check)?;
    lock.private().replace(Some(Receipt {
        version: stamp,
        ..receipt
    }));
    Ok(stamp)
}

#[cfg(any(not(feature = "native-tests"), test))]
pub(super) fn verify_release(
    lock: &impl Access,
    stamp: u32,
    owner: impl Fn() -> bool,
    receipt: Option<Receipt>,
    text: Option<&str>,
) -> Result<(), Error> {
    if !owner() {
        return Err(Error::Changed);
    }
    lock.check(stamp)?;
    let formats = lock.formats()?;
    if let Some(receipt) = receipt {
        receipt.verify(lock, &formats)?;
    } else {
        let rest = formats
            .strip_prefix(&[(u32::from(CF_UNICODETEXT), Kind::Text)])
            .ok_or(Error::Changed)?;
        if !aliases(rest) || text.is_none() {
            return Err(Error::Changed);
        }
    }
    if let Some(text) = text {
        let units = text.encode_utf16().count();
        let bytes = lock.bounded_unicode(CF_UNICODETEXT.into(), super::MAX_TEXT_UNITS)?;
        if bytes.len() < (units + 1) * 2
            || !bytes[..(units + 1) * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| u16::from_le_bytes(*v))
                .eq(text.encode_utf16().chain([0]))
        {
            return Err(Error::Changed);
        }
    }
    if !owner() {
        return Err(Error::Changed);
    }
    lock.check(stamp)
}

/// USER32 can synthesize aliases when the writer releases its lock. Never
/// substitute a new stamp without the same live HWND and unchanged payload.
#[cfg(not(feature = "native-tests"))]
pub(super) fn finish(
    guard: super::Open,
    hwnd: super::HWND,
    result: Result<u32, Error>,
    text: Option<&str>,
) -> Result<u32, Error> {
    let before = guard.stamp();
    let saved = before.and_then(|v| guard.private().get(v));
    drop(guard);
    if result.is_err() && saved.is_none() {
        return result;
    }
    let after = super::raw_stamp().ok_or(Error::Unavailable)?;
    if before == Some(after) {
        return result;
    }
    let guard = super::Open::raw_acquire(std::ptr::null_mut())?;
    // SAFETY: The caller's message-only owner remains alive throughout.
    let owns = || unsafe { windows_sys::Win32::System::DataExchange::GetClipboardOwner() == hwnd };
    verify_release(
        &guard,
        after,
        owns,
        saved,
        if result.is_ok() { text } else { None },
    )?;
    if let Some(receipt) = saved {
        guard.private().replace(Some(Receipt {
            version: after,
            ..receipt
        }));
    }
    drop(guard);
    if super::raw_stamp() != Some(after) {
        return Err(Error::Changed);
    }
    result.map(|_| after)
}

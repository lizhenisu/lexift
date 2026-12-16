//! Read a small explicit paste for a filename editor. Never enumerate shell
//! items, resolve a shortcut, open a document, or materialize an image.
use super::{Error, Paste};
use std::path::{Component, Path, Prefix};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
};

/// Iterate parent components in order, stopping at the first reparse point.
/// Never issue metadata calls for network, device or volume-relative paths.
pub fn local_output_directory(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir) {
        return false;
    }
    let root = [u16::from(drive), 58, 92, 0];
    // SAFETY: Stack-owned, terminated local drive root, one synchronous call.
    if !matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_RAMDISK | DRIVE_REMOVABLE
    ) {
        return false;
    }
    let mut checked = std::path::PathBuf::from(format!("{}:\\", char::from(drive)));
    let ordinary = |p: &Path| {
        std::fs::symlink_metadata(p)
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    };
    if !ordinary(&checked) {
        return false;
    }
    for part in parts {
        let Component::Normal(name) = part else {
            return false;
        };
        checked.push(name);
        if !ordinary(&checked) {
            return false;
        }
    }
    true
}

pub fn destination_paste(expected: u32) -> Result<Option<Paste>, Error> {
    #[cfg(feature = "native-tests")]
    {
        let _ = expected;
        Err(Error::Unavailable)
    }
    #[cfg(not(feature = "native-tests"))]
    {
        let data = read::capture(&super::Open::acquire(std::ptr::null_mut())?, expected)?;
        read::decode(data)
    }
}

#[cfg(any(not(feature = "native-tests"), test))]
pub(super) mod read {
    use super::super::{Access, CF_HDROP, Kind, decode_text};
    use super::*;
    use windows_sys::Win32::Globalization::{CP_ACP, MB_ERR_INVALID_CHARS, MultiByteToWideChar};
    use zeroize::Zeroizing;
    const MAX_UNITS: usize = 65536;
    pub(in crate::clipboard::windows) enum Payload {
        Text(Zeroizing<Vec<u8>>),
        Files(Zeroizing<Vec<u8>>),
    }

    pub(in crate::clipboard::windows) fn capture(
        source: &impl Access,
        expected: u32,
    ) -> Result<Option<Payload>, Error> {
        source.check(expected)?;
        let formats = source.inspect()?;
        let value = if formats.iter().any(|(id, _)| *id == u32::from(CF_HDROP)) {
            Some(Payload::Files(Zeroizing::new(
                source.bytes(CF_HDROP.into(), MAX_UNITS * 2 + 128)?,
            )))
        } else if let Some((id, _)) = formats.iter().find(|(_, kind)| *kind == Kind::Text) {
            Some(Payload::Text(source.bounded_unicode(*id, MAX_UNITS)?))
        } else {
            None
        };
        source.check(expected)?;
        Ok(value)
    }
    pub(in crate::clipboard::windows) fn decode(
        data: Option<Payload>,
    ) -> Result<Option<Paste>, Error> {
        match data {
            None => Ok(None),
            Some(Payload::Text(v)) => Ok(decode_text(&v)?.map(Paste::Text)),
            Some(Payload::Files(v)) => single_file(&v).map(Paste::File).map(Some),
        }
    }

    fn single_file(bytes: &[u8]) -> Result<String, Error> {
        // DROPFILES.pFiles identifies a byte offset. The following list
        // contains terminated strings and an additional empty terminator.
        let header = bytes.get(..20).ok_or(Error::Invalid)?;
        let offset =
            u32::from_le_bytes(header[..4].try_into().map_err(|_| Error::Invalid)?) as usize;
        if offset < 20 {
            return Err(Error::Invalid);
        }
        let raw = bytes.get(offset..).ok_or(Error::Invalid)?;
        let wide = header[16..20] != [0; 4];
        let units = if wide {
            if !offset.is_multiple_of(2) {
                return Err(Error::Invalid);
            }
            let iter = raw
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes);
            let count = iter.clone().position(|v| v == 0).ok_or(Error::Invalid)?;
            if count == 0 || count > MAX_UNITS || iter.clone().nth(count + 1) != Some(0) {
                return Err(Error::Invalid);
            }
            Zeroizing::new(iter.take(count).collect::<Vec<_>>())
        } else {
            let count = raw.iter().position(|v| *v == 0).ok_or(Error::Invalid)?;
            if count == 0 || count > MAX_UNITS || raw.get(count + 1) != Some(&0) {
                return Err(Error::Invalid);
            }
            let mut decoded = Zeroizing::new(vec![0u16; count]);
            // SAFETY: Both owned buffers outlive the bounded conversion;
            // the sizes describe exactly the slices supplied above.
            let written = unsafe {
                MultiByteToWideChar(
                    CP_ACP,
                    MB_ERR_INVALID_CHARS,
                    raw.as_ptr(),
                    count as i32,
                    decoded.as_mut_ptr(),
                    count as i32,
                )
            };
            if written <= 0 {
                return Err(Error::Invalid);
            }
            decoded.truncate(written as usize);
            decoded
        };
        String::from_utf16(&units).map_err(|_| Error::Invalid)
    }
}

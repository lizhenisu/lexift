//! In-memory equality witnesses for original media. Never derive Debug,
//! serialize fingerprints, or expose any original bytes to the controller.

use super::{super::Backup, Error, Prepared, valid};
use std::ptr::null;
use windows_sys::Win32::{
    Graphics::Gdi::{BITMAP, GetObjectW, GetPaletteEntries, PALETTEENTRY},
    Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    System::{
        Memory::{GlobalLock, GlobalUnlock},
        Ole::{CF_BITMAP, CF_PALETTE},
    },
};
use zeroize::Zeroizing;

#[derive(PartialEq, Eq)]
struct Stamp {
    format: u32,
    bytes: usize,
    shape: [i32; 4],
    digest: Zeroizing<[u8; 32]>,
}

fn stamp(format: u32, bytes: &[u8], shape: [i32; 4]) -> Result<Stamp, Error> {
    let mut digest = Zeroizing::new([0u8; 32]);
    let len = u32::try_from(bytes.len()).map_err(|_| Error::TooLarge)?;
    // SAFETY: The SHA-256 pseudo-handle needs no provider lifetime. Both
    // buffers remain owned until this synchronous operation returns.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            bytes.as_ptr(),
            len,
            digest.as_mut_ptr(),
            32,
        )
    };
    valid(status >= 0)?;
    Ok(Stamp {
        format,
        bytes: bytes.len(),
        shape,
        digest,
    })
}

fn fingerprint(block: &Prepared) -> Result<Stamp, Error> {
    let raw = block.raw();
    valid(!raw.is_null())?;
    // SAFETY: All objects are detached private duplicates produced by
    // Prepared::capture, never pointers borrowed from a clipboard owner.
    unsafe {
        if block.id == u32::from(CF_BITMAP) {
            let mut data = BITMAP::default();
            valid(
                GetObjectW(raw, size_of::<BITMAP>() as i32, (&raw mut data).cast())
                    == size_of::<BITMAP>() as i32
                    && data.bmHeight > 0
                    && data.bmWidthBytes > 0
                    && !data.bmBits.is_null(),
            )?;
            let length = (data.bmWidthBytes as usize)
                .checked_mul(data.bmHeight as usize)
                .ok_or(Error::Invalid)?;
            valid(length <= block.size)?;
            let shape = [
                data.bmWidth,
                data.bmHeight,
                data.bmWidthBytes,
                data.bmBitsPixel.into(),
            ];
            stamp(
                block.id,
                std::slice::from_raw_parts(data.bmBits.cast(), length),
                shape,
            )
        } else if block.id == u32::from(CF_PALETTE) {
            let mut entries = [PALETTEENTRY::default(); 256];
            let count = GetPaletteEntries(raw, 0, 256, entries.as_mut_ptr());
            valid(count > 0 && count <= 256)?;
            stamp(
                block.id,
                std::slice::from_raw_parts(
                    entries.as_ptr().cast(),
                    count as usize * size_of::<PALETTEENTRY>(),
                ),
                [0; 4],
            )
        } else {
            let ptr = GlobalLock(raw);
            valid(!ptr.is_null())?;
            let result = stamp(
                block.id,
                std::slice::from_raw_parts(ptr.cast(), block.size),
                [0; 4],
            );
            GlobalUnlock(raw);
            result
        }
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Witness(Vec<Stamp>);
impl Witness {
    pub fn from(backup: &Backup) -> Result<Self, Error> {
        let locked = backup.prepared.try_lock().map_err(|_| Error::Busy)?;
        let media = locked.as_ref().ok_or(Error::Invalid)?;
        media
            .iter()
            .map(fingerprint)
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
}

#[test]
fn native_witness_checks_content_format_order_and_length_in_private_allocations() {
    fn sample(media: &[(u32, &[u8])]) -> Witness {
        let blocks = media
            .iter()
            .map(|(id, data)| Prepared::global(*id, data).unwrap())
            .collect();
        let staged = Backup {
            sequence: 23,
            prepared: std::sync::Mutex::new(Some(blocks)),
        };
        Witness::from(&staged).unwrap()
    }
    let reference = sample(&[(0xc001, b"ABC"), (0xc002, b"DEF")]);
    assert_eq!(reference.count(), 2);
    assert!(reference == sample(&[(0xc001, b"ABC"), (0xc002, b"DEF")]));
    assert!(reference != sample(&[(0xc001, b"ABX"), (0xc002, b"DEF")]));
    assert!(reference != sample(&[(0xc001, b"ABC\0"), (0xc002, b"DEF")]));
    assert!(reference != sample(&[(0xc002, b"DEF"), (0xc001, b"ABC")]));
    assert!(reference != sample(&[(0xc003, b"ABC"), (0xc002, b"DEF")]));
}

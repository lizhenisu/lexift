//! Per-run, page-file-backed control state. No original clipboard data,
//! synthetic payload, executable path or user identity enters the mapping.
use super::{Error, valid};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    sync::atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst},
};
#[cfg(test)]
use windows_sys::Win32::System::Threading::SetEvent;
use windows_sys::Win32::{
    Foundation::*,
    Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
    System::{
        Memory::*,
        Threading::{CreateEventW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
    },
};

pub(super) const READY: u32 = 1;
pub(super) const COPY: u32 = 2;
pub(super) const RESTORED: u32 = 3;
pub(super) const WRITE_TEXT: u32 = 4;
pub(super) const WRITE_TRIM: u32 = 5;
pub(super) const WRITE_SELECTION: u32 = 6;
pub(super) const WRITTEN: u32 = 7;
pub(super) const ROLLED_BACK: u32 = 8;
pub(super) const SEALED_RESTORE: u32 = 9;
pub(super) const SEALED_WRITE: u32 = 10;
pub(super) const DRAIN_COPY: u32 = 11;
pub(super) const CLOSED: u32 = u32::MAX;

#[repr(C)]
#[derive(Default)]
pub(super) struct Control {
    marker: [AtomicU32; 8],
    pub round: AtomicU32,
    pub phase: AtomicU32,
    pub guardian: AtomicIsize,
    pub guardian_pid: AtomicU32,
    pub owner: AtomicIsize,
    pub owner_pid: AtomicU32,
    pub stamp: AtomicU32,
    pub app: AtomicU32,
    pub edit: AtomicIsize,
    pub edit_root: AtomicIsize,
    pub source: AtomicU32,
    pub copied: AtomicU32,
}

pub(super) struct Mapping {
    address: usize,
    _file: OwnedHandle,
    handoff: OwnedHandle,
    marker: [u8; 32],
    pub guardian: bool,
}

impl Mapping {
    pub fn attach(guardian: bool) -> Result<Self, Error> {
        let input = std::env::var("LEXIFT_TEST_CLIPBOARD_NONCE").map_err(|_| Error::Unavailable)?;
        Self::open(guardian, &input)
    }

    fn open(guardian: bool, input: &str) -> Result<Self, Error> {
        valid(input.len() == 32 && input.bytes().all(|b| b.is_ascii_hexdigit()))?;
        let name: Vec<_> = format!(r"Local\LexiftNext.Clipboard.Test.v2.{input}")
            .encode_utf16()
            .chain([0])
            .collect();
        let event: Vec<_> = format!(r"Local\LexiftNext.Clipboard.Handoff.v2.{input}")
            .encode_utf16()
            .chain([0])
            .collect();
        // The public clipboard marker must not reveal the private mapping
        // name. Generate a second, unrelated value for each session.
        let mut marker = [0_u8; 32];
        if guardian {
            // SAFETY: The system RNG fills the fixed, caller-owned buffer.
            let status = unsafe {
                BCryptGenRandom(
                    std::ptr::null_mut(),
                    marker.as_mut_ptr(),
                    marker.len() as u32,
                    BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                )
            };
            if status < 0 {
                return Err(Error::Unavailable);
            }
        }
        let len = size_of::<Control>();
        let access = FILE_MAP_READ | FILE_MAP_WRITE;
        // SAFETY: The controller must create a new, noninheritable mapping,
        // with the calling logon's default ACL. Clients can only open it.
        unsafe {
            SetLastError(0);
            let file = if guardian {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    null(),
                    PAGE_READWRITE,
                    0,
                    len as u32,
                    name.as_ptr(),
                )
            } else {
                OpenFileMappingW(access, 0, name.as_ptr())
            };
            let error = GetLastError();
            if file.is_null() {
                return Err(Error::Unavailable);
            }
            let file = OwnedHandle::from_raw_handle(file);
            valid(!guardian || error != ERROR_ALREADY_EXISTS)?;
            SetLastError(0);
            let handoff = if guardian {
                CreateEventW(null(), 0, 0, event.as_ptr())
            } else {
                OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, event.as_ptr())
            };
            let error = GetLastError();
            if handoff.is_null() {
                return Err(Error::Unavailable);
            }
            let handoff = OwnedHandle::from_raw_handle(handoff);
            valid(!guardian || error != ERROR_ALREADY_EXISTS)?;
            let ptr = MapViewOfFile(file.as_raw_handle(), access, 0, 0, len).Value;
            if ptr.is_null() {
                return Err(Error::Unavailable);
            }
            if guardian {
                ptr.cast::<Control>().write(Control::default());
            }
            let control = &*ptr.cast::<Control>();
            for (chunk, word) in marker
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&control.marker)
            {
                if guardian {
                    word.store(u32::from_le_bytes(*chunk), SeqCst);
                } else {
                    *chunk = word.load(SeqCst).to_le_bytes();
                }
            }
            Ok(Self {
                address: ptr as usize,
                _file: file,
                handoff,
                marker,
                guardian,
            })
        }
    }

    pub fn control(&self) -> &Control {
        // SAFETY: The view stays mapped for the lifetime of self. The object
        // contains only aligned atomics with fixed-size cross-process values.
        unsafe { &*(self.address as *const Control) }
    }

    pub fn phase(&self) -> u32 {
        self.control().phase.load(SeqCst)
    }

    pub fn wait_for_handoff(&self) -> Result<(), Error> {
        // SAFETY: A live, process-owned synchronization handle. Only the
        // background test worker waits, after releasing the clipboard.
        if unsafe { WaitForSingleObject(self.handoff.as_raw_handle(), 2500) } == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err(Error::Unavailable)
        }
    }

    #[cfg(test)]
    pub fn acknowledge(&self) -> Result<(), Error> {
        // SAFETY: Only the creating guardian can signal the auto-reset event.
        if unsafe { SetEvent(self.handoff.as_raw_handle()) } != 0 {
            Ok(())
        } else {
            Err(Error::Unavailable)
        }
    }

    pub fn round(&self) -> u32 {
        self.control().round.load(SeqCst)
    }

    pub fn marker(&self, round: u32) -> [u8; 32] {
        let mut result = self.marker;
        result[28..].copy_from_slice(&round.to_le_bytes());
        result
    }

    pub fn record_owner(&self, hwnd: HWND, pid: u32, version: u32, phase: u32) {
        let state = self.control();
        state.owner.store(hwnd as isize, SeqCst);
        state.owner_pid.store(pid, SeqCst);
        state.stamp.store(version, SeqCst);
        state.phase.store(phase, SeqCst);
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: This view was obtained from MapViewOfFile exactly once.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.address as *mut _,
            });
        }
    }
}

#[test]
fn native_private_mapping_and_event_require_an_existing_controller() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let name = format!("{stamp:032x}");
    assert!(Mapping::open(false, &name).is_err());
    let guardian = Mapping::open(true, &name).unwrap();
    assert!(Mapping::open(true, &name).is_err());
    let client = Mapping::open(false, &name).unwrap();
    guardian.control().round.store(8, SeqCst);
    assert_eq!(client.round(), 8);
    assert!(client.marker(8) == guardian.marker(8));
    assert!(client.marker(8) != guardian.marker(9));
    assert!(client.marker(8) != name.as_bytes());
    let worker = std::thread::spawn(move || client.wait_for_handoff());
    guardian.acknowledge().unwrap();
    worker.join().unwrap().unwrap();
    drop(guardian);
    assert!(Mapping::open(false, &name).is_err());
}

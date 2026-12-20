//! Instrument real Win32 calls on the one test thread. The Windows loader
//! may keep a module mapped after the caller released its own reference.
//! No attempt is made to close a handle that this code did not acquire.
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HANDLE, HMODULE},
        System::LibraryLoader::{LOAD_LIBRARY_FLAGS, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{PCWSTR, Result},
};

#[derive(Default)]
struct Counts {
    attempted: usize,
    loaded: usize,
    returned: usize,
    failed_release: usize,
    unmatched: usize,
    live: [Option<HMODULE>; 2],
}
thread_local! {static TRIAL:RefCell<Option<Counts>>=const { RefCell::new(None) };}

pub(super) fn start() {
    TRIAL.with_borrow_mut(|trace| assert!(trace.replace(Counts::default()).is_none()));
}
pub(super) fn check(attempted: usize, loaded: usize, held: usize) {
    TRIAL.with_borrow(|trace| {
        let trace = trace.as_ref().unwrap();
        assert_eq!(trace.attempted, attempted);
        assert_eq!(trace.loaded, loaded);
        assert_eq!(trace.returned, loaded - held);
        assert_eq!(trace.failed_release, 0);
        assert_eq!(trace.unmatched, 0);
        assert_eq!(trace.live.iter().flatten().count(), held);
    });
}
pub(super) fn finish() {
    TRIAL.with_borrow_mut(|trace| {
        let counts = trace.take().unwrap();
        assert!(counts.live.iter().all(Option::is_none));
        assert_eq!(counts.loaded, counts.returned);
        eprintln!(
            "module references attempted={} acquired={} released={} held=0",
            counts.attempted, counts.loaded, counts.returned
        );
    })
}

/// # Safety
/// Same requirements as LoadLibraryExW. The caller supplies a fixed string.
pub(in crate::codec::foundation) unsafe fn load(
    name: PCWSTR,
    file: Option<HANDLE>,
    flags: LOAD_LIBRARY_FLAGS,
) -> Result<HMODULE> {
    assert!(file.is_none() && flags == LOAD_LIBRARY_SEARCH_SYSTEM32);
    // SAFETY: Forward the same arguments to the real system function.
    let result = unsafe { LoadLibraryExW(name, file, flags) };
    TRIAL.with_borrow_mut(|trace| {
        let Some(trace) = trace else { return };
        trace.attempted += 1;
        if let Ok(handle) = &result {
            trace.loaded += 1;
            if let Some(place) = trace.live.iter_mut().find(|h| h.is_none()) {
                *place = Some(*handle);
            } else {
                trace.unmatched += 1;
            }
        }
    });
    result
}

/// # Safety
/// The caller owns exactly one matching HMODULE reference.
pub(in crate::codec::foundation) unsafe fn free(handle: HMODULE) -> Result<()> {
    // SAFETY: One call for this reference, including on failure. Do not
    // issue another call based on GetModuleHandleW or a presence snapshot.
    let result = unsafe { FreeLibrary(handle) };
    TRIAL.with_borrow_mut(|trace| {
        let Some(trace) = trace else { return };
        if result.is_err() {
            trace.failed_release += 1;
        } else if let Some(place) = trace.live.iter_mut().find(|h| **h == Some(handle)) {
            *place = None;
            trace.returned += 1;
        } else {
            trace.unmatched += 1;
        }
    });
    result
}

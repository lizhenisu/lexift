//! A previous WGC session can retire before its last compositor update.
//! Keep this wait off the UI thread and optional on older Windows builds.
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HANDLE, HMODULE},
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{s, w},
};

const BUDGET: Duration = Duration::from_millis(100);
const TICKS: usize = 3;

fn wait_ticks(mut elapsed: impl FnMut() -> Duration, mut wait: impl FnMut(u32) -> u32) -> bool {
    for _ in 0..TICKS {
        let remaining = BUDGET.saturating_sub(elapsed()).as_millis() as u32;
        if remaining == 0 || wait(remaining) != 0 {
            return false;
        }
    }
    elapsed() <= BUDGET
}

struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: Release just the reference obtained by LoadLibraryExW.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

/// True allows reuse of the approved item, never the pool or the session.
/// A missing export, timeout or occlusion requires a fresh item instead.
pub(super) fn can_reuse() -> bool {
    type Tick = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;
    // SAFETY: Only resolve the documented system entry point on builds
    // that expose it. The loaded library is retained through the last call.
    // https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-dcompositionwaitforcompositorclock
    let Ok(library) =
        (unsafe { LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) })
    else {
        return false;
    };
    let module = Module(library);
    let Some(address) =
        (unsafe { GetProcAddress(module.0, s!("DCompositionWaitForCompositorClock")) })
    else {
        return false;
    };
    // SAFETY: Signature as in dcomp.h. There are no event handles or
    // caller allocations to keep alive. Only STATUS_SUCCESS qualifies.
    let wait: Tick = unsafe { std::mem::transmute(address) };
    let start = Instant::now();
    wait_ticks(
        || start.elapsed(),
        |ms| unsafe { wait(0, std::ptr::null(), ms) },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn status_and_one_shared_deadline_control_reuse() {
        let now = Cell::new(Duration::ZERO);
        let mut received = Vec::new();
        assert!(wait_ticks(
            || now.get(),
            |budget| {
                received.push(budget);
                now.set(now.get() + Duration::from_millis(16));
                0
            }
        ));
        assert_eq!(received, [100, 84, 68]);
        for fail in 0..TICKS {
            let mut attempts = 0;
            assert!(!wait_ticks(
                || Duration::ZERO,
                |_| {
                    attempts += 1;
                    u32::from(attempts > fail)
                }
            ));
            assert_eq!(attempts, fail + 1);
        }
        assert!(!wait_ticks(|| BUDGET, |_| unreachable!()));
        now.set(Duration::ZERO);
        assert!(!wait_ticks(
            || now.get(),
            |_| {
                now.set(now.get() + Duration::from_millis(34));
                0
            }
        ));
    }
}

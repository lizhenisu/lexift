//! An owned one-shot timer that leaves system timer resolution unchanged.
use std::time::Duration;
use windows::{
    Win32::{Foundation::*, System::Threading::*},
    core::Result,
};

pub(super) struct WaitableTimer(HANDLE);

// Windows timer handles can be moved between threads. Access to a shared
// timer is serialized by its owner so an arm and wait cannot interleave.
unsafe impl Send for WaitableTimer {}

impl WaitableTimer {
    pub(super) fn new() -> Result<Self> {
        unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .map(Self)
        }
    }

    pub(super) fn handle(&self) -> HANDLE {
        self.0
    }

    pub(super) fn arm(&self, duration: Duration) -> Result<()> {
        let ticks = duration.as_nanos().div_ceil(100).clamp(1, i64::MAX as u128) as i64;
        unsafe { SetWaitableTimer(self.0, &-ticks, 0, None, None, false) }
    }

    pub(super) fn wait(&self, duration: Duration) -> Result<()> {
        if duration.is_zero() {
            return Ok(());
        }
        self.arm(duration)?;
        if unsafe { WaitForSingleObject(self.0, INFINITE) } == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err(windows::core::Error::from_thread())
        }
    }

    pub(super) fn cancel(&self) {
        let _ = unsafe { CancelWaitableTimer(self.0) };
    }
}

impl Drop for WaitableTimer {
    fn drop(&mut self) {
        self.cancel();
        let _ = unsafe { CloseHandle(self.0) };
    }
}

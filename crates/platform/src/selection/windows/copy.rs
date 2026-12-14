//! Explicit, version-guarded copy to the original control. Never activated
//! from the passive UI Automation path.
use super::{
    CopyTarget, Error, Foreground, Operation, SelectionTarget, capture, is_current, valid, worker,
};
use crate::clipboard::Backup;
use std::{
    mem::size_of,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::{EM_GETPASSWORDCHAR, EM_GETSEL},
        Input::KeyboardAndMouse::{GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::{
            ES_PASSWORD, GWL_STYLE, GetClassNameW, GetWindowLongW, SMTO_ABORTIFHUNG, SMTO_BLOCK,
            SMTO_ERRORONEXIT, SendMessageTimeoutW, SetForegroundWindow, WM_COPY,
        },
    },
};

pub(crate) fn last_input() -> Result<u32, Error> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: A single initialized record is borrowed for this query only.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return Err(Error::Unavailable);
    }
    Ok(info.dwTime)
}

fn message(hwnd: HWND, id: u32) -> Result<usize, Error> {
    let mut result = 0;
    // SAFETY: Only system-defined, pointer-free messages are used. Dispatch
    // has a finite timeout. No user buffer crosses the process boundary.
    if unsafe {
        SendMessageTimeoutW(
            hwnd,
            id,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            120,
            &mut result,
        )
    } == 0
    {
        return Err(Error::Timeout);
    }
    Ok(result)
}

pub(super) fn plain_edit(target: SelectionTarget) -> Result<bool, Error> {
    let hwnd = target.focus as HWND;
    let mut name = [0_u16; 64];
    // SAFETY: name has exactly the capacity passed to the system.
    let count = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    if count <= 0 {
        return Err(Error::Stale);
    }
    let name = String::from_utf16_lossy(&name[..count as usize]).to_ascii_lowercase();
    if !matches!(
        name.as_str(),
        "edit" | "richedit" | "richedit20a" | "richedit20w" | "richedit50w"
    ) {
        return Ok(false);
    }
    // SAFETY: Win32 validates the non-owning handle. Query only the style.
    if unsafe { GetWindowLongW(hwnd, GWL_STYLE) } & ES_PASSWORD != 0
        || message(hwnd, EM_GETPASSWORDCHAR)? != 0
    {
        return Err(Error::Protected);
    }
    Ok(true)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Check {
    Begin = 1,
    Handoff = 2,
    Focus = 4,
    Transfer = 8,
}

impl CopyTarget {
    fn uninterrupted(
        &self,
        check: Check,
        authorized: &impl Fn(Check) -> bool,
    ) -> Result<(), Error> {
        // SAFETY: Only check whether a modifier or mouse button is currently
        // held. No text, keyboard state or input timestamps are recorded.
        let held = [1, 2, 4, 0x10, 0x11, 0x12, 0x5b, 0x5c]
            .into_iter()
            .any(|key| unsafe { GetAsyncKeyState(key) } < 0);
        if !authorized(check) || held || self.input_tick != last_input()? {
            return Err(Error::Stale);
        }
        Ok(())
    }

    fn return_to_source(&self, authorized: &impl Fn(Check) -> bool) -> Result<(), Error> {
        self.uninterrupted(Check::Handoff, authorized)?;
        if !is_current(self.target, self.owner) {
            return Err(Error::Stale);
        }
        // SAFETY: Only the captured original application may be activated.
        // Never retry a denied foreground request or attach input queues.
        if unsafe { SetForegroundWindow(self.target.root as HWND) } == 0 {
            return Err(Error::Stale);
        }
        let start = Instant::now();
        loop {
            self.uninterrupted(Check::Focus, authorized)?;
            if let Some(active) = Foreground::capture() {
                if capture(active) == Some(self.target) {
                    return Ok(());
                }
                let restoring = active.identity()
                    == (self.target.root, self.target.process, self.target.thread)
                    && super::focus(self.target.thread)?
                        .is_none_or(|hwnd| hwnd == self.target.root);
                if active != self.owner && !restoring {
                    return Err(Error::Stale);
                }
            }
            if start.elapsed() >= Duration::from_millis(150) {
                return Err(Error::Stale);
            }
            thread::sleep(Duration::from_millis(4));
        }
    }
}

pub(crate) fn request(action: CopyTarget, backup: &Backup, expected: u32) -> Result<(), Error> {
    #[cfg(feature = "native-tests")]
    if !crate::clipboard::live_copy_target_for_test(action.target.process, action.target.focus) {
        return Err(Error::Protected);
    }
    execute(
        action,
        |_| backup.verify(expected),
        |target| {
            #[cfg(feature = "native-tests")]
            if !crate::clipboard::live_copy_target_for_test(target.process, target.focus) {
                return Err(Error::Protected);
            }
            message(target.focus as HWND, WM_COPY).map_err(|_| Error::CopyUnconfirmed)?;
            Ok(())
        },
    )
}

fn execute(
    action: CopyTarget,
    authorized: impl Fn(Check) -> bool,
    transfer: impl FnOnce(SelectionTarget) -> Result<(), Error>,
) -> Result<(), Error> {
    let target = action.target;
    action.uninterrupted(Check::Begin, &authorized)?;
    if !is_current(target, action.owner) || !valid(target) {
        return Err(Error::Stale);
    }
    let standard = plain_edit(target)?;
    worker::run(target, Operation::Inspect)?;
    action.return_to_source(&authorized)?;
    if standard {
        let bounds = message(target.focus as HWND, EM_GETSEL)? as u32;
        if bounds == u32::MAX {
            // The packed return value cannot prove the original selection.
            return Err(Error::TooLarge);
        }
        if bounds >> 16 == bounds & 0xffff {
            return Err(Error::Unavailable);
        }
    } else {
        worker::run(target, Operation::ConfirmFocus)?;
    }
    if plain_edit(target)? != standard || Foreground::capture().and_then(capture) != Some(target) {
        return Err(Error::Stale);
    }
    action.uninterrupted(Check::Transfer, &authorized)?;
    transfer(target)
}

#[cfg(feature = "native-tests")]
impl CopyTarget {
    /// Diagnostic terminal for synthetic windows. The caller cannot supply a
    /// transfer implementation, obtain a backup or reach the WM_COPY path.
    /// Returns the outcome, reached checkpoints and terminal invocation count.
    #[doc(hidden)]
    pub fn inspect_without_copy(self, deny_at: u8) -> (Result<(), Error>, u8, u8) {
        let checks = std::cell::Cell::new(0_u8);
        let mut transfers = 0;
        let outcome = execute(
            self,
            |check| {
                let flag = check as u8;
                let before = checks.get();
                if before & (flag - 1) != flag - 1 {
                    return false;
                }
                checks.set(before | flag);
                flag != deny_at
            },
            |_| {
                transfers += 1;
                if deny_at == 16 {
                    Err(Error::CopyUnconfirmed)
                } else {
                    Ok(())
                }
            },
        );
        (outcome, checks.get(), transfers)
    }
}

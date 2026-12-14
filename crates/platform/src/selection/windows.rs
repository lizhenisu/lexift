mod copy;
mod provider;
mod worker;

use super::{CopyReturn, CopyTarget, Error, Foreground, SelectionSnapshot, SelectionTarget};
pub(super) use copy::{last_input, request};
use std::{io, mem::size_of, process};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::IsWindowEnabled,
        WindowsAndMessaging::{
            GA_ROOT, GUITHREADINFO, GetAncestor, GetGUIThreadInfo, GetWindowThreadProcessId,
            IsIconic, IsWindowVisible,
        },
    },
};

fn identity(hwnd: isize) -> Option<(u32, u32)> {
    let mut pid = 0;
    // SAFETY: Win32 validates the non-owning handle and writes one local u32.
    let tid = unsafe { GetWindowThreadProcessId(hwnd as HWND, &mut pid) };
    (tid != 0 && pid != 0).then_some((pid, tid))
}

fn focus(thread: u32) -> Result<Option<isize>, Error> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info has the required size and is exclusively borrowed.
    if thread == 0 || unsafe { GetGUIThreadInfo(thread, &mut info) } == 0 {
        return Err(Error::Stale);
    }
    Ok((!info.hwndFocus.is_null()).then_some(info.hwndFocus as isize))
}

fn valid(target: SelectionTarget) -> bool {
    let root = target.root as HWND;
    let control = target.focus as HWND;
    if target.process == process::id()
        || identity(target.root) != Some((target.process, target.thread))
        || identity(target.focus) != Some((target.process, target.focus_thread))
    {
        return false;
    }
    // SAFETY: Native queries validate handles and transfer no ownership.
    unsafe {
        GetAncestor(control, GA_ROOT) == root
            && IsWindowVisible(root) != 0
            && IsWindowVisible(control) != 0
            && IsWindowEnabled(root) != 0
            && IsWindowEnabled(control) != 0
            && IsIconic(root) == 0
    }
}

pub(super) fn capture(source: Foreground) -> Option<SelectionTarget> {
    let (root, process, thread) = source.identity();
    #[cfg(feature = "native-tests")]
    if !crate::native::fixture::permits(process, false) {
        return None;
    }
    if process == process::id() || Foreground::capture()? != source {
        return None;
    }
    let focus = focus(thread).ok()??;
    let (pid, focus_thread) = identity(focus)?;
    let target = SelectionTarget {
        root,
        focus,
        process,
        thread,
        focus_thread,
    };
    (pid == process && valid(target) && Foreground::capture() == Some(source)).then_some(target)
}

pub(super) fn is_current(target: SelectionTarget, owner: Foreground) -> bool {
    owner.identity().1 == process::id()
        && Foreground::capture() == Some(owner)
        && valid(target)
        && background_focus_matches(target)
}

pub(super) fn can_return(guard: CopyReturn) -> bool {
    let (panel, process_id, thread) = guard.owner.identity();
    if process_id != process::id() || identity(panel) != Some((process_id, thread)) {
        return false;
    }
    // SAFETY: All calls validate the original borrowed HWND. No activation
    // or input attachment is attempted by the guard.
    let available = unsafe {
        IsWindowVisible(panel as HWND) != 0
            && IsWindowEnabled(panel as HWND) != 0
            && IsIconic(panel as HWND) == 0
    };
    available
        && Foreground::capture().and_then(capture) == Some(guard.target)
        && last_input() == Ok(guard.input_tick)
}

const MAX_UNITS: usize = 65_536;
const MAX_RECTS: usize = 256;
const MAX_RUNTIME: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Read,
    Inspect,
    ConfirmFocus,
    ReadBounds = 4,
    Editable = 5,
}

fn background_focus_matches(target: SelectionTarget) -> bool {
    // A deactivated thread can have no focused HWND. This is different from
    // failure to query the thread. The active handoff always needs exact focus.
    focus(target.thread).is_ok_and(|value| value.is_none_or(|hwnd| hwnd == target.focus))
}

fn allowed(target: SelectionTarget, owner: u32) -> bool {
    if !valid(target) || target.process == owner {
        return false;
    }
    let Some(active) = Foreground::capture() else {
        return false;
    };
    let foreground = active.identity();
    if foreground == (target.root, target.process, target.thread) {
        return focus(target.thread) == Ok(Some(target.focus));
    }
    foreground.1 == owner && background_focus_matches(target)
}

pub(super) fn read(target: SelectionTarget) -> Result<Option<String>, Error> {
    worker::run(target, Operation::Read)
}

pub(super) fn editable(target: SelectionTarget) -> Result<Vec<i32>, Error> {
    if !target.is_foreground() {
        return Err(Error::Stale);
    }
    let runtime = worker::editable(target)?;
    if !target.is_foreground() {
        return Err(Error::Stale);
    }
    Ok(runtime)
}

pub(super) fn read_with_bounds(
    target: SelectionTarget,
) -> Result<Option<SelectionSnapshot>, Error> {
    if !target.is_foreground() {
        return Err(Error::Stale);
    }
    let result = worker::run_full(target, Operation::ReadBounds)?;
    if !target.is_foreground() {
        return Err(Error::Stale);
    }
    Ok(result)
}

pub(super) fn serve() -> io::Result<()> {
    worker::serve()
}

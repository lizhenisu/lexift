//! A self-rendering IME client for one synthetic window. No global hook,
//! candidate queries, text buffer, process attachment or IME setting change.
mod receipt;

use super::{Check, ROOTS, answer, require};
use receipt::Receipt;
use std::{
    cell::Cell,
    collections::hash_map::RandomState,
    hash::BuildHasher,
    ptr::null_mut,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
    Graphics::{Dwm::DwmFlush, Gdi::*},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::{Ime::*, KeyboardAndMouse::*},
        WindowsAndMessaging::*,
    },
};

const BEGIN: isize = -6;
const PRESS: isize = -7;
const STATE: isize = -8;
const CANCEL: isize = -9;
const FINISH: isize = -10;
const UI: u32 = ISC_SHOWUICOMPOSITIONWINDOW | (ISC_SHOWUICANDIDATEWINDOW * 15);
// Above the test control at (44,52) and far outside the stitched document.
const INLINE: RECT = RECT {
    left: 70,
    top: 12,
    right: 112,
    bottom: 42,
};

pub(super) fn parse(verb: &str) -> Option<isize> {
    match verb {
        "begin" => Some(BEGIN),
        "press" => Some(PRESS),
        "state" => Some(STATE),
        "cancel" => Some(CANCEL),
        "finish" => Some(FINISH),
        _ => None,
    }
}

pub(super) fn action(code: isize) -> bool {
    (FINISH..=BEGIN).contains(&code)
}

#[derive(Clone, Copy)]
struct Session {
    target: HWND,
    started: Instant,
    ticket: usize,
    context: usize,
    receipt: Receipt,
}

thread_local! {
    static SESSION: Cell<Option<Session>> = const { Cell::new(None) };
}

fn current(target: HWND) -> Option<Session> {
    SESSION.get().filter(|s| s.target == target)
}

pub(super) fn retire(hwnd: HWND) {
    if current(hwnd).is_some() {
        SESSION.set(None);
    }
}

fn update(change: impl FnOnce(&mut Receipt)) {
    if let Some(mut s) = SESSION.get() {
        change(&mut s.receipt);
        SESSION.set(Some(s));
    }
}

fn owner(hwnd: HWND) -> bool {
    let mut pid = 0;
    // SAFETY: Only a live top-level window from this thread's own card list.
    !hwnd.is_null()
        && ROOTS
            .iter()
            .any(|id| id.load(Ordering::Acquire) == hwnd as isize)
        && unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid) == GetCurrentThreadId()
                && pid == std::process::id()
                && GetAncestor(hwnd, GA_ROOT) == hwnd
                && IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
        }
}

fn focused(hwnd: HWND) -> bool {
    // SAFETY: The keyboard focus belongs to this thread. No input queue is attached.
    owner(hwnd) && unsafe { GetForegroundWindow() == hwnd && GetFocus() == hwnd }
}

fn ready(hwnd: HWND) -> bool {
    let mut cursor = POINT::default();
    // SAFETY: Require the exact end of the scripted pointer receipt on this
    // window and idle modifiers/buttons immediately before the one key pair.
    unsafe {
        [
            VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON,
            VK_ESCAPE, VK_L,
        ]
        .iter()
        .all(|k| GetAsyncKeyState(i32::from(*k)) >= 0)
            && GetCursorPos(&mut cursor) != 0
            && WindowFromPoint(cursor) == hwnd
            && ScreenToClient(hwnd, &mut cursor) != 0
            && (cursor.x - 856).abs() <= 1
            && (cursor.y - 537).abs() <= 1
            && GetQueueStatus(QS_KEY | QS_MOUSEBUTTON) >> 16 == 0
            && focused(hwnd)
    }
}

struct Context(HWND, HIMC);
impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: Release exactly the association borrowed on this UI thread.
        unsafe { ImmReleaseContext(self.0, self.1) };
    }
}
impl Context {
    fn open(hwnd: HWND) -> Option<Self> {
        if !focused(hwnd) {
            return None;
        }
        // SAFETY: The calling thread owns the exact focused source.
        let imc = unsafe { ImmGetContext(hwnd) };
        if imc.is_null() {
            None
        } else {
            Some(Self(hwnd, imc))
        }
    }
    fn size(&self) -> i32 {
        // SAFETY: A null destination and zero size return the required byte
        // count only. Never inspect a composition string or a candidate.
        unsafe { ImmGetCompositionStringW(self.1, GCS_COMPSTR, null_mut(), 0) }
    }
    fn empty(&self) -> bool {
        matches!(self.size(), 0 | IMM_ERROR_NODATA)
    }
}

pub(super) fn pointer(hwnd: HWND, complete: bool) {
    if current(hwnd).is_some() {
        update(|r| {
            if !complete || r.pointer || r.sent {
                r.reject("pointer");
            } else {
                r.pointer = true;
            }
        });
    }
}

// GetMessage has returned but TranslateMessage has not yet consumed the
// original virtual key. Never recover any other window's or user's key.
pub(super) fn translate(msg: &MSG) -> bool {
    let Some(s) = SESSION.get() else { return false };
    if !matches!(
        msg.message,
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP
    ) {
        return false;
    }
    // SAFETY: This value belongs to the current message on this thread.
    let tagged = unsafe { GetMessageExtraInfo() } as usize == s.ticket;
    if msg.hwnd != s.target
        || !s.receipt.sent
        || !tagged
        || !matches!(msg.message, WM_KEYDOWN | WM_KEYUP)
        || !focused(s.target)
    {
        update(|r| r.reject("unmarked"));
        return false;
    }
    let down = msg.message == WM_KEYDOWN;
    let processed = msg.wParam == usize::from(VK_PROCESSKEY);
    let key = if down && processed {
        // SAFETY: Only for our tagged WM_KEYDOWN(VK_PROCESSKEY) before translation.
        unsafe { ImmGetVirtualKey(s.target) }
    } else {
        msg.wParam as u32
    };
    update(|r| r.key(down, key, processed, tagged, msg.lParam));
    current(s.target).is_some_and(|s| s.receipt.clean())
}

pub(super) fn filter(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LPARAM> {
    let Some(mut s) = current(hwnd) else {
        return Some(lp);
    };
    let r = &mut s.receipt;
    let result = match msg {
        WM_IME_SETCONTEXT if wp != 0 => {
            r.context |= lp as u32 & ISC_SHOWUICOMPOSITIONWINDOW != 0;
            // The subclass forwards all unrelated IME flags as received.
            Some(lp & !(UI as LPARAM))
        }
        WM_IME_SETCONTEXT | WM_KILLFOCUS => {
            if r.context || r.sent {
                r.reject("focus");
            }
            Some(lp)
        }
        WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION | WM_IME_ENDCOMPOSITION => {
            r.event(msg, lp as u32);
            None
        }
        WM_IME_NOTIFY
            if matches!(
                wp as u32,
                IMN_OPENCANDIDATE | IMN_CHANGECANDIDATE | IMN_CLOSECANDIDATE
            ) =>
        {
            None
        }
        WM_CHAR | WM_SYSCHAR | WM_IME_CHAR | WM_DEADCHAR | WM_SYSDEADCHAR | WM_PASTE => {
            r.reject("committed");
            None
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL
            if r.sent =>
        {
            r.reject("interference");
            Some(lp)
        }
        _ => return Some(lp),
    };
    SESSION.set(Some(s));
    result
}

// Only a fixed literal from the test recipe is drawn. No input data enters
// the document or its generated combined output.
pub(super) fn paint(hwnd: HWND, dc: HDC, dirty: &RECT) {
    let Some(s) = current(hwnd) else { return };
    if dirty.left > INLINE.left
        || dirty.top > INLINE.top
        || dirty.right < INLINE.right
        || dirty.bottom < INLINE.bottom
        || !s.receipt.clean()
    {
        return;
    }
    if s.receipt.cancel && s.receipt.ended {
        update(|r| r.cleared = !dc.is_null());
        return;
    }
    if !s.receipt.active() || dc.is_null() {
        return;
    }
    // SAFETY: Only the current source's WM_PAINT DC. A small L and an
    // underline show an active, uncommitted preedit above the document.
    let ok = unsafe {
        let pen = GetStockObject(WHITE_BRUSH);
        !pen.is_null()
            && [
                RECT {
                    left: 78,
                    top: 15,
                    right: 81,
                    bottom: 31,
                },
                RECT {
                    left: 78,
                    top: 28,
                    right: 92,
                    bottom: 31,
                },
                RECT {
                    left: 74,
                    top: 36,
                    right: 105,
                    bottom: 38,
                },
            ]
            .iter()
            .all(|r| FillRect(dc, r, pen) != 0)
            && GdiFlush() != 0
    };
    update(|r| {
        if ok {
            r.painted = true
        } else {
            r.reject("paint")
        }
    });
}

fn refresh(hwnd: HWND) {
    // SAFETY: Restrict invalidation to the source's own inline indicator.
    let ok = focused(hwnd)
        && unsafe {
            InvalidateRect(hwnd, &INLINE, 0) != 0 && UpdateWindow(hwnd) != 0 && DwmFlush() >= 0
        };
    if !ok {
        update(|r| r.reject("present"));
    }
}

fn press(mut s: Session) {
    if !s.receipt.armed() || !ready(s.target) {
        update(|r| r.reject("not-armed"));
        return;
    }
    let Some(context) = Context::open(s.target).filter(Context::empty) else {
        update(|r| r.reject("busy-context"));
        return;
    };
    s.context = context.1 as usize;
    drop(context);
    let key = |dw_flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_L,
                dwFlags: dw_flags,
                dwExtraInfo: s.ticket,
                ..Default::default()
            },
        },
    };
    let pair = [key(0), key(KEYEVENTF_KEYUP)];
    if !ready(s.target) || !current(s.target).is_some_and(|v| v.receipt.armed()) {
        update(|r| r.reject("focus"));
        return;
    }
    s.receipt.sent = true;
    SESSION.set(Some(s));
    // SAFETY: One atomic, tagged down/up pair. Both entries are fixed by
    // this source. No controller-supplied key, handle or text is accepted.
    if unsafe { SendInput(2, pair.as_ptr(), size_of::<INPUT>() as i32) } != 2 {
        update(|r| r.reject("send"));
    }
}

fn observe(s: Session, cancel: bool) {
    let Some(context) = Context::open(s.target).filter(|c| c.1 as usize == s.context) else {
        update(|r| r.reject("context"));
        return;
    };
    if s.receipt.active() {
        if context.size() != 2 {
            update(|r| r.reject("length"));
        } else if cancel {
            if !s.receipt.painted
                || !ready(s.target)
                || !current(s.target).is_some_and(|v| v.receipt.active())
            {
                update(|r| r.reject("cancel-owner"));
                return;
            }
            update(|r| r.cancel = true);
            // SAFETY: Cancel only the one proven synthetic preedit, in this
            // focused window's original HIMC. Never synthesize a global Esc.
            if unsafe { ImmNotifyIME(context.1, NI_COMPOSITIONSTR, CPS_CANCEL, 0) } == 0 {
                update(|r| r.reject("cancel"));
            }
        } else if !s.receipt.painted {
            refresh(s.target);
        }
    } else if s.receipt.ended && !s.receipt.cleared && context.empty() {
        refresh(s.target);
    }
}

pub(super) fn command(target: HWND, code: isize) -> Check<()> {
    require(owner(target), "hosted source")?;
    if code == BEGIN {
        require(SESSION.get().is_none() && !focused(target), "hosted target")?;
        let ticket = RandomState::new().hash_one(std::process::id()) as usize;
        SESSION.set(Some(Session {
            target,
            started: Instant::now(),
            ticket: (ticket & 0x3fff_ffff) | 0x4000_0000,
            context: 0,
            receipt: Receipt::default(),
        }));
        return answer(r#"{"Ok":true}"#);
    }
    let s = current(target).ok_or("missing hosted session")?;
    if s.started.elapsed() > Duration::from_secs(15) || !focused(target) {
        update(|r| r.reject("focus"));
    } else if s.receipt.clean() {
        match code {
            PRESS => press(s),
            STATE | CANCEL | FINISH if s.receipt.sent => observe(s, code == CANCEL),
            _ => update(|r| r.reject("sequence")),
        }
    }
    let r = current(target).ok_or("retired hosted session")?.receipt;
    if code == FINISH {
        retire(target)
    }
    answer(&format!(
        concat!(
            r#"{{"Ok":true,"Focused":{},"Clean":{},"Fault":"{}","Context":{},"Pointer":{},"Sent":{},"#,
            r#""Letters":{},"Released":{},"Processed":{},"Started":{},"Composition":{},"#,
            r#""Painted":{},"Cancelled":{},"Ended":{},"Cleared":{},"Complete":{}}}"#
        ),
        focused(target),
        r.clean(),
        r.fault,
        r.context,
        r.pointer,
        r.sent,
        u8::from(r.down),
        r.up,
        r.processed,
        r.started,
        r.updated,
        r.painted,
        r.cancel,
        r.ended,
        r.cleared,
        r.done()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_flags_and_focus_are_scoped_to_one_pending_control() {
        // Opaque identities only. No Win32 calls or real input contexts.
        let ours = std::ptr::without_provenance_mut(1);
        let other = std::ptr::without_provenance_mut(2);
        SESSION.set(Some(Session {
            target: ours,
            started: Instant::now(),
            ticket: 17,
            context: 0,
            receipt: Receipt::default(),
        }));
        let flags = 0xc000000f_u32 as isize;
        assert_eq!(filter(other, WM_IME_SETCONTEXT, 1, flags), Some(flags));
        assert_eq!(filter(other, WM_IME_COMPOSITION, 0, 42), Some(42));
        pointer(other, true);
        retire(other);
        let initial = current(ours).unwrap().receipt;
        assert!(!initial.pointer && !initial.context && initial.clean());
        assert_eq!(filter(ours, WM_IME_SETCONTEXT, 1, flags), Some(0x40000000));
        assert_eq!(
            filter(ours, WM_IME_NOTIFY, IMN_OPENCANDIDATE as usize, 1),
            None
        );
        pointer(ours, true);
        assert!(current(ours).unwrap().receipt.armed());
        assert_eq!(filter(ours, WM_KILLFOCUS, 0, 0), Some(0));
        assert!(!current(ours).unwrap().receipt.armed());
        retire(ours);
        assert_eq!(filter(ours, WM_IME_SETCONTEXT, 1, flags), Some(flags));
    }
}

//! No desktop DC even during integration tests. Verify the entire named
//! opaque client and reject any overlying window other than our previously
//! validated exclusion list. A single session PID cannot be refreshed.
use super::{Exclusion, Screen};
use crate::{denied, fixture::process};
use lexift_capture::Rect;
use std::{
    io::{self, ErrorKind},
    ptr::null_mut,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Gdi::ClientToScreen,
    },
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy)]
struct Card {
    token: isize,
    thread: u32,
}

static CARDS: OnceLock<Vec<Card>> = OnceLock::new();

/// May be called once after restrict_capture_for_test. Separate permission
/// from one-shot capture because only explicitly excluded overlays may
/// cover these dedicated synthetic windows.
pub fn restrict_viewport_for_test(pid: u32, windows: &[isize]) -> io::Result<()> {
    if process()? != pid || !(1..=64).contains(&windows.len()) {
        return denied();
    }
    let mut cards = Vec::<Card>::with_capacity(windows.len());
    for &token in windows {
        let mut actual = 0;
        // SAFETY: Read the identity first, never the target's title or data.
        let thread = unsafe { GetWindowThreadProcessId(token as HWND, &mut actual) };
        if actual != pid || thread == 0 || cards.iter().any(|c| c.token == token) {
            return denied();
        }
        cards.push(Card { token, thread });
    }
    CARDS
        .set(cards)
        .map_err(|_| ErrorKind::AlreadyExists.into())
}

pub(super) fn configured() -> io::Result<()> {
    process()?;
    if CARDS.get().is_none() {
        return denied();
    }
    Ok(())
}

fn clear(hwnd: HWND, area: RECT, excluded: &[Exclusion], viewport: Rect) -> io::Result<()> {
    // SAFETY: The occlusion guard performs scalar checks only. It doesn't
    // request text, contents or handles for drawing on other applications.
    unsafe {
        let mut next = GetWindow(hwnd, GW_HWNDPREV);
        for _ in 0..512 {
            if next.is_null() {
                return Ok(());
            }
            if IsWindowVisible(next) != 0 && IsIconic(next) == 0 {
                let mut r = RECT::default();
                if GetWindowRect(next, &mut r) == 0 {
                    return denied();
                }
                if r.left.max(area.left) < r.right.min(area.right)
                    && r.top.max(area.top) < r.bottom.min(area.bottom)
                    && !excluded.iter().any(|e| e.hwnd.0 == next as isize)
                {
                    let mut cloaked = 0u32;
                    if DwmGetWindowAttribute(
                        next,
                        DWMWA_CLOAKED as u32,
                        (&raw mut cloaked).cast(),
                        size_of::<u32>() as u32,
                    ) < 0
                    {
                        return denied();
                    }
                    if cloaked == 0 {
                        // Solely classify the failure. Obstruction anywhere
                        // on either full-screen card still rejects the sample.
                        return Err(super::super::obstruction(
                            Rect::new(area.left, area.top, area.right, area.bottom),
                            Rect::new(r.left, r.top, r.right, r.bottom),
                            viewport,
                        ));
                    }
                }
            }
            next = GetWindow(next, GW_HWNDPREV);
        }
    }
    denied()
}

pub(super) fn sources(
    displays: &[Screen],
    excluded: &[Exclusion],
    viewport: Rect,
) -> io::Result<Vec<HWND>> {
    let pid = process()?;
    let cards = CARDS.get().ok_or(ErrorKind::PermissionDenied)?;
    if cards.len() != displays.len() {
        return denied();
    }
    let mut sources = vec![null_mut::<std::ffi::c_void>(); displays.len()];
    for card in cards {
        let hwnd = card.token as HWND;
        let mut owner = 0;
        let mut area = RECT::default();
        let mut client = RECT::default();
        let mut origin = POINT::default();
        let mut cloak = 0u32;
        // SAFETY: Validate exact process and thread before any additional
        // geometry. No redirected, translucent or cropped surfaces.
        unsafe {
            if GetWindowThreadProcessId(hwnd, &mut owner) != card.thread || owner != pid {
                return denied();
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if GetAncestor(hwnd, GA_ROOT) != hwnd
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || ex & WS_EX_TOPMOST == 0
                || ex & (WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP) != 0
                || DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&raw mut cloak).cast(),
                    size_of::<u32>() as u32,
                ) < 0
                || cloak != 0
                || GetWindowRect(hwnd, &mut area) == 0
                || GetClientRect(hwnd, &mut client) == 0
                || ClientToScreen(hwnd, &mut origin) == 0
                || area.left != origin.x
                || area.top != origin.y
            {
                return denied();
            }
            clear(hwnd, area, excluded, viewport)?;
        }
        let Some(index) = displays.iter().position(|d| {
            d.rect == lexift_capture::Rect::new(area.left, area.top, area.right, area.bottom)
        }) else {
            return denied();
        };
        let r = displays[index].rect;
        if !sources[index].is_null()
            || client.right != r.width() as i32
            || client.bottom != r.height() as i32
        {
            return denied();
        }
        sources[index] = hwnd;
    }
    if sources.iter().any(|w| w.is_null()) || process()? != pid {
        return denied();
    }
    Ok(sources)
}

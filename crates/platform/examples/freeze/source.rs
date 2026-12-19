//! Temporary source for GPUI integration. This process draws, dispatches
//! window messages and returns metadata only. It never captures pixels.
use super::{Card, Check, Monitor, SOURCE, enable_per_monitor_dpi, ensure, settle};
use lexift_platform::{Rect, freeze};
use std::{
    io::{self, BufRead, Read, Write},
    ptr::null_mut,
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::RECT, Graphics::Gdi::*, System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const TEXT: &str = "Morning light";
const CONTROL: u32 = WM_APP + 69;
const CLOSE: usize = 0;
const ACTIVATE: usize = 1;
const PALETTE: usize = 2;
const COUNTS: usize = 3;

thread_local! {
    static ALT:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
}

fn background(dpi: u32) -> [u8; 3] {
    if ALT.get() {
        if dpi == 120 {
            [87, 114, 79]
        } else {
            [194, 115, 52]
        }
    } else if dpi == 120 {
        [88, 70, 118]
    } else {
        [36, 70, 91]
    }
}
fn label(area: RECT, dpi: u32) -> RECT {
    let scale = |value: i32| ((value * dpi as i32) + 48) / 96;
    let width = scale(440).min(area.right);
    let height = scale(102).min(area.bottom);
    let left = (area.right - width) / 2;
    let top = (area.bottom - height) / 3;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

pub(super) fn draw(dc: HDC, area: RECT, dpi: u32) {
    let mut line = label(area, dpi);
    let [r, g, b] = background(dpi);
    let caption = TEXT.encode_utf16().collect::<Vec<_>>();
    // SAFETY: This is an active WM_PAINT on the fixture's UI thread. All
    // selected GDI handles are restored before the paint context is released.
    unsafe {
        let brush = CreateSolidBrush(u32::from_le_bytes([r, g, b, 0]));
        if !brush.is_null() {
            FillRect(dc, &area, brush);
            DeleteObject(brush);
        }
        FillRect(dc, &line, GetStockObject(WHITE_BRUSH));
        let font = CreateFontW(
            -((36 * dpi as i32 + 48) / 96),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            OUT_DEFAULT_PRECIS.into(),
            CLIP_DEFAULT_PRECIS.into(),
            ANTIALIASED_QUALITY.into(),
            DEFAULT_PITCH.into(),
            w!("Microsoft YaHei"),
        );
        if !font.is_null() {
            let prior = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0);
            DrawTextW(
                dc,
                caption.as_ptr(),
                caption.len() as i32,
                &mut line,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(dc, prior);
            DeleteObject(font);
        }
    }
}

struct Screen {
    monitor: Monitor,
    card: Card,
}
impl Screen {
    fn metadata(&self) -> String {
        let hwnd = self.card.0 as usize;
        let dpi = self.monitor.dpi();
        let r = self.monitor.bounds();
        let (x, y, width, height) = (r.x(), r.y(), r.width(), r.height());
        let text = label(
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            dpi,
        );
        let (tx, ty, tw, th) = (
            x + text.left,
            y + text.top,
            text.right - text.left,
            text.bottom - text.top,
        );
        let [red, green, blue] = background(dpi);
        format!(
            r##"{{"Hwnd":{hwnd},"Dpi":{dpi},"X":{x},"Y":{y},"Width":{width},"Height":{height},"Color":"#{red:02X}{green:02X}{blue:02X}","TextRect":{{"X":{tx},"Y":{ty},"Width":{tw},"Height":{th}}}}}"##
        )
    }
}

fn command_reader(id: u32) {
    let mut input = io::stdin().lock();
    loop {
        let mut line = String::new();
        let (command, dpi) = match input.by_ref().take(32).read_line(&mut line) {
            Ok(1..) => match line.trim() {
                "activate 96" => (ACTIVATE, 96),
                "activate 120" => (ACTIVATE, 120),
                "palette 0" => (PALETTE, 0),
                "palette 1" => (PALETTE, 1),
                "counts" => (COUNTS, 0),
                _ => (CLOSE, 0),
            },
            _ => (CLOSE, 0),
        };
        // SAFETY: Post scalar identifiers only to our own message pump.
        if unsafe { PostThreadMessageW(id, CONTROL, command, dpi) } == 0 || command == CLOSE {
            return;
        }
    }
}

fn activate(screens: &[Screen], dpi: u32) -> Check<usize> {
    let target = screens
        .iter()
        .find(|s| s.monitor.dpi() == dpi)
        .ok_or("dpi-unavailable")?
        .card
        .0;
    // SAFETY: Only our two previously created test cards may be reordered
    // and activated. The launcher has explicitly granted this child access.
    unsafe {
        for screen in screens {
            let hwnd = screen.card.0;
            ensure(
                IsWindow(hwnd) != 0
                    && SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    ) != 0,
                "raise-card",
            )?;
            InvalidateRect(hwnd, null_mut(), 0);
            UpdateWindow(hwnd);
        }
        ensure(
            GetForegroundWindow() == target || SetForegroundWindow(target) != 0,
            "activate",
        )?;
        settle()?;
        ensure(GetForegroundWindow() == target, "foreground-changed")?;
    }
    Ok(target as usize)
}

fn answer(text: String) -> Check<()> {
    writeln!(io::stdout().lock(), "{text}").map_err(|_| "response")
}

pub(crate) fn serve(selectable: bool) -> Check<()> {
    enable_per_monitor_dpi().map_err(|_| "dpi")?;
    let screens = Monitor::all().map_err(|_| "displays")?;
    ensure(
        screens.len() == 2
            && [96, 120]
                .into_iter()
                .all(|v| screens.iter().any(|m| m.dpi() == v)),
        "two-displays",
    )?;
    let screens = screens
        .into_iter()
        .map(|monitor| {
            let card = Card::create(monitor.bounds(), SOURCE, monitor.dpi() as usize, selectable)?;
            Ok(Screen { monitor, card })
        })
        .collect::<Check<Vec<_>>>()?;
    settle()?;
    // SAFETY: Creation of the two windows established this thread's queue.
    let id = unsafe { GetCurrentThreadId() };
    thread::Builder::new()
        .name("lexift-fixture-input".into())
        .spawn(move || command_reader(id))
        .map_err(|_| "commands")?;
    let items = screens
        .iter()
        .map(Screen::metadata)
        .collect::<Vec<_>>()
        .join(",");
    let pid = std::process::id();
    answer(format!(
        r#"{{"Ready":true,"Selectable":{selectable},"Pid":{pid},"Text":"{TEXT}","Displays":[{items}]}}"#
    ))?;
    let mut msg = MSG::default();
    let (mut presses, mut releases, mut drags, mut wheels) = (0u64, 0u64, 0u64, 0u64);
    loop {
        // SAFETY: The temporary foreground test process owns all dispatched
        // messages. Never register or intercept a shortcut.
        let read = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        ensure(read >= 0, "message")?;
        if read == 0 || (msg.hwnd.is_null() && msg.message == CONTROL && msg.wParam == CLOSE) {
            return Ok(());
        }
        // Count only pointer messages delivered to this process's opaque
        // test cards. No hook, key, position or third-party HWND is recorded.
        if screens.iter().any(|screen| screen.card.0 == msg.hwnd) {
            match msg.message {
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => presses += 1,
                WM_LBUTTONUP => releases += 1,
                WM_MOUSEMOVE if msg.wParam & 1 != 0 => drags += 1,
                WM_MOUSEWHEEL => wheels += 1,
                _ => {}
            }
        }
        if msg.hwnd.is_null() && msg.message == CONTROL && msg.wParam == COUNTS {
            answer(format!(
                r#"{{"Ok":true,"Down":{presses},"Up":{releases},"Drag":{drags},"Wheel":{wheels}}}"#
            ))?;
        } else if msg.hwnd.is_null() && msg.message == CONTROL && msg.wParam == PALETTE {
            ALT.set(msg.lParam == 1);
            for screen in &screens {
                // SAFETY: The two source cards are owned by this thread.
                // Paint behind the frozen overlay without activating either.
                unsafe {
                    InvalidateRect(screen.card.0, null_mut(), 0);
                    UpdateWindow(screen.card.0);
                }
            }
            let items = screens
                .iter()
                .map(Screen::metadata)
                .collect::<Vec<_>>()
                .join(",");
            answer(format!(r#"{{"Ok":true,"Displays":[{items}]}}"#))?;
        } else if msg.hwnd.is_null() && msg.message == CONTROL && msg.wParam == ACTIVATE {
            match activate(&screens, msg.lParam as u32) {
                Ok(hwnd) => answer(format!(r#"{{"Ok":true,"Foreground":{hwnd}}}"#))?,
                Err(stage) => answer(format!(r#"{{"Ok":false,"Stage":"{stage}"}}"#))?,
            }
        } else {
            // SAFETY: This is the fixture thread's normal, non-intercepting
            // dispatch. No text is retained and no key is forwarded manually.
            unsafe { DispatchMessageW(&msg) };
        }
    }
}

/// Validate the exact cross-process path used by the GPUI test app.
/// Read only authorized opaque source windows. Never persist pixels.
pub(crate) fn verify() -> Check<()> {
    enable_per_monitor_dpi().map_err(|_| "dpi")?;
    let arg = std::env::args().nth(2).ok_or("identity")?;
    let mut ids = arg.split(',');
    let pid = ids
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or("owner")?;
    let parse = |s: &str| s.parse::<isize>().map_err(|_| "window");
    let windows = ids.map(parse).collect::<Check<Vec<_>>>()?;
    // SAFETY: Observe the scalar foreground identity only.
    ensure(
        windows.len() == 2 && windows.contains(&(unsafe { GetForegroundWindow() } as isize)),
        "foreground",
    )?;
    freeze::restrict_desktop_for_test(pid, &windows).map_err(|_| "authorization")?;
    let desktop = freeze::desktop().map_err(|_| "opaque-coverage")?;
    for frame in desktop.frames() {
        let r = frame.bounds();
        let dpi = frame.dpi();
        let line = label(
            RECT {
                left: 0,
                top: 0,
                right: r.width(),
                bottom: r.height(),
            },
            dpi,
        );
        let [red, green, blue] = background(dpi);
        for (y, row) in frame
            .rgba()
            .chunks_exact(r.width() as usize * 4)
            .enumerate()
        {
            for (x, p) in row.as_chunks::<4>().0.iter().enumerate() {
                if !(line.top..line.bottom).contains(&(y as i32))
                    || !(line.left..line.right).contains(&(x as i32))
                {
                    ensure(*p == [red, green, blue, 255], "background")?;
                }
            }
        }
        let text = desktop
            .crop(Rect::new(
                r.x() + line.left,
                r.y() + line.top,
                line.right - line.left,
                line.bottom - line.top,
            ))
            .map_err(|_| "label")?;
        let samples = text.as_chunks::<4>().0;
        let dark = samples
            .iter()
            .filter(|p| p[0] < 45 && p[1] < 45 && p[2] < 45 && p[3] == 255)
            .count();
        let white = samples.iter().filter(|p| **p == [255; 4]).count();
        ensure(dark > 150 && white > samples.len() / 2, "glyphs")?;
        println!("passed dpi={dpi} glyph_pixels={dark} white_pixels={white}");
    }
    Ok(())
}

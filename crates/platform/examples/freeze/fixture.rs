use lexift_platform::{Monitor, Rect, enable_per_monitor_dpi, freeze};
use std::{
    io::ErrorKind,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{Dwm::DwmFlush, Gdi::*},
        System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

type Check<T> = Result<T, &'static str>;
pub(super) mod source;
const SOURCE: usize = 2;
const CARD: usize = 1;
fn ensure(ok: bool, name: &'static str) -> Check<()> {
    ok.then_some(()).ok_or(name)
}

fn color(index: usize, right: bool, bottom: bool) -> [u8; 4] {
    [
        45 + (index % 32) as u8,
        if right { 80 } else { 58 },
        if bottom { 118 } else { 94 },
        255,
    ]
}

unsafe extern "system" fn paint(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    index: usize,
) -> LRESULT {
    // SAFETY: Windows dispatches on this fixture's owning thread. Every
    // solid brush and paint context is released before returning.
    unsafe {
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut area = RECT::default();
                GetClientRect(hwnd, &mut area);
                if id == SOURCE {
                    source::draw(dc, area, index as u32);
                    EndPaint(hwnd, &ps);
                    return 0;
                }
                for right in [false, true] {
                    for bottom in [false, true] {
                        let r = RECT {
                            left: if right { area.right / 2 } else { 0 },
                            right: if right { area.right } else { area.right / 2 },
                            top: if bottom { area.bottom / 2 } else { 0 },
                            bottom: if bottom { area.bottom } else { area.bottom / 2 },
                        };
                        let [red, green, blue, _] = color(index, right, bottom);
                        let brush = CreateSolidBrush(u32::from_le_bytes([red, green, blue, 0]));
                        if !brush.is_null() {
                            FillRect(dc, &r, brush);
                            DeleteObject(brush);
                        }
                    }
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_CLOSE if id == SOURCE => {
                PostQuitMessage(0);
                return 0;
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(paint), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

struct Card(HWND);
impl Card {
    fn show(r: Rect, index: usize) -> Check<Self> {
        Self::create(r, CARD, index, false)
    }
    fn create(r: Rect, role: usize, index: usize, selectable: bool) -> Check<Self> {
        // SAFETY: All windows and visible rectangles are synthetic, owned by
        // this temporary process. No input or foreground changes are sent.
        unsafe {
            let window = CreateWindowExW(
                (if role == SOURCE { 0 } else { WS_EX_NOACTIVATE })
                    | (if selectable { 0 } else { WS_EX_TOOLWINDOW })
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Lexift Next"),
                WS_POPUP | 0x100, // SS_NOTIFY for controlled client hit-testing
                r.x(),
                r.y(),
                r.width(),
                r.height(),
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            ensure(!window.is_null(), "create-card")?;
            let card = Self(window);
            ensure(
                SetWindowSubclass(window, Some(paint), role, index) != 0,
                "paint-handler",
            )?;
            ensure(
                SetWindowPos(
                    window,
                    HWND_TOPMOST,
                    r.x(),
                    r.y(),
                    r.width(),
                    r.height(),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) != 0,
                "show-card",
            )?;
            ensure(
                InvalidateRect(window, null(), 0) != 0 && UpdateWindow(window) != 0,
                "draw-card",
            )?;
            Ok(card)
        }
    }
}
impl Drop for Card {
    fn drop(&mut self) {
        // SAFETY: Each window has exactly this owner.
        unsafe { DestroyWindow(self.0) };
    }
}

fn settle() -> Check<()> {
    // SAFETY: Dispatch only messages addressed to this temporary process.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&msg);
        }
        ensure(GdiFlush() != 0 && DwmFlush() >= 0, "flush")
    }
}
fn handles() -> (u32, u32) {
    // SAFETY: Resource counters for this process only.
    unsafe {
        (
            GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
            GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS),
        )
    }
}

fn verify(frames: &freeze::Desktop, monitors: &[Monitor]) -> Check<()> {
    ensure(frames.frames().len() == monitors.len(), "count")?;
    for (index, (frame, monitor)) in frames.frames().iter().zip(monitors).enumerate() {
        let r = frame.bounds();
        ensure(
            r == monitor.bounds() && frame.dpi() == monitor.dpi(),
            "display",
        )?;
        let rows = frame.rgba().chunks_exact(r.width() as usize * 4);
        ensure(rows.len() == r.height() as usize, "rows")?;
        for (y, row) in rows.enumerate() {
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                ensure(
                    *pixel
                        == color(
                            index,
                            x >= r.width() as usize / 2,
                            y >= r.height() as usize / 2,
                        ),
                    "pixel",
                )?;
            }
        }
        let middle = Rect::new(r.x() + r.width() / 2 - 1, r.y() + r.height() / 2 - 1, 2, 2);
        let crop = frames.crop(middle).map_err(|_| "crop")?;
        for (i, px) in crop.as_chunks::<4>().0.iter().enumerate() {
            ensure(*px == color(index, i % 2 != 0, i >= 2), "crop-color")?;
        }
    }
    Ok(())
}

pub fn run() -> Check<()> {
    enable_per_monitor_dpi().map_err(|_| "dpi")?;
    let monitors = Monitor::all().map_err(|_| "monitors")?;
    ensure(!monitors.is_empty(), "no-display")?;
    ensure(
        freeze::desktop().is_err_and(|e| e.kind() == ErrorKind::PermissionDenied),
        "implicit-authorization",
    )?;
    // Separate Windows' one-time lazy DC/class setup from frame ownership.
    let cold = handles();
    let baseline = Card::show(monitors[0].position(16, 16, 0.5), 0)?;
    settle()?;
    drop(baseline);
    settle()?;
    let start = handles();
    let cards = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| Card::show(m.bounds(), i))
        .collect::<Check<Vec<_>>>()?;
    settle()?;
    let windows = cards.iter().map(|c| c.0 as isize).collect::<Vec<_>>();
    freeze::restrict_desktop_for_test(std::process::id(), &windows).map_err(|_| "authorization")?;
    let first = monitors[0].bounds();
    {
        let _occluder = Card::show(Rect::new(first.x() + 20, first.y() + 20, 96, 80), 100)?;
        settle()?;
        ensure(
            freeze::desktop().is_err_and(|e| e.kind() == ErrorKind::PermissionDenied),
            "occlusion",
        )?;
    }
    settle()?;
    let before = handles();
    let mut durations = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        let frame = freeze::desktop().map_err(|e| {
            if e.kind() == ErrorKind::PermissionDenied {
                "opaque-coverage"
            } else {
                "capture"
            }
        })?;
        durations.push(start.elapsed().as_micros());
        verify(&frame, &monitors)?;
    }
    let after = handles();
    ensure(after == before, "live-resource-growth")?;
    drop(cards);
    settle()?;
    ensure(
        freeze::desktop().is_err_and(|e| e.kind() == ErrorKind::PermissionDenied),
        "stale-authorization",
    )?;
    let closed = handles();
    println!(
        "passed sample cold_gdi={} cold_user={} warm_gdi={} warm_user={} open_gdi={} open_user={} final_gdi={} final_user={}",
        cold.0, cold.1, start.0, start.1, before.0, before.1, closed.0, closed.1
    );
    ensure(closed == start, "retired-windows")?;
    durations.sort_unstable();
    println!(
        "passed rounds=10 displays={} median_us={} max_us={}",
        monitors.len(),
        durations[4],
        durations[9]
    );
    for m in monitors {
        println!(
            "passed dpi={} width={} height={}",
            m.dpi(),
            m.bounds().width(),
            m.bounds().height()
        );
    }
    println!("passed occlusion full-pixels crop identity retirement gdi user");
    Ok(())
}

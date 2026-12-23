//! Diagnostic-only source. Same chart, marker clock, passive full-window
//! geometry and command protocol as the original GDI fixture. Each completed
//! frame is queued as a single DXGI flip, with tearing disabled.
use super::{capture::qpc_100ns, data::Chart, deny, fail};
use std::{
    cell::RefCell,
    io::{self, Write},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Result, w},
};

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: A top-level passive window created on this same thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}
struct Card {
    chart: Chart,
    context: ID3D11DeviceContext,
    swap: IDXGISwapChain,
    window: Window,
    pitch: u32,
    mode: u8,
}
impl Card {
    fn open(bounds: RECT, instance: HINSTANCE) -> Result<Self> {
        let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        let chart = Chart::new(width as usize, height as usize)?;
        // SAFETY: No menu, parent, activation or externally supplied class.
        // Place at the bottom of the z-order before the window is shown.
        let window = unsafe {
            let window = Window(CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("LexiftNextRecorderFixture"),
                w!("Lexift test"),
                WS_POPUP,
                bounds.left,
                bounds.top,
                width,
                height,
                None,
                None,
                Some(instance),
                None,
            )?);
            SetWindowPos(
                window.0,
                Some(HWND_BOTTOM),
                bounds.left,
                bounds.top,
                width,
                height,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            )?;
            window
        };
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: width as u32,
                Height: height as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            OutputWindow: window.0,
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            Flags: 0,
        };
        let (mut device, mut context, mut swap) = (None, None, None);
        // SAFETY: Only our own passive window. Keep the immediate context
        // and swap chain on its creating thread. Both retain the device.
        unsafe {
            D3D11CreateDeviceAndSwapChain(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&desc),
                Some(&mut swap),
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let mut value = Self {
            chart,
            context: context.ok_or_else(fail)?,
            swap: swap.ok_or_else(fail)?,
            window,
            pitch: width as u32 * 4,
            mode: 0,
        };
        value.present()?;
        Ok(value)
    }
    fn present(&mut self) -> Result<()> {
        self.chart.draw(qpc_100ns()? as u64, self.mode);
        // SAFETY: Full back buffer, BGRA bytes. No map, drawing or access
        // to the front buffer. Present publishes completed images only.
        unsafe {
            let next: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            self.context.UpdateSubresource(
                &next,
                0,
                None,
                self.chart.pixels.as_ptr().cast(),
                self.pitch,
                0,
            );
            drop(next);
            self.swap.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}

thread_local! {static CARDS:RefCell<Vec<Card>>=const{RefCell::new(Vec::new())};}
static STOP: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn procedure(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == 0x8371 {
        if w.0 > 3 {
            return LRESULT(0);
        }
        let applied = CARDS.with(|state| {
            let Ok(mut cards) = state.try_borrow_mut() else {
                return false;
            };
            let Some(card) = cards.iter_mut().find(|c| c.window.0 == hwnd) else {
                return false;
            };
            card.mode = w.0 as u8;
            card.present().is_ok()
        });
        return LRESULT(isize::from(applied));
    }
    if m == WM_CLOSE {
        STOP.store(true, Ordering::Release);
        return LRESULT(0);
    }
    if m == WM_ERASEBKGND {
        return LRESULT(1);
    }
    // SAFETY: An ordinary unhandled message on this window.
    unsafe { DefWindowProcW(hwnd, m, w, l) }
}
unsafe extern "system" fn display(
    monitor: HMONITOR,
    _: HDC,
    area: *mut RECT,
    context: LPARAM,
) -> BOOL {
    let (mut x, mut y) = (0, 0);
    // SAFETY: EnumDisplayMonitors supplies the valid rectangle and makes
    // synchronous calls while our stack array is alive and exclusive.
    unsafe {
        let displays = &mut *(context.0 as *mut [Option<RECT>; 2]);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y).is_err()
            || x != y
            || !matches!(x, 96 | 120)
            || area.is_null()
        {
            return false.into();
        }
        displays[usize::from(x == 120)]
            .replace(*area)
            .is_none()
            .into()
    }
}

pub(super) fn run() -> Result<()> {
    let mut areas: [Option<RECT>; 2] = [None, None];
    // SAFETY: Fixed class, current module, display coordinates only.
    let instance = unsafe {
        if !EnumDisplayMonitors(None, None, Some(display), LPARAM((&raw mut areas) as isize))
            .as_bool()
        {
            return Err(deny());
        }
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: w!("LexiftNextRecorderFixture"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(deny());
        }
        instance
    };
    let one = Card::open(areas[0].ok_or_else(deny)?, instance)?;
    let two = Card::open(areas[1].ok_or_else(deny)?, instance)?;
    let windows = [one.window.0, two.window.0];
    CARDS.with(|state| *state.borrow_mut() = vec![one, two]);
    let result = pump(windows);
    // Drop acquired references before destroying the Windows thread.
    CARDS.with(|state| state.borrow_mut().clear());
    result
}
fn pump(windows: [HWND; 2]) -> Result<()> {
    // SAFETY: Read only foreground identity, never window contents.
    if windows.contains(&unsafe { GetForegroundWindow() }) {
        return Err(deny());
    }
    println!("ready {} {}", windows[0].0 as isize, windows[1].0 as isize);
    io::stdout().flush().map_err(|_| fail())?;
    let stop = std::thread::spawn(|| {
        let mut buf = [0u8; 5];
        let _ = io::Read::read_exact(&mut io::stdin().lock(), &mut buf);
        STOP.store(true, Ordering::Release);
    });
    let until = Instant::now() + Duration::from_secs(680);
    let mut message = MSG::default();
    while !STOP.load(Ordering::Acquire) {
        // SAFETY: Process only this dedicated thread's two windows.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            if windows.contains(&GetForegroundWindow()) || Instant::now() > until {
                return Err(deny());
            }
        }
        let changed = CARDS.with(|state| -> Result<bool> {
            let mut active = false;
            for card in state.borrow_mut().iter_mut() {
                if card.mode == 1 {
                    card.present()?;
                    active = true;
                }
            }
            Ok(active)
        })?;
        std::thread::sleep(Duration::from_micros(if changed { 5500 } else { 15000 }));
    }
    if stop.is_finished() {
        let _ = stop.join();
    }
    Ok(())
}

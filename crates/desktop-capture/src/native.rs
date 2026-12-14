//! One-shot observations of top-level geometry. No title, name, process path
//! or accessible text is requested or retained.
use crate::{Rect, WindowCandidate, layout::Layout};
use lexift_capture::WindowToken;
use std::{
    io::{self, ErrorKind},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::WindowsAndMessaging::*,
};

const MAX_WINDOWS: usize = 4096;
const MAX_PARTS: usize = 4096;
const MAX_COVERAGE: usize = 65536;

pub fn sync() -> io::Result<()> {
    lexift_platform::enable_per_monitor_dpi()?;
    // SAFETY: Synchronize composition after the host retired overlay windows.
    let hr = unsafe { DwmFlush() };
    if hr < 0 {
        return Err(io::Error::other("desktop composition unavailable"));
    }
    Ok(())
}

fn dwm_frame(hwnd: HWND) -> Option<Rect> {
    let mut frame = RECT::default();
    // SAFETY: Output is exactly one RECT in physical screen pixels.
    if unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut frame).cast(),
            size_of::<RECT>() as u32,
        )
    } < 0
    {
        return None;
    }
    let rect = Rect::new(frame.left, frame.top, frame.right, frame.bottom);
    rect.valid().then_some(rect)
}

fn visible(hwnd: HWND) -> bool {
    let mut hidden = 0u32;
    // SAFETY: Query only scalar visibility flags on a non-owning HWND.
    unsafe {
        IsWindowVisible(hwnd) != 0
            && IsIconic(hwnd) == 0
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut hidden).cast(),
                size_of::<u32>() as u32,
            ) >= 0
            && hidden == 0
    }
}

pub fn matches(w: WindowCandidate, tid: u32) -> bool {
    let hwnd = w.window.0 as HWND;
    let mut pid = 0;
    // SAFETY: Every observation is scoped to this borrowed identity.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    thread != 0
        && thread == tid
        && w.process_id == pid
        && pid != 0
        && visible(hwnd)
        && dwm_frame(hwnd) == Some(w.bounds)
}

struct Region(HRGN);
impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: Owned and never selected into a drawing surface.
        unsafe { DeleteObject(self.0) };
    }
}

fn shape(hwnd: HWND, bounds: Rect) -> Option<Vec<Rect>> {
    // SAFETY: Region data is queried into aligned local storage. Validate
    // the returned header and count before forming a slice of RECT records.
    unsafe {
        let raw = CreateRectRgn(0, 0, 0, 0);
        if raw.is_null() {
            return None;
        }
        let region = Region(raw);
        if GetWindowRgn(hwnd, region.0) == 0 {
            return (IsWindow(hwnd) != 0).then(|| vec![bounds]);
        }
        let header = size_of::<RGNDATAHEADER>();
        let size = GetRegionData(region.0, 0, null_mut()) as usize;
        if !(header..=header + MAX_PARTS * size_of::<RECT>()).contains(&size) {
            return None;
        }
        let mut bytes = vec![0u32; size.div_ceil(4)];
        if GetRegionData(region.0, size as u32, bytes.as_mut_ptr().cast()) as usize != size {
            return None;
        }
        let meta = &*bytes.as_ptr().cast::<RGNDATAHEADER>();
        let count = meta.nCount as usize;
        if meta.dwSize as usize != header || count > (size - header) / size_of::<RECT>() {
            return None;
        }
        let mut origin = RECT::default();
        if GetWindowRect(hwnd, &mut origin) == 0 {
            return None;
        }
        let parts = std::slice::from_raw_parts(
            bytes.as_ptr().cast::<u8>().add(header).cast::<RECT>(),
            count,
        );
        let mut out = Vec::with_capacity(count);
        for item in parts {
            let rect = Rect::new(
                origin.left.checked_add(item.left)?,
                origin.top.checked_add(item.top)?,
                origin.left.checked_add(item.right)?,
                origin.top.checked_add(item.bottom)?,
            );
            if let Some(part) = bounds.intersection(rect) {
                out.push(part)
            }
        }
        Some(out)
    }
}

fn eligible(class: &str, style: u32) -> bool {
    !class.is_empty()
        && style & WS_EX_TOOLWINDOW == 0
        && !matches!(
            class,
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "#32768"
                | "tooltips_class32"
        )
}

struct Enumeration {
    layout: Layout,
    parts: usize,
    #[cfg(feature = "native-tests")]
    pid: u32,
}
impl Enumeration {
    fn window(&mut self, hwnd: HWND) -> bool {
        let mut process = 0;
        // SAFETY: Obtain only the ID first. Test replicas must never inspect
        // class, shape or visibility of a different application's windows.
        let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
        #[cfg(feature = "native-tests")]
        if process != self.pid {
            return true;
        }
        if tid == 0 || process == 0 || !visible(hwnd) {
            return true;
        }
        let Some(bounds) = dwm_frame(hwnd) else {
            return true;
        };
        let mut name = [0u16; 128];
        let mut opacity = 255;
        let mut flags = 0;
        // SAFETY: Window class only. No window title or accessible content.
        let (class, style) = unsafe {
            let length = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if style & WS_EX_LAYERED != 0
                && GetLayeredWindowAttributes(hwnd, null_mut(), &mut opacity, &mut flags) != 0
                && flags & LWA_ALPHA != 0
                && opacity == 0
            {
                return true;
            }
            (String::from_utf16_lossy(&name[..length]), style)
        };
        if matches!(class.as_str(), "Progman" | "WorkerW") {
            return true;
        }
        if self.layout.layers.len() >= MAX_WINDOWS {
            return false;
        }
        let candidate = WindowCandidate {
            window: WindowToken(hwnd as isize),
            process_id: process,
            bounds,
            order: self.layout.layers.len() as u32,
        };
        let (coverage, reliable) = match shape(hwnd, bounds) {
            Some(parts) if parts.is_empty() => return true,
            Some(parts) => (parts, true),
            None => (vec![bounds], false),
        };
        self.parts += coverage.len();
        if self.parts > MAX_COVERAGE {
            return false;
        }
        let target = eligible(&class, style);
        let opaque = reliable && process != std::process::id() && style & WS_EX_LAYERED == 0;
        self.layout.push(candidate, tid, coverage, target, opaque);
        true
    }
}

unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> i32 {
    // SAFETY: EnumWindows invokes this synchronously and never retains param.
    unsafe { (&mut *(param as *mut Enumeration)).window(hwnd) as i32 }
}

pub fn layout() -> io::Result<Layout> {
    let mut state = Enumeration {
        layout: Layout::default(),
        parts: 0,
        #[cfg(feature = "native-tests")]
        pid: crate::fixture::process()?,
    };
    // SAFETY: All stored results are copied geometry, never borrowed handles.
    if unsafe { EnumWindows(Some(visit), (&raw mut state) as isize) } == 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(state.layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menus_and_transient_tools_are_never_targets() {
        for class in [
            "",
            "#32768",
            "tooltips_class32",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "Progman",
            "WorkerW",
        ] {
            assert!(!eligible(class, 0));
        }
        assert!(!eligible("Window", WS_EX_TOOLWINDOW));
        assert!(eligible("Window", WS_EX_TOPMOST));
    }
}

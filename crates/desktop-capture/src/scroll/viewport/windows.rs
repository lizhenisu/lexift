//! Only the selected, fully covered rectangle is sampled. All GDI objects
//! are frame-local. Desktop pixels never cross a thread or API on failure.
use super::{check, size, tiles};
use lexift_capture::{Image, Rect, WindowToken};
use lexift_platform::Monitor;
use std::{
    io::{self, Error, ErrorKind},
    ptr::null_mut,
    sync::atomic::AtomicBool,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

#[cfg(feature = "native-tests")]
mod guarded;
#[cfg(feature = "native-tests")]
pub use guarded::restrict_viewport_for_test;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Screen {
    rect: Rect,
    dpi: u32,
    primary: bool,
}
fn screens() -> io::Result<Vec<Screen>> {
    let mut screens = Monitor::all()?
        .into_iter()
        .map(|s| Screen {
            rect: crate::rect(s.bounds()),
            dpi: s.dpi(),
            primary: s.is_primary(),
        })
        .collect::<Vec<_>>();
    screens.sort_unstable_by_key(|s| (s.rect.left, s.rect.top, s.rect.right, s.rect.bottom));
    Ok(screens)
}

#[derive(Clone, Copy)]
struct Exclusion {
    hwnd: WindowToken,
    thread: u32,
}
impl Exclusion {
    fn read(window: WindowToken) -> io::Result<Self> {
        let mut pid = 0;
        let mut affinity = 0;
        let hwnd = window.0 as HWND;
        // SAFETY: Inspect only the supplied top-level handle. A different
        // process must never authorize an exemption from the fixture guard.
        unsafe {
            let thread = GetWindowThreadProcessId(hwnd, &mut pid);
            if thread == 0
                || pid != std::process::id()
                || GetAncestor(hwnd, GA_ROOT) != hwnd
                || GetWindowDisplayAffinity(hwnd, &mut affinity) == 0
                || affinity != WDA_EXCLUDEFROMCAPTURE
            {
                return crate::denied();
            }
            Ok(Self {
                hwnd: window,
                thread,
            })
        }
    }
}
struct OwnWindows<'a> {
    rect: Rect,
    excluded: &'a [Exclusion],
    rejected: bool,
}
unsafe extern "system" fn check_overlay(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: Synchronous EnumWindows context. Only inspect rectangles for
    // this process. Reject a transient new toolbar during a live capture.
    unsafe {
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid != std::process::id()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
        {
            return 1;
        }
        let s = &mut *(data as *mut OwnWindows<'_>);
        if s.excluded.iter().any(|e| e.hwnd.0 == hwnd as isize) {
            return 1;
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) != 0
            && s.rect
                .intersection(Rect::new(r.left, r.top, r.right, r.bottom))
                .is_none()
        {
            return 1;
        }
        s.rejected = true;
        0
    }
}

pub(super) struct Source {
    displays: Vec<Screen>,
    exclusions: Vec<Exclusion>,
    #[cfg(feature = "native-tests")]
    parts: Vec<(usize, Rect)>,
}

impl Source {
    pub fn new(rect: Rect, excluded: &[WindowToken]) -> io::Result<Self> {
        #[cfg(feature = "native-tests")]
        guarded::configured()?;
        if excluded.len() > 256
            || excluded
                .iter()
                .enumerate()
                .any(|(i, h)| excluded[..i].contains(h))
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        size(rect)?;
        lexift_platform::enable_per_monitor_dpi()?;
        let displays = screens()?;
        let parts = tiles(rect, &displays.iter().map(|s| s.rect).collect::<Vec<_>>())?;
        #[cfg(not(feature = "native-tests"))]
        drop(parts);
        let exclusions = excluded
            .iter()
            .copied()
            .map(Exclusion::read)
            .collect::<io::Result<_>>()?;
        let source = Self {
            displays,
            exclusions,
            #[cfg(feature = "native-tests")]
            parts,
        };
        source.validate(rect)?;
        Ok(source)
    }

    fn validate(&self, rect: Rect) -> io::Result<()> {
        if screens()? != self.displays {
            return Err(ErrorKind::Interrupted.into());
        }
        for excluded in &self.exclusions {
            if Exclusion::read(excluded.hwnd)?.thread != excluded.thread {
                return crate::denied();
            }
        }
        let mut visibility = OwnWindows {
            rect,
            excluded: &self.exclusions,
            rejected: false,
        };
        // SAFETY: The local scan lifetime ends before the function returns.
        let complete = unsafe { EnumWindows(Some(check_overlay), (&raw mut visibility) as LPARAM) };
        if visibility.rejected || complete == 0 {
            return crate::denied();
        }
        #[cfg(feature = "native-tests")]
        guarded::sources(&self.displays, &self.exclusions, rect)?;
        Ok(())
    }

    pub fn read(&self, rect: Rect, cancel: &AtomicBool) -> io::Result<Image> {
        crate::native::sync()?;
        self.validate(rect)?;
        check(cancel)?;
        let bytes = size(rect)?;
        let mut dest = Dib::new(rect)?;
        #[cfg(not(feature = "native-tests"))]
        dest.copy(null_mut(), rect, 0, 0, SRCCOPY | CAPTUREBLT)?;
        #[cfg(feature = "native-tests")]
        {
            let sources = guarded::sources(&self.displays, &self.exclusions, rect)?;
            for &(i, part) in &self.parts {
                check(cancel)?;
                let origin = self.displays[i].rect;
                let src = Rect::new(
                    part.left - origin.left,
                    part.top - origin.top,
                    part.right - origin.left,
                    part.bottom - origin.top,
                );
                dest.copy(
                    sources[i],
                    src,
                    part.left - rect.left,
                    part.top - rect.top,
                    SRCCOPY,
                )?;
            }
        }
        // SAFETY: Complete all writes to the frame before reading its DIB.
        if unsafe { GdiFlush() } == 0 {
            return Err(Error::last_os_error());
        }
        self.validate(rect)?;
        check(cancel)?;
        let mut pixels = Vec::<u8>::new();
        pixels
            .try_reserve_exact(bytes)
            .map_err(|_| ErrorKind::OutOfMemory)?;
        pixels.resize(bytes, 0);
        // SAFETY: Exactly one checked, top-down 32-bit surface. Every pixel
        // was covered by a successful blit. No DC operation until copy ends.
        let raw = unsafe { std::slice::from_raw_parts(dest.data.cast::<[u8; 4]>(), bytes / 4) };
        let output = pixels.as_chunks_mut::<4>().0;
        for (chunk, source) in output.chunks_mut(65536).zip(raw.chunks(65536)) {
            check(cancel)?;
            for (p, &[b, g, r, _]) in chunk.iter_mut().zip(source) {
                *p = [r, g, b, 255];
            }
        }
        check(cancel)?;
        Ok(Image {
            bounds: rect,
            pixels,
        })
    }
}

struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    data: *mut std::ffi::c_void,
}
impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: The previous selection belongs to this memory DC. Only
        // the bitmap and DC created by this scope are released.
        unsafe {
            if !self.previous.is_null() && self.previous as isize != -1 {
                SelectObject(self.dc, self.previous);
            }
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}
impl Dib {
    fn new(rect: Rect) -> io::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: rect.width() as i32,
                biHeight: -(rect.height() as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: Caller has validated the frame dimensions and size. The
        // memory DC is confined to the current call and never shared.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(Error::last_os_error());
            }
            let mut dest = Self {
                dc,
                bitmap: null_mut(),
                previous: null_mut(),
                data: null_mut(),
            };
            dest.bitmap =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut dest.data, null_mut(), 0);
            if dest.bitmap.is_null() || dest.data.is_null() {
                return Err(Error::last_os_error());
            }
            dest.previous = SelectObject(dc, dest.bitmap);
            if dest.previous.is_null() || dest.previous as isize == -1 {
                return Err(Error::last_os_error());
            }
            Ok(dest)
        }
    }

    fn copy(&mut self, hwnd: HWND, r: Rect, x: i32, y: i32, op: ROP_CODE) -> io::Result<()> {
        #[cfg(feature = "native-tests")]
        if hwnd.is_null() || op != SRCCOPY {
            return crate::denied();
        }
        // SAFETY: In tests this is exclusively an authorized opaque fixture
        // HWND. Production reads one explicit physical rectangle only.
        unsafe {
            let source = GetDC(hwnd);
            if source.is_null() {
                return Err(Error::last_os_error());
            }
            let ok = BitBlt(
                self.dc,
                x,
                y,
                r.width() as i32,
                r.height() as i32,
                source,
                r.left,
                r.top,
                op,
            );
            let error = (ok == 0).then(Error::last_os_error);
            ReleaseDC(hwnd, source);
            if let Some(e) = error {
                return Err(e);
            }
        }
        Ok(())
    }
}

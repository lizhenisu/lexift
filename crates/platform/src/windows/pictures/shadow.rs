//! Four non-interactive strips keep the physical content rectangle unchanged.
//! Storage scales with the perimeter. No full-frame texture, timers or borrowed
//! GPUI objects live here. Windows destroys owned popups with their pin.
use super::*;
use windows_sys::{
    Win32::{
        Foundation::{LPARAM, LRESULT, POINT, SIZE, WPARAM},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            SelectObject,
        },
        UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    },
    core::{PCWSTR, w},
};

const EDGES: [PCWSTR; 4] = [
    w!("LexiftNext.PinShadow.Top"),
    w!("LexiftNext.PinShadow.Bottom"),
    w!("LexiftNext.PinShadow.Left"),
    w!("LexiftNext.PinShadow.Right"),
];
const SUBCLASS: usize = 0x4c585348;
const POSITION: u32 = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER;

#[derive(Clone, Copy)]
struct Strip {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    side: usize,
}

fn layout(r: RECT, dpi: u32) -> Result<[Strip; 4]> {
    let width = r.right.saturating_sub(r.left);
    let height = r.bottom.saturating_sub(r.top);
    if !(1..=32768).contains(&width)
        || !(1..=32768).contains(&height)
        || r.left < i32::MIN + 40
        || r.top < i32::MIN + 40
        || r.right > i32::MAX - 40
        || r.bottom > i32::MAX - 40
        || dpi == 0
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let radius = ((dpi.clamp(64, 256) + 4) / 8) as i32;
    let positions = [
        (r.left - radius, r.top - radius, width + 2 * radius, radius),
        (r.left - radius, r.bottom, width + 2 * radius, radius),
        (r.left - radius, r.top, radius, height),
        (r.right, r.top, radius, height),
    ];
    Ok(std::array::from_fn(|side| {
        let (x, y, w, h) = positions[side];
        Strip {
            x,
            y,
            w,
            h,
            radius,
            side,
        }
    }))
}

impl Strip {
    fn pixel(self, x: i32, y: i32) -> u32 {
        let r = self.radius;
        let distance = match self.side {
            0 | 1 => {
                let y = if self.side == 0 { r - 1 - y } else { y };
                let x = (r - 1 - x).max(x - self.w + r).max(0);
                ((x * x + y * y) as f32).sqrt()
            }
            2 => (r - 1 - x) as f32,
            _ => x as f32,
        };
        let strength = (1. - distance / r as f32).max(0.);
        let a = (52. * strength * strength).round() as u32;
        let premul = |channel: u32| (channel * a + 127) / 255;
        (a << 24) | (premul(46) << 16) | (premul(35) << 8) | premul(70)
    }

    fn paint(self, hwnd: HWND) -> Result<()> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.w,
                biHeight: -self.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut address = null_mut();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: The selected top-down DIB has exactly w*h 32-bit pixels.
        // layout bounds its longer edge to 32832 and shorter edge to 32.
        // UpdateLayeredWindow copies the pixels. Restore the previous bitmap
        // before releasing the memory DC and our DIB on every path.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(Error::last_os_error());
            }
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut address, null_mut(), 0);
            let result = if bitmap.is_null() || address.is_null() {
                Err(Error::last_os_error())
            } else {
                let pixels = std::slice::from_raw_parts_mut(
                    address.cast::<u32>(),
                    (self.w * self.h) as usize,
                );
                for (y, row) in pixels.chunks_exact_mut(self.w as usize).enumerate() {
                    for (x, pixel) in row.iter_mut().enumerate() {
                        *pixel = self.pixel(x as i32, y as i32);
                    }
                }
                let old = SelectObject(dc, bitmap);
                if old.is_null() {
                    Err(Error::last_os_error())
                } else {
                    let result = check(UpdateLayeredWindow(
                        hwnd,
                        null_mut(),
                        &POINT {
                            x: self.x,
                            y: self.y,
                        },
                        &SIZE {
                            cx: self.w,
                            cy: self.h,
                        },
                        dc,
                        &POINT::default(),
                        0,
                        &blend,
                        ULW_ALPHA,
                    ));
                    SelectObject(dc, old);
                    result
                }
            };
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            result
        }
    }
}

// A property holds only the identity of a same-thread owned helper. Revalidate
// every use, including when Windows already destroyed the owned popups.
fn edge(owner: HWND, key: PCWSTR) -> Option<HWND> {
    // SAFETY: Private constant property names. No pointer is dereferenced.
    unsafe {
        let hwnd = GetPropW(owner, key);
        let mut pid = 0;
        (!hwnd.is_null()
            && GetWindowThreadProcessId(hwnd, &mut pid) == GetCurrentThreadId()
            && pid == GetCurrentProcessId()
            && GetWindow(hwnd, GW_OWNER) == owner)
            .then_some(hwnd)
    }
}
fn attach(owner: HWND, key: PCWSTR) -> Result<()> {
    // SAFETY: Same-thread standard control. The no-activate, transparent
    // layered style passes clicks to other processes as well as other pins.
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            owner,
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(Error::last_os_error());
        }
        if let Err(error) = check(SetPropW(owner, key, hwnd)) {
            DestroyWindow(hwnd);
            return Err(error);
        }
        Ok(())
    }
}
fn clear(owner: HWND) {
    // SAFETY: Only validated owned strips can be destroyed. An owned window
    // already retired by Win32 will fail edge() and is never reused.
    unsafe {
        RemoveWindowSubclass(owner, Some(follow), SUBCLASS);
        for key in EDGES {
            let hwnd = edge(owner, key);
            RemovePropW(owner, key);
            if let Some(hwnd) = hwnd {
                DestroyWindow(hwnd);
            }
        }
    }
}
fn hide(owner: HWND) -> Result<()> {
    let mut failure = None;
    for key in EDGES {
        if let Some(hwnd) = edge(owner, key) {
            // SAFETY: A validated helper never activates when hidden.
            unsafe {
                if IsWindowVisible(hwnd) != 0
                    && let Err(error) = check(SetWindowPos(
                        hwnd,
                        null_mut(),
                        0,
                        0,
                        0,
                        0,
                        POSITION | SWP_NOSIZE | SWP_NOMOVE | SWP_HIDEWINDOW,
                    ))
                {
                    failure = Some(error);
                }
            }
        }
    }
    failure.map_or(Ok(()), Err)
}
fn synchronize(owner: HWND) -> Result<()> {
    let mut area = RECT::default();
    // SAFETY: The owner is the validated window or the current subclass HWND.
    // Demoting an owner does not reliably demote its layered popups.
    // Verify each strip and update only a mismatched band, without raising
    // the pin above other applications or requesting activation.
    unsafe {
        if IsWindowVisible(owner) == 0 || IsIconic(owner) != 0 {
            return hide(owner);
        }
        check(GetWindowRect(owner, &mut area))?;
        let strips = layout(area, GetDpiForWindow(owner))?;
        let topmost = GetWindowLongW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST;
        for (key, strip) in EDGES.into_iter().zip(strips) {
            let hwnd = edge(owner, key).ok_or(ErrorKind::InvalidData)?;
            if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != topmost {
                let band = if topmost == 0 {
                    HWND_NOTOPMOST
                } else {
                    HWND_TOPMOST
                };
                check(SetWindowPos(
                    hwnd,
                    band,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                ))?;
                if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != topmost {
                    return Err(ErrorKind::InvalidData.into());
                }
            }
            let mut old = RECT::default();
            check(GetWindowRect(hwnd, &mut old))?;
            if old.right - old.left != strip.w || old.bottom - old.top != strip.h {
                strip.paint(hwnd)?;
            } else if old.left == strip.x && old.top == strip.y && IsWindowVisible(hwnd) != 0 {
                continue;
            }
            check(SetWindowPos(
                hwnd,
                null_mut(),
                strip.x,
                strip.y,
                0,
                0,
                POSITION | SWP_NOSIZE | SWP_SHOWWINDOW,
            ))?;
        }
    }
    Ok(())
}

unsafe extern "system" fn follow(
    owner: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: Called by the owner thread. We carry no pointers to Rust state.
    // All owned resources and callbacks retire no later than WM_NCDESTROY.
    unsafe {
        match msg {
            WM_WINDOWPOSCHANGED if synchronize(owner).or_else(|_| hide(owner)).is_err() => {
                clear(owner)
            }
            WM_NCDESTROY => clear(owner),
            _ => {}
        }
        DefSubclassProc(owner, msg, w, l)
    }
}

pub(super) fn present(owner: HWND) -> bool {
    edge(owner, EDGES[0]).is_some()
}

pub(super) fn configure(owner: HWND, enabled: bool) -> Result<()> {
    let present = present(owner);
    if !enabled {
        if present {
            clear(owner);
        }
        return Ok(());
    }
    if present {
        return synchronize(owner);
    }
    let result = (|| {
        for key in EDGES {
            attach(owner, key)?;
        }
        // SAFETY: Owner is a top-level window validated by NativeWindow.
        check(unsafe { SetWindowSubclass(owner, Some(follow), SUBCLASS, 0) })?;
        synchronize(owner)
    })();
    if result.is_err() {
        clear(owner);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_exclude_the_entire_image_and_do_not_overlap() {
        for dpi in [96, 120, 192] {
            for (w, h) in [(1, 1), (47, 25), (86, 20)] {
                let rect = RECT {
                    left: -42,
                    top: -11,
                    right: -42 + w,
                    bottom: -11 + h,
                };
                let sides = layout(rect, dpi).unwrap();
                let mut seen = std::collections::BTreeSet::new();
                for strip in sides {
                    for y in 0..strip.h {
                        for x in 0..strip.w {
                            let (a, b) = (x + strip.x, y + strip.y);
                            assert!(
                                a < rect.left
                                    || a >= rect.right
                                    || b < rect.top
                                    || b >= rect.bottom
                            );
                            assert!(seen.insert((a, b)));
                            let pixel = strip.pixel(x, y);
                            for channel in [0, 8, 16] {
                                assert!((pixel >> channel) & 255 <= pixel >> 24);
                            }
                        }
                    }
                }
                let r = sides[0].radius;
                assert_eq!(seen.len() as i32, (w + 2 * r) * (h + 2 * r) - w * h);
                assert!(sides[0].pixel(r, r - 1) >> 24 > sides[0].pixel(r, 0) >> 24);
            }
        }
    }
}

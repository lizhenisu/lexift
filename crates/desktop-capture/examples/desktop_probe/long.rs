//! Physical GDI verification over two private, changing test surfaces.
use super::super::DOCUMENT;
use super::{
    Check, HORIZONTAL, HWND, Rect, Status, Target, VERTICAL, command, count, handles, request,
    require,
};
use lexift_capture::{
    Raster, Stitcher, WindowToken,
    long_capture::{Axis, Feedback, Growth, auto_scroll::wheel_amount},
};
use lexift_desktop_capture::scroll::Viewport;
use std::{
    io::ErrorKind,
    ptr::{null, null_mut},
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::Duration,
};
use windows_sys::{
    Win32::{
        System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

fn set(root: HWND, pid: u32, axis: Axis, offset: usize) -> Check<()> {
    let base = if axis == Axis::Horizontal {
        20000
    } else {
        10000
    };
    require(
        request(root, pid, DOCUMENT, base + offset)? != 0,
        "document-command",
    )
}

fn sample(viewport: &Viewport, cancel: &AtomicBool) -> Check<Arc<Raster>> {
    let frame = viewport.read_raster(cancel).map_err(|_| "region-read")?;
    require(frame.bounds == viewport.bounds(), "physical-bounds")?;
    Ok(Arc::new(frame))
}

/// Decode the actual observed image independently of the drawing function.
fn sequence(raster: &Raster, axis: Axis, begin: usize, end: usize) -> Check<()> {
    let w = 450
        + if axis == Axis::Horizontal {
            end - begin
        } else {
            0
        };
    let h = 380
        + if axis == Axis::Vertical {
            end - begin
        } else {
            0
        };
    require(
        raster.bounds.width() as usize == w
            && raster.bounds.height() as usize == h
            && raster.pixels.len() == w * h * 4,
        "region-extent",
    )?;
    for (i, [red, green, blue, a]) in raster.pixels.as_chunks::<4>().0.iter().copied().enumerate() {
        let (index, other, max) = match axis {
            Axis::Vertical => (i / w, i % w, h),
            Axis::Horizontal => (i % w, i / w, w),
        };
        let wanted = if index < 24 {
            61440 + index
        } else if index + 16 >= max {
            40960 + index + 16 - max
        } else {
            begin + index - 24
        };
        let id = u16::from_le_bytes([green, blue]) as usize;
        require(id == wanted && a == 255, "region-sequence")?;
        require(
            red == (id as u8).wrapping_mul(67) ^ (other as u8).wrapping_mul(113),
            "region-channel",
        )?;
    }
    Ok(())
}

struct Overlay(HWND);
impl Drop for Overlay {
    fn drop(&mut self) {
        // SAFETY: Only our own transient synthetic marker.
        unsafe { DestroyWindow(self.0) };
    }
}
fn exclusion(rect: Rect, cancel: &AtomicBool, first: &Raster) -> Check<()> {
    let overlay = unsafe {
        // SAFETY: A new unowned non-activating window inside our synthetic area.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            w!("STATIC"),
            w!("Test marker"),
            WS_POPUP | 0x4,
            rect.left + 10,
            rect.top + 20,
            160,
            70,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        require(!hwnd.is_null(), "marker-create")?;
        let overlay = Overlay(hwnd);
        require(
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) != 0
                && SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) != 0,
            "marker-show",
        )?;
        overlay
    };
    let items = [WindowToken(overlay.0 as isize)];
    for excluded in [items.as_slice(), &[]] {
        require(
            Viewport::new(rect, excluded).is_err_and(|e| e.kind() == ErrorKind::PermissionDenied),
            "unexcluded",
        )?;
    }
    // SAFETY: Affinity is changed only on this process's newly created surface.
    require(
        unsafe { SetWindowDisplayAffinity(overlay.0, WDA_EXCLUDEFROMCAPTURE) } != 0,
        "marker-exclude",
    )?;
    let view = Viewport::new(rect, &items).map_err(|_| "marker-check")?;
    let output = view.read(cancel).map_err(|_| "marker-read")?;
    require(output.pixels == first.pixels, "marker-in-frame")?;
    // SAFETY: Restore capture of the same synthetic marker to inject loss.
    require(
        unsafe { SetWindowDisplayAffinity(overlay.0, WDA_NONE) } != 0,
        "marker-restore",
    )?;
    require(
        view.read(cancel)
            .is_err_and(|e| e.kind() == ErrorKind::PermissionDenied),
        "exclusion-lost",
    )?;
    drop(overlay);
    require(
        view.read(cancel)
            .is_err_and(|e| e.kind() == ErrorKind::PermissionDenied),
        "marker-retired",
    )
}

fn resources() -> Check<(u32, u32, u32)> {
    // SAFETY: This verifier's own aggregate resource counters only.
    unsafe {
        Ok((
            handles()?,
            GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
            GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS),
        ))
    }
}

pub fn run(root: HWND, pid: u32, rect: Rect, target: &mut Target) -> Check<()> {
    let cancel = AtomicBool::new(false);
    let view = Viewport::new(rect, &[]).map_err(|_| "region-arm")?;
    require(
        view.read(&AtomicBool::new(true))
            .is_err_and(|e| e.kind() == ErrorKind::Interrupted),
        "region-cancel",
    )?;
    const START: usize = 240;
    let mut final_size = [0; 2];
    for (slot, axis) in [Axis::Vertical, Axis::Horizontal].into_iter().enumerate() {
        set(root, pid, axis, START)?;
        let first = sample(&view, &cancel)?;
        sequence(&first, axis, START, START)?;
        if slot == 0 {
            exclusion(rect, &cancel, &first)?;
        }
        let mut stitch =
            Stitcher::from_capture(first, axis, &cancel).map_err(|_| "stitch-start")?;
        let held = sample(&view, &cancel)?;
        require(
            stitch.push(held, &cancel).ok() == Some(Feedback::Unchanged),
            "region-hold",
        )?;
        let before = resources()?;
        let code = if slot == 0 { VERTICAL } else { HORIZONTAL };
        let old = command(root, pid, code)?;
        let delta = wheel_amount(rect, axis, target.dpi());
        thread::sleep(Duration::from_millis(125));
        require(
            target.step(axis, delta).ok() == Some(Status::Ready),
            "region-wheel",
        )?;
        count(
            root,
            pid,
            code,
            old + if slot == 0 {
                -(delta as i32)
            } else {
                delta as i32
            },
        )?;
        let offset = START + delta as usize;
        let next = sample(&view, &cancel)?;
        sequence(&next, axis, offset, offset)?;
        require(
            stitch.sample(next, Growth::TailOnly, &cancel).ok() == Some(Feedback::Accepted),
            "automatic-growth",
        )?;
        sequence(
            &stitch.flatten(&cancel).map_err(|_| "flatten-auto")?,
            axis,
            START,
            offset,
        )?;
        for position in [340, 341, 421, 560, 700, 840, 940, 640, START, 120, 0] {
            set(root, pid, axis, position)?;
            let frame = sample(&view, &cancel)?;
            sequence(&frame, axis, position, position)?;
            let feedback = stitch.push(frame, &cancel).map_err(|_| "manual-growth")?;
            let expected = if position == 640 || position == START {
                Feedback::Located
            } else {
                Feedback::Accepted
            };
            require(feedback == expected, "region-feedback")?;
            let output = stitch.flatten(&cancel).map_err(|_| "flatten")?;
            let end = if position <= START || position == 640 {
                940
            } else {
                position
            };
            sequence(&output, axis, START.min(position), end)?;
            final_size[slot] = if slot == 0 {
                output.bounds.height()
            } else {
                output.bounds.width()
            };
        }
        set(root, pid, axis, 321)?;
        let previous = stitch.flatten(&cancel).map_err(|_| "region-last")?;
        let frame = sample(&view, &cancel)?;
        require(
            stitch.push(frame, &cancel).ok() == Some(Feedback::Located),
            "region-return",
        )?;
        require(
            stitch.flatten(&cancel).ok() == Some(previous),
            "region-repeat",
        )?;
        let after = resources()?;
        require(
            after.0 <= before.0 && after.1 <= before.1 && after.2 <= before.2,
            "region-leak",
        )?;
    }
    require(request(root, pid, DOCUMENT, 0)? != 0, "document-release")?;
    println!(
        "passed rows={} columns={} bands=2 guards=4 stable=1",
        final_size[0], final_size[1]
    );
    Ok(())
}

#[test]
fn indexed_fixture_detects_a_missing_pixel_in_both_axes() {
    let cancel = AtomicBool::new(false);
    for axis in [Axis::Vertical, Axis::Horizontal] {
        let create = |offset| {
            let base = if axis == Axis::Vertical {
                10000u32
            } else {
                20000u32
            };
            let bgra = super::super::document::image(base + offset);
            let pixels = bgra
                .into_iter()
                .flat_map(|[b, g, r, a]| [r, g, b, a])
                .collect();
            Arc::new(Raster {
                bounds: Rect::new(600, 340, 1050, 720),
                pixels,
            })
        };
        let mut stitch = Stitcher::from_capture(create(240), axis, &cancel).unwrap();
        for offset in [275, 340, 341, 421, 560, 700, 840, 940, 640, 240, 120, 0] {
            let expected = if matches!(offset, 640 | 240) {
                Feedback::Located
            } else {
                Feedback::Accepted
            };
            assert_eq!(
                stitch.push(create(offset), &cancel).unwrap(),
                expected,
                "{axis:?} {offset}"
            );
        }
        let mut result = stitch.flatten(&cancel).unwrap();
        sequence(&result, axis, 0, 940).unwrap();
        result.pixels[24001] ^= 1;
        assert!(sequence(&result, axis, 0, 940).is_err());
    }
}

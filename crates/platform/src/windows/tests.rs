use super::*;
use crate::Monitor;
use raw_window_handle::{HandleError, Win32WindowHandle};
use std::{num::NonZeroIsize, ptr::null, sync::Once};
use windows_sys::core::w;

/// A real, hidden, caller-owned HWND. These checks do not assert taskbar,
/// Alt+Tab, rendered pixel or routed mouse behavior on a visible desktop.
struct Hidden(HWND);

impl Hidden {
    fn new() -> Self {
        static SET_DPI: Once = Once::new();
        SET_DPI.call_once(|| enable_per_monitor_dpi().expect("initialize per-monitor DPI"));
        // SAFETY: STATIC is a built-in class. The window never receives a
        // visible style or focus. Its owner destroys it on this thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                w!("STATIC"),
                null(),
                WS_OVERLAPPEDWINDOW,
                10,
                10,
                320,
                240,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!hwnd.is_null(), "{}", Error::last_os_error());
        Self(hwnd)
    }
}

impl HasWindowHandle for Hidden {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let handle = Win32WindowHandle::new(NonZeroIsize::new(self.0 as isize).unwrap());
        // SAFETY: This test owns the HWND and the borrow cannot outlive it.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        // SAFETY: This type owns one HWND on its creating thread.
        unsafe { DestroyWindow(self.0) };
    }
}

#[test]
fn desktop_toolbar_mouse_actions_leave_keyboard_ownership_alone() -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HTCLIENT, MA_NOACTIVATE, SendMessageW, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    };
    let owner = Hidden::new();
    let _window = NativeWindow::prepare(&owner, WindowRole::AnnotationToolbar)?;
    // SAFETY: Synchronous, scalar hit-test parameters for our own HWND.
    let answer = unsafe {
        SendMessageW(
            owner.0,
            WM_MOUSEACTIVATE,
            owner.0 as usize,
            ((WM_LBUTTONDOWN << 16) | HTCLIENT) as isize,
        )
    };
    assert_eq!(answer, MA_NOACTIVATE as isize);
    Ok(())
}

#[test]
fn roles_are_assigned_before_showing_and_do_not_own_the_window() -> Result<()> {
    for role in [
        WindowRole::Settings,
        WindowRole::Panel,
        WindowRole::Hint,
        WindowRole::Overlay,
        WindowRole::Translation,
        WindowRole::SelectionToolbar,
        WindowRole::ImageEditor,
        WindowRole::ImagePin,
        WindowRole::PinMenu,
        WindowRole::AnnotationToolbar,
        WindowRole::TrayMenu,
        WindowRole::TextPin,
        WindowRole::PinManager,
        WindowRole::ClipboardHistory,
        WindowRole::RecordingPreview,
        WindowRole::VideoEditor,
    ] {
        let owner = Hidden::new();
        let window = NativeWindow::prepare(&owner, role)?;
        let style = window.style(GWL_STYLE)?;
        let ex = window.style(GWL_EXSTYLE)?;
        assert_eq!(style & WS_VISIBLE, 0);
        assert_ne!(ex & WS_EX_NOREDIRECTIONBITMAP, 0);
        let ordinary = matches!(
            role,
            WindowRole::Settings
                | WindowRole::ImageEditor
                | WindowRole::RecordingPreview
                | WindowRole::VideoEditor
        );
        assert_eq!(ex & WS_EX_APPWINDOW != 0, ordinary);
        assert_eq!(ex & WS_EX_TOOLWINDOW != 0, !ordinary);
        assert_eq!(ex & WS_EX_TOPMOST != 0, !ordinary);
        assert_eq!(
            ex & WS_EX_NOACTIVATE != 0,
            matches!(
                role,
                WindowRole::Hint
                    | WindowRole::SelectionToolbar
                    | WindowRole::AnnotationToolbar
                    | WindowRole::ImagePin
                    | WindowRole::ClipboardHistory
            )
        );
        if !ordinary {
            assert_ne!(style & WS_POPUP, 0);
            assert_eq!(
                style & WS_OVERLAPPEDWINDOW,
                if matches!(
                    role,
                    WindowRole::Translation | WindowRole::TextPin | WindowRole::ClipboardHistory
                ) {
                    WS_THICKFRAME
                } else {
                    0
                }
            );
        }
        if let Some(previous) = Foreground::capture() {
            assert!(!previous.restore_if_owned(&window)?);
        }
        let hwnd = owner.0;
        drop(owner);
        // SAFETY: IsWindow checks validity without dereferencing a stale value.
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    }
    Ok(())
}

#[test]
fn physical_placement_on_attached_monitors_matches_requested_bounds() -> Result<()> {
    let owner = Hidden::new();
    let window = NativeWindow::prepare(&owner, WindowRole::Panel)?;
    let displays = Monitor::all()?;
    assert!(displays.iter().any(|monitor| monitor.is_primary()));
    for display in displays {
        let bounds = display.position(520, 340, 0.25);
        window.place(bounds)?;
        eprintln!(
            "monitor {display:?}, bounds {:?}, DPI {}",
            window.bounds()?,
            window.dpi()?
        );
        assert_eq!(window.bounds()?, bounds);
        assert_eq!(window.dpi()?, display.dpi());
        assert!(!window.is_foreground());
    }
    let original = window.bounds()?;
    for bad in [Rect::new(1, 1, 0, 120), Rect::new(i32::MAX, 1, 1, 120)] {
        assert_eq!(
            window.place(bad).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert_eq!(window.bounds()?, original);
    }
    Ok(())
}

#[test]
fn switching_passthrough_retains_shell_and_composition_styles() -> Result<()> {
    let owner = Hidden::new();
    let window = NativeWindow::prepare(&owner, WindowRole::Overlay)?;
    let initial = window.style(GWL_EXSTYLE)?;
    for enabled in [false, true, true, false, true, false] {
        window.set_passthrough(enabled)?;
        let expected = if enabled {
            initial | WS_EX_TRANSPARENT | WS_EX_LAYERED
        } else {
            initial
        };
        assert_eq!(window.style(GWL_EXSTYLE)?, expected);
    }
    Ok(())
}

#[test]
fn capture_affinity_is_independent_of_hit_testing() -> Result<()> {
    let owner = Hidden::new();
    let window = NativeWindow::prepare(&owner, WindowRole::Hint)?;
    window.set_capture_exclusion(true)?;
    window.set_passthrough(true)?;
    for excluded in [false, true] {
        window.set_capture_exclusion(excluded)?;
        window.set_passthrough(false)?;
        window.set_passthrough(true)?;
        let mut actual = 0;
        // SAFETY: owner retains a layered HWND and the output DWORD is local.
        check(unsafe { GetWindowDisplayAffinity(owner.0, &mut actual) })?;
        assert_eq!(
            actual,
            if excluded {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            }
        );
    }
    window.set_passthrough(false)?;
    window.set_capture_exclusion(false)?;
    Ok(())
}

#[test]
fn an_unavailable_window_cannot_be_shown_or_configured() {
    struct Unavailable;
    impl HasWindowHandle for Unavailable {
        fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
            Err(HandleError::Unavailable)
        }
    }
    assert!(NativeWindow::prepare(&Unavailable, WindowRole::Panel).is_err());
}

#[test]
fn provider_cleanup_runs_once_at_destruction_not_at_borrow_end() {
    let initial = accessibility::RETIRED.with(|count| count.get());
    {
        let owner = Hidden::new();
        NativeWindow::prepare(&owner, WindowRole::Panel).unwrap();
        NativeWindow::prepare(&owner, WindowRole::Panel).unwrap();
        assert_eq!(accessibility::RETIRED.with(|count| count.get()), initial);
    }
    assert_eq!(
        accessibility::RETIRED.with(|count| count.get()),
        initial + 1
    );
}

#[test]
fn document_capture_loss_survives_late_up_and_never_crosses_windows() -> Result<()> {
    let a = Hidden::new();
    let b = Hidden::new();
    let window = NativeWindow::prepare(&a, WindowRole::RecordingPreview)?;
    let sibling = NativeWindow::prepare(&b, WindowRole::ImageEditor)?;
    let send = |msg| {
        // SAFETY: Only send client messages to this thread's own hidden fixture.
        unsafe {
            SendMessageW(a.0, msg, 0, 0);
        }
    };
    assert!(!window.drag_cancelled());
    for msg in [WM_CAPTURECHANGED, WM_CANCELMODE, WM_KILLFOCUS] {
        send(WM_LBUTTONDOWN);
        assert!(!window.drag_cancelled());
        send(msg);
        assert!(window.drag_cancelled());
        assert!(!sibling.drag_cancelled());
        send(WM_LBUTTONUP);
        assert!(window.drag_cancelled());
        send(WM_LBUTTONDBLCLK);
        send(WM_LBUTTONUP);
        send(WM_CAPTURECHANGED);
        assert!(!window.drag_cancelled());
    }
    Ok(())
}

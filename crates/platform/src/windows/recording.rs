//! Operations on the host's own top-level composition surfaces.
use super::*;

impl NativeWindow<'_> {
    /// An opaque HWND value, not ownership. The native service must recheck
    /// process, lifetime and display affinity immediately before every use.
    pub fn recording_token(&self) -> isize {
        self.hwnd as isize
    }

    /// The Windows GPUI backend does not implement start_window_move. Post
    /// a native caption drag only from an actual primary-button press. No
    /// nested move loop is entered while the view entity is mutably borrowed.
    pub fn begin_recording_drag(&self) -> Result<()> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        let style = self.style(GWL_EXSTYLE)?;
        if style & WS_EX_TOOLWINDOW == 0
            || style & WS_EX_TRANSPARENT != 0
            || (style & WS_EX_NOACTIVATE != 0
                && !(self.is_foreground() && super::popup::annotation(self.hwnd)))
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let (x, y) = crate::Monitor::cursor_position()?;
        // SAFETY: Current process, current UI thread, local checked handle.
        unsafe {
            if GetAsyncKeyState(i32::from(VK_LBUTTON)) >= 0 {
                return Err(ErrorKind::Interrupted.into());
            }
            let coords = (x as u16 as u32) | ((y as u16 as u32) << 16);
            check(PostMessageW(
                self.hwnd,
                WM_SYSCOMMAND,
                (SC_MOVE | HTCAPTION) as usize,
                coords as isize,
            ))
        }
    }

    /// Preserve the view, its frozen source and its placement without
    /// activating a different overlay or changing any global input policy.
    pub fn hide_auxiliary(&self) -> Result<()> {
        let style = self.style(GWL_EXSTYLE)?;
        if style & WS_EX_TOOLWINDOW == 0 || style & WS_EX_APPWINDOW != 0 {
            return Err(ErrorKind::PermissionDenied.into());
        }
        // SAFETY: from_window verified that this is our own UI-thread HWND.
        check(unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOZORDER
                    | SWP_NOOWNERZORDER
                    | SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | SWP_HIDEWINDOW,
            )
        })
    }
}

/// Wait off the UI thread, after submitting the frame. This fences compositor
/// work, not the capture stream. The recorder still requests a new WGC frame.
pub fn flush_compositor() -> Result<()> {
    // SAFETY: DwmFlush takes no handles or pointers.
    let hr = unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
    if hr < 0 {
        return Err(Error::other("compositor synchronization failed"));
    }
    Ok(())
}

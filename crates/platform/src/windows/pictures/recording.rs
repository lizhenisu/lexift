//! A temporary reveal borrows the existing tool HWND. All operations require
//! a fresh UI-thread borrow of that exact owner. No HWND is created or adopted.
use super::*;

const INPUT: u32 = WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE;
const ROLE: u32 = WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;

fn passive_style(original: u32, current: u32) -> bool {
    current & INPUT == INPUT && current & ROLE == original & ROLE
}
fn restored_style(original: u32, current: u32) -> u32 {
    (current & !INPUT) | (original & INPUT)
}

pub struct RecordingPin {
    identity: isize,
    original: u32,
    bounds: Rect,
}

impl RecordingPin {
    /// Only a pin already hidden by the screenshot may enter this state.
    /// Never weaken affinity on an excluded surface.
    pub fn inspect(window: &NativeWindow<'_>, passthrough: bool) -> Result<Self> {
        let original = window.style(GWL_EXSTYLE)?;
        if original & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW) != WS_EX_TOOLWINDOW
            || (original & WS_EX_TRANSPARENT != 0) != passthrough
            || window.is_foreground()
            || visible(window)
            || window.excluded_from_capture()
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(Self {
            identity: window.recording_token(),
            original,
            bounds: window.bounds()?,
        })
    }
    fn owner(&self, window: &NativeWindow<'_>) -> Result<u32> {
        if window.recording_token() != self.identity {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let style = window.style(GWL_EXSTYLE)?;
        if style & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW) != WS_EX_TOOLWINDOW {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(style)
    }
    /// The caller rolls back even a partly applied reveal.
    pub fn reveal(&self, window: &NativeWindow<'_>) -> Result<()> {
        let style = self.owner(window)?;
        if style & (INPUT | ROLE) != self.original & (INPUT | ROLE)
            || visible(window)
            || window.is_foreground()
            || window.excluded_from_capture()
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        // Text pins are normally focusable. Protect keyboard focus before
        // making any borrowed surface visible, including across processes.
        if style & WS_EX_NOACTIVATE == 0 {
            window.set_style(GWL_EXSTYLE, style | WS_EX_NOACTIVATE)?;
        }
        window.set_passthrough(true)?;
        window.reveal_passive()?;
        self.verify(window)
    }
    pub fn verify(&self, window: &NativeWindow<'_>) -> Result<()> {
        let style = self.owner(window)?;
        if !passive_style(self.original, style)
            || window.bounds()? != self.bounds
            || window.is_foreground()
            || !visible(window)
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut affinity = 0;
        // SAFETY: The same owned, visible, layered HWND and one scalar output.
        check(unsafe { GetWindowDisplayAffinity(window.hwnd, &mut affinity) })?;
        if affinity != WDA_NONE {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }
    pub fn retire(&self, window: &NativeWindow<'_>) -> Result<()> {
        self.owner(window)?;
        window.hide_auxiliary()?;
        if visible(window) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        // Restore the precise original input flags only after hiding. The
        // user's topmost band, bounds and other styles remain untouched.
        let style = self.owner(window)?;
        let original = restored_style(self.original, style);
        if original != style {
            window.set_style(GWL_EXSTYLE, original)?;
            // SAFETY: Own UI thread, same verified hidden window, no activation.
            check(unsafe {
                SetWindowPos(
                    window.hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    FRAME_ONLY | SWP_NOZORDER,
                )
            })?;
        }
        Ok(())
    }
}
fn visible(window: &NativeWindow<'_>) -> bool {
    // SAFETY: NativeWindow validates the owning UI thread for this borrow.
    unsafe { IsWindowVisible(window.hwnd) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recording_pins_restore_text_image_and_existing_through_styles_without_promoting() {
        for role in [WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW | WS_EX_TOPMOST] {
            for policy in [0, WS_EX_NOACTIVATE, WS_EX_NOACTIVATE | WS_EX_LAYERED, INPUT] {
                let original = role | policy;
                let borrowed = original | INPUT;
                assert!(passive_style(original, borrowed));
                assert_eq!(restored_style(original, borrowed), original);
                for flag in [
                    WS_EX_NOACTIVATE,
                    WS_EX_LAYERED,
                    WS_EX_TRANSPARENT,
                    WS_EX_TOPMOST,
                    WS_EX_TOOLWINDOW,
                    WS_EX_APPWINDOW,
                ] {
                    assert!(!passive_style(original, borrowed ^ flag));
                }
                let changed = borrowed | WS_EX_ACCEPTFILES;
                assert_eq!(
                    restored_style(original, changed),
                    original | WS_EX_ACCEPTFILES
                );
            }
        }
    }
}

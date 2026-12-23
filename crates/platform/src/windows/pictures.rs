//! A passive pin may enter focused editing without recreating the GPUI surface.
//! A failed transition restores its last acknowledged input policy and bounds.
use super::*;
mod recording;
mod shadow;
pub use recording::RecordingPin;

pub fn apply(
    window: &NativeWindow<'_>,
    bounds: Rect,
    topmost: bool,
    passthrough: bool,
    editing: bool,
    visible: bool,
    shadow: bool,
) -> Result<()> {
    if editing && passthrough {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    let old = window.style(GWL_EXSTYLE)?;
    if old & WS_EX_TOOLWINDOW == 0 || old & WS_EX_APPWINDOW != 0 {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    let previous = window.bounds()?;
    let previous_shadow = shadow::present(window.hwnd);
    // SAFETY: NativeWindow requires an owned, top-level window on this UI thread.
    let shown = unsafe { IsWindowVisible(window.hwnd) } != 0;
    let result = (|| {
        window.set_passthrough(passthrough)?;
        let style = window.style(GWL_EXSTYLE)?;
        let next = if editing {
            style & !WS_EX_NOACTIVATE
        } else {
            style | WS_EX_NOACTIVATE
        };
        if style != next {
            window.set_style(GWL_EXSTYLE, next)?;
        }
        if previous != bounds {
            window.place(bounds)?;
        }
        if shown != visible || (old & WS_EX_TOPMOST != 0) != topmost || style != next {
            visibility(window, topmost, visible)?;
        }
        if editing && visible && (old & WS_EX_NOACTIVATE != 0 || !shown) {
            window.show()?;
        }
        shadow::configure(window.hwnd, shadow && !editing)
    })();
    if result.is_err() {
        let _ = window.set_passthrough(old & WS_EX_TRANSPARENT != 0);
        let _ = window.set_style(GWL_EXSTYLE, old);
        let _ = window.place(previous);
        let _ = visibility(window, old & WS_EX_TOPMOST != 0, shown);
        let _ = shadow::configure(window.hwnd, previous_shadow);
    }
    result
}

fn visibility(window: &NativeWindow<'_>, topmost: bool, visible: bool) -> Result<()> {
    let after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let flag = if visible {
        SWP_SHOWWINDOW
    } else {
        SWP_HIDEWINDOW
    };
    // SAFETY: Only this owned pin changes bands. Neither call activates another HWND.
    check(unsafe { SetWindowPos(window.hwnd, after, 0, 0, 0, 0, FRAME_ONLY | flag) })
}

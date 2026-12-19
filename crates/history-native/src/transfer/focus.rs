//! Metadata only. Production and the controlled editor fixture apply the
//! same foreground, keyboard and provider identity checks.
use super::{Action, Error, Result};
use lexift_platform::{
    Foreground,
    selection::{EditableIdentity, SelectionTarget},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub(super) struct Focus {
    foreground: Foreground,
    edit: Option<SelectionTarget>,
    tick: u32,
}

fn tick() -> Option<u32> {
    let mut input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: Only a last-event timestamp is returned, never input contents.
    (unsafe { GetLastInputInfo(&mut input) } != 0).then_some(input.dwTime)
}
fn released() -> bool {
    [
        VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_V, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON,
    ]
    .iter()
    // SAFETY: Check only whether a conflicting key is currently held.
    .all(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } >= 0)
}

impl Focus {
    pub(super) fn capture(action: Action) -> Result<Self> {
        let foreground = Foreground::capture().ok_or(Error::UnsupportedTarget)?;
        let edit = match action {
            Action::Copy => None,
            Action::Paste => {
                Some(SelectionTarget::capture(foreground).ok_or(Error::UnsupportedTarget)?)
            }
        };
        let target = Self {
            foreground,
            edit,
            tick: tick().ok_or(Error::UnsupportedTarget)?,
        };
        if !target.active() {
            return Err(Error::UnsupportedTarget);
        }
        Ok(target)
    }
    pub(super) fn active(&self) -> bool {
        Foreground::capture() == Some(self.foreground)
            && self.edit.is_none_or(|target| {
                target.is_foreground() && tick() == Some(self.tick) && released()
            })
    }
    pub(super) fn can_paste(&self) -> bool {
        self.edit.is_some() && self.active()
    }
    pub(super) fn identity(&self) -> Result<EditableIdentity> {
        self.edit
            .ok_or(Error::UnsupportedTarget)?
            .editable_identity()
            .map_err(|_| Error::UnsupportedTarget)
    }
}

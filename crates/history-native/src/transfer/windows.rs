use super::*;
use lexift_platform::{
    Foreground, clipboard,
    selection::{EditableIdentity, SelectionTarget},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub(super) struct Target {
    foreground: Foreground,
    edit: Option<SelectionTarget>,
    version: u32,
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

impl Target {
    pub(super) fn capture(action: Action) -> Result<Self> {
        let foreground = Foreground::capture().ok_or(Error::UnsupportedTarget)?;
        let edit = match action {
            Action::Copy => None,
            Action::Paste => {
                Some(SelectionTarget::capture(foreground).ok_or(Error::UnsupportedTarget)?)
            }
        };
        let version = clipboard::version().ok_or(Error::Clipboard)?;
        let tick = tick().ok_or(Error::UnsupportedTarget)?;
        let target = Self {
            foreground,
            edit,
            version,
            tick,
        };
        if !target.active() {
            return Err(Error::UnsupportedTarget);
        }
        Ok(target)
    }
}

impl Endpoint for Target {
    type Identity = EditableIdentity;
    fn active(&self) -> bool {
        Foreground::capture() == Some(self.foreground)
            && self.edit.is_none_or(|target| {
                target.is_foreground() && tick() == Some(self.tick) && released()
            })
    }
    fn current(&self) -> Option<u32> {
        clipboard::version()
    }
    fn captured(&self) -> u32 {
        self.version
    }
    fn identity(&self) -> Result<EditableIdentity> {
        self.edit
            .ok_or(Error::UnsupportedTarget)?
            .editable_identity()
            .map_err(|_| Error::UnsupportedTarget)
    }
    fn publish(&self, text: &str, check: impl Fn() -> bool) -> Result<u32> {
        clipboard::write_text_if_checked(self.version, text, check).map_err(|e| match e {
            clipboard::Error::Changed => Error::Changed,
            _ => Error::Clipboard,
        })
    }
    fn paste(&self) -> Result<()> {
        if self.edit.is_none() || !self.active() {
            return Err(Error::UnsupportedTarget);
        }
        let key = |code, up| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: code,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    ..Default::default()
                },
            },
        };
        let keys = [
            key(VK_CONTROL, false),
            key(VK_V, false),
            key(VK_V, true),
            key(VK_CONTROL, true),
        ];
        // SAFETY: One non-retried user-requested chord to the verified active
        // editor. Each INPUT is fully initialized with a keyboard payload.
        let sent = unsafe { SendInput(4, keys.as_ptr(), size_of::<INPUT>() as i32) };
        if sent == 4 {
            return Ok(());
        }
        if sent > 0 && sent < 4 {
            let cleanup = if sent == 2 { &keys[2..] } else { &keys[3..] };
            // SAFETY: Release only keys whose down events succeeded. Never
            // replay Ctrl+V or insert text into a different application.
            unsafe {
                SendInput(
                    cleanup.len() as u32,
                    cleanup.as_ptr(),
                    size_of::<INPUT>() as i32,
                );
            }
        }
        Err(Error::Paste)
    }
}

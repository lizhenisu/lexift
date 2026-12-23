use super::*;
use focus::Focus;
use lexift_platform::{clipboard, selection::EditableIdentity};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub(super) struct Target {
    focus: Focus,
    version: u32,
}

impl Target {
    pub(super) fn capture(action: Action) -> Result<Self> {
        let version = clipboard::version().ok_or(Error::Clipboard)?;
        let focus = Focus::capture(action)?;
        Ok(Self { focus, version })
    }
}

impl Endpoint for Target {
    type Identity = EditableIdentity;
    fn active(&self) -> bool {
        self.focus.active()
    }
    fn current(&self) -> Option<u32> {
        clipboard::version()
    }
    fn captured(&self) -> u32 {
        self.version
    }
    fn identity(&self) -> Result<EditableIdentity> {
        self.focus.identity()
    }
    fn publish(&self, text: &str, check: impl Fn() -> bool) -> Result<u32> {
        clipboard::write_text_if_checked(self.version, text, check).map_err(|e| match e {
            clipboard::Error::Changed => Error::Changed,
            _ => Error::Clipboard,
        })
    }
    fn paste(&self, check: impl FnOnce() -> Result<()>) -> Result<()> {
        if !self.focus.can_paste() {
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
        check()?;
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

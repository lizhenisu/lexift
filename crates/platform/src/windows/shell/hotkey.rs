use std::{
    io::{Error, ErrorKind, Result},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::Input::KeyboardAndMouse::*,
};

use super::{COMMIT, Reply, UNDECIDED};

/// A checked native registration. Parsing shortcuts and deciding which
/// combinations a user can assign belongs to the command model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shortcut {
    modifiers: u32,
    key: u32,
}

impl Shortcut {
    pub(crate) fn parts(self) -> (u32, u32) {
        (self.modifiers, self.key)
    }

    pub fn new(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> Result<Self> {
        let modifiers = [
            (ctrl, MOD_CONTROL),
            (alt, MOD_ALT),
            (shift, MOD_SHIFT),
            (win, MOD_WIN),
        ]
        .into_iter()
        .filter(|(pressed, _)| *pressed)
        .fold(0, |mask, (_, flag)| mask | flag);
        let key = virtual_key(key)
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "unsupported shortcut key"))?;
        Ok(Self {
            modifiers,
            key: u32::from(key),
        })
    }
}

fn virtual_key(key: &str) -> Option<u16> {
    if let [byte @ (b'A'..=b'Z' | b'0'..=b'9')] = key.as_bytes() {
        return Some(u16::from(*byte));
    }
    if let Some(index) = key.strip_prefix('F') {
        let n = index.parse::<u16>().ok()?;
        return ((1..=24).contains(&n) && n != 12 && index == n.to_string()).then(|| VK_F1 + n - 1);
    }
    Some(match key {
        "Space" => VK_SPACE,
        "Enter" => VK_RETURN,
        "Backspace" => VK_BACK,
        "Home" => VK_HOME,
        "End" => VK_END,
        "Insert" => VK_INSERT,
        "Delete" => VK_DELETE,
        "PageUp" => VK_PRIOR,
        "PageDown" => VK_NEXT,
        "Up" => VK_UP,
        "Down" => VK_DOWN,
        "Left" => VK_LEFT,
        "Right" => VK_RIGHT,
        _ => return None,
    })
}

struct Registration {
    hwnd: HWND,
    id: i32,
    shortcut: Shortcut,
}

impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: Registrations are local to the message pump and die before
        // the host HWND on the same thread.
        unsafe { UnregisterHotKey(self.hwnd, self.id) };
    }
}

struct Staged {
    decision: Arc<AtomicU8>,
    finished: Reply,
    replacement: Option<Registration>,
}

/// Only the active registration can dispatch. A second registration reserves
/// the new key while storage commits, without releasing the old key.
pub(super) struct Hotkeys {
    hwnd: HWND,
    next_id: i32,
    requested: Shortcut,
    active: Option<Registration>,
    staged: Option<Staged>,
}

impl Hotkeys {
    pub(super) fn new(hwnd: HWND, requested: Shortcut) -> Self {
        Self {
            hwnd,
            next_id: 1,
            requested,
            active: None,
            staged: None,
        }
    }

    fn register(&mut self, shortcut: Shortcut) -> Result<Registration> {
        let id = self.next_id;
        self.next_id = if id == 0xbfff { 1 } else { id + 1 };
        // The active binding may have survived a complete ID wrap.
        if self.active.as_ref().is_some_and(|binding| binding.id == id) {
            return self.register(shortcut);
        }
        // SAFETY: This thread owns the hidden window. RegisterHotKey copies
        // all arguments, and the RAII registration releases exactly this ID.
        let registered = unsafe {
            RegisterHotKey(
                self.hwnd,
                id,
                shortcut.modifiers | MOD_NOREPEAT,
                shortcut.key,
            )
        };
        if registered == 0 {
            return Err(Error::last_os_error());
        }
        Ok(Registration {
            hwnd: self.hwnd,
            id,
            shortcut,
        })
    }

    pub(super) fn retry(&mut self) -> Result<()> {
        if self.active.is_none() {
            if self.staged.is_some() {
                return Err(ErrorKind::WouldBlock.into());
            }
            self.active = Some(self.register(self.requested)?);
        }
        Ok(())
    }

    pub(super) fn begin(
        &mut self,
        shortcut: Shortcut,
        decision: Arc<AtomicU8>,
        finished: Reply,
    ) -> Result<()> {
        if self.staged.is_some() {
            return Err(ErrorKind::WouldBlock.into());
        }
        if decision.load(Ordering::Acquire) != UNDECIDED {
            return Err(ErrorKind::Interrupted.into());
        }
        let unchanged = self
            .active
            .as_ref()
            .is_some_and(|binding| binding.shortcut == shortcut);
        let replacement = if unchanged {
            None
        } else {
            Some(self.register(shortcut)?)
        };
        self.staged = Some(Staged {
            decision,
            finished,
            replacement,
        });
        Ok(())
    }

    pub(super) fn settle(&mut self) -> Option<(Reply, bool)> {
        let decision = self.staged.as_ref()?.decision.load(Ordering::Acquire);
        if decision == UNDECIDED {
            return None;
        }
        let staged = self.staged.take()?;
        if decision == COMMIT
            && let Some(next) = staged.replacement
        {
            self.requested = next.shortcut;
            self.active = Some(next);
        }
        Some((staged.finished, decision == COMMIT))
    }

    pub(super) fn accepts(&self, id: WPARAM, chord: LPARAM) -> bool {
        self.active.as_ref().is_some_and(|binding| {
            binding.id as usize == id
                && binding.shortcut.modifiers == (chord as u32 & 0xffff)
                && binding.shortcut.key == (chord as u32 >> 16)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_every_canonical_key_and_rejects_aliases() {
        for key in b'A'..=b'Z' {
            assert_eq!(
                virtual_key(&(key as char).to_string()),
                Some(u16::from(key))
            );
        }
        for index in 1..=24 {
            let expected = (index != 12).then_some(VK_F1 + index - 1);
            assert_eq!(virtual_key(&format!("F{index}")), expected);
        }
        for name in [
            "0",
            "9",
            "Space",
            "Enter",
            "Backspace",
            "Home",
            "End",
            "Insert",
            "Delete",
            "PageUp",
            "PageDown",
            "Up",
            "Down",
            "Left",
            "Right",
        ] {
            assert!(virtual_key(name).is_some());
        }
        for name in ["F0", "F01", "F25", "F+1", "Escape", "Tab", "a", "", "🦀"] {
            assert!(virtual_key(name).is_none());
        }
        let key = Shortcut::new(false, true, false, false, "Space").unwrap();
        assert_eq!(key.modifiers, MOD_ALT);
        assert_eq!(key.key, u32::from(VK_SPACE));
    }
}

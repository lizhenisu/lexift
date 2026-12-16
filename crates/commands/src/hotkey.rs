use std::{fmt, str::FromStr};

// Deliberately independent of Win32 modifier bits and VK codes.
const CTRL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const WIN: u8 = 8;
const MODIFIERS: [(u8, &str); 4] = [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")];
const KEYS: &str = concat!(
    "A B C D E F G H I J K L M N O P Q R S T U V W X Y Z 0 1 2 3 4 5 6 7 8 9 ",
    "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 F13 F14 F15 F16 F17 F18 F19 F20 F21 F22 F23 F24 ",
    "Space Enter Backspace Home End Insert Delete PageUp PageDown Up Down Left Right"
);
/// A validated global shortcut. Display is the canonical, locale-independent
/// storage format. Registration and conflict checks belong to the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    modifiers: u8,
    key: &'static str,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self {
            modifiers: ALT,
            key: "Space",
        }
    }
}

/// Features with independent global bindings. The launcher is a
/// distinct recovery path and is registered with the tray host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Feature {
    Translation,
    Ocr,
    Annotate,
    Capture,
    CustomCapture,
    RecordPause,
    RecordStop,
}

impl Feature {
    pub const ALL: [Self; 7] = [
        Self::Translation,
        Self::Ocr,
        Self::Annotate,
        Self::Capture,
        Self::CustomCapture,
        Self::RecordPause,
        Self::RecordStop,
    ];
    pub const fn fixed(self) -> bool {
        matches!(self, Self::CustomCapture)
    }
    pub const fn temporary(self) -> bool {
        matches!(self, Self::RecordPause | Self::RecordStop)
    }
    pub const fn hotkey(self) -> Hotkey {
        match self {
            Self::Translation => Hotkey::translation(),
            Self::Ocr => Hotkey::ocr(),
            Self::Annotate => Hotkey::annotate(),
            Self::Capture => Hotkey::capture(),
            Self::CustomCapture => Hotkey::custom_capture(),
            Self::RecordPause => Hotkey::record_pause(),
            Self::RecordStop => Hotkey::record_stop(),
        }
    }
}

impl Hotkey {
    pub const fn custom_capture() -> Self {
        Self {
            modifiers: ALT,
            key: "1",
        }
    }
    pub const fn record_pause() -> Self {
        Self {
            modifiers: CTRL | ALT,
            key: "F9",
        }
    }
    pub const fn record_stop() -> Self {
        Self {
            modifiers: CTRL | ALT,
            key: "F10",
        }
    }
    pub const fn annotate() -> Self {
        Self {
            modifiers: ALT,
            key: "A",
        }
    }
    pub const fn capture() -> Self {
        Self {
            modifiers: ALT,
            key: "S",
        }
    }
    pub const fn ocr() -> Self {
        Self {
            modifiers: ALT,
            key: "T",
        }
    }
    pub const fn translation() -> Self {
        Self {
            modifiers: ALT,
            key: "X",
        }
    }

    /// Turn a keyboard event into the same validated representation as TOML.
    /// Shifted number-row symbols are reported by some keyboard layouts.
    pub fn from_key(
        key: &str,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
    ) -> Result<Self, HotkeyError> {
        let modifiers = (u8::from(ctrl) * CTRL)
            | (u8::from(alt) * ALT)
            | (u8::from(shift) * SHIFT)
            | (u8::from(win) * WIN);
        let key = if shift {
            match key {
                ")" => "0",
                "!" => "1",
                "@" => "2",
                "#" => "3",
                "$" => "4",
                "%" => "5",
                "^" => "6",
                "&" => "7",
                "*" => "8",
                "(" => "9",
                other => other,
            }
        } else {
            key
        };
        Self::validate(modifiers, key)
    }

    pub const fn ctrl(self) -> bool {
        self.modifiers & CTRL != 0
    }
    pub const fn alt(self) -> bool {
        self.modifiers & ALT != 0
    }
    pub const fn shift(self) -> bool {
        self.modifiers & SHIFT != 0
    }
    pub const fn win(self) -> bool {
        self.modifiers & WIN != 0
    }
    pub const fn key(self) -> &'static str {
        self.key
    }

    fn validate(modifiers: u8, name: &str) -> Result<Self, HotkeyError> {
        if name.is_empty() {
            return Err(HotkeyError::MissingKey);
        }
        let name = match name.to_ascii_lowercase().as_str() {
            "escape" | "esc" | "tab" | "printscreen" | "prtsc" => {
                return Err(HotkeyError::Reserved);
            }
            "return" => "Enter",
            "del" => "Delete",
            "ins" => "Insert",
            "pgup" => "PageUp",
            "pgdn" => "PageDown",
            "spacebar" | " " => "Space",
            _ => name,
        };
        let key = KEYS
            .split_ascii_whitespace()
            .find(|key| name.eq_ignore_ascii_case(key))
            .ok_or(HotkeyError::UnsupportedKey)?;
        if modifiers == 0 || (modifiers == SHIFT && (key.len() == 1 || key == "Space")) {
            // A global Shift+letter binding would steal ordinary typing.
            return Err(HotkeyError::MissingModifier);
        }
        let shortcut = Self { modifiers, key };
        if shortcut.reserved() {
            return Err(HotkeyError::Reserved);
        }
        Ok(shortcut)
    }

    fn reserved(self) -> bool {
        // Keep task switching, debugger, security and shell gestures available.
        // Other conflicts are detected transactionally at registration time.
        self.key == "F12"
            || (self.alt() && self.key == "F4")
            || (self.ctrl() && self.alt() && self.key == "Delete")
            || (self.win()
                && (self.modifiers == WIN
                    || self.key == "L"
                    || (self.shift()
                        && matches!(self.key, "S" | "R" | "Left" | "Right" | "Up" | "Down"))
                    || (self.ctrl()
                        && matches!(self.key, "D" | "Left" | "Right" | "F4" | "Enter" | "Space"))))
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (mask, name) in MODIFIERS {
            if self.modifiers & mask != 0 {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(self.key)
    }
}

impl FromStr for Hotkey {
    type Err = HotkeyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.chars().any(char::is_control) {
            return Err(HotkeyError::UnsupportedKey);
        }
        let mut modifiers = 0;
        let mut key = None;
        for token in value.split('+').map(str::trim) {
            let bit = match token.to_ascii_lowercase().as_str() {
                "" => return Err(HotkeyError::MissingKey),
                "ctrl" | "control" => CTRL,
                "alt" => ALT,
                "shift" => SHIFT,
                "win" | "windows" | "meta" => WIN,
                _ => {
                    if key.replace(token).is_some() {
                        return Err(HotkeyError::MultipleKeys);
                    }
                    continue;
                }
            };
            if modifiers & bit != 0 {
                return Err(HotkeyError::DuplicateModifier);
            }
            modifiers |= bit;
        }
        Self::validate(modifiers, key.ok_or(HotkeyError::MissingKey)?)
    }
}

/// Stable failure categories, without retaining any text supplied by a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyError {
    MissingKey,
    MissingModifier,
    MultipleKeys,
    DuplicateModifier,
    UnsupportedKey,
    Reserved,
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingKey => "missing shortcut key",
            Self::MissingModifier => "missing shortcut modifier",
            Self::MultipleKeys => "multiple shortcut keys",
            Self::DuplicateModifier => "duplicate shortcut modifier",
            Self::UnsupportedKey => "unsupported shortcut key",
            Self::Reserved => "reserved shortcut",
        })
    }
}
impl std::error::Error for HotkeyError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_storage_and_platform_parts_agree() {
        assert_eq!(" alt + space ".parse(), Ok(Hotkey::default()));
        assert_eq!(Hotkey::default().to_string(), "Alt+Space");
        let key: Hotkey = "Shift+ALT+control+f10".parse().unwrap();
        assert!(key.ctrl() && key.alt() && key.shift() && !key.win());
        assert_eq!(key.key(), "F10");
        assert_eq!(key.to_string(), "Ctrl+Alt+Shift+F10");
        assert_eq!("Ctrl+PgDn".parse::<Hotkey>().unwrap().key(), "PageDown");
    }

    #[test]
    fn every_recordable_shortcut_round_trips() {
        for bits in 0..16 {
            for key in KEYS.split_ascii_whitespace() {
                if let Ok(shortcut) = Hotkey::validate(bits, key) {
                    let raw = shortcut.to_string();
                    assert_eq!(raw.parse(), Ok(shortcut));
                    assert_eq!(
                        Hotkey::from_key(
                            shortcut.key(),
                            shortcut.ctrl(),
                            shortcut.alt(),
                            shortcut.shift(),
                            shortcut.win()
                        ),
                        Ok(shortcut)
                    );
                }
            }
        }
        for (digit, symbol) in ")!@#$%^&*(".chars().enumerate() {
            let shortcut = Hotkey::from_key(&symbol.to_string(), true, false, true, false).unwrap();
            assert_eq!(shortcut.to_string(), format!("Ctrl+Shift+{digit}"));
        }
    }

    #[test]
    fn broken_input_cannot_silently_change_a_registration() {
        use HotkeyError::*;
        for (text, expected) in [
            ("", MissingKey),
            ("Ctrl+", MissingKey),
            ("Ctrl++K", MissingKey),
            ("Ctrl+Shift", MissingKey),
            ("Space", MissingModifier),
            ("Shift+S", MissingModifier),
            ("Alt+F25", UnsupportedKey),
            ("Alt+F01", UnsupportedKey),
            ("Ctrl+K+L", MultipleKeys),
            ("Ctrl+Control+S", DuplicateModifier),
            ("Ctrl+设置", UnsupportedKey),
            ("Alt+\nA", UnsupportedKey),
        ] {
            assert_eq!(text.parse::<Hotkey>(), Err(expected), "{text}");
        }
    }

    #[test]
    fn system_and_navigation_combinations_are_protected() {
        for text in [
            "Alt+F4",
            "Ctrl+Alt+Del",
            "Ctrl+Shift+Esc",
            "Alt+Tab",
            "Alt+PrintScreen",
            "Ctrl+F12",
            "Win+L",
            "Win+Shift+S",
            "Win+Ctrl+F4",
        ] {
            assert_eq!(text.parse::<Hotkey>(), Err(HotkeyError::Reserved), "{text}");
        }
    }
}

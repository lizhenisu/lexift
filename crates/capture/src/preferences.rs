//! Shared screenshot preferences. A directory can be retained when unattended
//! saving is disabled. The output layer revalidates it for every write.
use crate::{
    Mode, decoration::Preference, filename::Prefix, long_capture::EntryMode, polygon::CornerRadius,
};
use std::path::PathBuf;

#[derive(Clone, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub pin_copy: bool,
    pub auto_save: bool,
    pub directory: Option<PathBuf>,
    pub prefix: Prefix,
    pub polygon_radius: CornerRadius,
    pub entry: EntryMode,
    pub auto_trim: bool,
    pub shortcuts: bool,
    pub mode: Mode,
    pub ask_mode: bool,
    pub confirm_small_pin: bool,
    pub confirm_clear_long: bool,
    #[serde(skip_serializing_if = "Preference::is_default")]
    pub decoration: Preference,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            pin_copy: false,
            auto_save: false,
            directory: None,
            prefix: Prefix::default(),
            polygon_radius: CornerRadius::default(),
            entry: EntryMode::default(),
            auto_trim: false,
            shortcuts: true,
            mode: Mode::default(),
            ask_mode: true,
            confirm_small_pin: true,
            confirm_clear_long: true,
            decoration: Preference::default(),
        }
    }
}

impl Preferences {
    pub fn valid(&self) -> bool {
        self.decoration.valid()
            && (!self.auto_save || self.directory.is_some())
            && self.directory.as_deref().is_none_or(|path| {
                path.is_absolute()
                    && path.to_str().is_some_and(|s| !s.contains('\0'))
                    && !path
                        .components()
                        .any(|part| matches!(part, std::path::Component::ParentDir))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_preserve_colours_across_an_explicit_disable_but_reject_broken_files() {
        let mut prefs = Preferences::default();
        assert!(!toml::to_string(&prefs).unwrap().contains("decoration"));
        assert_eq!(prefs.decoration.initial_effect(), None);
        for enabled in [true, false] {
            prefs.decoration = Preference {
                automatic: true,
                enabled,
                kind: crate::decoration::Kind::Border,
                strength: 37,
                shadow_rgb: [1, 2, 3],
                border_rgb: [255, 14, 78],
            };
            let saved = toml::to_string(&prefs).unwrap();
            let back: Preferences = toml::from_str(&saved).unwrap();
            assert!(back == prefs && back.valid());
            assert_eq!(
                back.decoration.initial_effect().map(|d| d.rgb),
                enabled.then_some([255, 14, 78])
            );
        }
        for bad in [
            "strength=51",
            "strength=-1",
            "kind='unknown'",
            "border_rgb=[0,1,256]",
            "shadow_rgb=[12,34]",
            "path='no'",
        ] {
            assert!(toml::from_str::<Preferences>(&format!("[decoration]\n{bad}")).is_err());
        }
        prefs.decoration.automatic = false;
        prefs.decoration.enabled = true;
        assert!(!prefs.valid());
    }

    #[test]
    fn default_behaviors_are_stable_when_loading_a_partial_file() {
        let p: Preferences = toml::from_str("pin_copy=true").unwrap();
        assert!(
            p.pin_copy && p.ask_mode && p.shortcuts && p.confirm_small_pin && p.confirm_clear_long
        );
        assert_eq!(p.mode, Mode::Rectangle);
        assert_eq!(p.entry, EntryMode::Vertical);
        assert_eq!(p.polygon_radius.get(), 5);
        assert!(p.valid());
        assert!(!p.auto_save && !p.auto_trim);
    }

    #[test]
    fn valid_rows_round_trip_without_normalizing_invalid_settings() {
        for mode in Mode::ALL {
            for entry in [
                EntryMode::Manual,
                EntryMode::StartStopButton,
                EntryMode::Vertical,
                EntryMode::Horizontal,
            ] {
                let value = Preferences {
                    mode,
                    entry,
                    prefix: Prefix::parse("文本").unwrap(),
                    ..Default::default()
                };
                let back: Preferences = toml::from_str(&toml::to_string(&value).unwrap()).unwrap();
                assert!(back == value);
            }
        }
        for input in [
            "prefix='NUL.foo'",
            "prefix='../escape'",
            "polygon_radius=11",
            "mode='auto'",
            "version_2=true",
        ] {
            assert!(toml::from_str::<Preferences>(input).is_err());
        }
        for input in ["auto_save=true", "directory='subfolder'", "directory='..'"] {
            assert!(!toml::from_str::<Preferences>(input).unwrap().valid());
        }
    }
}

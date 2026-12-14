use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use atomic_write_file::AtomicWriteFile;
use lexift_core::{Error, Result, domain::settings::Settings, ports::settings::SettingsStore};

use crate::{migration, paths, schema::ConfigFile};

#[derive(Debug, Clone)]
pub struct FileSettingsStore {
    path: PathBuf,
}

impl FileSettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn for_current_user() -> Result<Self> {
        Ok(Self::new(paths::default_config_path()?))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl SettingsStore for FileSettingsStore {
    fn load(&self) -> Result<Settings> {
        let contents = match fs::read_to_string(&self.path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                tracing::debug!(path = %self.path.display(), "settings file does not exist; using defaults");
                return Ok(Settings::default());
            }
            Err(error) => {
                return Err(Error::new(format!("Could not read settings: {error}")));
            }
        };
        let config: ConfigFile = toml::from_str(&contents)
            .map_err(|error| Error::new(format!("Could not parse settings: {error}")))?;
        let config = migration::migrate(config)?;
        tracing::debug!(
            path = %self.path.display(),
            schema_version = config.schema_version,
            "settings loaded"
        );
        config.into_settings()
    }

    fn save(&self, settings: &Settings) -> Result<()> {
        let parent = self
            .path
            .parent()
            .ok_or_else(|| Error::new("Settings path has no parent directory"))?;
        fs::create_dir_all(parent)
            .map_err(|error| Error::new(format!("Could not create settings directory: {error}")))?;
        let config = ConfigFile::from_settings(settings);
        let contents = toml::to_string_pretty(&config)
            .map_err(|error| Error::new(format!("Could not serialize settings: {error}")))?;
        let mut file = AtomicWriteFile::open(&self.path)
            .map_err(|error| Error::new(format!("Could not open settings for writing: {error}")))?;
        file.write_all(contents.as_bytes())
            .map_err(|error| Error::new(format!("Could not write settings: {error}")))?;
        file.commit()
            .map_err(|error| Error::new(format!("Could not commit settings: {error}")))?;
        tracing::debug!(
            path = %self.path.display(),
            schema_version = config.schema_version,
            "settings saved"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use lexift_core::domain::language::Language;
    use tempfile::TempDir;

    use super::*;

    fn fixture() -> (TempDir, FileSettingsStore) {
        let directory = tempfile::tempdir().unwrap();
        let store = FileSettingsStore::new(directory.path().join("nested").join("config.toml"));
        (directory, store)
    }

    fn settings(language: &str) -> Settings {
        Settings {
            target_language: Language(language.into()),
            ..Settings::default()
        }
    }

    #[test]
    fn themes_round_trip_and_legacy_config_defaults_to_light() {
        use lexift_core::domain::settings::ThemePreference;
        let (_directory, store) = fixture();
        for theme in [
            ThemePreference::Light,
            ThemePreference::Dark,
            ThemePreference::System,
        ] {
            let value = Settings {
                theme,
                ..Settings::default()
            };
            store.save(&value).unwrap();
            assert_eq!(store.load().unwrap(), value);
        }
        let saved = fs::read_to_string(store.path()).unwrap();
        let legacy = saved
            .lines()
            .filter(|line| !line.starts_with("theme ="))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(store.path(), legacy).unwrap();
        assert_eq!(store.load().unwrap().theme, ThemePreference::Light);
        fs::write(
            store.path(),
            saved.replace("theme = \"system\"", "theme = \"invalid\""),
        )
        .unwrap();
        assert!(store.load().is_err());
    }

    #[test]
    fn missing_file_uses_defaults_without_creating_it() {
        let (_directory, store) = fixture();
        assert_eq!(store.load().unwrap(), Settings::default());
        assert!(!store.path().exists());
    }

    #[test]
    fn save_creates_parent_and_v11_file() {
        let (_directory, store) = fixture();
        store.save(&settings("ja")).unwrap();
        let contents = fs::read_to_string(store.path()).unwrap();
        assert!(contents.contains("schema_version = 18"));
        assert!(contents.contains("target_language = \"ja\""));
        assert!(contents.contains("provider = \"deepl\""));
        assert!(contents.contains("key = \"X\""));
        assert!(contents.contains("launch_at_login = false"));
        assert!(!contents.contains("deepl-primary"));
    }

    #[test]
    fn ocr_migrates_defaults_and_roundtrips_independent_settings() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 9\n[settings]\ntarget_language = 'de'\nprovider = 'deepl'\n",
        )
        .unwrap();
        let mut settings = store.load().unwrap();
        assert_eq!(
            settings.ocr_hotkey,
            lexift_core::domain::runtime_config::HotkeyConfig::ocr_default()
        );
        assert_eq!(settings.ocr_language, None);
        lexift_core::domain::settings::SettingsChange::OcrLanguage(Some("ja".into()))
            .apply_to(&mut settings);
        settings.ocr_hotkey = "Control + T".parse().unwrap();
        store.save(&settings).unwrap();
        let saved = store.load().unwrap();
        assert_eq!(saved.ocr_language, Some("ja".into()));
        assert_eq!(saved.ocr_hotkey, settings.ocr_hotkey);
        assert_eq!(saved.target_language.0, "de");
    }

    #[test]
    fn ocr_auto_is_default_only_for_new_installations_and_round_trips() {
        let (_directory, store) = fixture();
        assert_eq!(store.load().unwrap().ocr_language.as_deref(), Some("auto"));
        for choice in [None, Some("auto".into()), Some("ko".into())] {
            let settings = Settings {
                ocr_language: choice.clone(),
                ..Settings::default()
            };
            store.save(&settings).unwrap();
            assert_eq!(store.load().unwrap().ocr_language, choice);
        }
        fs::write(
            store.path(),
            "schema_version = 10\n[settings]\ntarget_language = 'en-US'\n",
        )
        .unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.ocr_language, None);
        assert!(!loaded.long_capture_auto_trim);
        assert!(loaded.long_capture_shortcuts);
        assert_eq!(
            loaded.long_capture_entry_mode,
            lexift_core::domain::long_capture::EntryMode::Vertical
        );
        fs::write(store.path(),"schema_version = 10\n[settings]\ntarget_language = 'en-US'\nocr_language = 'invalid'\n").unwrap();
        assert!(store.load().is_err());
    }
    #[test]
    fn saved_settings_round_trip() {
        let (_directory, store) = fixture();
        let mut configured = settings("fr");
        configured.selection_toolbar = false;
        assert!(!configured.skip_long_capture_clear_confirmation);
        configured.skip_long_capture_clear_confirmation = true;
        configured.long_capture_auto_trim = true;
        configured.long_capture_shortcuts = false;
        store.save(&configured).unwrap();
        assert_eq!(store.load().unwrap(), configured);
        for mode in [
            lexift_core::domain::long_capture::EntryMode::Manual,
            lexift_core::domain::long_capture::EntryMode::StartStopButton,
            lexift_core::domain::long_capture::EntryMode::Horizontal,
        ] {
            configured.long_capture_entry_mode = mode;
            store.save(&configured).unwrap();
            assert_eq!(store.load().unwrap(), configured);
        }
    }

    #[test]
    fn runtime_configuration_round_trips() {
        let (_directory, store) = fixture();
        let settings = Settings {
            hotkey: "Ctrl + Shift + F12".parse().unwrap(),
            ..settings("fr")
        };
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
    }

    #[test]
    fn ollama_round_trips_without_credentials_and_v5_keeps_deepl() {
        use lexift_core::domain::{ollama::OllamaConfig, runtime_config::ProviderConfig};
        let (_directory, store) = fixture();
        let configured = Settings {
            provider: ProviderConfig::Ollama,
            ollama: OllamaConfig {
                address: "http://[::1]:11434".into(),
                model: "local:small".into(),
            },
            ..Settings::default()
        };
        store.save(&configured).unwrap();
        assert_eq!(store.load().unwrap(), configured);
        assert_eq!(store.load().unwrap().deepl_credential_id, None);
        fs::write(
            store.path(),
            "schema_version = 5\n[settings]\ntarget_language = \"zh-CN\"\nprovider = \"deepl\"\n",
        )
        .unwrap();
        let legacy = store.load().unwrap();
        assert_eq!(legacy.provider, ProviderConfig::DeepL);
        assert_eq!(legacy.ollama, OllamaConfig::default());
        store.save(&legacy).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("schema_version = 18")
        );
    }

    #[test]
    fn v1_schema_is_migrated_without_a_credential_reference() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 1\n\n[settings]\ntarget_language = \"de\"\n",
        )
        .unwrap();
        assert_eq!(
            store.load().unwrap(),
            Settings {
                ocr_language: None,
                ..settings("de")
            }
        );
    }

    #[test]
    fn v2_schema_adds_runtime_configuration_defaults() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 2\n\n[settings]\ntarget_language = \"de\"\n",
        )
        .unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.target_language.0, "de");
        assert_eq!(loaded.hotkey.to_string(), "Alt + X");
        assert_eq!(loaded.annotation_hotkey.to_string(), "Alt + A");
        assert_eq!(loaded.provider.to_string(), "DeepL");
        assert!(!loaded.launch_at_login);
        assert!(loaded.selection_toolbar);
    }

    #[test]
    fn v3_schema_adds_launch_at_login_default() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 3\n\n[settings]\ntarget_language = \"de\"\nprovider = \"deepl\"\n",
        )
        .unwrap();
        let loaded = store.load().unwrap();
        assert!(!loaded.launch_at_login);
    }

    #[test]
    fn v4_schema_defaults_annotation_hotkey_and_new_value_round_trips() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 4\n\n[settings]\ntarget_language = \"de\"\n",
        )
        .unwrap();
        let mut loaded = store.load().unwrap();
        assert_eq!(loaded.annotation_hotkey.to_string(), "Alt + A");
        loaded.annotation_hotkey = "Ctrl + Shift + 9".parse().unwrap();
        store.save(&loaded).unwrap();
        assert_eq!(
            store.load().unwrap().annotation_hotkey,
            loaded.annotation_hotkey
        );
    }

    #[test]
    fn old_schemas_add_screenshot_shortcut_without_changing_existing_settings() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        for version in 1..=15 {
            fs::write(
                store.path(),
                format!("schema_version = {version}\n[settings]\ntarget_language = 'de'\n"),
            )
            .unwrap();
            let mut settings = store.load().unwrap();
            assert_eq!(settings.quick_save_directory, None);
            assert!(!settings.screenshot_auto_save);
            assert!(!settings.screenshot_pin_copy);
            assert!(!settings.skip_small_screenshot_pin_confirmation);
            assert_eq!(settings.screenshot_decoration, Default::default());
            assert_eq!(settings.screenshot_save_prefix.as_str(), "Lexift");
            assert_eq!(settings.polygon_radius.get(), 5);
            assert!(settings.screenshot_presets.is_empty());
            assert_eq!(settings.screenshot_hotkey.to_string(), "Alt + S");
            assert_eq!(
                settings.recording_pause_hotkey.to_string(),
                "Ctrl + Alt + F9"
            );
            assert_eq!(
                settings.recording_finish_hotkey.to_string(),
                "Ctrl + Alt + F10"
            );
            assert_eq!(settings.target_language.0.as_str(), "de");
            settings.screenshot_auto_save = true;
            settings.screenshot_pin_copy = true;
            settings.skip_small_screenshot_pin_confirmation = true;
            settings.screenshot_decoration =
                lexift_core::domain::screenshot_decoration::Preference {
                    automatic: true,
                    enabled: true,
                    kind: lexift_core::domain::screenshot_decoration::Kind::Border,
                    strength: 28,
                    shadow_rgb: [25, 39, 88],
                    border_rgb: [98, 19, 52],
                };
            settings.screenshot_mode = lexift_core::domain::screenshot::ModePreference {
                mode: lexift_core::domain::screenshot::SelectionMode::Freehand,
                ask: false,
            };
            settings.polygon_radius = lexift_core::domain::screenshot_polygon::CornerRadius::new(0);
            settings.screenshot_save_prefix =
                lexift_core::domain::screenshot_save_name::Prefix::parse("文档 2.0").unwrap();
            settings.screenshot_hotkey = "Ctrl+Shift+F9".parse().unwrap();
            settings.quick_save_directory = Some("D:\\图片\\截图".into());
            let bounds = lexift_core::domain::geometry::Rect {
                left: -300,
                top: 10,
                right: -100,
                bottom: 110,
            };
            settings
                .screenshot_presets
                .push(lexift_core::domain::screenshot_presets::Preset {
                    id: 1,
                    name: "报表".into(),
                    region: lexift_core::domain::screenshot::LastRegion {
                        bounds,
                        layout: vec![bounds],
                    },
                });
            store.save(&settings).unwrap();
            assert_eq!(store.load().unwrap(), settings);
            assert!(
                fs::read_to_string(store.path())
                    .unwrap()
                    .contains("schema_version = 18")
            );
        }
    }

    #[test]
    fn invalid_screenshot_prefix_falls_back_without_losing_other_settings() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 16\n[settings]\nscreenshot_save_prefix = '../invalid'\ntarget_language = 'ja'\n",
        )
        .unwrap();
        let settings = store.load().unwrap();
        assert_eq!(settings.screenshot_save_prefix.as_str(), "Lexift");
        assert_eq!(settings.target_language.0, "ja");
    }

    #[test]
    fn screenshot_path_tags_round_trip_and_remove_without_touching_quick_save() {
        use lexift_core::domain::screenshot_save_paths::{Edit, Tag, apply};
        let (directory, store) = fixture();
        let mut settings = Settings::default();
        let quick = directory.path().join("quick");
        settings.quick_save_directory = Some(quick.to_string_lossy().into());
        let favorite = directory
            .path()
            .join("截图资料")
            .to_string_lossy()
            .into_owned();
        apply(
            &mut settings.screenshot_save_paths,
            &Edit::Save {
                previous: None,
                tag: Tag {
                    directory: favorite.clone(),
                    name: String::new(),
                },
            },
        )
        .unwrap();
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
        assert_eq!(settings.screenshot_save_paths[0].name, "截图资料");
        apply(&mut settings.screenshot_save_paths, &Edit::Delete(favorite)).unwrap();
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
    }

    #[test]
    fn named_screenshot_presets_round_trip_and_keep_the_identity_after_reset() {
        use lexift_core::domain::{
            geometry::Point, screenshot::CustomPreferences, screenshot_presets::CustomEdit,
        };
        let (_directory, store) = fixture();
        let mut settings = Settings::default();
        let params = CustomPreferences {
            size: (220, 140),
            position: Point { x: -100, y: 42 },
            fixed_size: true,
            fixed_position: true,
            locked: true,
            delay_ms: 500,
        };
        settings
            .custom_screenshot_presets
            .apply(&CustomEdit::Save {
                id: None,
                title: "Fixture".into(),
                description: "Capture report".into(),
                parameters: params,
            })
            .unwrap();
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
        settings
            .custom_screenshot_presets
            .apply(&CustomEdit::RestoreDefaults)
            .unwrap();
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
        assert_eq!(settings.custom_screenshot_presets.last_id, 1);
    }

    #[test]
    fn custom_screenshot_round_trips_disabled_geometry_and_delay() {
        use lexift_core::domain::{geometry::Point, screenshot::CustomPreferences};
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 16\n[settings]\ntarget_language = 'ja'\n",
        )
        .unwrap();
        let mut settings = store.load().unwrap();
        assert_eq!(settings.custom_screenshot, CustomPreferences::default());
        settings.custom_screenshot = CustomPreferences {
            size: (440, 280),
            position: Point { x: -800, y: 50 },
            fixed_size: false,
            fixed_position: true,
            locked: true,
            delay_ms: 500,
        };
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);

        let serialized = fs::read_to_string(store.path()).unwrap();
        fs::write(
            store.path(),
            serialized.replace("delay_ms = 500", "delay_ms = 499"),
        )
        .unwrap();
        let restored = store.load().unwrap();
        assert_eq!(restored.custom_screenshot, CustomPreferences::default());
        assert_eq!(restored.target_language.0, "ja");
    }

    #[test]
    fn credential_reference_round_trips_without_a_secret() {
        let (_directory, store) = fixture();
        let settings = Settings {
            target_language: Language("ja".into()),
            deepl_credential_id: Some("deepl-primary".into()),
            ..Settings::default()
        };
        store.save(&settings).unwrap();
        let contents = fs::read_to_string(store.path()).unwrap();
        assert!(contents.contains("schema_version = 18"));
        assert!(contents.contains("[credentials]"));
        assert!(contents.contains("deepl = \"deepl-primary\""));
        assert!(!contents.contains("api_key"));
        assert!(!contents.contains("auth_key"));
        assert_eq!(store.load().unwrap(), settings);
    }

    #[test]
    fn future_schema_is_rejected() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 99\n\n[settings]\ntarget_language = \"de\"\n",
        )
        .unwrap();
        assert!(store.load().unwrap_err().to_string().contains("future"));
    }

    #[test]
    fn malformed_toml_is_rejected() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), "not = [valid").unwrap();
        assert!(store.load().unwrap_err().to_string().contains("parse"));
    }

    #[test]
    fn second_save_atomically_replaces_the_first() {
        let (_directory, store) = fixture();
        store.save(&settings("en-US")).unwrap();
        store.save(&settings("pt-BR")).unwrap();
        assert_eq!(store.load().unwrap(), settings("pt-BR"));
    }
    #[test]
    fn v8_history_is_opt_in_and_settings_round_trip_without_text() {
        let (_directory, store) = fixture();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(
            store.path(),
            "schema_version = 8\n[settings]\ntarget_language = \"de\"\n",
        )
        .unwrap();
        let mut settings = store.load().unwrap();
        assert!(!settings.clipboard_history_enabled);
        assert_eq!(settings.clipboard_history_limit, 50);
        settings.clipboard_history_enabled = true;
        settings.clipboard_history_limit = 123;
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("entries"));
        assert!(!text.contains("clipboard_text"));
    }
}

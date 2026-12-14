use super::service_provider::ServiceProviderId;
use super::{
    language::Language,
    runtime_config::{HotkeyConfig, ProviderConfig, RuntimeConfig},
    ui_language::UiLanguage,
};

/// Persisted appearance preference; System resolves in the UI backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemePreference {
    #[default]
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsField {
    TargetLanguage,
    Hotkey,
    AnnotationHotkey,
    OcrHotkey,
    ScreenshotHotkey,
    RecordingPauseHotkey,
    RecordingFinishHotkey,
    QuickSaveDirectory,
    ScreenshotAutoSave,
    ScreenshotPinCopy,
    SkipSmallScreenshotPinConfirmation,
    SkipLongCaptureClearConfirmation,
    LongCaptureAutoTrim,
    LongCaptureShortcuts,
    LongCaptureEntryMode,
    ScreenshotSavePrefix,
    ScreenshotMode,
    PolygonRadius,
    CustomScreenshot,
    ScreenshotDecoration,
    ScreenshotPresets,
    CustomScreenshotPresets,
    ScreenshotSavePaths,
    OcrLanguage,
    OcrKoreanAuto,
    Provider,
    Ollama,
    Llm,
    ProviderEnabled(ServiceProviderId),
    TranslationSelection,
    TranslationOptions,
    LaunchAtLogin,
    SelectionToolbar,
    ClipboardHistoryEnabled,
    ClipboardHistoryLimit,
    Theme,
    UiLanguage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsFeedback {
    SettingsSaved(SettingsField),
    CustomScreenshotPresetCompleted {
        request: u64,
        saved: bool,
    },
    ScreenshotSavePathsCompleted {
        request: u64,
        saved: bool,
    },
    ScreenshotPresetCompleted {
        request: u64,
        saved: bool,
    },
    SettingsSaveFailed(SettingsField),
    TranslationSettingsCompleted {
        request_id: u64,
        field: SettingsField,
        saved: bool,
    },
    ProviderEnabledCompleted {
        request_id: u64,
        provider: ServiceProviderId,
        saved: bool,
    },
    CredentialSaved,
    CredentialRemoved,
    CredentialCopied {
        generation: u64,
    },
    CredentialOperationFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsChange {
    TargetLanguage(Language),
    Hotkey(HotkeyConfig),
    AnnotationHotkey(HotkeyConfig),
    OcrHotkey(HotkeyConfig),
    ScreenshotHotkey(HotkeyConfig),
    RecordingPauseHotkey(HotkeyConfig),
    RecordingFinishHotkey(HotkeyConfig),
    CustomScreenshotPresets {
        request: u64,
        edit: super::screenshot_presets::CustomEdit,
    },
    ScreenshotSavePaths {
        request: u64,
        edit: super::screenshot_save_paths::Edit,
    },
    ScreenshotPresets {
        request: u64,
        edit: super::screenshot_presets::Edit,
    },
    QuickSaveDirectory {
        directory: String,
        session: u64,
        operation: u64,
    },
    ScreenshotPinCopy(bool),
    SkipSmallScreenshotPinConfirmation(bool),
    SkipLongCaptureClearConfirmation(bool),
    LongCaptureAutoTrim(bool),
    LongCaptureShortcuts(bool),
    LongCaptureEntryMode(crate::domain::long_capture::EntryMode),
    ScreenshotAutoSave {
        enabled: Option<bool>,
        directory: Option<String>,
    },
    ScreenshotSavePrefix(super::screenshot_save_name::Prefix),
    ScreenshotMode(super::screenshot::ModePreference),
    PolygonRadius(super::screenshot_polygon::CornerRadius),
    CustomScreenshot(super::screenshot::CustomPreferences),
    ScreenshotDecoration(super::screenshot_decoration::Preference),
    OcrLanguage(Option<String>),
    OcrKoreanAuto(bool),
    Provider(ProviderConfig),
    Ollama(super::ollama::OllamaConfig),
    Llm(super::llm::LlmSettings),
    /// Toggle one provider without applying connection drafts.
    ProviderEnabled {
        request_id: u64,
        provider: ServiceProviderId,
        enabled: bool,
    },
    /// Select a service and model together without replacing connection/catalog state.
    TranslationSelection {
        request_id: u64,
        provider: ProviderConfig,
        model: Option<super::llm::TranslationModel>,
    },
    /// Edit one model and the shared prompt without changing the selected service.
    TranslationOptions {
        request_id: u64,
        model: super::llm::TranslationModel,
        prompt: String,
    },
    LaunchAtLogin(bool),
    SelectionToolbar(bool),
    ClipboardHistoryEnabled(bool),
    ClipboardHistoryLimit(u16),
    Theme(ThemePreference),
    UiLanguage(UiLanguage),
}

impl SettingsChange {
    pub const fn field(&self) -> SettingsField {
        match self {
            Self::TargetLanguage(_) => SettingsField::TargetLanguage,
            Self::Hotkey(_) => SettingsField::Hotkey,
            Self::AnnotationHotkey(_) => SettingsField::AnnotationHotkey,
            Self::OcrHotkey(_) => SettingsField::OcrHotkey,
            Self::ScreenshotHotkey(_) => SettingsField::ScreenshotHotkey,
            Self::RecordingPauseHotkey(_) => SettingsField::RecordingPauseHotkey,
            Self::RecordingFinishHotkey(_) => SettingsField::RecordingFinishHotkey,
            Self::ScreenshotPresets { .. } => SettingsField::ScreenshotPresets,
            Self::CustomScreenshotPresets { .. } => SettingsField::CustomScreenshotPresets,
            Self::ScreenshotSavePaths { .. } => SettingsField::ScreenshotSavePaths,
            Self::QuickSaveDirectory { .. } => SettingsField::QuickSaveDirectory,
            Self::ScreenshotPinCopy(_) => SettingsField::ScreenshotPinCopy,
            Self::SkipSmallScreenshotPinConfirmation(_) => {
                SettingsField::SkipSmallScreenshotPinConfirmation
            }
            Self::LongCaptureAutoTrim(_) => SettingsField::LongCaptureAutoTrim,
            Self::LongCaptureShortcuts(_) => SettingsField::LongCaptureShortcuts,
            Self::LongCaptureEntryMode(_) => SettingsField::LongCaptureEntryMode,
            Self::SkipLongCaptureClearConfirmation(_) => {
                SettingsField::SkipLongCaptureClearConfirmation
            }
            Self::ScreenshotAutoSave { .. } => SettingsField::ScreenshotAutoSave,
            Self::ScreenshotSavePrefix(_) => SettingsField::ScreenshotSavePrefix,
            Self::ScreenshotMode(_) => SettingsField::ScreenshotMode,
            Self::PolygonRadius(_) => SettingsField::PolygonRadius,
            Self::CustomScreenshot(_) => SettingsField::CustomScreenshot,
            Self::ScreenshotDecoration(_) => SettingsField::ScreenshotDecoration,
            Self::OcrLanguage(_) => SettingsField::OcrLanguage,
            Self::OcrKoreanAuto(_) => SettingsField::OcrKoreanAuto,
            Self::Provider(_) => SettingsField::Provider,
            Self::Ollama(_) => SettingsField::Ollama,
            Self::Llm(_) => SettingsField::Llm,
            Self::ProviderEnabled { provider, .. } => SettingsField::ProviderEnabled(*provider),
            Self::TranslationSelection { .. } => SettingsField::TranslationSelection,
            Self::TranslationOptions { .. } => SettingsField::TranslationOptions,
            Self::LaunchAtLogin(_) => SettingsField::LaunchAtLogin,
            Self::SelectionToolbar(_) => SettingsField::SelectionToolbar,
            Self::ClipboardHistoryEnabled(_) => SettingsField::ClipboardHistoryEnabled,
            Self::ClipboardHistoryLimit(_) => SettingsField::ClipboardHistoryLimit,
            Self::Theme(_) => SettingsField::Theme,
            Self::UiLanguage(_) => SettingsField::UiLanguage,
        }
    }

    /// Check six configured combinations without requiring idle recording keys to be registered.
    pub fn validate_shortcuts(
        &self,
        settings: &Settings,
        recording_locked: bool,
    ) -> crate::Result<()> {
        let recording = matches!(
            self,
            Self::RecordingPauseHotkey(_) | Self::RecordingFinishHotkey(_)
        );
        if recording && recording_locked {
            return Err(crate::Error::new("Unavailable during recording"));
        }
        if !matches!(
            self,
            Self::Hotkey(_)
                | Self::AnnotationHotkey(_)
                | Self::OcrHotkey(_)
                | Self::ScreenshotHotkey(_)
                | Self::RecordingPauseHotkey(_)
                | Self::RecordingFinishHotkey(_)
        ) {
            return Ok(());
        }
        let mut candidate = settings.clone();
        self.apply_to(&mut candidate);
        let keys = [
            candidate.hotkey,
            candidate.annotation_hotkey,
            candidate.ocr_hotkey,
            candidate.screenshot_hotkey,
            candidate.recording_pause_hotkey,
            candidate.recording_finish_hotkey,
        ];
        if keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k)) {
            return Err(crate::Error::new("All shortcuts must differ"));
        }
        Ok(())
    }
    /// Validate targeted translation edits against the current configuration at dispatch time.
    pub fn validate_translation_change(&self, settings: &Settings) -> crate::Result<()> {
        if let Self::OcrLanguage(Some(value)) = self
            && value != "auto"
            && !super::ocr::LANGUAGES.contains(&value.as_str())
        {
            return Err(crate::Error::new("Unsupported OCR language"));
        }
        if let Self::ClipboardHistoryLimit(value) = self
            && !(10..=200).contains(value)
        {
            return Err(crate::Error::new(
                "Clipboard history limit must be between 10 and 200",
            ));
        }
        if !matches!(
            self,
            Self::TranslationSelection { .. } | Self::TranslationOptions { .. }
        ) {
            return Ok(());
        }
        if let Self::TranslationSelection {
            provider, model, ..
        } = self
        {
            let valid = match (provider, model) {
                (ProviderConfig::DeepL, None) => settings.llm.deepl_enabled,
                (provider, Some(model)) => {
                    provider.id() == model.provider.id()
                        && settings.llm.connection(model.provider).enabled
                        && settings.llm.model_enabled(model.provider, &model.model)
                }
                _ => false,
            };
            if !valid {
                return Err(crate::Error::new(
                    "Selected model is not enabled or needs confirmation in Provider settings",
                ));
            }
        }
        let mut candidate = settings.clone();
        self.apply_to(&mut candidate);
        candidate.llm.validate()
    }

    pub fn feedback(&self, saved: bool) -> SettingsFeedback {
        match self {
            Self::ScreenshotSavePaths { request, .. } => {
                SettingsFeedback::ScreenshotSavePathsCompleted {
                    request: *request,
                    saved,
                }
            }
            Self::CustomScreenshotPresets { request, .. } => {
                SettingsFeedback::CustomScreenshotPresetCompleted {
                    request: *request,
                    saved,
                }
            }
            Self::ScreenshotPresets { request, .. } => {
                SettingsFeedback::ScreenshotPresetCompleted {
                    request: *request,
                    saved,
                }
            }
            Self::ProviderEnabled {
                request_id,
                provider,
                ..
            } => SettingsFeedback::ProviderEnabledCompleted {
                request_id: *request_id,
                provider: *provider,
                saved,
            },
            Self::TranslationSelection { request_id, .. }
            | Self::TranslationOptions { request_id, .. } => {
                SettingsFeedback::TranslationSettingsCompleted {
                    request_id: *request_id,
                    field: self.field(),
                    saved,
                }
            }
            _ if saved => SettingsFeedback::SettingsSaved(self.field()),
            _ => SettingsFeedback::SettingsSaveFailed(self.field()),
        }
    }

    pub fn apply_to(&self, settings: &mut Settings) {
        match self {
            Self::TargetLanguage(value) => settings.target_language = value.clone(),
            Self::Hotkey(value) => settings.hotkey = *value,
            Self::AnnotationHotkey(value) => settings.annotation_hotkey = *value,
            Self::OcrHotkey(value) => settings.ocr_hotkey = *value,
            Self::ScreenshotHotkey(value) => settings.screenshot_hotkey = *value,
            Self::RecordingPauseHotkey(value) => settings.recording_pause_hotkey = *value,
            Self::RecordingFinishHotkey(value) => settings.recording_finish_hotkey = *value,
            Self::ScreenshotSavePaths { edit, .. } => {
                let _ =
                    super::screenshot_save_paths::apply(&mut settings.screenshot_save_paths, edit);
            }
            Self::CustomScreenshotPresets { edit, .. } => {
                let _ = settings.custom_screenshot_presets.apply(edit);
            }
            Self::ScreenshotPresets { edit, .. } => {
                let _ = super::screenshot_presets::apply(&mut settings.screenshot_presets, edit);
            }
            Self::QuickSaveDirectory {
                directory: value, ..
            } => settings.quick_save_directory = Some(value.clone()),
            Self::ScreenshotSavePrefix(prefix) => settings.screenshot_save_prefix = prefix.clone(),
            Self::ScreenshotMode(preference) => settings.screenshot_mode = *preference,
            Self::PolygonRadius(radius) => settings.polygon_radius = *radius,
            Self::CustomScreenshot(preference) => settings.custom_screenshot = *preference,
            Self::ScreenshotDecoration(preference) => settings.screenshot_decoration = *preference,
            Self::ScreenshotPinCopy(enabled) => settings.screenshot_pin_copy = *enabled,
            Self::SkipSmallScreenshotPinConfirmation(skip) => {
                settings.skip_small_screenshot_pin_confirmation = *skip
            }
            Self::LongCaptureAutoTrim(enabled) => settings.long_capture_auto_trim = *enabled,
            Self::LongCaptureShortcuts(enabled) => settings.long_capture_shortcuts = *enabled,
            Self::LongCaptureEntryMode(mode) => settings.long_capture_entry_mode = *mode,
            Self::SkipLongCaptureClearConfirmation(skip) => {
                settings.skip_long_capture_clear_confirmation = *skip
            }
            Self::ScreenshotAutoSave { enabled, directory } => {
                if let Some(enabled) = enabled {
                    settings.screenshot_auto_save = *enabled;
                }
                if let Some(path) = directory {
                    settings.quick_save_directory = Some(path.clone());
                }
            }
            Self::OcrLanguage(value) => settings.ocr_language = value.clone(),
            Self::OcrKoreanAuto(value) => settings.ocr_korean_auto = *value,
            Self::Provider(value) => settings.provider = *value,
            Self::Ollama(value) => settings.ollama = value.clone(),
            Self::Llm(value) => {
                let previous = settings.llm.clone();
                settings.llm = value.clone();
                settings.llm.deepl_enabled = previous.deepl_enabled;
                for c in &mut settings.llm.connections {
                    c.enabled = previous.connection(c.provider).enabled;
                }
            }
            Self::ProviderEnabled {
                provider, enabled, ..
            } => provider.set_enabled(settings, *enabled),
            Self::TranslationSelection {
                provider, model, ..
            } => {
                settings.provider = *provider;
                if let Some(model) = model {
                    let mut selected = model.clone();
                    if let Some(saved) = settings
                        .llm
                        .models
                        .iter()
                        .find(|m| m.provider == model.provider && m.model == model.model)
                    {
                        selected.parameters = saved.parameters.clone();
                        selected.streaming = saved.streaming;
                    }
                    settings
                        .llm
                        .models
                        .retain(|m| m.provider != model.provider || m.model != model.model);
                    settings.llm.models.push(selected);
                }
            }
            Self::TranslationOptions { model, prompt, .. } => {
                if let Some(saved) = settings
                    .llm
                    .models
                    .iter_mut()
                    .find(|m| m.provider == model.provider && m.model == model.model)
                {
                    saved.parameters = model.parameters.clone();
                    saved.streaming = model.streaming;
                } else {
                    settings.llm.models.insert(0, model.clone());
                }
                settings.llm.prompt = prompt.clone();
            }
            Self::LaunchAtLogin(value) => settings.launch_at_login = *value,
            Self::SelectionToolbar(value) => settings.selection_toolbar = *value,
            Self::ClipboardHistoryEnabled(value) => settings.clipboard_history_enabled = *value,
            Self::ClipboardHistoryLimit(value) => settings.clipboard_history_limit = *value,
            Self::Theme(value) => settings.theme = *value,
            Self::UiLanguage(value) => settings.ui_language = *value,
        }
    }

    pub fn matches(&self, settings: &Settings) -> bool {
        match self {
            Self::TargetLanguage(value) => settings.target_language == *value,
            Self::Hotkey(value) => settings.hotkey == *value,
            Self::AnnotationHotkey(value) => settings.annotation_hotkey == *value,
            Self::OcrHotkey(value) => settings.ocr_hotkey == *value,
            Self::ScreenshotHotkey(value) => settings.screenshot_hotkey == *value,
            Self::RecordingPauseHotkey(value) => settings.recording_pause_hotkey == *value,
            Self::RecordingFinishHotkey(value) => settings.recording_finish_hotkey == *value,
            Self::ScreenshotPresets { .. }
            | Self::CustomScreenshotPresets { .. }
            | Self::ScreenshotSavePaths { .. } => false,
            Self::ScreenshotSavePrefix(prefix) => settings.screenshot_save_prefix == *prefix,
            Self::ScreenshotMode(preference) => settings.screenshot_mode == *preference,
            Self::PolygonRadius(radius) => settings.polygon_radius == *radius,
            Self::CustomScreenshot(preference) => settings.custom_screenshot == *preference,
            Self::ScreenshotDecoration(preference) => settings.screenshot_decoration == *preference,
            Self::ScreenshotPinCopy(enabled) => settings.screenshot_pin_copy == *enabled,
            Self::SkipSmallScreenshotPinConfirmation(skip) => {
                settings.skip_small_screenshot_pin_confirmation == *skip
            }
            Self::LongCaptureAutoTrim(enabled) => settings.long_capture_auto_trim == *enabled,
            Self::LongCaptureShortcuts(enabled) => settings.long_capture_shortcuts == *enabled,
            Self::LongCaptureEntryMode(mode) => settings.long_capture_entry_mode == *mode,
            Self::SkipLongCaptureClearConfirmation(skip) => {
                settings.skip_long_capture_clear_confirmation == *skip
            }
            Self::ScreenshotAutoSave { enabled, directory } => {
                enabled.is_none_or(|value| settings.screenshot_auto_save == value)
                    && directory
                        .as_ref()
                        .is_none_or(|path| settings.quick_save_directory.as_ref() == Some(path))
            }
            Self::QuickSaveDirectory {
                directory: value, ..
            } => settings.quick_save_directory.as_ref() == Some(value),
            Self::OcrLanguage(value) => settings.ocr_language == *value,
            Self::OcrKoreanAuto(value) => settings.ocr_korean_auto == *value,
            Self::Provider(value) => settings.provider == *value,
            Self::Ollama(value) => settings.ollama == *value,
            Self::Llm(value) => settings.llm == *value,
            Self::ProviderEnabled {
                provider, enabled, ..
            } => provider.enabled(settings) == *enabled,
            Self::TranslationSelection {
                provider, model, ..
            } => {
                settings.provider == *provider
                    && model.as_ref().is_none_or(|m| {
                        settings
                            .llm
                            .selected(m.provider)
                            .is_some_and(|s| s.model == m.model)
                    })
            }
            Self::TranslationOptions { model, prompt, .. } => {
                settings.llm.prompt == *prompt && settings.llm.models.iter().any(|m| m == model)
            }
            Self::LaunchAtLogin(value) => settings.launch_at_login == *value,
            Self::SelectionToolbar(value) => settings.selection_toolbar == *value,
            Self::ClipboardHistoryEnabled(value) => settings.clipboard_history_enabled == *value,
            Self::ClipboardHistoryLimit(value) => settings.clipboard_history_limit == *value,
            Self::Theme(value) => settings.theme == *value,
            Self::UiLanguage(value) => settings.ui_language == *value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub target_language: Language,
    pub hotkey: HotkeyConfig,
    pub annotation_hotkey: HotkeyConfig,
    pub ocr_hotkey: HotkeyConfig,
    pub screenshot_hotkey: HotkeyConfig,
    pub recording_pause_hotkey: HotkeyConfig,
    pub recording_finish_hotkey: HotkeyConfig,
    pub screenshot_presets: Vec<super::screenshot_presets::Preset>,
    pub screenshot_save_paths: Vec<super::screenshot_save_paths::Tag>,
    pub custom_screenshot_presets: super::screenshot_presets::CustomPresets,
    pub quick_save_directory: Option<String>,
    pub screenshot_auto_save: bool,
    pub screenshot_pin_copy: bool,
    pub skip_small_screenshot_pin_confirmation: bool,
    pub skip_long_capture_clear_confirmation: bool,
    pub long_capture_auto_trim: bool,
    pub long_capture_shortcuts: bool,
    pub long_capture_entry_mode: crate::domain::long_capture::EntryMode,
    pub screenshot_mode: super::screenshot::ModePreference,
    pub polygon_radius: super::screenshot_polygon::CornerRadius,
    pub custom_screenshot: super::screenshot::CustomPreferences,
    pub screenshot_decoration: super::screenshot_decoration::Preference,
    pub screenshot_save_prefix: super::screenshot_save_name::Prefix,
    pub ocr_language: Option<String>,
    pub ocr_enabled: bool,
    pub ocr_korean_auto: bool,
    pub provider: ProviderConfig,
    pub ollama: super::ollama::OllamaConfig,
    pub llm: super::llm::LlmSettings,
    pub launch_at_login: bool,
    pub selection_toolbar: bool,
    pub clipboard_history_enabled: bool,
    pub clipboard_history_limit: u16,
    pub theme: ThemePreference,
    pub ui_language: UiLanguage,
    /// Reference to a system credential. This value is never the credential secret.
    pub deepl_credential_id: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target_language: Language("zh-CN".into()),
            hotkey: HotkeyConfig::default(),
            annotation_hotkey: HotkeyConfig::annotation_default(),
            ocr_hotkey: HotkeyConfig::ocr_default(),
            screenshot_hotkey: HotkeyConfig::screenshot_default(),
            recording_pause_hotkey: super::recording_hotkeys::default_pause(),
            recording_finish_hotkey: super::recording_hotkeys::default_finish(),
            screenshot_presets: vec![],
            custom_screenshot_presets: Default::default(),
            screenshot_save_paths: Vec::new(),
            quick_save_directory: None,
            screenshot_auto_save: false,
            screenshot_pin_copy: false,
            skip_small_screenshot_pin_confirmation: false,
            skip_long_capture_clear_confirmation: false,
            long_capture_auto_trim: false,
            long_capture_shortcuts: true,
            long_capture_entry_mode: Default::default(),
            screenshot_save_prefix: Default::default(),
            screenshot_mode: Default::default(),
            polygon_radius: Default::default(),
            custom_screenshot: Default::default(),
            screenshot_decoration: Default::default(),
            ocr_language: Some("auto".into()),
            ocr_enabled: true,
            ocr_korean_auto: false,
            provider: ProviderConfig::default(),
            ollama: super::ollama::OllamaConfig::default(),
            llm: super::llm::LlmSettings::default(),
            launch_at_login: false,
            selection_toolbar: true,
            clipboard_history_enabled: false,
            clipboard_history_limit: 50,
            theme: ThemePreference::default(),
            ui_language: UiLanguage::default(),
            deepl_credential_id: None,
        }
    }
}

impl Settings {
    pub fn runtime_config(&self) -> RuntimeConfig {
        RuntimeConfig {
            hotkey: self.hotkey,
            annotation_hotkey: self.annotation_hotkey,
            ocr_hotkey: self.ocr_hotkey,
            screenshot_hotkey: self.screenshot_hotkey,
            recording_pause_hotkey: self.recording_pause_hotkey,
            recording_finish_hotkey: self.recording_finish_hotkey,
            provider: self.provider,
            ollama: self.ollama.clone(),
            llm: self.llm.clone(),
            launch_at_login: self.launch_at_login,
        }
    }
}

#[cfg(test)]
mod translation_change_tests {
    use super::*;
    use crate::domain::llm::*;
    fn fixture() -> Settings {
        let mut settings = Settings::default();
        for id in ["first", "second"] {
            settings.llm.catalog.push(CatalogModel {
                provider: LlmProvider::Ollama,
                model: LlmModel {
                    id: id.into(),
                    aliases: vec![],
                    reasoning: vec!["off".into()],
                    issue: None,
                },
                enabled: true,
                available: true,
                endpoint: settings.llm.connection(LlmProvider::Ollama).endpoint_key(),
            });
            settings.llm.models.push(TranslationModel {
                streaming: true,
                provider: LlmProvider::Ollama,
                model: id.into(),
                parameters: GenerationParameters {
                    temperature: Some(42),
                    ..Default::default()
                },
            });
        }
        settings
    }
    #[test]
    fn atomic_selection_preserves_latest_connections_catalog_and_parameters() {
        let mut settings = fixture();
        settings.llm.prompt = "Latest {target_language}".into();
        let catalog = settings.llm.catalog.clone();
        let connections = settings.llm.connections.clone();
        let change = SettingsChange::TranslationSelection {
            request_id: 1,
            provider: ProviderConfig::Ollama,
            model: Some(TranslationModel {
                streaming: true,
                provider: LlmProvider::Ollama,
                model: "first".into(),
                parameters: GenerationParameters::default(),
            }),
        };
        change.validate_translation_change(&settings).unwrap();
        change.apply_to(&mut settings);
        assert_eq!(settings.provider, ProviderConfig::Ollama);
        assert!(change.matches(&settings));
        assert_eq!(
            settings.llm.selected(LlmProvider::Ollama).unwrap().model,
            "first"
        );
        assert_eq!(
            settings
                .llm
                .selected(LlmProvider::Ollama)
                .unwrap()
                .parameters
                .temperature,
            Some(42)
        );
        assert_eq!(settings.llm.catalog, catalog);
        assert_eq!(settings.llm.connections, connections);
        assert_eq!(settings.llm.prompt, "Latest {target_language}");
    }
    #[test]
    fn options_merge_does_not_select_a_model_or_replace_unrelated_settings() {
        let mut settings = fixture();
        let provider = settings.provider;
        let selected = settings
            .llm
            .selected(LlmProvider::Ollama)
            .unwrap()
            .model
            .clone();
        let mut model = settings.llm.models[0].clone();
        model.parameters.top_p = Some(75);
        let change = SettingsChange::TranslationOptions {
            request_id: 2,
            model,
            prompt: "New {target_language}".into(),
        };
        change.validate_translation_change(&settings).unwrap();
        change.apply_to(&mut settings);
        assert!(change.matches(&settings));
        assert_eq!(settings.provider, provider);
        assert_eq!(
            settings.llm.selected(LlmProvider::Ollama).unwrap().model,
            selected
        );
        assert_eq!(settings.llm.models[1].parameters.top_p, None);
    }
    #[test]
    fn selection_revalidates_disabled_missing_and_changed_endpoints() {
        let mut settings = fixture();
        let change = SettingsChange::TranslationSelection {
            request_id: 1,
            provider: ProviderConfig::Ollama,
            model: Some(settings.llm.models[0].clone()),
        };
        settings.llm.catalog[0].available = false;
        assert!(change.validate_translation_change(&settings).is_err());
        settings.llm.catalog[0].available = true;
        settings.llm.connections[0].enabled = false;
        assert!(change.validate_translation_change(&settings).is_err());
        settings.llm.connections[0].enabled = true;
        settings.llm.catalog[0].endpoint = "old".into();
        assert!(change.validate_translation_change(&settings).is_err());
        assert!(
            SettingsChange::TranslationSelection {
                request_id: 1,
                provider: ProviderConfig::DeepL,
                model: None
            }
            .validate_translation_change(&settings)
            .is_ok()
        );
        settings.llm.deepl_enabled = false;
        assert!(
            SettingsChange::TranslationSelection {
                request_id: 1,
                provider: ProviderConfig::DeepL,
                model: None
            }
            .validate_translation_change(&settings)
            .is_err()
        );
    }
}

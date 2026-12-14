use lexift_core::{AppState, TranslationPhase, state::PopupSessionState};

pub(crate) struct UiState {
    pub target_language: String,
    pub hotkey: String,
    pub annotation_hotkey: String,
    pub provider: String,
    pub llm: lexift_core::domain::llm::LlmSettings,
    pub launch_at_login: bool,
    pub selection_toolbar: bool,
    pub history_enabled: bool,
    pub screenshot_auto_save: bool,
    pub long_capture_auto_trim: bool,
    pub long_capture_shortcuts: bool,
    pub long_capture_entry_mode: i32,
    pub screenshot_pin_copy: bool,
    pub screenshot_save_prefix: String,
    pub polygon_radius: i32,
    pub quick_save_directory: Option<String>,
    pub screenshot_save_busy: bool,
    pub history_limit: i32,
    pub history_error: String,
    pub ui_language: lexift_core::domain::ui_language::UiLanguage,
    pub theme: lexift_core::domain::settings::ThemePreference,
    pub target_language_error: String,
    pub hotkey_error: String,
    pub annotation_hotkey_error: String,
    pub provider_error: String,
    pub launch_at_login_error: String,
    pub deepseek_environment_key: bool,
    pub credential_configured: bool,
    pub credential_busy: bool,
    pub credential_error: String,
}

#[derive(Clone)]
pub(crate) struct PopupUiState {
    pub copy: [lexift_core::domain::copy_feedback::CopyStatus; 2],
    pub copy_text: [String; 2],
    pub session_id: u64,
    pub status: String,
    pub busy: bool,
    pub source: String,
    pub translated: String,
    pub error: String,
    pub source_index: i32,
    pub source_label: String,
    pub source_language: String,
    pub target_index: i32,
    pub target_label: String,
    pub detected_language: String,
    pub pinned: bool,
    pub speaking_source: bool,
    pub speaking_translation: bool,
    pub feedback: String,
    pub feedback_error: bool,
}

pub(crate) fn view_state(state: &AppState) -> UiState {
    UiState {
        target_language: state.desired_settings.target_language.0.clone(),
        hotkey: state.desired_settings.hotkey.to_string(),
        annotation_hotkey: state.desired_settings.annotation_hotkey.to_string(),
        provider: state.settings.provider.id().into(),
        llm: state.settings.llm.clone(),
        launch_at_login: state.desired_settings.launch_at_login,
        selection_toolbar: state.desired_settings.selection_toolbar,
        history_enabled: state.desired_settings.clipboard_history_enabled,
        screenshot_auto_save: state.settings.screenshot_auto_save,
        long_capture_auto_trim: state.settings.long_capture_auto_trim,
        long_capture_shortcuts: state.settings.long_capture_shortcuts,
        long_capture_entry_mode: match state.settings.long_capture_entry_mode {
            lexift_core::domain::long_capture::EntryMode::Manual => 0,
            lexift_core::domain::long_capture::EntryMode::StartStopButton => 1,
            lexift_core::domain::long_capture::EntryMode::Vertical => 2,
            lexift_core::domain::long_capture::EntryMode::Horizontal => 3,
        },
        screenshot_pin_copy: state.settings.screenshot_pin_copy,
        screenshot_save_prefix: state.settings.screenshot_save_prefix.as_str().into(),
        polygon_radius: i32::from(state.settings.polygon_radius.get()),
        quick_save_directory: state.settings.quick_save_directory.clone(),
        screenshot_save_busy: state.settings_saving
            || state.screenshot.save_directory_picker.is_some(),
        history_limit: i32::from(state.desired_settings.clipboard_history_limit),
        history_error: crate::i18n::tr(&state.clipboard_history.error),
        theme: state.desired_settings.theme,
        ui_language: state.desired_settings.ui_language,
        target_language_error: crate::i18n::error(&state.target_language_settings_error),
        hotkey_error: crate::i18n::error(&state.hotkey_settings_error),
        annotation_hotkey_error: crate::i18n::error(&state.annotation_hotkey_settings_error),
        provider_error: crate::i18n::error(&state.provider_settings_error),
        launch_at_login_error: crate::i18n::error(&state.launch_at_login_settings_error),
        deepseek_environment_key: state.deepseek_environment_key,
        credential_configured: state.credential_configured,
        credential_busy: state.credential_busy,
        credential_error: crate::i18n::error(&state.credential_error_message),
    }
}

pub(crate) fn popup_states(state: &AppState) -> Vec<PopupUiState> {
    state
        .popup_sessions
        .iter()
        .map(|session| {
            let mut view = popup_state(session);
            if state.ocr.popup == Some(session.id)
                && state.ocr.phase == lexift_core::domain::ocr::OcrPhase::Recognizing
            {
                view.status = crate::i18n::tr("Recognizing text…");
            }
            view
        })
        .collect()
}

fn popup_state(session: &PopupSessionState) -> PopupUiState {
    PopupUiState {
        copy: session.copy.clone(),
        copy_text: session.copy_text.clone(),
        session_id: session.id.value(),
        status: crate::i18n::tr(phase_label(session.phase)),
        busy: matches!(
            session.phase,
            TranslationPhase::Capturing | TranslationPhase::Translating
        ),
        source: session.source_text.clone(),
        translated: session.translated_text.clone(),
        error: crate::i18n::error(&session.error_message),
        source_index: source_language_index(session.source_language.as_ref()),
        source_label: session
            .source_language
            .as_ref()
            .map(|language| source_language_label(&language.0))
            .map(crate::i18n::tr)
            .unwrap_or_else(|| crate::i18n::tr("Auto detect")),
        source_language: session
            .source_language
            .as_ref()
            .map(|language| language.0.clone())
            .unwrap_or_default(),
        target_index: language_index(&session.target_language.0),
        target_label: crate::i18n::tr(language_label(&session.target_language.0)),
        detected_language: session
            .detected_source_language
            .as_ref()
            .map(|language| language.0.clone())
            .unwrap_or_default(),
        pinned: session.pinned,
        speaking_source: session.speaking_source,
        speaking_translation: session.speaking_translation,
        feedback: crate::i18n::error(&session.feedback_message),
        feedback_error: session.feedback_error,
    }
}

pub(crate) fn source_language_index(
    language: Option<&lexift_core::domain::language::Language>,
) -> i32 {
    match language.map(|language| language.0.as_str()) {
        None => 0,
        Some("en-US") => 1,
        Some("zh-CN") => 2,
        Some("ja") => 3,
        Some("ko") => 4,
        Some("de") => 5,
        Some("fr") => 6,
        Some("es") => 7,
        Some("it") => 8,
        Some("pt-PT") => 9,
        Some(_) => 0,
    }
}

fn source_language_label(language: &str) -> &'static str {
    match language {
        "en-US" => "English",
        "zh-CN" => "中文",
        "ja" => "日本語",
        "ko" => "한국어",
        "de" => "Deutsch",
        "fr" => "Français",
        "es" => "Español",
        "it" => "Italiano",
        "pt-PT" => "Português",
        _ => "Auto detect",
    }
}

fn phase_label(phase: TranslationPhase) -> &'static str {
    match phase {
        TranslationPhase::Idle => "Idle",
        TranslationPhase::NoSelection => "No selection",
        TranslationPhase::Capturing => "Capturing selection…",
        TranslationPhase::Translating => "Translating…",
        TranslationPhase::Success => "Translation complete",
        TranslationPhase::Error => "Translation failed",
    }
}

pub(crate) fn language_index(language: &str) -> i32 {
    match language {
        "zh-CN" => 0,
        "zh-TW" => 1,
        "en-US" => 2,
        "en-GB" => 3,
        "ja" => 4,
        "ko" => 5,
        "de" => 6,
        "fr" => 7,
        "es" => 8,
        "it" => 9,
        "pt-PT" => 10,
        "pt-BR" => 11,
        _ => 0,
    }
}

pub(crate) fn language_label(language: &str) -> &'static str {
    match language {
        "zh-CN" => "简体中文",
        "zh-TW" => "繁體中文",
        "en-US" => "English (US)",
        "en-GB" => "English (UK)",
        "ja" => "日本語",
        "ko" => "한국어",
        "de" => "Deutsch",
        "fr" => "Français",
        "es" => "Español",
        "it" => "Italiano",
        "pt-PT" => "Português (Portugal)",
        "pt-BR" => "Português (Brasil)",
        _ => "Detected",
    }
}

#[cfg(test)]
mod tests {
    use lexift_core::domain::{language::Language, settings::Settings};

    use super::*;

    #[test]
    fn maps_target_language_from_core_settings() {
        let state = AppState::new(Settings {
            target_language: Language("ja".into()),
            ..Settings::default()
        });

        assert_eq!(view_state(&state).target_language, "ja");
    }

    #[test]
    fn labels_translation_phases() {
        let cases = [
            (TranslationPhase::Idle, "Idle", false),
            (TranslationPhase::NoSelection, "No selection", false),
            (TranslationPhase::Capturing, "Capturing selection…", true),
            (TranslationPhase::Translating, "Translating…", true),
            (TranslationPhase::Success, "Translation complete", false),
            (TranslationPhase::Error, "Translation failed", false),
        ];

        for (phase, expected_status, expected_busy) in cases {
            assert_eq!(phase_label(phase), expected_status);
            assert_eq!(
                matches!(
                    phase,
                    TranslationPhase::Capturing | TranslationPhase::Translating
                ),
                expected_busy
            );
        }
    }

    #[test]
    fn maps_desired_settings_and_field_errors_separately() {
        let mut state = AppState::default();
        state.desired_settings.hotkey = "Ctrl+Shift+Y".parse().unwrap();
        state.hotkey_settings_error = "save failed".into();
        state.provider_settings_error = "runtime failed".into();
        state.credential_configured = true;
        state.credential_busy = true;
        state.credential_error_message = "credential failed".into();
        let mapped = view_state(&state);
        assert_eq!(mapped.hotkey, "Ctrl + Shift + Y");
        assert_eq!(mapped.hotkey_error, "Operation failed: save failed");
        assert_eq!(mapped.provider_error, "Operation failed: runtime failed");
        assert!(mapped.credential_configured);
        assert!(mapped.credential_busy);
        assert_eq!(
            mapped.credential_error,
            "Operation failed: credential failed"
        );
    }
}

use crate::domain::message::MessageId;
use crate::{
    AppCommand, AppEvent,
    domain::{
        language::Language,
        runtime_config::RuntimeConfig,
        selection::Selection,
        settings::{Settings, SettingsChange, SettingsFeedback, SettingsField},
        translation::{PopupSessionId, TranslateRequest, TranslationTaskId},
    },
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TranslationPhase {
    #[default]
    Idle,
    NoSelection,
    Capturing,
    Translating,
    Success,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupSessionState {
    pub copy: [crate::domain::copy_feedback::CopyStatus; 2],
    pub copy_text: [String; 2],
    pub copy_context: [String; 2],
    pub id: PopupSessionId,
    pub phase: TranslationPhase,
    pub source_text: String,
    pub translated_text: String,
    pub error_message: String,
    pub source_language: Option<Language>,
    pub target_language: Language,
    pub detected_source_language: Option<Language>,
    pub pinned: bool,
    pub current_translation_task: Option<TranslationTaskId>,
    pub feedback_message: String,
    pub feedback_error: bool,
    pub speaking_source: bool,
    pub speaking_translation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppState {
    pub editor_ocr: crate::domain::editor_ocr::State,
    pub image_import: crate::domain::image_import::State,
    pub image_history: crate::domain::image_history::workflow::Workflow,
    pub last_pin_id: u64,
    pub closed_pin: Option<crate::domain::pinned_image::ClosedPin>,
    pub live_pin: Option<crate::domain::pinned_image::live::State>,
    pub pin_restore: Option<(u64, u64)>,
    pub pin_restore_serial: u64,
    pub pin_restore_notice: Option<(crate::domain::geometry::Point, bool)>,
    pub pin_manager: crate::domain::pinned_image::manager::State,
    pub text_pins: crate::domain::text_pin::State,
    pub pinned_images: crate::domain::pinned_image::States,
    pub pin_visibility: crate::domain::pinned_image::visibility::State,
    pub screenshot: crate::domain::screenshot::ScreenshotState,
    pub annotation_export: crate::domain::annotation_export::ExportState,
    pub ocr: crate::domain::ocr::OcrState,
    pub clipboard_history: crate::domain::clipboard_history::HistoryState,
    pub phase: TranslationPhase,
    pub current_translation_task: Option<TranslationTaskId>,
    pub settings: Settings,
    pub desired_settings: Settings,
    pub runtime_config: RuntimeConfig,
    pub registered_hotkeys: crate::domain::runtime_config::HotkeyRegistrations,
    pub source_text: String,
    pub translated_text: String,
    pub error_message: String,
    pub settings_saving: bool,
    pub settings_saving_field: Option<SettingsField>,
    pub settings_error_field: Option<SettingsField>,
    pub settings_error_message: String,
    pub runtime_config_error_message: String,
    pub target_language_settings_error: String,
    pub hotkey_settings_error: String,
    pub annotation_hotkey_settings_error: String,
    pub provider_settings_error: String,
    pub launch_at_login_settings_error: String,
    pub deepseek_environment_key: bool,
    pub credential_configured: bool,
    pub credential_busy: bool,
    pub credential_error_message: String,
    pub popup_sessions: Vec<PopupSessionState>,
    pub active_popup_session: Option<PopupSessionId>,
    pub toolbar_selection: Option<Selection>,
    pub toolbar_generation: u64,
    pub toolbar_target: Option<crate::domain::selection::SelectionTarget>,
    next_translation_task: u64,
    next_popup_session: u64,
    queued_settings_changes: Vec<SettingsChange>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(Settings::default())
    }
}

impl AppState {
    pub fn new(settings: Settings) -> Self {
        Self {
            editor_ocr: Default::default(),
            image_import: Default::default(),
            image_history: Default::default(),
            last_pin_id: 0,
            closed_pin: None,
            live_pin: None,
            pin_restore: None,
            pin_restore_serial: 0,
            pin_restore_notice: None,
            pin_manager: Default::default(),
            text_pins: Default::default(),
            pinned_images: Default::default(),
            pin_visibility: Default::default(),
            screenshot: Default::default(),
            annotation_export: Default::default(),
            ocr: Default::default(),
            clipboard_history: Default::default(),
            phase: TranslationPhase::Idle,
            current_translation_task: None,
            runtime_config: settings.runtime_config(),
            registered_hotkeys: Default::default(),
            desired_settings: settings.clone(),
            settings,
            source_text: String::new(),
            translated_text: String::new(),
            error_message: String::new(),
            settings_saving: false,
            settings_saving_field: None,
            settings_error_field: None,
            settings_error_message: String::new(),
            runtime_config_error_message: String::new(),
            target_language_settings_error: String::new(),
            hotkey_settings_error: String::new(),
            annotation_hotkey_settings_error: String::new(),
            provider_settings_error: String::new(),
            launch_at_login_settings_error: String::new(),
            deepseek_environment_key: false,
            credential_configured: false,
            credential_busy: false,
            credential_error_message: String::new(),
            popup_sessions: Vec::new(),
            active_popup_session: None,
            toolbar_selection: None,
            toolbar_generation: 0,
            toolbar_target: None,
            next_translation_task: 0,
            next_popup_session: 0,
            queued_settings_changes: Vec::new(),
        }
    }

    pub fn with_credential_status(settings: Settings, credential_configured: bool) -> Self {
        let mut state = Self::new(settings);
        state.credential_configured = credential_configured;
        state
    }

    /// Applies a domain event and returns the capabilities the app must execute.
    pub fn reduce(&mut self, event: AppEvent) -> Vec<AppCommand> {
        let success = crate::domain::image_history::workflow::successful_output(self, &event);
        let quitting = matches!(event, AppEvent::ExitRequested);
        let pin_counts = (self.pinned_images.len(), self.text_pins.pins.len());
        let opening_pin_manager = matches!(
            event,
            AppEvent::PinManager(crate::domain::pinned_image::manager::Event::Open(_))
        );
        let saved = event.clone();
        let mut commands = self.reduce_inner(event);
        commands.extend(crate::domain::image_import::after(self, &saved));
        crate::domain::editor_ocr::after(self, &saved);
        crate::domain::image_history::workflow::after(self, quitting, &commands, success);
        let pins_changed = pin_counts != (self.pinned_images.len(), self.text_pins.pins.len());
        commands.extend(crate::domain::pinned_image::manager::after(
            self,
            quitting,
            pins_changed || (opening_pin_manager && self.pin_manager.window.is_some()),
        ));
        commands
    }

    fn reduce_inner(&mut self, event: AppEvent) -> Vec<AppCommand> {
        if crate::domain::pinned_image::visibility::blocks_event(self, &event) {
            return vec![];
        }
        if self.image_import.request.is_some()
            && matches!(
                event,
                AppEvent::AnnotationExport(
                    crate::domain::annotation_export::ExportEvent::Requested(_)
                ) | AppEvent::PinnedImage(
                    crate::domain::pinned_image::Event::EditRequested { .. }
                        | crate::domain::pinned_image::Event::Requested { .. }
                        | crate::domain::pinned_image::Event::Recognize { .. }
                ) | AppEvent::ImageHistory(
                    crate::domain::image_history::workflow::Event::Open { .. }
                )
            )
        {
            return vec![];
        }
        if (self.image_history.editor.is_some() || self.image_import.request.is_some())
            && matches!(
                event,
                AppEvent::Screenshot(
                    crate::domain::screenshot::ScreenshotEvent::Requested(_)
                        | crate::domain::screenshot::ScreenshotEvent::Delayed { .. }
                ) | AppEvent::Ocr(crate::domain::ocr::OcrEvent::Requested { .. })
            )
        {
            return vec![];
        }
        if self.screenshot.active()
            && matches!(
                event,
                AppEvent::SelectionInteractionStarted
                    | AppEvent::SelectionGestureCompleted { .. }
                    | AppEvent::SelectionToolbarCaptured { .. }
                    | AppEvent::Ocr(crate::domain::ocr::OcrEvent::Requested { .. })
            )
        {
            return vec![];
        }
        if self.editor_ocr.request.is_some()
            && matches!(
                event,
                AppEvent::ImageHistory(
                    crate::domain::image_history::workflow::Event::EditorOutput { .. }
                        | crate::domain::image_history::workflow::Event::EditorVisibility { .. }
                ) | AppEvent::Screenshot(crate::domain::screenshot::ScreenshotEvent::Output { .. })
            )
        {
            return vec![];
        }
        crate::domain::pinned_image::before_event(&mut self.pinned_images, &event);
        match event {
            AppEvent::EditorOcr(event) => crate::domain::editor_ocr::reduce(self, event),
            AppEvent::ImageImport(event) => crate::domain::image_import::reduce(self, event),
            AppEvent::ImageHistory(event) => {
                crate::domain::image_history::workflow::reduce(self, event)
            }
            AppEvent::PinManager(event) => {
                crate::domain::pinned_image::manager::reduce(self, event)
            }
            AppEvent::TextPin(event) => crate::domain::text_pin::reduce(self, event),
            AppEvent::PinnedImage(event) => crate::domain::pinned_image::reduce(self, event),
            AppEvent::Screenshot(event) => {
                let commands = crate::domain::screenshot::reduce(self, event);
                if self.screenshot.phase == crate::domain::screenshot::ScreenshotPhase::Idle {
                    self.screenshot.cursor = None;
                    self.screenshot.include_cursor = false;
                }
                commands
            }
            AppEvent::AnnotationExport(event) => {
                crate::domain::annotation_export::reduce(self, event)
            }
            AppEvent::Ocr(event) => crate::domain::ocr::reduce(self, event),
            AppEvent::SelectionGestureCompleted { .. }
            | AppEvent::SelectionTranslationRequested
                if matches!(
                    self.ocr.phase,
                    crate::domain::ocr::OcrPhase::Checking
                        | crate::domain::ocr::OcrPhase::Capturing
                ) =>
            {
                vec![]
            }
            AppEvent::ClipboardHistory(event) => {
                crate::domain::clipboard_history::reduce(self, event)
            }
            AppEvent::Started => Vec::new(),
            AppEvent::SelectionTranslationRequested => self.request_selection_translation(),
            AppEvent::SelectionInteractionStarted | AppEvent::SelectionToolbarDismissRequested => {
                if matches!(event, AppEvent::SelectionInteractionStarted)
                    && !self
                        .clipboard_history
                        .session
                        .as_ref()
                        .is_some_and(|s| s.pinned)
                {
                    self.clipboard_history.session = None;
                }
                self.toolbar_generation = self.toolbar_generation.wrapping_add(1);
                self.toolbar_selection = None;
                self.toolbar_target = None;
                Vec::new()
            }
            AppEvent::SelectionGestureCompleted {
                anchor,
                target,
                start,
            } if self.desired_settings.selection_toolbar => {
                self.toolbar_generation = self.toolbar_generation.wrapping_add(1);
                self.toolbar_selection = None;
                self.toolbar_target = target;
                vec![AppCommand::CaptureToolbarSelection {
                    start,
                    target,
                    generation: self.toolbar_generation,
                    anchor,
                }]
            }
            AppEvent::SelectionGestureCompleted { .. } => Vec::new(),
            AppEvent::SelectionToolbarCaptured {
                generation,
                selection,
            } if self.desired_settings.selection_toolbar
                && generation == self.toolbar_generation =>
            {
                self.toolbar_selection = Some(selection);
                Vec::new()
            }
            AppEvent::SelectionToolbarCaptureEmpty { generation }
                if generation == self.toolbar_generation =>
            {
                self.toolbar_selection = None;
                self.toolbar_target = None;
                Vec::new()
            }
            AppEvent::SelectionToolbarCaptured { .. }
            | AppEvent::SelectionToolbarCaptureEmpty { .. } => Vec::new(),
            AppEvent::SelectionToolbarTranslateRequested => {
                let Some(selection) = self.toolbar_selection.take() else {
                    return Vec::new();
                };
                self.toolbar_generation = self.toolbar_generation.wrapping_add(1);
                self.toolbar_target = None;
                let task_id = self.begin_translation_task();
                self.phase = TranslationPhase::Translating;
                self.source_text = selection.text.clone();
                let session_id = self.prepare_active_popup_session(
                    selection.text.clone(),
                    self.settings.target_language.clone(),
                    TranslationPhase::Translating,
                    Some(task_id),
                );
                vec![
                    AppCommand::ShowPopup {
                        session_id,
                        anchor: selection.anchor,
                    },
                    AppCommand::Translate {
                        task_id,
                        request: TranslateRequest {
                            text: selection.text,
                            source_language: None,
                            target_language: self.settings.target_language.clone(),
                        },
                    },
                ]
            }
            AppEvent::SelectionToolbarCopyRequested => {
                let Some(selection) = self.toolbar_selection.take() else {
                    return Vec::new();
                };
                self.toolbar_generation = self.toolbar_generation.wrapping_add(1);
                self.toolbar_target = None;
                vec![AppCommand::CopyToolbarText {
                    text: selection.text,
                }]
            }
            AppEvent::MainWindowClosed => {
                if self.current_translation_task.is_some()
                    && !self
                        .popup_sessions
                        .iter()
                        .any(|s| s.current_translation_task == self.current_translation_task)
                {
                    self.current_translation_task = None;
                    self.phase = TranslationPhase::Idle;
                    self.translated_text.clear();
                }
                Vec::new()
            }
            AppEvent::InputTranslationRequested { text } => self.request_input_translation(text),
            AppEvent::SelectionCaptured { task_id, selection } if self.is_current_task(task_id) => {
                let anchor = selection.anchor;
                self.source_text = selection.text.clone();
                let session_id = self.prepare_active_popup_session(
                    selection.text.clone(),
                    self.settings.target_language.clone(),
                    TranslationPhase::Translating,
                    Some(task_id),
                );
                vec![
                    AppCommand::ShowPopup { session_id, anchor },
                    AppCommand::Translate {
                        task_id,
                        request: TranslateRequest {
                            text: selection.text,
                            source_language: None,
                            target_language: self.settings.target_language.clone(),
                        },
                    },
                ]
            }
            AppEvent::SelectionCaptureEmpty { task_id } if self.is_current_task(task_id) => {
                self.phase = TranslationPhase::NoSelection;
                self.current_translation_task = None;
                self.source_text.clear();
                self.translated_text.clear();
                self.error_message.clear();
                let session_id = self.prepare_active_popup_session(
                    String::new(),
                    self.settings.target_language.clone(),
                    TranslationPhase::NoSelection,
                    None,
                );
                vec![AppCommand::ShowPopup {
                    session_id,
                    anchor: None,
                }]
            }
            AppEvent::SelectionCaptureFailed { task_id, error }
                if self.is_current_task(task_id) =>
            {
                self.phase = TranslationPhase::Error;
                self.error_message = error.clone();
                self.current_translation_task = None;
                let session_id = self.prepare_active_popup_session(
                    String::new(),
                    self.settings.target_language.clone(),
                    TranslationPhase::Error,
                    None,
                );
                if let Some(session) = self.popup_session_mut(session_id) {
                    session.error_message = error;
                }
                vec![AppCommand::ShowPopup {
                    session_id,
                    anchor: None,
                }]
            }
            AppEvent::TranslationStarted { task_id } if self.is_current_task(task_id) => {
                self.phase = TranslationPhase::Translating;
                if let Some(session) = self
                    .popup_sessions
                    .iter_mut()
                    .find(|session| session.current_translation_task == Some(task_id))
                {
                    session.phase = TranslationPhase::Translating;
                }
                Vec::new()
            }
            AppEvent::TranslationProgress { task_id, text } => {
                if self.is_current_task(task_id) {
                    self.translated_text.push_str(&text);
                }
                if let Some(session) = self
                    .popup_sessions
                    .iter_mut()
                    .find(|s| s.current_translation_task == Some(task_id))
                {
                    session.translated_text.push_str(&text);
                }
                Vec::new()
            }
            AppEvent::TranslationFinished { task_id, result } => {
                if self.is_current_task(task_id) {
                    self.phase = TranslationPhase::Success;
                    self.translated_text = result.text.clone();
                    self.error_message.clear();
                    self.current_translation_task = None;
                }
                if let Some(session) = self
                    .popup_sessions
                    .iter_mut()
                    .find(|session| session.current_translation_task == Some(task_id))
                {
                    session.phase = TranslationPhase::Success;
                    session.copy[1].pending = false;
                    session.copy[1].completed = 0;
                    session.translated_text = result.text;
                    session.detected_source_language = result.detected_source_language;
                    session.error_message.clear();
                    session.current_translation_task = None;
                }
                Vec::new()
            }
            AppEvent::TranslationFailed { task_id, error } => {
                if self.is_current_task(task_id) {
                    self.phase = TranslationPhase::Error;
                    self.error_message = error.clone();
                    self.current_translation_task = None;
                }
                if let Some(session) = self
                    .popup_sessions
                    .iter_mut()
                    .find(|session| session.current_translation_task == Some(task_id))
                {
                    session.phase = TranslationPhase::Error;
                    session.error_message = error;
                    session.current_translation_task = None;
                }
                Vec::new()
            }
            AppEvent::SelectionCaptured { .. }
            | AppEvent::SelectionCaptureEmpty { .. }
            | AppEvent::SelectionCaptureFailed { .. }
            | AppEvent::TranslationStarted { .. } => Vec::new(),
            AppEvent::PopupTranslationRequested {
                session_id,
                text,
                source_language,
                target_language,
            } => {
                if self.ocr.popup == Some(session_id)
                    && self.ocr.phase == crate::domain::ocr::OcrPhase::Recognizing
                {
                    self.ocr.generation = self.ocr.generation.wrapping_add(1);
                    self.ocr.phase = crate::domain::ocr::OcrPhase::Idle;
                    self.ocr.popup = None;
                }
                self.request_popup_translation(session_id, text, source_language, target_language)
            }
            AppEvent::PopupTranslationStarted {
                session_id,
                task_id,
            } => {
                if let Some(session) = self.popup_session_mut(session_id)
                    && session.current_translation_task == Some(task_id)
                {
                    session.phase = TranslationPhase::Translating;
                }
                Vec::new()
            }
            AppEvent::PopupTranslationProgress {
                session_id,
                task_id,
                text,
            } => {
                if let Some(session) = self.popup_session_mut(session_id)
                    && session.current_translation_task == Some(task_id)
                {
                    session.translated_text.push_str(&text);
                }
                Vec::new()
            }
            AppEvent::PopupTranslationFinished {
                session_id,
                task_id,
                result,
            } => {
                if let Some(session) = self.popup_session_mut(session_id)
                    && session.current_translation_task == Some(task_id)
                {
                    session.phase = TranslationPhase::Success;
                    session.copy[1].pending = false;
                    session.copy[1].completed = 0;
                    session.translated_text = result.text;
                    session.detected_source_language = result.detected_source_language;
                    session.error_message.clear();
                    session.current_translation_task = None;
                    if self.ocr.popup == Some(session_id)
                        && self.ocr.phase == crate::domain::ocr::OcrPhase::Translating
                    {
                        self.ocr.phase = crate::domain::ocr::OcrPhase::Idle;
                    }
                }
                Vec::new()
            }
            AppEvent::PopupTranslationFailed {
                session_id,
                task_id,
                error,
            } => {
                if let Some(session) = self.popup_session_mut(session_id)
                    && session.current_translation_task == Some(task_id)
                {
                    session.phase = TranslationPhase::Error;
                    session.error_message = error;
                    session.current_translation_task = None;
                    if self.ocr.popup == Some(session_id)
                        && self.ocr.phase == crate::domain::ocr::OcrPhase::Translating
                    {
                        self.ocr.phase = crate::domain::ocr::OcrPhase::Error;
                    }
                }
                Vec::new()
            }
            AppEvent::PopupPinChanged { session_id, pinned } => {
                let Some(session) = self.popup_session_mut(session_id) else {
                    return Vec::new();
                };
                session.pinned = pinned;
                if pinned && self.active_popup_session == Some(session_id) {
                    self.active_popup_session = None;
                } else if !pinned {
                    let previous = self
                        .active_popup_session
                        .filter(|previous| *previous != session_id);
                    self.active_popup_session = Some(session_id);
                    if let Some(previous) = previous
                        && let Some(index) = self
                            .popup_sessions
                            .iter()
                            .position(|session| session.id == previous && !session.pinned)
                    {
                        self.popup_sessions.remove(index);
                        return vec![
                            AppCommand::StopPopupSpeech {
                                session_id: previous,
                            },
                            AppCommand::HidePopup {
                                session_id: previous,
                            },
                        ];
                    }
                }
                Vec::new()
            }
            AppEvent::PopupClosed { session_id } => self.close_popup_session(session_id),
            AppEvent::PopupCopyRequested {
                session_id,
                source,
                text,
            } => {
                let Some(session) = self.popup_session_mut(session_id) else {
                    return vec![];
                };
                let current = if source {
                    &session.source_text
                } else {
                    &session.translated_text
                };
                if text.is_empty()
                    || (!source && (current != &text || session.phase != TranslationPhase::Success))
                {
                    return vec![];
                }
                let Some(request) = session.copy[usize::from(!source)].begin() else {
                    return vec![];
                };
                session.copy_context[usize::from(!source)] = current.clone();
                session.copy_text[usize::from(!source)] = text.clone();
                vec![AppCommand::CopyPopupText {
                    session_id,
                    source,
                    request,
                    text,
                }]
            }
            AppEvent::PopupCopyFinished {
                session_id,
                source,
                request,
                text,
                error,
            } => {
                if let Some(session) = self.popup_session_mut(session_id) {
                    let current = if source {
                        &session.source_text
                    } else {
                        &session.translated_text
                    };
                    let valid = current == &session.copy_context[usize::from(!source)]
                        && text == session.copy_text[usize::from(!source)];
                    if session.copy[usize::from(!source)].finish(request, valid && error.is_none())
                        && valid
                    {
                        session.feedback_error = error.is_some();
                        session.feedback_message = error.unwrap_or_default();
                    }
                }
                vec![]
            }
            AppEvent::PopupCopyFeedbackCleared {
                session_id,
                source,
                request,
            } => {
                if let Some(session) = self.popup_session_mut(session_id) {
                    session.copy[usize::from(!source)].clear(request);
                }
                vec![]
            }
            AppEvent::PopupFeedbackCleared { session_id } => {
                if let Some(session) = self.popup_session_mut(session_id) {
                    session.feedback_message.clear();
                    session.feedback_error = false;
                }
                Vec::new()
            }
            AppEvent::PopupSpeechRequested {
                session_id,
                source,
                text,
                language,
            } => self.request_popup_speech(session_id, source, text, language),
            AppEvent::PopupSpeechStateChanged {
                session_id,
                source,
                speaking,
                error,
            } => {
                if let Some(session) = self.popup_session_mut(session_id) {
                    if source {
                        session.speaking_source = speaking;
                    } else {
                        session.speaking_translation = speaking;
                    }
                    if let Some(error) = error {
                        session.feedback_message = error;
                        session.feedback_error = true;
                    }
                }
                Vec::new()
            }
            AppEvent::HotkeyRegistrationsChanged(registered) => {
                self.registered_hotkeys = registered;
                Vec::new()
            }
            AppEvent::MainWindowRequested => vec![AppCommand::ShowMainWindow],
            AppEvent::SettingsWindowRequested => {
                self.settings_error_message.clear();
                self.runtime_config_error_message.clear();
                self.settings_error_field = None;
                self.target_language_settings_error.clear();
                self.hotkey_settings_error.clear();
                self.provider_settings_error.clear();
                self.launch_at_login_settings_error.clear();
                self.credential_error_message.clear();
                let mut commands = if self.screenshot.active() {
                    crate::domain::screenshot::reduce(
                        self,
                        crate::domain::screenshot::ScreenshotEvent::Cancelled {
                            session: self.screenshot.session,
                        },
                    )
                } else {
                    vec![]
                };
                commands.extend([
                    AppCommand::ShowSettingsWindow,
                    AppCommand::Ocr(crate::domain::ocr::OcrCommand::Check {
                        generation: self.ocr.generation,
                    }),
                ]);
                commands
            }
            AppEvent::SettingsChangeRequested { change } => {
                if matches!(change, SettingsChange::SelectionToolbar(false)) {
                    self.toolbar_generation = self.toolbar_generation.wrapping_add(1);
                    self.toolbar_selection = None;
                    self.toolbar_target = None;
                }
                self.request_settings_change(change)
            }
            AppEvent::RuntimeConfigChanged {
                settings,
                config,
                change,
            } => {
                vec![AppCommand::ApplyRuntimeConfig {
                    previous_settings: Box::new(self.settings.clone()),
                    settings,
                    config: Box::new(config),
                    change,
                }]
            }
            AppEvent::RuntimeConfigUpdated {
                settings,
                config,
                change,
            } => {
                self.settings = settings;
                if matches!(change, SettingsChange::LongCaptureEntryMode(_)) {
                    self.desired_settings.long_capture_entry_mode =
                        self.settings.long_capture_entry_mode;
                }
                if matches!(change, SettingsChange::LongCaptureShortcuts(_)) {
                    self.desired_settings.long_capture_shortcuts =
                        self.settings.long_capture_shortcuts;
                    if let Some(long) = &mut self.screenshot.long {
                        long.shortcuts = self.settings.long_capture_shortcuts;
                    }
                }
                if matches!(change, SettingsChange::LongCaptureAutoTrim(_)) {
                    self.desired_settings.long_capture_auto_trim =
                        self.settings.long_capture_auto_trim;
                    if let Some(long) = &mut self.screenshot.long {
                        long.auto_trim = self.settings.long_capture_auto_trim;
                    }
                }
                self.desired_settings.screenshot_presets = self.settings.screenshot_presets.clone();
                self.desired_settings.custom_screenshot_presets =
                    self.settings.custom_screenshot_presets.clone();
                self.desired_settings.screenshot_save_paths =
                    self.settings.screenshot_save_paths.clone();
                self.desired_settings.screenshot_save_prefix =
                    self.settings.screenshot_save_prefix.clone();
                self.desired_settings.screenshot_mode = self.settings.screenshot_mode;
                self.desired_settings.screenshot_pin_copy = self.settings.screenshot_pin_copy;
                self.desired_settings.skip_small_screenshot_pin_confirmation =
                    self.settings.skip_small_screenshot_pin_confirmation;
                self.desired_settings.skip_long_capture_clear_confirmation =
                    self.settings.skip_long_capture_clear_confirmation;
                self.desired_settings.custom_screenshot = self.settings.custom_screenshot;
                self.desired_settings.screenshot_decoration = self.settings.screenshot_decoration;
                if matches!(change, SettingsChange::ScreenshotDecoration(_)) {
                    self.screenshot.decoration_pending = None;
                    self.screenshot.decoration = self.settings.screenshot_decoration;
                }

                if matches!(
                    change,
                    SettingsChange::QuickSaveDirectory { .. }
                        | SettingsChange::ScreenshotAutoSave { .. }
                ) {
                    self.desired_settings.screenshot_auto_save = self.settings.screenshot_auto_save;
                    self.desired_settings.quick_save_directory =
                        self.settings.quick_save_directory.clone();
                }
                if !self.settings.selection_toolbar {
                    self.toolbar_generation = self.toolbar_generation.wrapping_add(1);
                    self.toolbar_selection = None;
                    self.toolbar_target = None;
                }
                self.runtime_config = config;
                self.settings_saving = false;
                self.settings_saving_field = None;
                self.settings_error_message.clear();
                self.runtime_config_error_message.clear();
                self.settings_error_field = None;
                self.clear_settings_field_error(change.field());
                let mut commands = vec![AppCommand::ShowSettingsFeedback {
                    feedback: change.feedback(true),
                }];
                if matches!(change, SettingsChange::OcrKoreanAuto(false)) {
                    commands.push(AppCommand::Ocr(
                        crate::domain::ocr::OcrCommand::ReleaseKorean,
                    ));
                }
                commands.extend(
                    self.clipboard_history
                        .reconcile_limit(self.settings.clipboard_history_limit),
                );
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::RuntimeConfigUpdateFailed { change, error } => {
                self.settings_saving = false;
                self.settings_saving_field = None;
                self.runtime_config_error_message = error;
                self.settings_error_message.clear();
                self.settings_error_field = Some(change.field());
                self.set_settings_field_error(
                    change.field(),
                    self.runtime_config_error_message.clone(),
                );
                self.restore_desired_field_after_failure(change.field());
                let mut commands = vec![AppCommand::ShowSettingsFeedback {
                    feedback: change.feedback(false),
                }];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::SettingsSaveFailed { change, error } => {
                self.settings_saving = false;
                self.settings_saving_field = None;
                self.settings_error_message = error;
                self.runtime_config_error_message.clear();
                self.settings_error_field = Some(change.field());
                self.set_settings_field_error(change.field(), self.settings_error_message.clone());
                self.restore_desired_field_after_failure(change.field());
                let mut commands = vec![AppCommand::ShowSettingsFeedback {
                    feedback: change.feedback(false),
                }];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::LlmCredentialAccessRequested {
                provider,
                purpose,
                generation,
            } if !self.credential_busy => {
                self.credential_busy = true;
                self.credential_error_message.clear();
                vec![AppCommand::AccessLlmCredential {
                    connection: self.settings.llm.connection(provider),
                    purpose,
                    generation,
                }]
            }
            AppEvent::LlmCredentialAccessRequested { .. } => Vec::new(),
            AppEvent::LlmConnectionApplyRequested {
                mut connection,
                headers,
            } if !self.credential_busy => {
                if let Err(e) = connection.validate() {
                    self.credential_error_message = e.to_string();
                    return Vec::new();
                }
                for header in &headers {
                    if let Err(e) = crate::domain::llm::validate_header_name(&header.name) {
                        self.credential_error_message = e.to_string();
                        return Vec::new();
                    }
                }
                connection.enabled = self.settings.llm.connection(connection.provider).enabled;
                connection.credential_id = self
                    .settings
                    .llm
                    .connection(connection.provider)
                    .credential_id;
                self.desired_settings
                    .llm
                    .connections
                    .retain(|c| c.provider != connection.provider);
                self.desired_settings
                    .llm
                    .connections
                    .push(connection.clone());
                self.credential_busy = true;
                self.credential_error_message.clear();
                vec![AppCommand::PersistLlmConnection {
                    connection,
                    headers,
                }]
            }
            AppEvent::LlmConnectionApplyRequested { .. } => Vec::new(),
            AppEvent::LlmConnectionApplied { config } => {
                if !self
                    .queued_settings_changes
                    .iter()
                    .any(|c| c.field() == SettingsField::Llm)
                {
                    self.desired_settings.llm = config.clone();
                }
                let mut commands = self.reduce(AppEvent::LlmCredentialChanged {
                    config,
                    removed: false,
                });
                for command in &mut commands {
                    if let AppCommand::ShowSettingsFeedback { feedback } = command {
                        *feedback = SettingsFeedback::SettingsSaved(SettingsField::Llm);
                    }
                }
                commands
            }
            AppEvent::LlmConnectionApplyFailed { error } => {
                self.restore_desired_field_after_failure(SettingsField::Llm);
                self.reduce(AppEvent::CredentialSaveFailed { error })
            }
            AppEvent::LlmCredentialChangeRequested { provider, secret } => {
                if self.credential_busy {
                    return Vec::new();
                }
                if secret
                    .as_ref()
                    .is_some_and(|s| s.expose().trim().is_empty())
                {
                    return Vec::new();
                }
                self.credential_busy = true;
                vec![AppCommand::PersistLlmCredential { provider, secret }]
            }
            AppEvent::LlmCredentialChanged { config, removed } => {
                self.settings.llm = config.clone();
                for connection in &mut self.desired_settings.llm.connections {
                    let saved = config.connection(connection.provider);
                    connection.credential_id = saved.credential_id;
                    for profile in &mut connection.protocols {
                        profile.headers = saved
                            .protocols
                            .iter()
                            .find(|p| p.protocol == profile.protocol)
                            .map(|p| p.headers.clone())
                            .unwrap_or_default();
                    }
                    for profile in saved.protocols {
                        if !connection
                            .protocols
                            .iter()
                            .any(|p| p.protocol == profile.protocol)
                        {
                            connection.protocols.push(profile);
                        }
                    }
                }
                for change in &mut self.queued_settings_changes {
                    if let SettingsChange::Llm(pending) = change {
                        for connection in &mut pending.connections {
                            let saved = config.connection(connection.provider);
                            connection.credential_id = saved.credential_id;
                            for profile in &mut connection.protocols {
                                profile.headers = saved
                                    .protocols
                                    .iter()
                                    .find(|p| p.protocol == profile.protocol)
                                    .map(|p| p.headers.clone())
                                    .unwrap_or_default();
                            }
                        }
                    }
                }
                self.runtime_config.llm = self.settings.llm.clone();
                self.credential_busy = false;
                self.credential_error_message.clear();
                let mut commands = vec![AppCommand::ShowSettingsFeedback {
                    feedback: if removed {
                        SettingsFeedback::CredentialRemoved
                    } else {
                        SettingsFeedback::CredentialSaved
                    },
                }];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::CredentialSaveRequested { secret } if !self.credential_busy => {
                let secret = secret.expose().trim().to_owned();
                if secret.is_empty() {
                    self.credential_error_message = MessageId::EmptyApiKey.id().into();
                    return Vec::new();
                }
                self.credential_busy = true;
                self.credential_error_message.clear();
                vec![AppCommand::PersistCredential {
                    credential_id: "deepl-primary".into(),
                    secret: crate::ports::credential::CredentialSecret::new(secret),
                }]
            }
            AppEvent::CredentialSaveRequested { .. } => Vec::new(),
            AppEvent::CredentialSaved { credential_id } => {
                self.settings.deepl_credential_id = Some(credential_id);
                self.desired_settings.deepl_credential_id =
                    self.settings.deepl_credential_id.clone();
                self.credential_configured = true;
                self.credential_busy = false;
                self.credential_error_message.clear();
                let mut commands = vec![
                    AppCommand::ClearCredentialDraft,
                    AppCommand::ShowSettingsFeedback {
                        feedback: SettingsFeedback::CredentialSaved,
                    },
                ];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::CredentialSaveFailed { error } => {
                self.credential_busy = false;
                self.credential_error_message = error;
                let mut commands = vec![AppCommand::ShowSettingsFeedback {
                    feedback: SettingsFeedback::CredentialOperationFailed,
                }];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::CredentialRemoveRequested if !self.credential_busy => {
                let Some(credential_id) = self.settings.deepl_credential_id.clone() else {
                    self.credential_configured = false;
                    self.credential_error_message.clear();
                    return Vec::new();
                };
                self.credential_busy = true;
                self.credential_error_message.clear();
                vec![AppCommand::RemoveCredential { credential_id }]
            }
            AppEvent::CredentialRemoveRequested => Vec::new(),
            AppEvent::CredentialRemoved => {
                self.settings.deepl_credential_id = None;
                self.desired_settings.deepl_credential_id = None;
                self.credential_configured = false;
                self.credential_busy = false;
                self.credential_error_message.clear();
                let mut commands = vec![
                    AppCommand::ClearCredentialDraft,
                    AppCommand::ShowSettingsFeedback {
                        feedback: SettingsFeedback::CredentialRemoved,
                    },
                ];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::CredentialRemoveFailed { error } => {
                self.credential_busy = false;
                self.credential_error_message = error;
                let mut commands = vec![AppCommand::ShowSettingsFeedback {
                    feedback: SettingsFeedback::CredentialOperationFailed,
                }];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::CredentialAccessRequested {
                purpose,
                generation,
            } if !self.credential_busy => {
                let Some(credential_id) = self.settings.deepl_credential_id.clone() else {
                    self.credential_configured = false;
                    self.credential_error_message = MessageId::MissingApiKey.id().into();
                    return Vec::new();
                };
                self.credential_busy = true;
                self.credential_error_message.clear();
                vec![AppCommand::AccessCredential {
                    credential_id,
                    purpose,
                    generation,
                }]
            }
            AppEvent::CredentialAccessRequested { .. } => Vec::new(),
            AppEvent::CredentialAccessCancelled => {
                self.credential_busy = false;
                self.credential_error_message.clear();
                self.start_next_settings_change()
            }
            AppEvent::CredentialAccessSucceeded {
                purpose,
                generation,
            } => {
                self.credential_busy = false;
                self.credential_error_message.clear();
                let mut commands = Vec::new();
                if purpose == crate::ports::credential::CredentialAccessPurpose::Copy {
                    commands.push(AppCommand::ShowSettingsFeedback {
                        feedback: SettingsFeedback::CredentialCopied { generation },
                    });
                }
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::CredentialAccessFailed { error } => {
                self.credential_busy = false;
                self.credential_error_message = error;
                let mut commands = vec![AppCommand::ShowSettingsFeedback {
                    feedback: SettingsFeedback::CredentialOperationFailed,
                }];
                commands.extend(self.start_next_settings_change());
                commands
            }
            AppEvent::ExitRequested => {
                self.screenshot.save_directory_picker = None;
                self.closed_pin = None;
                self.pin_restore = None;
                self.pin_restore_notice = None;
                self.pin_visibility.pending = None;
                self.pin_visibility.notice = None;
                self.pin_visibility.serial = self
                    .pin_visibility
                    .serial
                    .checked_add(1)
                    .expect("pin visibility exhausted");
                self.pinned_images.clear();
                self.text_pins.pins.clear();
                self.text_pins.creation = None;
                self.screenshot.shortcut_pending = None;
                self.screenshot.phase = crate::domain::screenshot::ScreenshotPhase::Idle;
                self.screenshot.refresh = None;
                let mut commands =
                    self.annotation_export
                        .session
                        .map_or_else(Vec::new, |session| {
                            crate::domain::annotation_export::reduce(
                                self,
                                crate::domain::annotation_export::ExportEvent::Closed { session },
                            )
                        });
                commands.push(AppCommand::Exit);
                commands
            }
        }
    }

    pub(crate) fn request_settings_change(&mut self, change: SettingsChange) -> Vec<AppCommand> {
        if let SettingsChange::Ollama(config) = &change
            && let Err(error) = config.validate()
        {
            self.settings_error_field = Some(SettingsField::Ollama);
            self.set_settings_field_error(SettingsField::Ollama, error.to_string());
            return vec![AppCommand::ShowSettingsFeedback {
                feedback: SettingsFeedback::SettingsSaveFailed(SettingsField::Ollama),
            }];
        }
        if let SettingsChange::Llm(config) = &change
            && let Err(error) = config.validate()
        {
            self.settings_error_field = Some(SettingsField::Llm);
            self.set_settings_field_error(SettingsField::Llm, error.to_string());
            return vec![AppCommand::ShowSettingsFeedback {
                feedback: SettingsFeedback::SettingsSaveFailed(SettingsField::Llm),
            }];
        }
        if let Err(error) = self.validate_ocr_setting(&change) {
            self.settings_error_field = Some(change.field());
            self.set_settings_field_error(change.field(), error.to_string());
            return vec![AppCommand::ShowSettingsFeedback {
                feedback: change.feedback(false),
            }];
        }
        if let Err(error) = change.validate_translation_change(&self.desired_settings) {
            self.settings_error_field = Some(change.field());
            self.set_settings_field_error(change.field(), error.to_string());
            return vec![AppCommand::ShowSettingsFeedback {
                feedback: change.feedback(false),
            }];
        }
        if !matches!(
            change,
            SettingsChange::QuickSaveDirectory { .. }
                | SettingsChange::ScreenshotPresets { .. }
                | SettingsChange::CustomScreenshotPresets { .. }
                | SettingsChange::ScreenshotSavePaths { .. }
                | SettingsChange::ScreenshotAutoSave { .. }
                | SettingsChange::ScreenshotPinCopy(_)
                | SettingsChange::SkipSmallScreenshotPinConfirmation(_)
                | SettingsChange::LongCaptureAutoTrim(_)
                | SettingsChange::LongCaptureShortcuts(_)
                | SettingsChange::LongCaptureEntryMode(_)
                | SettingsChange::SkipLongCaptureClearConfirmation(_)
                | SettingsChange::ScreenshotSavePrefix(_)
                | SettingsChange::ScreenshotMode(_)
                | SettingsChange::PolygonRadius(_)
                | SettingsChange::CustomScreenshot(_)
                | SettingsChange::ScreenshotDecoration(_)
        ) {
            change.apply_to(&mut self.desired_settings);
        }
        if self.settings_saving || self.credential_busy {
            self.queued_settings_changes
                .retain(|queued| queued.field() != change.field());
            self.queued_settings_changes.push(change);
            return Vec::new();
        }
        self.start_settings_change(change)
    }

    fn start_settings_change(&mut self, mut change: SettingsChange) -> Vec<AppCommand> {
        let preset_validation = match &change {
            SettingsChange::ScreenshotPresets { edit, .. } => {
                crate::domain::screenshot_presets::apply(
                    &mut self.settings.screenshot_presets.clone(),
                    edit,
                )
            }
            SettingsChange::ScreenshotSavePaths { edit, .. } => {
                crate::domain::screenshot_save_paths::apply(
                    &mut self.settings.screenshot_save_paths.clone(),
                    edit,
                )
            }
            SettingsChange::CustomScreenshotPresets { edit, .. } => {
                self.settings.custom_screenshot_presets.clone().apply(edit)
            }
            _ => Ok(()),
        };
        if let Err(error) = preset_validation {
            self.settings_error_field = Some(change.field());
            self.set_settings_field_error(change.field(), error.into());
            let mut commands = vec![AppCommand::ShowSettingsFeedback {
                feedback: change.feedback(false),
            }];
            commands.extend(self.start_next_settings_change());
            return commands;
        }

        if let SettingsChange::QuickSaveDirectory {
            session, operation, ..
        } = &change
            && (self.screenshot.session != *session
                || self.screenshot.operation != *operation
                || !(self.screenshot.quick_directory_pending
                    || self.screenshot.phase == crate::domain::screenshot::ScreenshotPhase::Output))
        {
            return self.start_next_settings_change();
        }

        // A queued enable can outlive removal of its required extension.
        if let Err(error) = self.validate_ocr_setting(&change) {
            self.settings_error_field = Some(change.field());
            self.set_settings_field_error(change.field(), error.to_string());
            self.restore_desired_field_after_failure(change.field());
            let mut commands = vec![AppCommand::ShowSettingsFeedback {
                feedback: change.feedback(false),
            }];
            commands.extend(self.start_next_settings_change());
            return commands;
        }
        if let SettingsChange::Llm(config) = &mut change {
            config.deepl_enabled = self.settings.llm.deepl_enabled;
            for c in &mut config.connections {
                let saved = self.settings.llm.connection(c.provider);
                c.enabled = saved.enabled;
                c.credential_id = saved.credential_id;
                for profile in &mut c.protocols {
                    profile.headers = saved
                        .protocols
                        .iter()
                        .find(|p| p.protocol == profile.protocol)
                        .map(|p| p.headers.clone())
                        .unwrap_or_default();
                }
            }
        }
        if let Err(error) = change
            .validate_translation_change(&self.settings)
            .and_then(|_| {
                change.validate_shortcuts(
                    &self.settings,
                    self.screenshot.recording.as_ref().is_some_and(|r| {
                        matches!(
                            r.lifecycle.phase,
                            crate::domain::screen_recording::Phase::PreparingCountdown
                                | crate::domain::screen_recording::Phase::CountingDown
                                | crate::domain::screen_recording::Phase::RetiringCountdown
                                | crate::domain::screen_recording::Phase::Starting
                                | crate::domain::screen_recording::Phase::Recording
                                | crate::domain::screen_recording::Phase::Pausing
                                | crate::domain::screen_recording::Phase::Paused
                                | crate::domain::screen_recording::Phase::Resuming
                                | crate::domain::screen_recording::Phase::PresentingFinalContent
                                | crate::domain::screen_recording::Phase::Finishing
                        )
                    }),
                )
            })
        {
            self.settings_error_field = Some(change.field());
            self.set_settings_field_error(change.field(), error.to_string());
            self.restore_desired_field_after_failure(change.field());
            let mut commands = vec![AppCommand::ShowSettingsFeedback {
                feedback: change.feedback(false),
            }];
            commands.extend(self.start_next_settings_change());
            return commands;
        }
        let screenshot_retry = matches!(&change,
            SettingsChange::ScreenshotHotkey(key) if self.registered_hotkeys.screenshot != Some(*key));
        if change.matches(&self.settings) && !screenshot_retry {
            let mut commands = self.start_next_settings_change();
            if matches!(
                &change,
                SettingsChange::TranslationSelection { .. }
                    | SettingsChange::TranslationOptions { .. }
                    | SettingsChange::ProviderEnabled { .. }
            ) {
                commands.insert(
                    0,
                    AppCommand::ShowSettingsFeedback {
                        feedback: change.feedback(true),
                    },
                );
            }
            return commands;
        }
        let mut settings = self.settings.clone();
        change.apply_to(&mut settings);
        self.settings_saving = true;
        self.settings_saving_field = Some(change.field());
        self.settings_error_field = None;
        self.clear_settings_field_error(change.field());
        vec![AppCommand::PersistSettings { settings, change }]
    }

    fn validate_ocr_setting(&self, change: &SettingsChange) -> crate::Result<()> {
        if matches!(change, SettingsChange::OcrKoreanAuto(true))
            && !self
                .ocr
                .resources
                .info
                .as_ref()
                .and_then(|r| r.korean.as_deref())
                .is_some_and(|r| r.ready)
        {
            return Err(crate::Error::new("Korean extension is unavailable"));
        }
        Ok(())
    }

    fn start_next_settings_change(&mut self) -> Vec<AppCommand> {
        if self.credential_busy || self.queued_settings_changes.is_empty() {
            return Vec::new();
        }
        let change = self.queued_settings_changes.remove(0);
        self.start_settings_change(change)
    }

    fn clear_settings_field_error(&mut self, field: SettingsField) {
        match field {
            SettingsField::TargetLanguage => self.target_language_settings_error.clear(),
            SettingsField::Hotkey => self.hotkey_settings_error.clear(),
            SettingsField::AnnotationHotkey => self.annotation_hotkey_settings_error.clear(),
            SettingsField::Provider
            | SettingsField::Ollama
            | SettingsField::Llm
            | SettingsField::TranslationSelection
            | SettingsField::ProviderEnabled(_)
            | SettingsField::TranslationOptions => self.provider_settings_error.clear(),
            SettingsField::LaunchAtLogin => self.launch_at_login_settings_error.clear(),
            SettingsField::OcrLanguage
            | SettingsField::OcrKoreanAuto
            | SettingsField::OcrHotkey
            | SettingsField::RecordingPauseHotkey
            | SettingsField::RecordingFinishHotkey
            | SettingsField::ScreenshotPresets
            | SettingsField::CustomScreenshotPresets
            | SettingsField::ScreenshotSavePaths
            | SettingsField::QuickSaveDirectory
            | SettingsField::ScreenshotAutoSave
            | SettingsField::ScreenshotPinCopy
            | SettingsField::SkipSmallScreenshotPinConfirmation
            | SettingsField::LongCaptureAutoTrim
            | SettingsField::LongCaptureShortcuts
            | SettingsField::LongCaptureEntryMode
            | SettingsField::SkipLongCaptureClearConfirmation
            | SettingsField::ScreenshotSavePrefix
            | SettingsField::ScreenshotMode
            | SettingsField::PolygonRadius
            | SettingsField::CustomScreenshot
            | SettingsField::ScreenshotDecoration
            | SettingsField::ScreenshotHotkey
            | SettingsField::ClipboardHistoryEnabled
            | SettingsField::ClipboardHistoryLimit
            | SettingsField::SelectionToolbar
            | SettingsField::Theme
            | SettingsField::UiLanguage => {}
        }
    }

    fn set_settings_field_error(&mut self, field: SettingsField, error: String) {
        match field {
            SettingsField::TargetLanguage => self.target_language_settings_error = error,
            SettingsField::Hotkey => self.hotkey_settings_error = error,
            SettingsField::AnnotationHotkey => self.annotation_hotkey_settings_error = error,
            SettingsField::Provider
            | SettingsField::Ollama
            | SettingsField::Llm
            | SettingsField::TranslationSelection
            | SettingsField::ProviderEnabled(_)
            | SettingsField::TranslationOptions => self.provider_settings_error = error,
            SettingsField::LaunchAtLogin => self.launch_at_login_settings_error = error,
            SettingsField::OcrLanguage
            | SettingsField::OcrKoreanAuto
            | SettingsField::OcrHotkey
            | SettingsField::RecordingPauseHotkey
            | SettingsField::RecordingFinishHotkey
            | SettingsField::ScreenshotPresets
            | SettingsField::CustomScreenshotPresets
            | SettingsField::ScreenshotSavePaths
            | SettingsField::QuickSaveDirectory
            | SettingsField::ScreenshotAutoSave
            | SettingsField::ScreenshotPinCopy
            | SettingsField::SkipSmallScreenshotPinConfirmation
            | SettingsField::LongCaptureAutoTrim
            | SettingsField::LongCaptureShortcuts
            | SettingsField::LongCaptureEntryMode
            | SettingsField::SkipLongCaptureClearConfirmation
            | SettingsField::ScreenshotSavePrefix
            | SettingsField::ScreenshotMode
            | SettingsField::PolygonRadius
            | SettingsField::CustomScreenshot
            | SettingsField::ScreenshotDecoration
            | SettingsField::ScreenshotHotkey
            | SettingsField::ClipboardHistoryEnabled
            | SettingsField::ClipboardHistoryLimit
            | SettingsField::SelectionToolbar
            | SettingsField::Theme
            | SettingsField::UiLanguage => {
                self.settings_error_message = error;
            }
        }
    }

    fn restore_desired_field_after_failure(&mut self, field: SettingsField) {
        if self
            .queued_settings_changes
            .iter()
            .any(|queued| queued.field() == field)
        {
            return;
        }
        match field {
            SettingsField::ProviderEnabled(provider) => {
                provider.set_enabled(&mut self.desired_settings, provider.enabled(&self.settings))
            }
            SettingsField::Theme => self.desired_settings.theme = self.settings.theme,
            SettingsField::UiLanguage => {
                self.desired_settings.ui_language = self.settings.ui_language
            }
            SettingsField::TargetLanguage => {
                self.desired_settings.target_language = self.settings.target_language.clone();
            }
            SettingsField::Hotkey => self.desired_settings.hotkey = self.settings.hotkey,
            SettingsField::AnnotationHotkey => {
                self.desired_settings.annotation_hotkey = self.settings.annotation_hotkey
            }
            SettingsField::Provider => self.desired_settings.provider = self.settings.provider,
            SettingsField::Ollama => self.desired_settings.ollama = self.settings.ollama.clone(),
            SettingsField::Llm | SettingsField::TranslationOptions => {
                self.desired_settings.llm = self.settings.llm.clone()
            }
            SettingsField::TranslationSelection => {
                self.desired_settings.provider = self.settings.provider;
                self.desired_settings.llm = self.settings.llm.clone();
            }
            SettingsField::LaunchAtLogin => {
                self.desired_settings.launch_at_login = self.settings.launch_at_login;
            }
            SettingsField::ClipboardHistoryEnabled => {
                self.desired_settings.clipboard_history_enabled =
                    self.settings.clipboard_history_enabled;
            }
            SettingsField::ClipboardHistoryLimit => {
                self.desired_settings.clipboard_history_limit =
                    self.settings.clipboard_history_limit;
            }
            SettingsField::OcrKoreanAuto => {
                self.desired_settings.ocr_korean_auto = self.settings.ocr_korean_auto;
            }
            SettingsField::OcrLanguage => {
                self.desired_settings.ocr_language = self.settings.ocr_language.clone()
            }
            SettingsField::OcrHotkey => self.desired_settings.ocr_hotkey = self.settings.ocr_hotkey,
            SettingsField::ScreenshotHotkey => {
                self.desired_settings.screenshot_hotkey = self.settings.screenshot_hotkey
            }
            SettingsField::RecordingPauseHotkey => {
                self.desired_settings.recording_pause_hotkey = self.settings.recording_pause_hotkey
            }
            SettingsField::RecordingFinishHotkey => {
                self.desired_settings.recording_finish_hotkey =
                    self.settings.recording_finish_hotkey
            }
            SettingsField::CustomScreenshotPresets => {
                self.desired_settings.custom_screenshot_presets =
                    self.settings.custom_screenshot_presets.clone();
            }
            SettingsField::ScreenshotSavePaths => {
                self.desired_settings.screenshot_save_paths =
                    self.settings.screenshot_save_paths.clone();
            }
            SettingsField::ScreenshotPresets => {
                self.desired_settings.screenshot_presets = self.settings.screenshot_presets.clone();
            }
            SettingsField::ScreenshotPinCopy => {
                self.desired_settings.screenshot_pin_copy = self.settings.screenshot_pin_copy;
            }
            SettingsField::SkipSmallScreenshotPinConfirmation => {
                self.desired_settings.skip_small_screenshot_pin_confirmation =
                    self.settings.skip_small_screenshot_pin_confirmation;
            }
            SettingsField::LongCaptureEntryMode => {
                self.desired_settings.long_capture_entry_mode =
                    self.settings.long_capture_entry_mode;
            }
            SettingsField::LongCaptureShortcuts => {
                self.desired_settings.long_capture_shortcuts = self.settings.long_capture_shortcuts;
            }
            SettingsField::LongCaptureAutoTrim => {
                self.desired_settings.long_capture_auto_trim = self.settings.long_capture_auto_trim;
            }
            SettingsField::SkipLongCaptureClearConfirmation => {
                self.desired_settings.skip_long_capture_clear_confirmation =
                    self.settings.skip_long_capture_clear_confirmation;
            }
            SettingsField::ScreenshotAutoSave => {
                self.desired_settings.screenshot_auto_save = self.settings.screenshot_auto_save;
            }
            SettingsField::CustomScreenshot => {
                self.desired_settings.custom_screenshot = self.settings.custom_screenshot;
            }
            SettingsField::ScreenshotMode => {
                self.desired_settings.screenshot_mode = self.settings.screenshot_mode;
            }
            SettingsField::PolygonRadius => {
                self.desired_settings.polygon_radius = self.settings.polygon_radius;
            }
            SettingsField::ScreenshotDecoration => {
                self.desired_settings.screenshot_decoration = self.settings.screenshot_decoration;
                if self.screenshot.decoration_pending.take() == Some(self.screenshot.session)
                    && self.screenshot.phase == crate::domain::screenshot::ScreenshotPhase::Editing
                {
                    self.screenshot.error = Some("Could not save screenshot settings".into());
                }
            }
            SettingsField::ScreenshotSavePrefix => {
                self.desired_settings.screenshot_save_prefix =
                    self.settings.screenshot_save_prefix.clone();
            }
            SettingsField::QuickSaveDirectory => {
                self.desired_settings.quick_save_directory =
                    self.settings.quick_save_directory.clone();
            }
            SettingsField::SelectionToolbar => {
                self.desired_settings.selection_toolbar = self.settings.selection_toolbar;
            }
        }
    }

    fn request_selection_translation(&mut self) -> Vec<AppCommand> {
        let task_id = self.begin_translation_task();
        self.phase = TranslationPhase::Capturing;
        self.source_text.clear();
        vec![AppCommand::CaptureSelection { task_id }]
    }

    fn request_input_translation(&mut self, text: String) -> Vec<AppCommand> {
        let text = text.trim();
        if text.is_empty() {
            self.current_translation_task = None;
            self.phase = TranslationPhase::Error;
            self.source_text.clear();
            self.translated_text.clear();
            self.error_message = MessageId::EmptyTranslation.id().into();
            return Vec::new();
        }

        let task_id = self.begin_translation_task();
        self.phase = TranslationPhase::Idle;
        self.source_text = text.into();
        vec![AppCommand::Translate {
            task_id,
            request: TranslateRequest {
                text: self.source_text.clone(),
                source_language: None,
                target_language: self.settings.target_language.clone(),
            },
        }]
    }

    fn request_popup_translation(
        &mut self,
        session_id: PopupSessionId,
        text: String,
        source_language: Option<Language>,
        target_language: Language,
    ) -> Vec<AppCommand> {
        let text = text.trim().to_owned();
        if text.is_empty() {
            if let Some(session) = self.popup_session_mut(session_id) {
                session.phase = TranslationPhase::Error;
                session.error_message = MessageId::EmptyTranslation.id().into();
            }
            return Vec::new();
        }
        if self.popup_session_mut(session_id).is_none() {
            return Vec::new();
        }

        let task_id = self.next_task_id();
        let session = self
            .popup_session_mut(session_id)
            .expect("popup session was checked above");
        session.phase = TranslationPhase::Translating;
        session.copy.iter_mut().for_each(|c| {
            c.pending = false;
            c.completed = 0;
        });
        session.source_text = text.clone();
        session.source_language = source_language.clone();
        session.target_language = target_language.clone();
        session.translated_text.clear();
        session.error_message.clear();
        session.detected_source_language = None;
        session.current_translation_task = Some(task_id);
        vec![AppCommand::TranslatePopup {
            session_id,
            task_id,
            request: TranslateRequest {
                text,
                source_language,
                target_language,
            },
        }]
    }

    fn request_popup_speech(
        &mut self,
        session_id: PopupSessionId,
        source: bool,
        text: String,
        language: Option<Language>,
    ) -> Vec<AppCommand> {
        let text = text.trim().to_owned();
        let Some(session) = self.popup_session_mut(session_id) else {
            return Vec::new();
        };
        if !source && session.phase != TranslationPhase::Success {
            return Vec::new();
        }
        if text.is_empty() {
            session.feedback_message = MessageId::NothingToRead.id().into();
            session.feedback_error = true;
            return Vec::new();
        }
        let already_speaking = if source {
            session.speaking_source
        } else {
            session.speaking_translation
        };
        if already_speaking {
            session.speaking_source = false;
            session.speaking_translation = false;
            return vec![AppCommand::StopPopupSpeech { session_id }];
        }
        for session in &mut self.popup_sessions {
            session.speaking_source = false;
            session.speaking_translation = false;
        }
        if let Some(session) = self.popup_session_mut(session_id) {
            session.speaking_source = source;
            session.speaking_translation = !source;
        }
        vec![AppCommand::SpeakPopupText {
            session_id,
            source,
            text,
            language,
        }]
    }

    pub(crate) fn prepare_active_popup_session(
        &mut self,
        source_text: String,
        target_language: Language,
        phase: TranslationPhase,
        task_id: Option<TranslationTaskId>,
    ) -> PopupSessionId {
        let session_id = self.active_popup_session.filter(|id| {
            self.popup_sessions
                .iter()
                .any(|session| session.id == *id && !session.pinned)
        });
        let session_id = session_id.unwrap_or_else(|| {
            self.next_popup_session = self.next_popup_session.wrapping_add(1);
            if self.next_popup_session == 0 {
                self.next_popup_session = 1;
            }
            let id = PopupSessionId::new(self.next_popup_session);
            self.popup_sessions.push(PopupSessionState {
                copy: Default::default(),
                copy_text: Default::default(),
                copy_context: Default::default(),
                id,
                phase,
                source_text: String::new(),
                translated_text: String::new(),
                error_message: String::new(),
                source_language: None,
                target_language: target_language.clone(),
                detected_source_language: None,
                pinned: false,
                current_translation_task: None,
                feedback_message: String::new(),
                feedback_error: false,
                speaking_source: false,
                speaking_translation: false,
            });
            id
        });
        self.active_popup_session = Some(session_id);
        let session = self
            .popup_session_mut(session_id)
            .expect("active popup session must exist");
        session.phase = phase;
        session.copy.iter_mut().for_each(|c| {
            c.pending = false;
            c.completed = 0;
        });
        session.source_text = source_text;
        session.translated_text.clear();
        session.error_message.clear();
        session.source_language = None;
        session.target_language = target_language;
        session.detected_source_language = None;
        session.current_translation_task = task_id;
        session.feedback_message.clear();
        session.feedback_error = false;
        session.speaking_source = false;
        session.speaking_translation = false;
        session_id
    }

    pub(crate) fn close_popup_session(&mut self, session_id: PopupSessionId) -> Vec<AppCommand> {
        if self.ocr.popup == Some(session_id) {
            self.ocr.generation = self.ocr.generation.wrapping_add(1);
            self.ocr.popup = None;
            self.ocr.phase = crate::domain::ocr::OcrPhase::Idle;
        }
        let Some(index) = self
            .popup_sessions
            .iter()
            .position(|session| session.id == session_id)
        else {
            return Vec::new();
        };
        let task = self.popup_sessions[index].current_translation_task;
        if task.is_some() && task == self.current_translation_task {
            self.current_translation_task = None;
            self.phase = TranslationPhase::Idle;
            self.translated_text.clear();
        }
        self.popup_sessions.remove(index);
        if self.active_popup_session == Some(session_id) {
            self.active_popup_session = None;
        }
        vec![
            AppCommand::StopPopupSpeech { session_id },
            AppCommand::HidePopup { session_id },
        ]
    }

    pub(crate) fn popup_session_mut(
        &mut self,
        session_id: PopupSessionId,
    ) -> Option<&mut PopupSessionState> {
        self.popup_sessions
            .iter_mut()
            .find(|session| session.id == session_id)
    }

    fn begin_translation_task(&mut self) -> TranslationTaskId {
        let task_id = self.next_task_id();
        self.current_translation_task = Some(task_id);
        self.translated_text.clear();
        self.error_message.clear();
        task_id
    }

    fn is_current_task(&self, task_id: TranslationTaskId) -> bool {
        self.current_translation_task == Some(task_id)
    }

    fn next_task_id(&mut self) -> TranslationTaskId {
        self.next_translation_task = self.next_translation_task.wrapping_add(1);
        if self.next_translation_task == 0 {
            self.next_translation_task = 1;
        }
        TranslationTaskId::new(self.next_translation_task)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn popup_copy_feedback_is_per_button_and_rejects_old_content() {
        let mut s = AppState::default();
        let id = create_popup_session(&mut s, "source");
        s.popup_sessions[0].phase = TranslationPhase::Success;
        s.popup_sessions[0].translated_text = "result".into();
        s.reduce(AppEvent::PopupCopyRequested {
            session_id: id,
            source: true,
            text: "source".into(),
        });
        assert!(
            s.reduce(AppEvent::PopupCopyRequested {
                session_id: id,
                source: true,
                text: "source".into()
            })
            .is_empty()
        );
        s.reduce(AppEvent::PopupCopyRequested {
            session_id: id,
            source: false,
            text: "result".into(),
        });
        s.reduce(AppEvent::PopupCopyFinished {
            session_id: id,
            source: true,
            request: 1,
            text: "source".into(),
            error: None,
        });
        assert_eq!(s.popup_sessions[0].copy[0].completed, 1);
        assert!(s.popup_sessions[0].copy[1].pending);
        assert!(s.popup_sessions[0].feedback_message.is_empty());
        s.popup_sessions[0].translated_text = "new result".into();
        s.reduce(AppEvent::PopupCopyFinished {
            session_id: id,
            source: false,
            request: 1,
            text: "result".into(),
            error: None,
        });
        assert_eq!(s.popup_sessions[0].copy[1].completed, 0);
        s.reduce(AppEvent::PopupCopyFeedbackCleared {
            session_id: id,
            source: true,
            request: 1,
        });
        assert_eq!(s.popup_sessions[0].copy[0].completed, 0);
        s.reduce(AppEvent::PopupCopyRequested {
            session_id: id,
            source: true,
            text: "source".into(),
        });
        s.reduce(AppEvent::PopupCopyFinished {
            session_id: id,
            source: true,
            request: 2,
            text: "source".into(),
            error: Some("copy failed".into()),
        });
        assert!(s.popup_sessions[0].feedback_error);
        assert_eq!(s.popup_sessions[0].copy[0].completed, 0);
    }
    #[test]
    fn toolbar_target_tracks_only_the_current_request_and_clears_on_dismissal() {
        use crate::{domain::selection::SelectionTarget, ports::magnifier::WindowToken};
        let mut state = AppState::default();
        let target = SelectionTarget {
            window: WindowToken(10),
            focus: Some(WindowToken(11)),
            process: 12,
            thread: 13,
        };
        let first = state.reduce(AppEvent::SelectionGestureCompleted {
            start: Default::default(),
            anchor: Point { x: 1, y: 2 },
            target: Some(target),
        });
        let first_generation = match first[0] {
            AppCommand::CaptureToolbarSelection {
                generation,
                target: Some(value),
                ..
            } => {
                assert_eq!(value, target);
                generation
            }
            _ => panic!("missing passive target"),
        };
        let next = SelectionTarget {
            focus: Some(WindowToken(20)),
            ..target
        };
        state.reduce(AppEvent::SelectionGestureCompleted {
            start: Default::default(),
            anchor: Point { x: 3, y: 4 },
            target: Some(next),
        });
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation: first_generation,
            selection: Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: "stale".into(),
                anchor: None,
            },
        });
        assert_eq!(state.toolbar_target, Some(next));
        assert!(state.toolbar_selection.is_none());
        state.reduce(AppEvent::SelectionToolbarDismissRequested);
        assert_eq!(state.toolbar_target, None);
    }
    use super::*;
    use crate::domain::{
        geometry::Point, language::Language, selection::Selection, translation::TranslateResult,
    };

    #[test]
    fn toolbar_keeps_the_latest_selection_and_ignores_late_captures() {
        let mut state = AppState::default();
        let first = state.reduce(AppEvent::SelectionGestureCompleted {
            start: Default::default(),
            target: None,
            anchor: Point { x: 10, y: 20 },
        });
        let first_generation = match first[0] {
            AppCommand::CaptureToolbarSelection { generation, .. } => generation,
            _ => panic!("expected passive capture"),
        };
        let second = state.reduce(AppEvent::SelectionGestureCompleted {
            start: Default::default(),
            target: None,
            anchor: Point { x: 30, y: 40 },
        });
        let second_generation = match second[0] {
            AppCommand::CaptureToolbarSelection { generation, .. } => generation,
            _ => panic!("expected passive capture"),
        };
        let selection = |text: &str| Selection {
            bounds: Vec::new(),
            gesture_start: None,
            text: text.into(),
            anchor: Some(Point { x: 30, y: 40 }),
        };
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation: second_generation,
            selection: selection("latest"),
        });
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation: first_generation,
            selection: selection("stale"),
        });
        assert_eq!(state.toolbar_selection.as_ref().unwrap().text, "latest");
        assert_eq!(
            state.reduce(AppEvent::SelectionToolbarCopyRequested),
            vec![AppCommand::CopyToolbarText {
                text: "latest".into()
            }]
        );
        assert!(state.toolbar_selection.is_none());
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation: second_generation,
            selection: selection("late result"),
        });
        assert!(state.toolbar_selection.is_none());
    }

    #[test]
    fn toolbar_translate_opens_popup_with_the_captured_text_and_anchor() {
        let mut state = AppState::default();
        let anchor = Point { x: 50, y: 60 };
        let commands = state.reduce(AppEvent::SelectionGestureCompleted {
            start: Default::default(),
            anchor,
            target: None,
        });
        let generation = match commands[0] {
            AppCommand::CaptureToolbarSelection { generation, .. } => generation,
            _ => unreachable!(),
        };
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation,
            selection: Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: "hello".into(),
                anchor: Some(anchor),
            },
        });
        let commands = state.reduce(AppEvent::SelectionToolbarTranslateRequested);
        assert!(
            matches!(commands.first(), Some(AppCommand::ShowPopup { anchor: Some(point), .. }) if *point == anchor)
        );
        assert!(
            matches!(commands.get(1), Some(AppCommand::Translate { request, .. }) if request.text == "hello")
        );
        assert!(state.toolbar_selection.is_none());
        assert_eq!(state.popup_sessions[0].source_text, "hello");
    }

    #[test]
    fn dismissing_toolbar_clears_snapshot_and_rejects_late_capture() {
        let mut state = AppState::default();
        let anchor = Point { x: 50, y: 60 };
        let commands = state.reduce(AppEvent::SelectionGestureCompleted {
            start: Default::default(),
            anchor,
            target: None,
        });
        let generation = match commands[0] {
            AppCommand::CaptureToolbarSelection { generation, .. } => generation,
            _ => unreachable!(),
        };
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation,
            selection: Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: "selected".into(),
                anchor: Some(anchor),
            },
        });
        state.reduce(AppEvent::SelectionToolbarDismissRequested);
        assert!(state.toolbar_selection.is_none());
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation,
            selection: Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: "stale".into(),
                anchor: Some(anchor),
            },
        });
        assert!(state.toolbar_selection.is_none());
    }

    #[test]
    fn disabling_toolbar_discards_pending_capture_and_prevents_new_capture() {
        let mut state = AppState::default();
        let anchor = Point { x: 1, y: 2 };
        let commands = state.reduce(AppEvent::SelectionGestureCompleted {
            start: Default::default(),
            anchor,
            target: None,
        });
        let generation = match commands[0] {
            AppCommand::CaptureToolbarSelection { generation, .. } => generation,
            _ => unreachable!(),
        };
        state.reduce(AppEvent::SettingsChangeRequested {
            change: SettingsChange::SelectionToolbar(false),
        });
        state.reduce(AppEvent::SelectionToolbarCaptured {
            generation,
            selection: Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: "private".into(),
                anchor: Some(anchor),
            },
        });
        assert!(state.toolbar_selection.is_none());
        assert!(
            state
                .reduce(AppEvent::SelectionGestureCompleted {
                    start: Default::default(),
                    anchor,
                    target: None
                })
                .is_empty()
        );
        assert!(
            state
                .reduce(AppEvent::SelectionToolbarCopyRequested)
                .is_empty()
        );
    }

    #[test]
    fn reduces_the_translation_vertical_slice() {
        let mut state = AppState::default();

        assert_eq!(
            state.reduce(AppEvent::SelectionTranslationRequested),
            vec![AppCommand::CaptureSelection {
                task_id: TranslationTaskId::new(1),
            }]
        );
        assert_eq!(state.phase, TranslationPhase::Capturing);
        assert_eq!(
            state.current_translation_task,
            Some(TranslationTaskId::new(1))
        );

        let commands = state.reduce(AppEvent::SelectionCaptured {
            task_id: TranslationTaskId::new(1),
            selection: Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: "Hello world".into(),
                anchor: Some(Point { x: 10, y: 20 }),
            },
        });
        assert_eq!(
            commands,
            vec![
                AppCommand::ShowPopup {
                    session_id: PopupSessionId::new(1),
                    anchor: Some(Point { x: 10, y: 20 }),
                },
                AppCommand::Translate {
                    task_id: TranslationTaskId::new(1),
                    request: TranslateRequest {
                        text: "Hello world".into(),
                        source_language: None,
                        target_language: Language("zh-CN".into()),
                    },
                },
            ]
        );

        state.reduce(AppEvent::TranslationStarted {
            task_id: TranslationTaskId::new(1),
        });
        assert_eq!(state.phase, TranslationPhase::Translating);

        state.reduce(AppEvent::TranslationFinished {
            task_id: TranslationTaskId::new(1),
            result: TranslateResult {
                text: "你好，世界".into(),
                detected_source_language: None,
            },
        });
        assert_eq!(state.phase, TranslationPhase::Success);
        assert_eq!(state.current_translation_task, None);
        assert_eq!(state.source_text, "Hello world");
        assert_eq!(state.translated_text, "你好，世界");
    }

    #[test]
    fn uses_the_current_target_language_for_translation_requests() {
        let mut state = AppState::new(Settings {
            target_language: Language("de".into()),
            ..Settings::default()
        });
        state.reduce(AppEvent::SelectionTranslationRequested);

        assert_eq!(
            state.reduce(AppEvent::SelectionCaptured {
                task_id: TranslationTaskId::new(1),
                selection: Selection {
                    bounds: Vec::new(),
                    gesture_start: None,
                    text: "Hello world".into(),
                    anchor: None,
                },
            }),
            vec![
                AppCommand::ShowPopup {
                    session_id: PopupSessionId::new(1),
                    anchor: None
                },
                AppCommand::Translate {
                    task_id: TranslationTaskId::new(1),
                    request: TranslateRequest {
                        text: "Hello world".into(),
                        source_language: None,
                        target_language: Language("de".into()),
                    },
                },
            ]
        );
    }

    #[test]
    fn input_translation_bypasses_selection() {
        let mut state = AppState::default();

        assert_eq!(
            state.reduce(AppEvent::InputTranslationRequested {
                text: "Hello world".into(),
            }),
            vec![AppCommand::Translate {
                task_id: TranslationTaskId::new(1),
                request: TranslateRequest {
                    text: "Hello world".into(),
                    source_language: None,
                    target_language: Language("zh-CN".into()),
                },
            }]
        );
    }

    #[test]
    fn input_translation_uses_current_settings() {
        let mut state = AppState::new(Settings {
            target_language: Language("ja".into()),
            ..Settings::default()
        });

        let commands = state.reduce(AppEvent::InputTranslationRequested {
            text: "Hello".into(),
        });

        let AppCommand::Translate { request, .. } = &commands[0] else {
            panic!("input translation should create a translate command");
        };
        assert_eq!(request.target_language, Language("ja".into()));
    }

    #[test]
    fn input_translation_trims_and_records_source_text() {
        let mut state = AppState::default();

        state.reduce(AppEvent::InputTranslationRequested {
            text: "  Hello world\n".into(),
        });

        assert_eq!(state.source_text, "Hello world");
    }

    #[test]
    fn empty_input_invalidates_current_task_without_translating() {
        let mut state = AppState::default();
        state.reduce(AppEvent::InputTranslationRequested {
            text: "old request".into(),
        });

        let commands = state.reduce(AppEvent::InputTranslationRequested {
            text: " \n\t ".into(),
        });

        assert!(commands.is_empty());
        assert_eq!(state.phase, TranslationPhase::Error);
        assert_eq!(state.current_translation_task, None);
        assert!(state.source_text.is_empty());
        assert!(state.translated_text.is_empty());
        assert_eq!(state.error_message, MessageId::EmptyTranslation.id());
    }

    #[test]
    fn newer_input_replaces_the_current_task() {
        let mut state = AppState::default();
        state.reduce(AppEvent::InputTranslationRequested {
            text: "Input A".into(),
        });
        state.reduce(AppEvent::InputTranslationRequested {
            text: "Input B".into(),
        });

        assert_eq!(
            state.current_translation_task,
            Some(TranslationTaskId::new(2))
        );
        assert_eq!(state.source_text, "Input B");
    }

    #[test]
    fn stale_input_result_does_not_overwrite_the_newest_result() {
        let mut state = AppState::default();
        state.reduce(AppEvent::InputTranslationRequested {
            text: "Input A".into(),
        });
        state.reduce(AppEvent::InputTranslationRequested {
            text: "Input B".into(),
        });

        state.reduce(AppEvent::TranslationFinished {
            task_id: TranslationTaskId::new(1),
            result: TranslateResult {
                text: "stale result".into(),
                detected_source_language: None,
            },
        });
        assert!(state.translated_text.is_empty());

        state.reduce(AppEvent::TranslationFinished {
            task_id: TranslationTaskId::new(2),
            result: TranslateResult {
                text: "current result".into(),
                detected_source_language: None,
            },
        });
        assert_eq!(state.phase, TranslationPhase::Success);
        assert_eq!(state.translated_text, "current result");
    }

    #[test]
    fn newer_requests_replace_the_current_task() {
        let mut state = AppState::default();
        state.reduce(AppEvent::SelectionTranslationRequested);

        assert_eq!(
            state.reduce(AppEvent::SelectionTranslationRequested),
            vec![AppCommand::CaptureSelection {
                task_id: TranslationTaskId::new(2),
            }]
        );
        assert_eq!(state.phase, TranslationPhase::Capturing);
        assert_eq!(
            state.current_translation_task,
            Some(TranslationTaskId::new(2))
        );
    }

    #[test]
    fn records_translation_failures() {
        let mut state = AppState::default();
        state.reduce(AppEvent::SelectionTranslationRequested);
        state.reduce(AppEvent::TranslationFailed {
            task_id: TranslationTaskId::new(1),
            error: "provider unavailable".into(),
        });

        assert_eq!(state.phase, TranslationPhase::Error);
        assert_eq!(state.error_message, "provider unavailable");
    }

    #[test]
    fn selection_capture_failure_opens_the_popup_with_an_error() {
        let mut state = AppState::default();
        state.reduce(AppEvent::SelectionTranslationRequested);

        assert_eq!(
            state.reduce(AppEvent::SelectionCaptureFailed {
                task_id: TranslationTaskId::new(1),
                error: "No selected text was found".into(),
            }),
            vec![AppCommand::ShowPopup {
                session_id: PopupSessionId::new(1),
                anchor: None
            }]
        );
        assert_eq!(state.phase, TranslationPhase::Error);
        assert_eq!(state.current_translation_task, None);
        assert_eq!(state.error_message, "No selected text was found");
    }

    #[test]
    fn empty_selection_opens_a_blank_popup_without_translating() {
        let mut state = AppState::default();
        state.reduce(AppEvent::SelectionTranslationRequested);

        assert_eq!(
            state.reduce(AppEvent::SelectionCaptureEmpty {
                task_id: TranslationTaskId::new(1),
            }),
            vec![AppCommand::ShowPopup {
                session_id: PopupSessionId::new(1),
                anchor: None,
            }]
        );
        assert_eq!(state.phase, TranslationPhase::NoSelection);
        assert_eq!(state.current_translation_task, None);
        assert!(state.error_message.is_empty());
        let popup = &state.popup_sessions[0];
        assert_eq!(popup.phase, TranslationPhase::NoSelection);
        assert!(popup.source_text.is_empty());
        assert!(popup.translated_text.is_empty());
        assert!(popup.error_message.is_empty());
        assert_eq!(popup.current_translation_task, None);
    }

    #[test]
    fn empty_selection_reuses_an_unpinned_popup_and_clears_its_content() {
        let mut state = AppState::default();
        let session_id = create_popup_session(&mut state, "old selection");
        let task_id = state.current_translation_task.expect("translation task");
        state.reduce(AppEvent::TranslationFinished {
            task_id,
            result: TranslateResult {
                text: "old translation".into(),
                detected_source_language: None,
            },
        });
        state.reduce(AppEvent::SelectionTranslationRequested);
        let capture_task = state.current_translation_task.expect("capture task");

        assert_eq!(
            state.reduce(AppEvent::SelectionCaptureEmpty {
                task_id: capture_task,
            }),
            vec![AppCommand::ShowPopup {
                session_id,
                anchor: None,
            }]
        );
        assert_eq!(state.popup_sessions.len(), 1);
        assert!(state.popup_sessions[0].source_text.is_empty());
        assert!(state.popup_sessions[0].translated_text.is_empty());
        assert!(state.source_text.is_empty());
        assert!(state.translated_text.is_empty());
    }

    #[test]
    fn empty_selection_leaves_pinned_popups_alone() {
        let mut state = AppState::default();
        let pinned_id = create_popup_session(&mut state, "keep this");
        state.reduce(AppEvent::PopupPinChanged {
            session_id: pinned_id,
            pinned: true,
        });
        state.reduce(AppEvent::SelectionTranslationRequested);
        let capture_task = state.current_translation_task.expect("capture task");

        assert_eq!(
            state.reduce(AppEvent::SelectionCaptureEmpty {
                task_id: capture_task,
            }),
            vec![AppCommand::ShowPopup {
                session_id: PopupSessionId::new(2),
                anchor: None,
            }]
        );
        assert_eq!(state.popup_sessions.len(), 2);
        assert_eq!(state.popup_sessions[0].id, pinned_id);
        assert_eq!(state.popup_sessions[0].source_text, "keep this");
        assert!(state.popup_sessions[0].pinned);
    }

    fn create_popup_session(state: &mut AppState, text: &str) -> PopupSessionId {
        state.reduce(AppEvent::SelectionTranslationRequested);
        let task_id = state.current_translation_task.expect("capture task");
        state.reduce(AppEvent::SelectionCaptured {
            task_id,
            selection: Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: text.into(),
                anchor: None,
            },
        });
        state.active_popup_session.expect("active popup")
    }

    #[test]
    fn reuses_unpinned_session_and_creates_a_new_one_after_pin() {
        let mut state = AppState::default();
        let first = create_popup_session(&mut state, "first");
        let reused = create_popup_session(&mut state, "second");
        assert_eq!(reused, first);
        assert_eq!(state.popup_sessions.len(), 1);
        assert_eq!(state.popup_sessions[0].source_text, "second");

        state.reduce(AppEvent::PopupPinChanged {
            session_id: first,
            pinned: true,
        });
        let second = create_popup_session(&mut state, "third");
        assert_ne!(second, first);
        assert_eq!(state.popup_sessions.len(), 2);
        assert!(
            state
                .popup_sessions
                .iter()
                .any(|session| session.id == first && session.pinned)
        );
    }

    #[test]
    fn popup_target_language_is_local_to_the_session() {
        let mut state = AppState::default();
        let session_id = create_popup_session(&mut state, "hello");
        let commands = state.reduce(AppEvent::PopupTranslationRequested {
            session_id,
            text: "edited".into(),
            source_language: None,
            target_language: Language("ja".into()),
        });

        assert_eq!(state.settings.target_language, Language("zh-CN".into()));
        assert_eq!(
            state.popup_sessions[0].target_language,
            Language("ja".into())
        );
        assert!(matches!(
            &commands[..],
            [AppCommand::TranslatePopup { session_id: id, request, .. }]
                if *id == session_id && request.target_language == Language("ja".into())
        ));
    }

    #[test]
    fn popup_source_language_is_local_and_resets_for_a_new_selection() {
        let mut state = AppState::default();
        let session_id = create_popup_session(&mut state, "hello");
        let source_language = Language("de".into());
        let commands = state.reduce(AppEvent::PopupTranslationRequested {
            session_id,
            text: "Hallo".into(),
            source_language: Some(source_language.clone()),
            target_language: Language("en-US".into()),
        });

        assert_eq!(
            state.popup_sessions[0].source_language,
            Some(source_language.clone())
        );
        assert!(matches!(
            &commands[..],
            [AppCommand::TranslatePopup { request, .. }]
                if request.source_language == Some(source_language)
        ));

        let reused = create_popup_session(&mut state, "bonjour");
        assert_eq!(reused, session_id);
        assert_eq!(state.popup_sessions[0].source_language, None);
    }

    #[test]
    fn pinned_popup_keeps_its_source_language_when_a_new_session_is_created() {
        let mut state = AppState::default();
        let pinned_id = create_popup_session(&mut state, "Hallo");
        state.reduce(AppEvent::PopupTranslationRequested {
            session_id: pinned_id,
            text: "Hallo".into(),
            source_language: Some(Language("de".into())),
            target_language: Language("en-US".into()),
        });
        state.reduce(AppEvent::PopupPinChanged {
            session_id: pinned_id,
            pinned: true,
        });

        let new_id = create_popup_session(&mut state, "bonjour");
        assert_ne!(new_id, pinned_id);
        let pinned = state
            .popup_sessions
            .iter()
            .find(|session| session.id == pinned_id)
            .expect("pinned session should remain");
        let active = state
            .popup_sessions
            .iter()
            .find(|session| session.id == new_id)
            .expect("new active session should exist");
        assert_eq!(pinned.source_language, Some(Language("de".into())));
        assert_eq!(active.source_language, None);
    }

    #[test]
    fn pinned_stream_survives_new_selection_and_closed_stream_is_cancelled() {
        let mut state = AppState::default();
        let first = create_popup_session(&mut state, "first");
        let task = state.current_translation_task.unwrap();
        state.reduce(AppEvent::PopupPinChanged {
            session_id: first,
            pinned: true,
        });
        let second = create_popup_session(&mut state, "second");
        let second_task = state.current_translation_task.unwrap();
        state.reduce(AppEvent::TranslationProgress {
            task_id: task,
            text: "partial".into(),
        });
        assert_eq!(state.popup_sessions[0].translated_text, "partial");
        assert!(state.translated_text.is_empty());
        state.reduce(AppEvent::TranslationFinished {
            task_id: task,
            result: TranslateResult {
                text: "final".into(),
                detected_source_language: None,
            },
        });
        assert_eq!(state.popup_sessions[0].phase, TranslationPhase::Success);
        assert_eq!(state.current_translation_task, Some(second_task));
        state.reduce(AppEvent::PopupClosed { session_id: second });
        assert_eq!(state.current_translation_task, None);
        state.reduce(AppEvent::TranslationProgress {
            task_id: second_task,
            text: "late".into(),
        });
        assert!(state.translated_text.is_empty());
        state.reduce(AppEvent::InputTranslationRequested {
            text: "main".into(),
        });
        state.reduce(AppEvent::MainWindowClosed);
        assert!(state.current_translation_task.is_none());
    }

    #[test]
    fn streaming_progress_is_scoped_to_the_current_task_and_session() {
        let mut state = AppState::default();
        let first = create_popup_session(&mut state, "hello");
        state.reduce(AppEvent::PopupTranslationRequested {
            session_id: first,
            text: "hello".into(),
            source_language: None,
            target_language: Language("de".into()),
        });
        let task = state.popup_sessions[0].current_translation_task.unwrap();
        state.reduce(AppEvent::PopupTranslationProgress {
            session_id: first,
            task_id: task,
            text: "partial".into(),
        });
        assert_eq!(state.popup_sessions[0].translated_text, "partial");
        assert_ne!(state.popup_sessions[0].phase, TranslationPhase::Success);
        assert!(
            state
                .reduce(AppEvent::PopupCopyRequested {
                    session_id: first,
                    source: false,
                    text: "partial".into()
                })
                .is_empty()
        );
        state.reduce(AppEvent::PopupTranslationRequested {
            session_id: first,
            text: "new".into(),
            source_language: None,
            target_language: Language("fr".into()),
        });
        state.reduce(AppEvent::PopupTranslationProgress {
            session_id: first,
            task_id: task,
            text: "stale".into(),
        });
        assert!(state.popup_sessions[0].translated_text.is_empty());
        state.reduce(AppEvent::PopupClosed { session_id: first });
        state.reduce(AppEvent::PopupTranslationProgress {
            session_id: first,
            task_id: task,
            text: "late".into(),
        });
        assert!(state.popup_sessions.is_empty());
        state.reduce(AppEvent::InputTranslationRequested {
            text: "input".into(),
        });
        let task = state.current_translation_task.unwrap();
        state.reduce(AppEvent::TranslationProgress {
            task_id: task,
            text: "one".into(),
        });
        state.reduce(AppEvent::TranslationProgress {
            task_id: task,
            text: "two".into(),
        });
        assert_eq!(state.translated_text, "onetwo");
        state.reduce(AppEvent::TranslationFinished {
            task_id: task,
            result: TranslateResult {
                text: "complete".into(),
                detected_source_language: None,
            },
        });
        state.reduce(AppEvent::TranslationProgress {
            task_id: task,
            text: "late".into(),
        });
        assert_eq!(state.translated_text, "complete");
    }

    #[test]
    fn popup_sessions_reject_stale_and_closed_results() {
        let mut state = AppState::default();
        let session_id = create_popup_session(&mut state, "hello");
        state.reduce(AppEvent::PopupTranslationRequested {
            session_id,
            text: "first edit".into(),
            source_language: None,
            target_language: Language("de".into()),
        });
        let stale_task = state.popup_sessions[0]
            .current_translation_task
            .expect("first task");
        state.reduce(AppEvent::PopupTranslationRequested {
            session_id,
            text: "second edit".into(),
            source_language: None,
            target_language: Language("fr".into()),
        });
        let current_task = state.popup_sessions[0]
            .current_translation_task
            .expect("second task");
        state.reduce(AppEvent::PopupTranslationFinished {
            session_id,
            task_id: stale_task,
            result: TranslateResult {
                text: "stale".into(),
                detected_source_language: None,
            },
        });
        assert!(state.popup_sessions[0].translated_text.is_empty());

        state.reduce(AppEvent::PopupClosed { session_id });
        state.reduce(AppEvent::PopupTranslationFinished {
            session_id,
            task_id: current_task,
            result: TranslateResult {
                text: "late".into(),
                detected_source_language: None,
            },
        });
        assert!(state.popup_sessions.is_empty());
    }

    #[test]
    fn input_translation_failure_does_not_open_the_selection_popup() {
        let mut state = AppState::default();
        state.reduce(AppEvent::InputTranslationRequested {
            text: "Hello".into(),
        });

        assert!(
            state
                .reduce(AppEvent::TranslationFailed {
                    task_id: TranslationTaskId::new(1),
                    error: "provider unavailable".into(),
                })
                .is_empty()
        );
        assert_eq!(state.phase, TranslationPhase::Error);
    }

    #[test]
    fn ignores_results_from_superseded_tasks() {
        let mut state = AppState::default();
        state.reduce(AppEvent::SelectionTranslationRequested);
        state.reduce(AppEvent::SelectionTranslationRequested);

        assert!(
            state
                .reduce(AppEvent::TranslationFinished {
                    task_id: TranslationTaskId::new(1),
                    result: TranslateResult {
                        text: "stale result".into(),
                        detected_source_language: None,
                    },
                })
                .is_empty()
        );
        assert_eq!(state.phase, TranslationPhase::Capturing);
        assert!(state.translated_text.is_empty());
        assert_eq!(
            state.current_translation_task,
            Some(TranslationTaskId::new(2))
        );

        state.reduce(AppEvent::TranslationFinished {
            task_id: TranslationTaskId::new(2),
            result: TranslateResult {
                text: "current result".into(),
                detected_source_language: None,
            },
        });
        assert_eq!(state.phase, TranslationPhase::Success);
        assert_eq!(state.translated_text, "current result");
    }

    #[test]
    fn ignores_stale_capture_and_failure_events() {
        let mut state = AppState::default();
        state.reduce(AppEvent::SelectionTranslationRequested);
        state.reduce(AppEvent::SelectionTranslationRequested);

        assert!(
            state
                .reduce(AppEvent::SelectionCaptured {
                    task_id: TranslationTaskId::new(1),
                    selection: Selection {
                        bounds: Vec::new(),
                        gesture_start: None,
                        text: "stale selection".into(),
                        anchor: None,
                    },
                })
                .is_empty()
        );
        state.reduce(AppEvent::TranslationFailed {
            task_id: TranslationTaskId::new(1),
            error: "stale error".into(),
        });
        state.reduce(AppEvent::SelectionCaptureFailed {
            task_id: TranslationTaskId::new(1),
            error: "stale capture error".into(),
        });
        assert!(
            state
                .reduce(AppEvent::SelectionCaptureEmpty {
                    task_id: TranslationTaskId::new(1),
                })
                .is_empty()
        );

        assert_eq!(state.phase, TranslationPhase::Capturing);
        assert!(state.source_text.is_empty());
        assert!(state.error_message.is_empty());
    }

    #[test]
    fn main_window_request_produces_show_command() {
        let mut state = AppState::default();
        assert_eq!(
            state.reduce(AppEvent::MainWindowRequested),
            vec![AppCommand::ShowMainWindow]
        );
    }

    #[test]
    fn settings_window_request_produces_show_command() {
        let mut state = AppState::default();
        assert_eq!(
            state.reduce(AppEvent::SettingsWindowRequested),
            vec![
                AppCommand::ShowSettingsWindow,
                AppCommand::Ocr(crate::domain::ocr::OcrCommand::Check { generation: 0 })
            ]
        );
    }

    #[test]
    fn settings_save_persists_before_committing() {
        let mut state = AppState::default();
        let requested = Settings {
            target_language: Language("ja".into()),
            ..Settings::default()
        };
        let change = SettingsChange::TargetLanguage(Language("ja".into()));
        assert_eq!(
            state.reduce(AppEvent::SettingsChangeRequested {
                change: change.clone(),
            }),
            vec![AppCommand::PersistSettings {
                settings: requested.clone(),
                change: change.clone(),
            }]
        );
        assert!(state.settings_saving);
        assert_eq!(state.settings, Settings::default());

        let config = requested.runtime_config();
        assert!(matches!(
            state
                .reduce(AppEvent::RuntimeConfigChanged {
                    settings: requested.clone(),
                    config: config.clone(),
                    change: change.clone(),
                })
                .as_slice(),
            [AppCommand::ApplyRuntimeConfig { .. }]
        ));
        assert_eq!(
            state.reduce(AppEvent::RuntimeConfigUpdated {
                settings: requested.clone(),
                config,
                change,
            }),
            vec![AppCommand::ShowSettingsFeedback {
                feedback: SettingsFeedback::SettingsSaved(SettingsField::TargetLanguage),
            }]
        );
        assert_eq!(state.settings, requested);
        assert!(!state.settings_saving);
    }

    #[test]
    fn ui_language_failure_and_rapid_changes_preserve_translation_target() {
        use crate::domain::ui_language::UiLanguage;
        let mut state = AppState::default();
        let japanese_request = SettingsChange::UiLanguage(UiLanguage::Japanese);
        state.reduce(AppEvent::SettingsChangeRequested {
            change: japanese_request.clone(),
        });
        assert_eq!(state.desired_settings.ui_language, UiLanguage::Japanese);
        state.reduce(AppEvent::SettingsSaveFailed {
            change: japanese_request.clone(),
            error: "disk full".into(),
        });
        assert_eq!(state.desired_settings.ui_language, UiLanguage::EnglishUs);
        assert_eq!(state.settings_error_field, Some(SettingsField::UiLanguage));

        state.reduce(AppEvent::SettingsChangeRequested {
            change: japanese_request.clone(),
        });
        state.reduce(AppEvent::SettingsChangeRequested {
            change: SettingsChange::UiLanguage(UiLanguage::EnglishUs),
        });
        state.reduce(AppEvent::SettingsChangeRequested {
            change: SettingsChange::UiLanguage(UiLanguage::German),
        });
        let commands = state.reduce(AppEvent::SettingsSaveFailed {
            change: japanese_request,
            error: "disk full".into(),
        });
        assert_eq!(state.desired_settings.ui_language, UiLanguage::German);
        assert!(
            matches!(commands.last(), Some(AppCommand::PersistSettings { settings, .. }) if settings.ui_language == UiLanguage::German)
        );
        let committed = Settings {
            ui_language: UiLanguage::German,
            ..state.settings.clone()
        };
        state.reduce(AppEvent::RuntimeConfigUpdated {
            config: committed.runtime_config(),
            settings: committed,
            change: SettingsChange::UiLanguage(UiLanguage::German),
        });
        assert_eq!(state.settings.ui_language, UiLanguage::German);
        assert!(!state.settings_saving);
        assert_eq!(
            state.settings.target_language,
            Settings::default().target_language
        );
    }

    #[test]
    fn theme_failure_restores_saved_theme_but_preserves_newer_request() {
        use crate::domain::settings::ThemePreference;
        let mut state = AppState::default();
        let dark = SettingsChange::Theme(ThemePreference::Dark);
        state.reduce(AppEvent::SettingsChangeRequested {
            change: dark.clone(),
        });
        assert_eq!(state.desired_settings.theme, ThemePreference::Dark);
        state.reduce(AppEvent::SettingsSaveFailed {
            change: dark.clone(),
            error: "disk full".into(),
        });
        assert_eq!(state.desired_settings.theme, ThemePreference::Light);
        assert_eq!(state.settings_error_field, Some(SettingsField::Theme));

        state.reduce(AppEvent::SettingsChangeRequested {
            change: dark.clone(),
        });
        state.reduce(AppEvent::SettingsChangeRequested {
            change: SettingsChange::Theme(ThemePreference::Light),
        });
        state.reduce(AppEvent::SettingsChangeRequested {
            change: SettingsChange::Theme(ThemePreference::System),
        });
        let commands = state.reduce(AppEvent::SettingsSaveFailed {
            change: dark,
            error: "disk full".into(),
        });
        assert_eq!(state.desired_settings.theme, ThemePreference::System);
        assert!(
            matches!(commands.last(), Some(AppCommand::PersistSettings { settings, .. }) if settings.theme == ThemePreference::System)
        );
        let committed = Settings {
            theme: ThemePreference::System,
            ..state.settings.clone()
        };
        state.reduce(AppEvent::RuntimeConfigUpdated {
            config: committed.runtime_config(),
            settings: committed,
            change: SettingsChange::Theme(ThemePreference::System),
        });
        assert_eq!(state.settings.theme, ThemePreference::System);
        assert!(!state.settings_saving);
    }

    #[test]
    fn settings_save_failure_preserves_committed_settings() {
        let committed = Settings {
            target_language: Language("de".into()),
            ..Settings::default()
        };
        let mut state = AppState::new(committed.clone());
        let change = SettingsChange::TargetLanguage(Language("fr".into()));
        state.reduce(AppEvent::SettingsChangeRequested {
            change: change.clone(),
        });

        assert_eq!(
            state.reduce(AppEvent::SettingsSaveFailed {
                change,
                error: "Could not save settings".into(),
            }),
            vec![AppCommand::ShowSettingsFeedback {
                feedback: SettingsFeedback::SettingsSaveFailed(SettingsField::TargetLanguage),
            }]
        );
        assert_eq!(state.settings, committed);
        assert!(!state.settings_saving);
        assert_eq!(state.settings_error_message, "Could not save settings");
        assert_eq!(state.phase, TranslationPhase::Idle);
    }

    #[test]
    fn settings_changes_queue_and_coalesce_by_field() {
        use crate::domain::runtime_config::HotkeyConfig;

        let mut state = AppState::default();
        let language_change = SettingsChange::TargetLanguage(Language("ja".into()));
        let first_hotkey: HotkeyConfig = "Ctrl + Shift + 7".parse().unwrap();
        let latest_hotkey: HotkeyConfig = "Alt + Shift + 8".parse().unwrap();

        state.reduce(AppEvent::SettingsChangeRequested {
            change: language_change.clone(),
        });
        assert!(
            state
                .reduce(AppEvent::SettingsChangeRequested {
                    change: SettingsChange::Hotkey(first_hotkey),
                })
                .is_empty()
        );
        assert!(
            state
                .reduce(AppEvent::SettingsChangeRequested {
                    change: SettingsChange::Hotkey(latest_hotkey),
                })
                .is_empty()
        );

        let mut language_settings = Settings::default();
        language_change.apply_to(&mut language_settings);
        let commands = state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: language_settings.clone(),
            config: language_settings.runtime_config(),
            change: language_change,
        });

        let mut expected = language_settings;
        expected.hotkey = latest_hotkey;
        assert_eq!(
            commands,
            vec![
                AppCommand::ShowSettingsFeedback {
                    feedback: SettingsFeedback::SettingsSaved(SettingsField::TargetLanguage),
                },
                AppCommand::PersistSettings {
                    settings: expected,
                    change: SettingsChange::Hotkey(latest_hotkey),
                },
            ]
        );
        assert_eq!(state.settings_saving_field, Some(SettingsField::Hotkey));
    }

    #[test]
    fn settings_change_waits_for_an_active_credential_operation() {
        let mut state = AppState {
            credential_busy: true,
            ..AppState::default()
        };
        let change = SettingsChange::TargetLanguage(Language("ja".into()));

        assert!(
            state
                .reduce(AppEvent::SettingsChangeRequested {
                    change: change.clone(),
                })
                .is_empty()
        );
        let commands = state.reduce(AppEvent::CredentialAccessSucceeded {
            generation: 1,
            purpose: crate::ports::credential::CredentialAccessPurpose::Reveal,
        });

        let mut settings = Settings::default();
        change.apply_to(&mut settings);
        assert_eq!(
            commands,
            vec![AppCommand::PersistSettings { settings, change }]
        );
    }

    #[test]
    fn credential_save_exposes_only_status_and_reference() {
        use crate::ports::credential::CredentialSecret;

        let mut state = AppState::default();
        let commands = state.reduce(AppEvent::CredentialSaveRequested {
            secret: CredentialSecret::new("private-key"),
        });
        assert_eq!(
            commands,
            vec![AppCommand::PersistCredential {
                credential_id: "deepl-primary".into(),
                secret: CredentialSecret::new("private-key"),
            }]
        );
        assert!(state.credential_busy);
        assert!(!state.credential_configured);
        assert!(!format!("{state:?}").contains("private-key"));

        assert_eq!(
            state.reduce(AppEvent::CredentialSaved {
                credential_id: "deepl-primary".into(),
            }),
            vec![
                AppCommand::ClearCredentialDraft,
                AppCommand::ShowSettingsFeedback {
                    feedback: SettingsFeedback::CredentialSaved,
                },
            ]
        );
        assert!(state.credential_configured);
        assert!(!state.credential_busy);
        assert_eq!(
            state.settings.deepl_credential_id.as_deref(),
            Some("deepl-primary")
        );
    }

    #[test]
    fn credential_failures_preserve_committed_status() {
        use crate::ports::credential::CredentialSecret;

        let settings = Settings {
            deepl_credential_id: Some("deepl-primary".into()),
            ..Settings::default()
        };
        let mut state = AppState::with_credential_status(settings.clone(), true);
        state.reduce(AppEvent::CredentialSaveRequested {
            secret: CredentialSecret::new("replacement"),
        });
        state.reduce(AppEvent::CredentialSaveFailed {
            error: "save failed".into(),
        });
        assert_eq!(state.settings, settings);
        assert!(state.credential_configured);
        assert!(!state.credential_busy);
        assert_eq!(state.credential_error_message, "save failed");

        state.reduce(AppEvent::CredentialRemoveRequested);
        state.reduce(AppEvent::CredentialRemoveFailed {
            error: "remove failed".into(),
        });
        assert_eq!(state.settings, settings);
        assert!(state.credential_configured);
        assert!(!state.credential_busy);
        assert_eq!(state.credential_error_message, "remove failed");
    }

    #[test]
    fn credential_remove_clears_only_the_reference_after_success() {
        let mut state = AppState::with_credential_status(
            Settings {
                deepl_credential_id: Some("deepl-primary".into()),
                ..Settings::default()
            },
            true,
        );
        assert_eq!(
            state.reduce(AppEvent::CredentialRemoveRequested),
            vec![AppCommand::RemoveCredential {
                credential_id: "deepl-primary".into(),
            }]
        );
        assert_eq!(
            state.reduce(AppEvent::CredentialRemoved),
            vec![
                AppCommand::ClearCredentialDraft,
                AppCommand::ShowSettingsFeedback {
                    feedback: SettingsFeedback::CredentialRemoved,
                },
            ]
        );
        assert!(!state.credential_configured);
        assert_eq!(state.settings.deepl_credential_id, None);
    }

    #[test]
    fn credential_access_is_a_transient_command_and_never_enters_state() {
        use crate::ports::credential::CredentialAccessPurpose;

        let mut state = AppState::with_credential_status(
            Settings {
                deepl_credential_id: Some("deepl-primary".into()),
                ..Settings::default()
            },
            true,
        );

        assert_eq!(
            state.reduce(AppEvent::CredentialAccessRequested {
                purpose: CredentialAccessPurpose::Reveal,
                generation: 42,
            }),
            vec![AppCommand::AccessCredential {
                credential_id: "deepl-primary".into(),
                purpose: CredentialAccessPurpose::Reveal,
                generation: 42,
            }]
        );
        assert!(state.credential_busy);
        assert!(!format!("{state:?}").contains("secret"));

        state.reduce(AppEvent::CredentialAccessSucceeded {
            generation: 1,
            purpose: CredentialAccessPurpose::Reveal,
        });
        assert!(!state.credential_busy);
    }

    #[test]
    fn credential_access_without_a_reference_fails_only_that_operation() {
        use crate::ports::credential::CredentialAccessPurpose;

        let mut state = AppState::default();
        assert!(
            state
                .reduce(AppEvent::CredentialAccessRequested {
                    purpose: CredentialAccessPurpose::Copy,
                    generation: 1,
                })
                .is_empty()
        );
        assert!(!state.credential_busy);
        assert_eq!(
            state.credential_error_message,
            MessageId::MissingApiKey.id()
        );
    }

    #[test]
    fn persisted_settings_are_applied_to_runtime_before_commit() {
        use crate::domain::runtime_config::HotkeyConfig;

        let mut state = AppState::default();
        let mut requested = state.settings.clone();
        requested.hotkey = "Ctrl + Shift + 7".parse::<HotkeyConfig>().unwrap();
        let change = SettingsChange::Hotkey(requested.hotkey);

        assert_eq!(
            state.reduce(AppEvent::SettingsChangeRequested {
                change: change.clone(),
            }),
            vec![AppCommand::PersistSettings {
                settings: requested.clone(),
                change: change.clone(),
            }]
        );
        let config = requested.runtime_config();
        assert_eq!(
            state.reduce(AppEvent::RuntimeConfigChanged {
                settings: requested.clone(),
                config: config.clone(),
                change: change.clone(),
            }),
            vec![AppCommand::ApplyRuntimeConfig {
                settings: requested.clone(),
                previous_settings: Box::default(),
                config: Box::new(config.clone()),
                change: change.clone(),
            }]
        );
        assert_eq!(state.settings, Settings::default());

        assert_eq!(
            state.reduce(AppEvent::RuntimeConfigUpdated {
                settings: requested.clone(),
                config: config.clone(),
                change,
            }),
            vec![AppCommand::ShowSettingsFeedback {
                feedback: SettingsFeedback::SettingsSaved(SettingsField::Hotkey),
            }]
        );
        assert_eq!(state.settings, requested);
        assert_eq!(state.runtime_config, config);
        assert!(!state.settings_saving);
    }

    #[test]
    fn runtime_configuration_error_is_separate_from_translation_error() {
        let mut state = AppState {
            error_message: "translation failed".into(),
            settings_saving: true,
            ..AppState::default()
        };
        assert_eq!(
            state.reduce(AppEvent::RuntimeConfigUpdateFailed {
                change: SettingsChange::Hotkey(
                    crate::domain::runtime_config::HotkeyConfig::default(),
                ),
                error: "hotkey conflict".into(),
            }),
            vec![AppCommand::ShowSettingsFeedback {
                feedback: SettingsFeedback::SettingsSaveFailed(SettingsField::Hotkey),
            }]
        );
        assert_eq!(state.runtime_config_error_message, "hotkey conflict");
        assert_eq!(state.error_message, "translation failed");
        assert!(!state.settings_saving);
    }
    #[test]
    fn provider_enable_queue_is_per_provider_and_connection_snapshots_cannot_revert_it() {
        use crate::domain::runtime_config::ProviderConfig;
        let mut state = AppState::default();
        let mut next = state.reduce(AppEvent::SettingsChangeRequested {
            change: SettingsChange::TargetLanguage(Language("ja".into())),
        });
        for (id, provider) in crate::domain::service_provider::ServiceProviderId::ALL
            .into_iter()
            .enumerate()
        {
            assert!(
                state
                    .reduce(AppEvent::SettingsChangeRequested {
                        change: SettingsChange::ProviderEnabled {
                            request_id: id as u64,
                            provider,
                            enabled: false
                        }
                    })
                    .is_empty()
            );
        }
        let mut stale = state.settings.llm.clone();
        stale.prompt = "Updated {target_language}".into();
        state.reduce(AppEvent::SettingsChangeRequested {
            change: SettingsChange::Llm(stale),
        });
        let mut completions = 0;
        while let Some((settings, change)) = next.into_iter().find_map(|c| {
            if let AppCommand::PersistSettings { settings, change } = c {
                Some((settings, change))
            } else {
                None
            }
        }) {
            completions += 1;
            next = state.reduce(AppEvent::RuntimeConfigUpdated {
                config: settings.runtime_config(),
                settings,
                change,
            });
        }
        assert_eq!(completions, 7);
        assert!(!state.settings.ocr_enabled);
        for provider in [
            ProviderConfig::DeepL,
            ProviderConfig::Ollama,
            ProviderConfig::LmStudio,
            ProviderConfig::DeepSeek,
        ] {
            assert!(!state.settings.llm.provider_enabled(provider));
        }
        assert_eq!(state.settings.llm.prompt, "Updated {target_language}");
    }

    #[test]
    fn failed_enable_save_restores_only_enablement_and_returns_correlated_feedback() {
        use crate::domain::runtime_config::ProviderConfig;
        let mut state = AppState::default();
        let change = SettingsChange::ProviderEnabled {
            request_id: 42,
            provider: ProviderConfig::Ollama.into(),
            enabled: false,
        };
        state.reduce(AppEvent::SettingsChangeRequested {
            change: change.clone(),
        });
        let before = state.settings.clone();
        let result = state.reduce(AppEvent::SettingsSaveFailed {
            change,
            error: "test failure".into(),
        });
        assert_eq!(state.settings, before);
        assert!(
            state
                .desired_settings
                .llm
                .provider_enabled(ProviderConfig::Ollama)
        );
        assert_eq!(
            result,
            vec![AppCommand::ShowSettingsFeedback {
                feedback: SettingsFeedback::ProviderEnabledCompleted {
                    request_id: 42,
                    provider: ProviderConfig::Ollama.into(),
                    saved: false
                }
            }]
        );
    }
}

#[cfg(test)]
mod registration_report_tests {
    use super::*;
    #[test]
    fn screenshot_same_key_retries_missing_registration_and_save_failure_preserves_old_key() {
        let mut state = AppState::default();
        let key = state.settings.screenshot_hotkey;
        let change = SettingsChange::ScreenshotHotkey(key);
        let commands = state.reduce(AppEvent::SettingsChangeRequested {
            change: change.clone(),
        });
        assert!(
            matches!(&commands[..], [AppCommand::PersistSettings { change: SettingsChange::ScreenshotHotkey(k), .. }] if *k == key)
        );
        state.reduce(AppEvent::SettingsSaveFailed {
            change: change.clone(),
            error: "write failed".into(),
        });
        assert_eq!(state.settings.screenshot_hotkey, key);
        assert_eq!(state.desired_settings.screenshot_hotkey, key);
        assert!(!state.settings_saving);
        state.registered_hotkeys.screenshot = Some(key);
        assert!(
            state
                .reduce(AppEvent::SettingsChangeRequested { change })
                .is_empty(),
            "registered unchanged shortcut remains a no-op"
        );
        let next = "Ctrl+F9".parse().unwrap();
        let change = SettingsChange::ScreenshotHotkey(next);
        state.reduce(AppEvent::SettingsChangeRequested {
            change: change.clone(),
        });
        state.reduce(AppEvent::SettingsSaveFailed {
            change,
            error: "write failed".into(),
        });
        assert_eq!(state.registered_hotkeys.screenshot, Some(key));
        assert_eq!(state.settings.screenshot_hotkey, key);
        assert_eq!(state.desired_settings.screenshot_hotkey, key);
    }

    #[test]
    fn registration_report_only_changes_confirmed_capabilities() {
        let mut state = AppState::default();
        state.desired_settings.hotkey = "Ctrl+Shift+F8".parse().unwrap();
        let mut expected = state.clone();
        let report = crate::domain::runtime_config::HotkeyRegistrations {
            translation: Some(state.runtime_config.hotkey),
            ..Default::default()
        };
        expected.registered_hotkeys = report;
        assert!(
            state
                .reduce(AppEvent::HotkeyRegistrationsChanged(report))
                .is_empty()
        );
        assert_eq!(state, expected);
    }
}

use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};

use lexift_core::{
    AppCommand, AppEvent, AppState, TranslationTaskId,
    domain::{
        geometry::{Point, Rect},
        runtime_config::RuntimeConfig,
        settings::{Settings, SettingsChange, SettingsFeedback},
        translation::PopupSessionId,
    },
    ports::{
        clipboard::ClipboardPort,
        credential::{
            CredentialAccessPurpose, CredentialError, CredentialErrorKind, CredentialSecret,
            CredentialStore,
        },
        hotkey::HotkeyHandler,
        screen::ScreenPort,
        selection::SelectionPort,
        settings::SettingsStore,
        speech::{SpeechPort, SpeechRequest},
        translator::TranslatorPort,
        tray::{TrayAction, TrayHandler},
    },
};
use tokio::{runtime::Handle, sync::Notify};

use crate::runtime::RuntimeManager;

#[path = "controller_text_pin.rs"]
mod text_pin;

pub(crate) trait ViewPort: Send + Sync {
    fn choose_screenshot_save_preview(&self, request: lexift_ui::ScreenshotSavePreviewRequest) {
        let _ = request
            .actions
            .send(lexift_ui::ScreenshotSavePreviewAction::Native);
    }

    fn update_screenshot_save_preview(
        &self,
        _owner: (u64, u64),
        _update: lexift_ui::ScreenshotSavePreviewUpdate,
    ) {
    }

    fn pin_manager(&self, _command: lexift_core::domain::pinned_image::manager::Command) {}
    fn text_pin(&self, _command: lexift_core::domain::text_pin::Command, _text: Option<Arc<str>>) {}
    fn screen_recording(&self, _command: lexift_core::domain::screenshot::recording::Command) {}
    fn open_image_editor(
        &self,
        _window: u64,
        _editor: u64,
        _image: lexift_core::domain::image_history::ImageSnapshot,
    ) {
    }

    fn show_history_pin(
        &self,
        _key: lexift_core::domain::image_history::workflow::OutputKey,
        _image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        _base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        _samples: Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>,
        _document: lexift_core::domain::annotation_export::ExportRequest,
        _hidden: bool,
    ) {
    }
    fn present_image_history(
        &self,
        _rows: Vec<(
            lexift_core::domain::image_history::Entry,
            Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        )>,
    ) {
    }

    fn freeze_screenshot_shortcut(
        &self,
        _id: u64,
        _trigger: lexift_core::domain::screenshot::ShortcutTrigger,
    ) {
    }
    fn update(&self, state: AppState);
    fn set_annotation_hotkey_status(&self, _status: String) {}
    fn show_popup(
        &self,
        session_id: PopupSessionId,
        anchor: Option<Point>,
        work_area: Option<Rect>,
    );
    fn hide_popup(&self, session_id: PopupSessionId);
    fn begin_screenshot_delay(
        &self,
        _session: u64,
        _delay: std::time::Duration,
        ready: Box<dyn FnOnce(lexift_core::Result<std::time::Instant>) + Send>,
    ) {
        ready(Err(lexift_core::Error::new("Countdown unavailable")));
    }
    fn suspend_screenshot_refresh(
        &self,
        _session: u64,
        _operation: u64,
        ready: Box<dyn FnOnce(lexift_core::Result<()>) + Send>,
    ) {
        ready(Err(lexift_core::Error::new(
            "Screenshot refresh unavailable",
        )));
    }
    fn present_screenshot_refresh(
        &self,
        _session: u64,
        _operation: u64,
        _frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
        _rollback: bool,
    ) {
    }
    fn finish_screenshot_refresh(&self, _session: u64, _operation: u64, _success: bool) {}
    fn suspend_for_screenshot(
        &self,
        _session: u64,
        ready: Box<dyn FnOnce(lexift_core::Result<Option<Point>>) + Send>,
    ) {
        ready(Ok(None));
    }
    fn reuse_screenshot_region(
        &self,
        _session: u64,
        _host: u64,
        _request: u64,
        _bounds: Option<Rect>,
    ) {
    }
    fn apply_screenshot_history_region(&self, _session: u64, _bounds: Rect) {}
    fn update_screenshot_elements(
        &self,
        _result: lexift_core::domain::element_candidate::ElementQueryResult,
    ) {
    }
    fn restore_screenshot(&self, _session: u64) {}
    fn long_screenshot(&self, _command: lexift_core::domain::long_capture::workflow::Command) {}
    fn prepare_mask_editor(
        &self,
        _session: u64,
        _request: u64,
        _result: lexift_core::Result<Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>>,
    ) {
    }
    fn show_screenshot_capture(
        &self,
        _session: u64,
        _frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
        _capture: Arc<dyn lexift_core::ports::screen_capture::ScreenCapturePort>,
        _windows: Vec<lexift_core::domain::window_candidate::WindowCandidate>,
        _raw_frames: Option<Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>>,
        _history: lexift_ui::ScreenshotHistoryView,
    ) {
    }
    fn close_pinned_image(&self, _id: u64) {}
    fn begin_pinned_edit(&self, _id: u64, _edit: u64) {}
    fn apply_pinned_interaction(
        &self,
        _id: u64,
        _request: u64,
        _policy: lexift_core::domain::pinned_image::interaction::Policy,
    ) -> bool {
        false
    }
    fn apply_pinned_visibility(
        &self,
        _request: lexift_core::domain::pinned_image::visibility::Request,
    ) -> bool {
        false
    }
    fn end_pinned_edit(&self, _id: u64, _edit: u64) {}
    fn present_pinned_image(
        &self,
        _id: u64,
        _revision: u64,
        _image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
    ) {
    }
    fn show_masked_recognition_result(
        &self,
        _identity: (u64, u64),
        _text: lexift_core::domain::ocr::ResultText,
        _copy: lexift_ui::CopyResultText,
    ) {
    }
    fn show_recognition_result(
        &self,
        _text: lexift_core::domain::ocr::ResultText,
        _copy: lexift_ui::CopyResultText,
    ) {
    }
    fn window_pin_frame(
        &self,
        _source: (u64, u64),
        _pull: crate::screenshot::window_pin::Pull,
    ) -> bool {
        false
    }
    fn window_pin_ended(
        &self,
        _source: (u64, u64),
        _reason: lexift_core::domain::pinned_image::live::Failure,
    ) -> bool {
        false
    }
    fn window_pin_installed(
        &self,
        _id: u64,
        _image: lexift_core::domain::image_history::ImageSnapshot,
    ) {
    }
    fn show_restored_pin(
        &self,
        _pin: lexift_core::domain::pinned_image::ClosedPin,
        _request: u64,
        _anchor: lexift_core::domain::geometry::Point,
        _image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        _base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        _samples: Option<Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>>,
    ) -> bool {
        false
    }
    fn show_editable_pinned_screenshot(
        &self,
        session: u64,
        operation: u64,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        _base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        _samples: Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>,
        _document: lexift_core::domain::annotation_export::ExportRequest,
    ) {
        self.show_pinned_screenshot(session, operation, image);
    }
    fn show_pinned_screenshot(
        &self,
        _session: u64,
        _operation: u64,
        _image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
    ) {
    }
    fn show_ocr_capture(
        &self,
        _generation: u64,
        _frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
    ) {
    }
    fn show_main_window(&self);
    fn show_settings_window(&self, settings: Settings);
    fn hide_settings_window(&self);
    fn clear_credential_draft(&self);
    fn credential_access_is_current(&self, _generation: u64) -> bool {
        true
    }
    fn present_credential_secret(
        &self,
        purpose: CredentialAccessPurpose,
        generation: u64,
        secret: CredentialSecret,
    );
    fn show_settings_feedback(&self, feedback: SettingsFeedback);
    fn show_pin_copy_failure(&self, _point: lexift_core::domain::geometry::Point) {}
    fn show_auto_save_failure(&self, _point: lexift_core::domain::geometry::Point) {}
    fn quit(&self);
}

impl ViewPort for lexift_ui::UiHandle {
    fn choose_screenshot_save_preview(&self, request: lexift_ui::ScreenshotSavePreviewRequest) {
        lexift_ui::UiHandle::choose_screenshot_save_preview(self, request);
    }

    fn update_screenshot_save_preview(
        &self,
        owner: (u64, u64),
        update: lexift_ui::ScreenshotSavePreviewUpdate,
    ) {
        lexift_ui::UiHandle::update_screenshot_save_preview(self, owner, update);
    }

    fn pin_manager(&self, command: lexift_core::domain::pinned_image::manager::Command) {
        lexift_ui::UiHandle::pin_manager(self, command);
    }
    fn text_pin(&self, command: lexift_core::domain::text_pin::Command, text: Option<Arc<str>>) {
        lexift_ui::UiHandle::text_pin(self, command, text);
    }
    fn freeze_screenshot_shortcut(
        &self,
        id: u64,
        trigger: lexift_core::domain::screenshot::ShortcutTrigger,
    ) {
        lexift_ui::UiHandle::freeze_screenshot_shortcut(self, id, trigger);
    }
    fn open_image_editor(
        &self,
        window: u64,
        editor: u64,
        image: lexift_core::domain::image_history::ImageSnapshot,
    ) {
        self.open_image_editor(window, editor, image);
    }

    fn show_history_pin(
        &self,
        key: lexift_core::domain::image_history::workflow::OutputKey,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        samples: Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>,
        document: lexift_core::domain::annotation_export::ExportRequest,
        hidden: bool,
    ) {
        self.show_history_pin(key, image, base, samples, document, hidden);
    }
    fn present_image_history(
        &self,
        rows: Vec<(
            lexift_core::domain::image_history::Entry,
            Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        )>,
    ) {
        self.present_image_history(rows);
    }

    fn begin_pinned_edit(&self, id: u64, edit: u64) {
        self.begin_pinned_edit(id, edit);
    }
    fn apply_pinned_interaction(
        &self,
        id: u64,
        request: u64,
        policy: lexift_core::domain::pinned_image::interaction::Policy,
    ) -> bool {
        self.apply_pinned_interaction(id, request, policy)
    }
    fn apply_pinned_visibility(
        &self,
        request: lexift_core::domain::pinned_image::visibility::Request,
    ) -> bool {
        self.apply_pinned_visibility(request)
    }
    fn end_pinned_edit(&self, id: u64, edit: u64) {
        self.end_pinned_edit(id, edit);
    }
    fn present_pinned_image(
        &self,
        id: u64,
        revision: u64,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
    ) {
        self.present_pinned_image(id, revision, image);
    }
    fn show_masked_recognition_result(
        &self,
        identity: (u64, u64),
        text: lexift_core::domain::ocr::ResultText,
        copy: lexift_ui::CopyResultText,
    ) {
        lexift_ui::UiHandle::show_masked_recognition_result(self, identity, text, copy);
    }
    fn show_recognition_result(
        &self,
        text: lexift_core::domain::ocr::ResultText,
        copy: lexift_ui::CopyResultText,
    ) {
        lexift_ui::UiHandle::show_recognition_result(self, text, copy);
    }
    fn window_pin_frame(
        &self,
        source: (u64, u64),
        pull: crate::screenshot::window_pin::Pull,
    ) -> bool {
        lexift_ui::UiHandle::window_pin_frame(self, source, pull)
    }
    fn window_pin_ended(
        &self,
        source: (u64, u64),
        reason: lexift_core::domain::pinned_image::live::Failure,
    ) -> bool {
        lexift_ui::UiHandle::window_pin_ended(self, source, reason)
    }
    fn window_pin_installed(
        &self,
        id: u64,
        image: lexift_core::domain::image_history::ImageSnapshot,
    ) {
        lexift_ui::UiHandle::window_pin_installed(self, id, image);
    }
    fn show_restored_pin(
        &self,
        pin: lexift_core::domain::pinned_image::ClosedPin,
        request: u64,
        anchor: lexift_core::domain::geometry::Point,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        samples: Option<Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>>,
    ) -> bool {
        lexift_ui::UiHandle::show_restored_pin(self, pin, request, anchor, image, base, samples)
    }
    fn show_editable_pinned_screenshot(
        &self,
        session: u64,
        operation: u64,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        samples: Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>,
        document: lexift_core::domain::annotation_export::ExportRequest,
    ) {
        self.show_editable_pinned_screenshot(session, operation, image, base, samples, document);
    }
    fn begin_screenshot_delay(
        &self,
        session: u64,
        delay: std::time::Duration,
        ready: Box<dyn FnOnce(lexift_core::Result<std::time::Instant>) + Send>,
    ) {
        self.begin_screenshot_delay(session, delay, ready);
    }
    fn suspend_screenshot_refresh(
        &self,
        session: u64,
        operation: u64,
        ready: Box<dyn FnOnce(lexift_core::Result<()>) + Send>,
    ) {
        self.suspend_screenshot_refresh(session, operation, ready);
    }
    fn present_screenshot_refresh(
        &self,
        session: u64,
        operation: u64,
        frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
        rollback: bool,
    ) {
        self.present_screenshot_refresh(session, operation, frames, rollback);
    }
    fn finish_screenshot_refresh(&self, session: u64, operation: u64, success: bool) {
        self.finish_screenshot_refresh(session, operation, success);
    }
    fn suspend_for_screenshot(
        &self,
        session: u64,
        ready: Box<dyn FnOnce(lexift_core::Result<Option<Point>>) + Send>,
    ) {
        self.suspend_for_screenshot(session, ready);
    }
    fn reuse_screenshot_region(&self, session: u64, host: u64, request: u64, bounds: Option<Rect>) {
        self.reuse_screenshot_region(session, host, request, bounds);
    }
    fn apply_screenshot_history_region(&self, session: u64, bounds: Rect) {
        self.apply_screenshot_history_region(session, bounds);
    }
    fn update_screenshot_elements(
        &self,
        result: lexift_core::domain::element_candidate::ElementQueryResult,
    ) {
        self.update_screenshot_elements(result);
    }
    fn restore_screenshot(&self, session: u64) {
        self.restore_screenshot(session);
    }
    fn long_screenshot(&self, command: lexift_core::domain::long_capture::workflow::Command) {
        self.long_screenshot(command);
    }
    fn screen_recording(&self, command: lexift_core::domain::screenshot::recording::Command) {
        self.screen_recording(command);
    }
    fn prepare_mask_editor(
        &self,
        session: u64,
        request: u64,
        result: lexift_core::Result<Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>>,
    ) {
        self.prepare_mask_editor(session, request, result);
    }
    fn show_screenshot_capture(
        &self,
        session: u64,
        frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
        capture: Arc<dyn lexift_core::ports::screen_capture::ScreenCapturePort>,
        windows: Vec<lexift_core::domain::window_candidate::WindowCandidate>,
        raw_frames: Option<Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>>,
        history: lexift_ui::ScreenshotHistoryView,
    ) {
        self.show_screenshot_capture(session, frames, capture, windows, raw_frames, history);
    }
    fn close_pinned_image(&self, id: u64) {
        self.close_pinned_image(id);
    }
    fn show_pinned_screenshot(
        &self,
        session: u64,
        operation: u64,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
    ) {
        self.show_pinned_screenshot(session, operation, image);
    }
    fn show_ocr_capture(
        &self,
        generation: u64,
        frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
    ) {
        self.show_ocr_capture(generation, frames);
    }
    fn credential_access_is_current(&self, generation: u64) -> bool {
        self.credential_access_is_current(generation)
    }
    fn update(&self, state: AppState) {
        self.update(state);
    }

    fn set_annotation_hotkey_status(&self, status: String) {
        lexift_ui::UiHandle::set_annotation_hotkey_status(self, status);
    }

    fn show_popup(
        &self,
        session_id: PopupSessionId,
        anchor: Option<Point>,
        work_area: Option<Rect>,
    ) {
        self.show_popup(session_id, anchor, work_area);
    }

    fn hide_popup(&self, session_id: PopupSessionId) {
        self.hide_popup(session_id);
    }

    fn show_main_window(&self) {
        self.show_main_window();
    }

    fn show_settings_window(&self, settings: Settings) {
        self.show_settings_window(settings);
    }

    fn hide_settings_window(&self) {
        self.hide_settings_window();
    }

    fn clear_credential_draft(&self) {
        self.clear_credential_draft();
    }

    fn present_credential_secret(
        &self,
        purpose: CredentialAccessPurpose,
        generation: u64,
        secret: CredentialSecret,
    ) {
        self.present_credential_secret(purpose, generation, secret);
    }

    fn show_settings_feedback(&self, feedback: SettingsFeedback) {
        self.show_settings_feedback(feedback);
    }

    fn show_pin_copy_failure(&self, point: lexift_core::domain::geometry::Point) {
        self.show_pin_copy_failure(point);
    }

    fn show_auto_save_failure(&self, point: lexift_core::domain::geometry::Point) {
        self.show_auto_save_failure(point);
    }

    fn quit(&self) {
        self.quit();
    }
}

/// Executes Core commands on background workers and returns events to Core.
pub(crate) struct AppController {
    screenshot: Option<Arc<crate::screenshot::ScreenshotRuntime>>,
    annotation_export: Option<Arc<crate::annotation_export::ExportRuntime>>,
    history: Option<Arc<crate::clipboard_history::HistoryRuntime>>,
    pub(crate) runtime: Handle,
    pub(crate) state: Arc<Mutex<AppState>>,
    selection: Option<Arc<dyn SelectionPort>>,
    screen: Option<Arc<dyn ScreenPort>>,
    translator: Arc<dyn TranslatorPort>,
    settings_store: Arc<dyn SettingsStore>,
    pub(crate) runtime_manager: Option<Arc<RuntimeManager>>,
    credential_store: Option<Arc<dyn CredentialStore>>,
    credential_reference: Option<Arc<RwLock<Option<String>>>>,
    clipboard: Option<Arc<dyn ClipboardPort>>,
    text_pins: text_pin::Resources,
    speech: Option<Arc<dyn SpeechPort>>,
    pub(crate) ui: Arc<dyn ViewPort>,
    pub(crate) ocr: Option<Arc<crate::ocr::OcrRuntime>>,
    selection_capture_in_flight: AtomicBool,
    exiting: AtomicBool,
    #[cfg(not(feature = "m1-demo"))]
    selection_toolbar_enabled: AtomicBool,
    state_changed: Arc<Notify>,
    translation_tasks: Mutex<std::collections::BTreeMap<u64, tokio::task::AbortHandle>>,
}

impl AppController {
    pub(crate) fn physical_displays(&self) -> lexift_core::Result<Vec<Rect>> {
        self.screen
            .as_ref()
            .ok_or_else(|| lexift_core::Error::new("Display enumeration unavailable"))?
            .displays()
    }
    pub(crate) fn new(
        runtime: Handle,
        state: Arc<Mutex<AppState>>,
        selection: Option<Arc<dyn SelectionPort>>,
        screen: Option<Arc<dyn ScreenPort>>,
        translator: Arc<dyn TranslatorPort>,
        settings_store: Arc<dyn SettingsStore>,
        ui: Arc<dyn ViewPort>,
    ) -> Self {
        #[cfg(not(feature = "m1-demo"))]
        let selection_toolbar_enabled = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .desired_settings
            .selection_toolbar;
        Self {
            screenshot: None,
            annotation_export: None,
            history: None,
            ocr: None,
            runtime,
            state,
            selection,
            screen,
            translator,
            settings_store,
            runtime_manager: None,
            credential_store: None,
            credential_reference: None,
            clipboard: None,
            text_pins: Default::default(),
            speech: None,
            ui,
            selection_capture_in_flight: AtomicBool::new(false),
            exiting: AtomicBool::new(false),
            #[cfg(not(feature = "m1-demo"))]
            selection_toolbar_enabled: AtomicBool::new(selection_toolbar_enabled),
            state_changed: Arc::new(Notify::new()),
            translation_tasks: Mutex::new(Default::default()),
        }
    }

    pub(crate) fn with_runtime_manager(mut self, manager: Arc<RuntimeManager>) -> Self {
        self.runtime_manager = Some(manager);
        self
    }

    pub(crate) fn with_credential_management(
        mut self,
        store: Arc<dyn CredentialStore>,
        credential_reference: Arc<RwLock<Option<String>>>,
        clipboard: Option<Arc<dyn ClipboardPort>>,
    ) -> Self {
        self.credential_store = Some(store);
        self.credential_reference = Some(credential_reference);
        self.clipboard = clipboard;
        self
    }

    pub(crate) fn with_screenshot(
        mut self,
        runtime: Option<Arc<crate::screenshot::ScreenshotRuntime>>,
    ) -> Self {
        self.screenshot = runtime;
        self
    }
    pub(crate) fn with_annotation_export(
        mut self,
        runtime: Option<Arc<crate::annotation_export::ExportRuntime>>,
    ) -> Self {
        self.annotation_export = runtime;
        self
    }
    pub(crate) fn with_ocr(mut self, ocr: Option<Arc<crate::ocr::OcrRuntime>>) -> Self {
        self.ocr = ocr;
        self
    }

    pub(crate) fn with_history(
        mut self,
        history: Option<crate::clipboard_history::HistoryRuntime>,
    ) -> Self {
        self.history = history.map(Arc::new);
        self
    }
    pub(crate) fn start_history(self: &Arc<Self>) {
        if let Some(h) = &self.history {
            h.start(self);
        }
    }
    pub(crate) fn spawn_history(&self, work: impl FnOnce() + Send + 'static) {
        self.runtime.spawn_blocking(work);
    }

    pub(crate) fn with_speech(mut self, speech: Option<Arc<dyn SpeechPort>>) -> Self {
        self.speech = speech;
        self
    }

    pub(crate) fn dispatch(self: &Arc<Self>, event: AppEvent) {
        if matches!(event, AppEvent::SelectionTranslationRequested)
            && self
                .selection_capture_in_flight
                .swap(true, Ordering::AcqRel)
        {
            tracing::debug!("selection capture is already running; ignoring repeated request");
            return;
        }
        if matches!(
            event,
            AppEvent::SelectionCaptured { .. }
                | AppEvent::SelectionCaptureEmpty { .. }
                | AppEvent::SelectionCaptureFailed { .. }
        ) {
            self.selection_capture_in_flight
                .store(false, Ordering::Release);
        }
        let quitting = matches!(event, AppEvent::ExitRequested);
        if let AppEvent::Screenshot(lexift_core::domain::screenshot::ScreenshotEvent::Recording(
            ref recording,
        )) = event
        {
            use lexift_core::domain::screenshot::recording::Event as RecordingEvent;
            match recording {
                RecordingEvent::Input { identity, event } => {
                    tracing::debug!(?identity, ?event, "Recording input event")
                }
                RecordingEvent::ViewReady { identity, result } => tracing::debug!(
                    ?identity,
                    success = result.is_ok(),
                    "Recording view ready event"
                ),
                RecordingEvent::Failed { identity, error } => {
                    tracing::warn!(?identity,%error,"Recording failed event")
                }
                RecordingEvent::Native(notice)
                    if !matches!(
                        notice,
                        lexift_core::ports::screen_recording::Notice::Progress(_)
                    ) =>
                {
                    tracing::debug!(?notice, "Recording native event")
                }
                _ => {}
            }
        }
        if let AppEvent::Screenshot(ref screenshot) = event
            && matches!(
                screenshot,
                lexift_core::domain::screenshot::ScreenshotEvent::Cancelled { .. }
                    | lexift_core::domain::screenshot::ScreenshotEvent::Failed { .. }
                    | lexift_core::domain::screenshot::ScreenshotEvent::Recording(_)
            )
            && !matches!(
                screenshot,
                lexift_core::domain::screenshot::ScreenshotEvent::Recording(
                    lexift_core::domain::screenshot::recording::Event::Progress(_)
                        | lexift_core::domain::screenshot::recording::Event::Native(
                            lexift_core::ports::screen_recording::Notice::Progress(_)
                        )
                )
            )
        {
            tracing::debug!(kind=?std::mem::discriminant(screenshot),"Screenshot event kind");
        }
        let progress_event = matches!(
            event,
            AppEvent::TranslationProgress { .. } | AppEvent::PopupTranslationProgress { .. }
        );
        if !progress_event {
            tracing::debug!(event = event_name(&event), "dispatching application event");
        }
        let commands = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if self.exiting.load(Ordering::Relaxed) {
                return;
            }
            if quitting {
                self.exiting.store(true, Ordering::Relaxed);
            }
            let commands = state.reduce(event);
            if !progress_event {
                tracing::debug!(
                    task_id = ?state.current_translation_task,
                    phase = ?state.phase,
                    command_count = commands.len(),
                    "application transition completed"
                );
            }
            self.translation_tasks
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .retain(|id, task| {
                    let current = !quitting
                        && (state
                            .current_translation_task
                            .is_some_and(|t| t.value() == *id)
                            || state.popup_sessions.iter().any(|s| {
                                s.current_translation_task.is_some_and(|t| t.value() == *id)
                            }));
                    if !current {
                        task.abort();
                    }
                    current
                });
            let snapshot = state.clone();
            if let Some(runtime) = &self.screenshot {
                runtime.sync_history(&snapshot.image_history);
                runtime.sync(&snapshot.screenshot, quitting);
                runtime.sync_closed_pin(&snapshot, &commands, quitting);
                crate::screenshot::window_pin::sync(runtime, &snapshot, quitting);
                runtime.sync_image_ocr(&snapshot, quitting);
            }
            if let Some(export) = &self.annotation_export {
                export.sync(&snapshot.annotation_export, quitting);
            }
            if let Some(ocr) = &self.ocr {
                ocr.sync(&snapshot);
            }
            if let Some(h) = &self.history {
                h.sync(self, &snapshot);
            }
            // Queue snapshots in transition order. A notification arriving on another
            // thread must not render an older session after its successor was closed.
            self.ui.update(snapshot.clone());
            if snapshot.image_history.window.is_some()
                && let Some(runtime) = &self.screenshot
            {
                self.ui
                    .present_image_history(runtime.history_previews(&snapshot.image_history));
            }

            #[cfg(not(feature = "m1-demo"))]
            self.selection_toolbar_enabled.store(
                snapshot.desired_settings.selection_toolbar,
                Ordering::Release,
            );
            commands
        };
        self.state_changed.notify_waiters();

        for command in commands {
            self.execute(command);
        }
    }

    #[cfg(not(feature = "m1-demo"))]
    pub(crate) fn selection_toolbar_enabled(&self) -> bool {
        self.selection_toolbar_enabled.load(Ordering::Acquire)
    }

    pub(crate) fn translate_hotkey_handler(self: &Arc<Self>) -> HotkeyHandler {
        let controller = Arc::downgrade(self);
        Arc::new(move || {
            if let Some(controller) = controller.upgrade() {
                controller.dispatch(AppEvent::SelectionTranslationRequested);
            }
        })
    }

    pub(crate) fn tray_handler(self: &Arc<Self>) -> TrayHandler {
        let controller = Arc::clone(self);
        Arc::new(move |action| controller.dispatch(tray_event(action)))
    }

    fn execute(self: &Arc<Self>, command: AppCommand) {
        match command {
            AppCommand::ImageImport(command) => {
                if let Some(runtime) = &self.screenshot {
                    runtime.execute_import(self, command);
                } else if let lexift_core::domain::image_import::Command::Read { id, .. } = command
                {
                    self.dispatch(AppEvent::ImageImport(
                        lexift_core::domain::image_import::Event::Completed {
                            id,
                            result: Err(lexift_core::Error::new("Image import unavailable")),
                        },
                    ));
                }
            }
            AppCommand::EditorOcr(command) => {
                if let Some(runtime) = &self.screenshot {
                    runtime.execute_editor_ocr(self, command);
                } else {
                    self.dispatch(AppEvent::EditorOcr(
                        lexift_core::domain::editor_ocr::Event::Completed {
                            request: command.request,
                            outcome: lexift_core::domain::ocr::OcrOutcome::ResourcesUnavailable,
                        },
                    ));
                }
            }
            AppCommand::ImageHistory(command) => {
                if let Some(runtime) = &self.screenshot {
                    runtime.execute_history(self, command);
                }
            }
            AppCommand::PinManager(command) => self.ui.pin_manager(command),
            AppCommand::TextPin(command) => self.execute_text_pin(command),
            AppCommand::PinnedImage(command) => {
                if let Some(runtime) = &self.screenshot {
                    runtime.execute_pin(self, command);
                } else {
                    use lexift_core::domain::pinned_image::{Command, Event};
                    match command {
                        Command::ApplyVisibility(request) => {
                            self.dispatch(AppEvent::PinnedImage(Event::WindowVisibility(
                                lexift_core::domain::pinned_image::visibility::Event::Applied {
                                    request,
                                    result: Err(lexift_core::Error::new("Window unavailable")),
                                },
                            )))
                        }
                        Command::Output { id, operation, .. } => {
                            self.dispatch(AppEvent::PinnedImage(Event::Completed {
                                id,
                                operation,
                                result: Err(lexift_core::Error::new("Screenshot unavailable")),
                            }))
                        }
                        Command::ApplyInteraction { id, request, .. } => {
                            self.dispatch(AppEvent::PinnedImage(Event::InteractionApplied {
                                id,
                                request,
                                result: Err(lexift_core::Error::new("Window unavailable")),
                            }))
                        }
                        _ => {}
                    }
                }
            }
            AppCommand::Screenshot(command) => {
                if let Some(runtime) = &self.screenshot {
                    runtime.execute(self, command);
                } else if let lexift_core::domain::screenshot::ScreenshotCommand::Prepare {
                    session,
                    ..
                }
                | lexift_core::domain::screenshot::ScreenshotCommand::Countdown {
                    session,
                    ..
                } = command
                {
                    self.dispatch(AppEvent::Screenshot(
                        lexift_core::domain::screenshot::ScreenshotEvent::Failed {
                            session,
                            error: "Screenshot unavailable".into(),
                        },
                    ));
                }
            }
            AppCommand::AnnotationExport(command) => {
                if let Some(export) = &self.annotation_export {
                    export.execute(self, command);
                } else if let lexift_core::domain::annotation_export::ExportCommand::Run(request) =
                    command
                {
                    self.dispatch(AppEvent::AnnotationExport(
                        lexift_core::domain::annotation_export::ExportEvent::Completed {
                            session: request.session,
                            request: request.request,
                            result: Err(lexift_core::Error::new("Annotation export unavailable")),
                        },
                    ));
                }
            }
            AppCommand::Ocr(command) => {
                if let Some(ocr) = &self.ocr {
                    ocr.execute(self, command);
                } else if command != lexift_core::domain::ocr::OcrCommand::Cancel {
                    let ocr = self
                        .state
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .ocr
                        .clone();
                    if matches!(command, lexift_core::domain::ocr::OcrCommand::Check { .. })
                        && ocr.phase == lexift_core::domain::ocr::OcrPhase::Idle
                    {
                        return;
                    }
                    let generation = ocr.generation;
                    self.dispatch(AppEvent::Ocr(lexift_core::domain::ocr::OcrEvent::Failed {
                        generation,
                        error: "Local OCR is unavailable".into(),
                    }));
                }
            }
            AppCommand::ClipboardHistory(command) => {
                if let Some(h) = &self.history {
                    h.execute(self, command);
                }
            }
            AppCommand::CaptureSelection { task_id } => self.capture_selection(task_id),
            AppCommand::CaptureToolbarSelection {
                start,
                generation,
                anchor,
                target,
            } => self.capture_toolbar_selection(generation, anchor, target, start),
            AppCommand::CopyToolbarText { text } => {
                if let Some(clipboard) = self.clipboard.clone() {
                    self.runtime.spawn(async move {
                        let result =
                            tokio::task::spawn_blocking(move || clipboard.write_text(&text)).await;
                        if !matches!(result, Ok(Ok(()))) {
                            tracing::warn!("selection toolbar could not copy text");
                        }
                    });
                }
            }
            AppCommand::Translate { task_id, request } => self.translate(task_id, request),
            AppCommand::TranslatePopup {
                session_id,
                task_id,
                request,
            } => self.translate_popup(session_id, task_id, request),
            AppCommand::ShowPopup { session_id, anchor } => self.show_popup(session_id, anchor),
            AppCommand::HidePopup { session_id } => self.ui.hide_popup(session_id),
            AppCommand::CopyPopupText {
                session_id,
                source,
                request,
                text,
            } => self.copy_popup_text(session_id, source, request, text),
            AppCommand::SpeakPopupText {
                session_id,
                source,
                text,
                language,
            } => {
                if let Some(speech) = &self.speech {
                    if let Err(error) = speech.speak(SpeechRequest {
                        session_id,
                        source,
                        text,
                        language,
                    }) {
                        self.dispatch(AppEvent::PopupSpeechStateChanged {
                            session_id,
                            source,
                            speaking: false,
                            error: Some(error.to_string()),
                        });
                    }
                } else {
                    self.dispatch(AppEvent::PopupSpeechStateChanged {
                        session_id,
                        source,
                        speaking: false,
                        error: Some("Speech is unavailable".into()),
                    });
                }
            }
            AppCommand::StopPopupSpeech { session_id } => {
                if let Some(speech) = &self.speech {
                    let _ = speech.stop(session_id);
                }
            }
            AppCommand::ShowMainWindow => self.ui.show_main_window(),
            AppCommand::ShowSettingsWindow => {
                let settings = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .settings
                    .clone();
                self.ui.show_settings_window(settings);
            }
            AppCommand::HideSettingsWindow => self.ui.hide_settings_window(),
            AppCommand::ShowSettingsFeedback { feedback } => {
                self.ui.show_settings_feedback(feedback)
            }
            AppCommand::PersistSettings { settings, change } => {
                self.persist_settings(settings, change)
            }
            AppCommand::ApplyRuntimeConfig {
                settings,
                previous_settings,
                config,
                change,
            } => self.apply_runtime_config(settings, *previous_settings, *config, change),
            AppCommand::PersistCredential {
                credential_id,
                secret,
            } => self.persist_credential(credential_id, secret),
            AppCommand::RemoveCredential { credential_id } => self.remove_credential(credential_id),
            AppCommand::AccessCredential {
                credential_id,
                purpose,
                generation,
            } => self.access_credential(credential_id, purpose, generation),
            AppCommand::AccessLlmCredential {
                connection,
                purpose,
                generation,
            } => self.access_llm_credential(connection, purpose, generation),
            AppCommand::PersistLlmConnection {
                connection,
                headers,
            } => self.persist_llm_connection(connection, headers),
            AppCommand::PersistLlmCredential { provider, secret } => {
                self.persist_llm_credential(provider, secret)
            }
            AppCommand::ClearCredentialDraft => self.ui.clear_credential_draft(),
            AppCommand::Exit => {
                self.text_pins.clear();
                if let Some(ocr) = &self.ocr {
                    ocr.shutdown();
                }
                let history = self.history.clone();
                let screenshot = self.screenshot.clone();
                let ui = self.ui.clone();
                self.runtime.spawn(async move {
                    if let Some(screenshot) = screenshot {
                        screenshot.wait_for_recording_shutdown().await;
                    }
                    if let Some(history) = history {
                        let _ = tokio::task::spawn_blocking(move || history.shutdown()).await;
                    }
                    ui.quit();
                });
            }
        }
    }

    fn access_credential(
        self: &Arc<Self>,
        credential_id: String,
        purpose: CredentialAccessPurpose,
        generation: u64,
    ) {
        let Some(store) = self.credential_store.clone() else {
            self.dispatch(AppEvent::CredentialAccessFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let clipboard = self.clipboard.clone();
        let view = self.ui.clone();
        let controller = Arc::clone(self);
        self.runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let secret = store
                    .get(&credential_id)
                    .map_err(credential_error_message)?
                    .ok_or_else(|| "Stored DeepL API key is missing".to_owned())?;
                let secret = CredentialSecret::new(secret);
                if purpose == CredentialAccessPurpose::Copy {
                    if !view.credential_access_is_current(generation) {
                        return Ok(None);
                    }
                    let clipboard =
                        clipboard.ok_or_else(|| "System clipboard is unavailable".to_owned())?;
                    clipboard
                        .write_sensitive_text(secret.expose())
                        .map_err(|error| format!("Could not copy DeepL API key: {error}"))?;
                    Ok(None)
                } else {
                    Ok(Some(secret))
                }
            })
            .await;
            if !controller.ui.credential_access_is_current(generation) {
                controller.dispatch(AppEvent::CredentialAccessCancelled);
                return;
            }
            match result {
                Ok(Ok(Some(secret))) => {
                    controller
                        .ui
                        .present_credential_secret(purpose, generation, secret);
                    controller.dispatch(AppEvent::CredentialAccessSucceeded {
                        purpose,
                        generation,
                    });
                }
                Ok(Ok(None)) => {
                    controller.dispatch(AppEvent::CredentialAccessSucceeded {
                        purpose,
                        generation,
                    });
                }
                Ok(Err(error)) => controller.dispatch(AppEvent::CredentialAccessFailed { error }),
                Err(_) => controller.dispatch(AppEvent::CredentialAccessFailed {
                    error: "Credential worker failed".into(),
                }),
            }
        });
    }

    fn access_llm_credential(
        self: &Arc<Self>,
        connection: lexift_core::domain::llm::LlmConnection,
        purpose: CredentialAccessPurpose,
        generation: u64,
    ) {
        let Some(store) = self.credential_store.clone() else {
            self.dispatch(AppEvent::CredentialAccessFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let clipboard = self.clipboard.clone();
        let view = self.ui.clone();
        let controller = self.clone();
        self.runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let secret = crate::llm_credentials::resolve(store.as_ref(), &connection)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "API key is not configured".to_owned())?;
                if purpose == CredentialAccessPurpose::Copy {
                    if !view.credential_access_is_current(generation) {
                        return Ok(None);
                    }
                    clipboard
                        .ok_or_else(|| "System clipboard is unavailable".to_owned())?
                        .write_sensitive_text(&secret)
                        .map_err(|_| "Could not copy API key".to_owned())?;
                    Ok(None)
                } else {
                    Ok(Some(CredentialSecret::new(secret)))
                }
            })
            .await;
            if !controller.ui.credential_access_is_current(generation) {
                controller.dispatch(AppEvent::CredentialAccessCancelled);
                return;
            }
            match result {
                Ok(Ok(secret)) => {
                    if let Some(secret) = secret {
                        controller
                            .ui
                            .present_credential_secret(purpose, generation, secret);
                    }
                    controller.dispatch(AppEvent::CredentialAccessSucceeded {
                        purpose,
                        generation,
                    });
                }
                Ok(Err(error)) => controller.dispatch(AppEvent::CredentialAccessFailed { error }),
                Err(_) => controller.dispatch(AppEvent::CredentialAccessFailed {
                    error: "Credential worker failed".into(),
                }),
            }
        });
    }
    fn persist_llm_connection(
        self: &Arc<Self>,
        connection: lexift_core::domain::llm::LlmConnection,
        headers: Vec<lexift_core::ports::llm::LlmHeaderUpdate>,
    ) {
        let Some(store) = self.credential_store.clone() else {
            self.dispatch(AppEvent::LlmConnectionApplyFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let controller = self.clone();
        self.runtime.spawn(async move {
            controller.wait_for_settings_idle().await;
            let settings = controller
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .settings
                .clone();
            let settings_store = controller.settings_store.clone();
            let result = tokio::task::spawn_blocking(move || {
                crate::llm_credentials::save_connection(
                    store.as_ref(),
                    settings_store.as_ref(),
                    settings,
                    connection,
                    headers,
                )
            })
            .await;
            match result {
                Ok(Ok(config)) => {
                    if let Some(runtime) = controller.runtime_manager.as_ref() {
                        let mut current = controller
                            .state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .settings
                            .runtime_config();
                        current.llm = config.clone();
                        let _ = runtime
                            .apply(lexift_core::domain::settings::SettingsField::Llm, current);
                    }
                    controller.dispatch(AppEvent::LlmConnectionApplied { config });
                }
                Ok(Err(error)) => controller.dispatch(AppEvent::LlmConnectionApplyFailed {
                    error: error.to_string(),
                }),
                Err(_) => controller.dispatch(AppEvent::LlmConnectionApplyFailed {
                    error: "Credential worker failed".into(),
                }),
            }
        });
    }

    fn persist_llm_credential(
        self: &Arc<Self>,
        provider: lexift_core::domain::llm::LlmProvider,
        secret: Option<CredentialSecret>,
    ) {
        let Some(store) = self.credential_store.clone() else {
            self.dispatch(AppEvent::CredentialSaveFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let controller = self.clone();
        self.runtime.spawn(async move {
            controller.wait_for_settings_idle().await;
            let removed = secret.is_none();
            let mut settings = controller
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .settings
                .clone();
            let mut connection = settings.llm.connection(provider);
            let id = connection
                .credential_id
                .clone()
                .unwrap_or_else(|| format!("llm-{}-primary", provider.id()));
            connection.credential_id = secret.as_ref().map(|_| id.clone());
            settings.llm.connections.retain(|c| c.provider != provider);
            settings.llm.connections.push(connection);
            let config = settings.llm.clone();
            let settings_store = controller.settings_store.clone();
            let result = tokio::task::spawn_blocking(move || {
                let previous = store.get(&id).map_err(credential_error_message)?;
                if let Some(secret) = secret {
                    store
                        .set(&id, secret.expose().trim())
                        .map_err(credential_error_message)?;
                } else {
                    store.delete(&id).map_err(credential_error_message)?;
                }
                if let Err(error) = settings_store.save(&settings) {
                    restore_credential(store.as_ref(), &id, previous.as_deref());
                    return Err(error.to_string());
                }
                Ok(())
            })
            .await;
            match result {
                Ok(Ok(())) => {
                    if let Some(runtime) = controller.runtime_manager.as_ref() {
                        let _ = runtime.apply(lexift_core::domain::settings::SettingsField::Llm, {
                            let mut current = controller
                                .state
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .settings
                                .runtime_config();
                            current.llm = config.clone();
                            current
                        });
                    }
                    controller.dispatch(AppEvent::LlmCredentialChanged { config, removed });
                }
                Ok(Err(error)) => controller.dispatch(AppEvent::CredentialSaveFailed { error }),
                Err(_) => controller.dispatch(AppEvent::CredentialSaveFailed {
                    error: "Credential worker failed".into(),
                }),
            }
        });
    }

    fn persist_credential(self: &Arc<Self>, credential_id: String, secret: CredentialSecret) {
        let Some(store) = self.credential_store.clone() else {
            self.dispatch(AppEvent::CredentialSaveFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let Some(reference) = self.credential_reference.clone() else {
            self.dispatch(AppEvent::CredentialSaveFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let settings_store = Arc::clone(&self.settings_store);
        let controller = Arc::clone(self);
        self.runtime.spawn(async move {
            controller.wait_for_settings_idle().await;
            let mut settings = controller
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .settings
                .clone();
            settings.deepl_credential_id = Some(credential_id.clone());
            let id_for_worker = credential_id.clone();
            let result = tokio::task::spawn_blocking(move || {
                let previous = store
                    .get(&id_for_worker)
                    .map_err(credential_error_message)?;
                store
                    .set(&id_for_worker, secret.expose())
                    .map_err(credential_error_message)?;
                if let Err(error) = settings_store.save(&settings) {
                    restore_credential(store.as_ref(), &id_for_worker, previous.as_deref());
                    return Err(format!("Could not save credential reference: {error}"));
                }
                Ok(())
            })
            .await;
            match result {
                Ok(Ok(())) => {
                    *reference
                        .write()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) =
                        Some(credential_id.clone());
                    controller.dispatch(AppEvent::CredentialSaved { credential_id });
                }
                Ok(Err(error)) => controller.dispatch(AppEvent::CredentialSaveFailed { error }),
                Err(_) => controller.dispatch(AppEvent::CredentialSaveFailed {
                    error: "Credential worker failed".into(),
                }),
            }
        });
    }

    fn remove_credential(self: &Arc<Self>, credential_id: String) {
        let Some(store) = self.credential_store.clone() else {
            self.dispatch(AppEvent::CredentialRemoveFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let Some(reference) = self.credential_reference.clone() else {
            self.dispatch(AppEvent::CredentialRemoveFailed {
                error: "Secure credential storage is unavailable".into(),
            });
            return;
        };
        let settings_store = Arc::clone(&self.settings_store);
        let controller = Arc::clone(self);
        self.runtime.spawn(async move {
            controller.wait_for_settings_idle().await;
            let mut settings = controller
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .settings
                .clone();
            settings.deepl_credential_id = None;
            let id_for_worker = credential_id;
            let result = tokio::task::spawn_blocking(move || {
                let previous = store
                    .get(&id_for_worker)
                    .map_err(credential_error_message)?;
                if previous.is_some() {
                    store
                        .delete(&id_for_worker)
                        .map_err(credential_error_message)?;
                }
                if let Err(error) = settings_store.save(&settings) {
                    restore_credential(store.as_ref(), &id_for_worker, previous.as_deref());
                    return Err(format!("Could not remove credential reference: {error}"));
                }
                Ok(())
            })
            .await;
            match result {
                Ok(Ok(())) => {
                    *reference
                        .write()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
                    controller.dispatch(AppEvent::CredentialRemoved);
                }
                Ok(Err(error)) => controller.dispatch(AppEvent::CredentialRemoveFailed { error }),
                Err(_) => controller.dispatch(AppEvent::CredentialRemoveFailed {
                    error: "Credential worker failed".into(),
                }),
            }
        });
    }

    fn persist_settings(self: &Arc<Self>, settings: Settings, change: SettingsChange) {
        let store = Arc::clone(&self.settings_store);
        let controller = Arc::clone(self);
        self.runtime.spawn(async move {
            let settings_to_save = settings.clone();
            let result = tokio::task::spawn_blocking(move || store.save(&settings_to_save)).await;
            match result {
                Ok(Ok(())) => controller.dispatch(AppEvent::RuntimeConfigChanged {
                    config: settings.runtime_config(),
                    settings,
                    change,
                }),
                Ok(Err(error)) => controller.dispatch(AppEvent::SettingsSaveFailed {
                    change,
                    error: error.to_string(),
                }),
                Err(error) => controller.dispatch(AppEvent::SettingsSaveFailed {
                    change,
                    error: format!("Settings worker failed: {error}"),
                }),
            }
        });
    }

    pub(crate) async fn wait_for_quick_save_settings(&self) {
        loop {
            let notified = self.state_changed.notified();
            let busy = {
                let state = self.state.lock().unwrap();
                state.settings_saving || state.credential_busy
            };
            if !busy {
                return;
            }
            notified.await;
        }
    }

    async fn wait_for_settings_idle(&self) {
        loop {
            let notified = self.state_changed.notified();
            if !self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .settings_saving
            {
                return;
            }
            notified.await;
        }
    }

    fn apply_runtime_config(
        self: &Arc<Self>,
        settings: Settings,
        previous_settings: Settings,
        config: RuntimeConfig,
        change: SettingsChange,
    ) {
        let manager = self.runtime_manager.clone();
        let store = Arc::clone(&self.settings_store);
        let controller = Arc::clone(self);
        let field = change.field();
        self.runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                if let Some(manager) = manager {
                    manager.apply(field, config.clone())?;
                }
                Ok::<_, lexift_core::Error>(config)
            })
            .await;
            if let Some(manager) = &controller.runtime_manager {
                controller.dispatch(AppEvent::HotkeyRegistrationsChanged(
                    manager.hotkey_registrations(),
                ));
            }
            match result {
                Ok(Ok(config)) => {
                    if field == lexift_core::domain::settings::SettingsField::AnnotationHotkey {
                        controller
                            .ui
                            .set_annotation_hotkey_status("Registered".into());
                    }
                    controller.dispatch(AppEvent::RuntimeConfigUpdated {
                        settings,
                        config,
                        change,
                    });
                }
                Ok(Err(error)) => {
                    let message = error.to_string();
                    let rollback =
                        tokio::task::spawn_blocking(move || store.save(&previous_settings)).await;
                    if !matches!(rollback, Ok(Ok(()))) {
                        tracing::warn!("settings rollback failed after runtime apply error");
                    }
                    controller.dispatch(AppEvent::RuntimeConfigUpdateFailed {
                        change,
                        error: message,
                    });
                }
                Err(error) => {
                    let rollback =
                        tokio::task::spawn_blocking(move || store.save(&previous_settings)).await;
                    if !matches!(rollback, Ok(Ok(()))) {
                        tracing::warn!("settings rollback failed after runtime worker error");
                    }
                    controller.dispatch(AppEvent::RuntimeConfigUpdateFailed {
                        change,
                        error: format!("Runtime configuration worker failed: {error}"),
                    });
                }
            }
        });
    }

    fn show_popup(&self, session_id: PopupSessionId, selection_anchor: Option<Point>) {
        let Some(screen) = &self.screen else {
            self.ui.show_popup(session_id, None, None);
            return;
        };

        let anchor = selection_anchor.or_else(|| match screen.cursor_position() {
            Ok(point) => Some(point),
            Err(error) => {
                tracing::warn!(%error, "popup cursor fallback is unavailable");
                None
            }
        });
        let work_area = anchor.and_then(|point| match screen.work_area_for_point(point) {
            Ok(area) => Some(area),
            Err(error) => {
                tracing::warn!(%error, "popup monitor work area is unavailable");
                None
            }
        });

        self.ui.show_popup(session_id, anchor, work_area);
    }

    fn capture_selection(self: &Arc<Self>, task_id: TranslationTaskId) {
        tracing::debug!(?task_id, "selection capture started");
        let Some(selection) = self.selection.clone() else {
            self.dispatch(AppEvent::SelectionCaptureFailed {
                task_id,
                error: "Selection capability is not available".into(),
            });
            return;
        };
        let controller = Arc::clone(self);
        self.runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || selection.selected_text()).await;
            match result {
                Ok(Ok(Some(selection))) => {
                    controller.dispatch(AppEvent::SelectionCaptured { task_id, selection });
                }
                Ok(Ok(None)) => controller.dispatch(AppEvent::SelectionCaptureEmpty { task_id }),
                Ok(Err(error)) => {
                    controller.dispatch(AppEvent::SelectionCaptureFailed {
                        task_id,
                        error: error.to_string(),
                    });
                }
                Err(error) => controller.dispatch(AppEvent::SelectionCaptureFailed {
                    task_id,
                    error: format!("Selection worker failed: {error}"),
                }),
            }
        });
    }

    fn capture_toolbar_selection(
        self: &Arc<Self>,
        generation: u64,
        anchor: Point,
        target: Option<lexift_core::domain::selection::SelectionTarget>,
        start: Point,
    ) {
        let Some(selection) = self.selection.clone() else {
            return;
        };
        let controller = Arc::clone(self);
        self.runtime.spawn(async move {
            // The target control receives mouse-up after our low-level hook returns.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            let result = tokio::task::spawn_blocking(move || match target {
                Some(target) => selection.selected_text_passive_for(target),
                None => Ok(None),
            })
            .await;
            match result {
                Ok(Ok(Some(mut selection))) => {
                    selection.anchor = Some(anchor);
                    selection.gesture_start = Some(start);
                    controller.dispatch(AppEvent::SelectionToolbarCaptured {
                        generation,
                        selection,
                    });
                }
                _ => controller.dispatch(AppEvent::SelectionToolbarCaptureEmpty { generation }),
            }
        });
    }

    /// Coalesce ordered fragments independently for each translation task.
    fn translation_progress(
        self: &Arc<Self>,
        task_id: TranslationTaskId,
        session: Option<PopupSessionId>,
    ) -> lexift_core::ports::translator::TranslationProgress {
        let controller = Arc::downgrade(self);
        let pending = Mutex::new((
            String::new(),
            std::time::Instant::now() - std::time::Duration::from_millis(33),
        ));
        Arc::new(move |text| {
            let chunk = {
                let mut pending = pending.lock().unwrap_or_else(|p| p.into_inner());
                pending.0.push_str(&text);
                if pending.1.elapsed() < std::time::Duration::from_millis(33) {
                    return;
                }
                pending.1 = std::time::Instant::now();
                std::mem::take(&mut pending.0)
            };
            if let Some(controller) = controller.upgrade() {
                controller.dispatch(if let Some(session_id) = session {
                    AppEvent::PopupTranslationProgress {
                        session_id,
                        task_id,
                        text: chunk,
                    }
                } else {
                    AppEvent::TranslationProgress {
                        task_id,
                        text: chunk,
                    }
                });
            }
        })
    }
    fn register_translation(&self, task_id: TranslationTaskId, task: tokio::task::JoinHandle<()>) {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let current = state.current_translation_task == Some(task_id)
            || state
                .popup_sessions
                .iter()
                .any(|s| s.current_translation_task == Some(task_id));
        if current {
            self.translation_tasks
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(task_id.value(), task.abort_handle());
        } else {
            task.abort();
        }
    }

    fn translate(
        self: &Arc<Self>,
        task_id: TranslationTaskId,
        request: lexift_core::domain::translation::TranslateRequest,
    ) {
        tracing::debug!(?task_id, "translation request started");
        self.dispatch(AppEvent::TranslationStarted { task_id });
        let controller = Arc::clone(self);
        let translator = self.runtime_manager.as_ref().map_or_else(
            || Arc::clone(&self.translator),
            |manager| manager.translation_snapshot(),
        );
        let progress = self.translation_progress(task_id, None);
        let task = self.runtime.spawn(async move {
            match translator.translate_with_progress(request, progress).await {
                Ok(result) => {
                    tracing::debug!(?task_id, "translation request finished");
                    controller.dispatch(AppEvent::TranslationFinished { task_id, result });
                }
                Err(error) => {
                    controller.dispatch(AppEvent::TranslationFailed {
                        task_id,
                        error: error.to_string(),
                    });
                }
            }
        });
        self.register_translation(task_id, task);
    }

    fn translate_popup(
        self: &Arc<Self>,
        session_id: PopupSessionId,
        task_id: TranslationTaskId,
        request: lexift_core::domain::translation::TranslateRequest,
    ) {
        self.dispatch(AppEvent::PopupTranslationStarted {
            session_id,
            task_id,
        });
        let controller = Arc::clone(self);
        let translator = self.runtime_manager.as_ref().map_or_else(
            || Arc::clone(&self.translator),
            |manager| manager.translation_snapshot(),
        );
        let progress = self.translation_progress(task_id, Some(session_id));
        let task = self.runtime.spawn(async move {
            match translator.translate_with_progress(request, progress).await {
                Ok(result) => controller.dispatch(AppEvent::PopupTranslationFinished {
                    session_id,
                    task_id,
                    result,
                }),
                Err(error) => controller.dispatch(AppEvent::PopupTranslationFailed {
                    session_id,
                    task_id,
                    error: error.to_string(),
                }),
            }
        });
        self.register_translation(task_id, task);
    }

    pub(crate) fn copy_history_entry(
        self: &Arc<Self>,
        session: u64,
        request: u64,
        entry: lexift_core::domain::clipboard_history::HistoryEntry,
    ) {
        let controller = self.clone();
        let clipboard = self.clipboard.clone();
        self.runtime.spawn_blocking(move || {
            let current = {
                let state = controller.state.lock().unwrap_or_else(|p| p.into_inner());
                state.clipboard_history.session.as_ref().is_some_and(|s| {
                    s.id == session
                        && s.copy
                            .get(&entry.id)
                            .is_some_and(|c| c.pending && c.request == request)
                }) && state
                    .clipboard_history
                    .entries
                    .iter()
                    .any(|e| e.id == entry.id)
            };
            if !current {
                return;
            }
            let success = clipboard.is_some_and(|c| c.write_text(&entry.text).is_ok());
            controller.dispatch(AppEvent::ClipboardHistory(
                lexift_core::domain::clipboard_history::HistoryEvent::CopyFinished {
                    session,
                    entry: entry.id,
                    request,
                    success,
                },
            ));
        });
    }
    fn copy_popup_text(
        self: &Arc<Self>,
        session_id: PopupSessionId,
        source: bool,
        request: u64,
        text: String,
    ) {
        let Some(clipboard) = self.clipboard.clone() else {
            self.dispatch(AppEvent::PopupCopyFinished {
                session_id,
                source,
                request,
                text,
                error: Some("System clipboard is unavailable".into()),
            });
            return;
        };
        let controller = Arc::clone(self);
        self.runtime.spawn(async move {
            let copied = text.clone();
            let result = tokio::task::spawn_blocking(move || clipboard.write_text(&copied)).await;
            let error = match result {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(format!("Could not copy text: {error}")),
                Err(error) => Some(format!("Clipboard worker failed: {error}")),
            };
            controller.dispatch(AppEvent::PopupCopyFinished {
                session_id,
                source,
                request,
                text,
                error,
            });
        });
    }
}

fn event_name(event: &AppEvent) -> &'static str {
    match event {
        AppEvent::ImageImport(_) => "image-import",
        AppEvent::EditorOcr(_) => "editor-ocr",
        AppEvent::ImageHistory(_) => "image-history",
        AppEvent::ClipboardHistory(_) => "clipboard_history",
        AppEvent::PinnedImage(_) => "pinned-image",
        AppEvent::TextPin(_) => "text-pin",
        AppEvent::PinManager(_) => "pin-manager",
        AppEvent::Screenshot(_) => "screenshot",
        AppEvent::AnnotationExport(_) => "annotation_export",
        AppEvent::Ocr(_) => "ocr",
        AppEvent::Started => "started",
        AppEvent::HotkeyRegistrationsChanged(_) => "hotkey_registrations_changed",
        AppEvent::SelectionTranslationRequested => "selection_translation_requested",
        AppEvent::SelectionInteractionStarted => "selection_interaction_started",
        AppEvent::SelectionGestureCompleted { .. } => "selection_gesture_completed",
        AppEvent::SelectionToolbarCaptured { .. } => "selection_toolbar_captured",
        AppEvent::SelectionToolbarCaptureEmpty { .. } => "selection_toolbar_capture_empty",
        AppEvent::SelectionToolbarTranslateRequested => "selection_toolbar_translate_requested",
        AppEvent::SelectionToolbarCopyRequested => "selection_toolbar_copy_requested",
        AppEvent::SelectionToolbarDismissRequested => "selection_toolbar_dismiss_requested",
        AppEvent::MainWindowClosed => "main_window_closed",
        AppEvent::InputTranslationRequested { .. } => "input_translation_requested",
        AppEvent::SelectionCaptured { .. } => "selection_captured",
        AppEvent::SelectionCaptureEmpty { .. } => "selection_capture_empty",
        AppEvent::SelectionCaptureFailed { .. } => "selection_capture_failed",
        AppEvent::TranslationStarted { .. } => "translation_started",
        AppEvent::TranslationProgress { .. } => "translation_progress",
        AppEvent::TranslationFinished { .. } => "translation_finished",
        AppEvent::TranslationFailed { .. } => "translation_failed",
        AppEvent::PopupTranslationRequested { .. } => "popup_translation_requested",
        AppEvent::PopupTranslationStarted { .. } => "popup_translation_started",
        AppEvent::PopupTranslationProgress { .. } => "popup_translation_progress",
        AppEvent::PopupTranslationFinished { .. } => "popup_translation_finished",
        AppEvent::PopupTranslationFailed { .. } => "popup_translation_failed",
        AppEvent::PopupPinChanged { .. } => "popup_pin_changed",
        AppEvent::PopupClosed { .. } => "popup_closed",
        AppEvent::PopupCopyRequested { .. } => "popup_copy_requested",
        AppEvent::PopupCopyFeedbackCleared { .. } => "popup_copy_feedback_cleared",
        AppEvent::PopupCopyFinished { .. } => "popup_copy_finished",
        AppEvent::PopupFeedbackCleared { .. } => "popup_feedback_cleared",
        AppEvent::PopupSpeechRequested { .. } => "popup_speech_requested",
        AppEvent::PopupSpeechStateChanged { .. } => "popup_speech_state_changed",
        AppEvent::MainWindowRequested => "main_window_requested",
        AppEvent::SettingsWindowRequested => "settings_window_requested",
        AppEvent::SettingsChangeRequested { .. } => "settings_change_requested",
        AppEvent::RuntimeConfigChanged { .. } => "runtime_config_changed",
        AppEvent::RuntimeConfigUpdated { .. } => "runtime_config_updated",
        AppEvent::RuntimeConfigUpdateFailed { .. } => "runtime_config_update_failed",
        AppEvent::SettingsSaveFailed { .. } => "settings_save_failed",
        AppEvent::LlmCredentialAccessRequested { .. } => "llm_credential_access_requested",
        AppEvent::LlmConnectionApplyRequested { .. } => "llm_connection_apply_requested",
        AppEvent::LlmConnectionApplied { .. } => "llm_connection_applied",
        AppEvent::LlmConnectionApplyFailed { .. } => "llm_connection_apply_failed",
        AppEvent::LlmCredentialChangeRequested { .. } => "llm_credential_change_requested",
        AppEvent::LlmCredentialChanged { .. } => "llm_credential_changed",
        AppEvent::CredentialSaveRequested { .. } => "credential_save_requested",
        AppEvent::CredentialSaved { .. } => "credential_saved",
        AppEvent::CredentialSaveFailed { .. } => "credential_save_failed",
        AppEvent::CredentialRemoveRequested => "credential_remove_requested",
        AppEvent::CredentialRemoved => "credential_removed",
        AppEvent::CredentialRemoveFailed { .. } => "credential_remove_failed",
        AppEvent::CredentialAccessRequested { purpose, .. } => match purpose {
            CredentialAccessPurpose::Reveal => "credential_reveal_requested",
            CredentialAccessPurpose::Edit => "credential_edit_requested",
            CredentialAccessPurpose::Copy => "credential_copy_requested",
        },
        AppEvent::CredentialAccessCancelled => "credential_access_cancelled",
        AppEvent::CredentialAccessSucceeded { purpose, .. } => match purpose {
            CredentialAccessPurpose::Reveal => "credential_reveal_succeeded",
            CredentialAccessPurpose::Edit => "credential_edit_succeeded",
            CredentialAccessPurpose::Copy => "credential_copy_succeeded",
        },
        AppEvent::CredentialAccessFailed { .. } => "credential_access_failed",
        AppEvent::ExitRequested => "exit_requested",
    }
}

fn credential_error_message(error: CredentialError) -> String {
    match error.kind() {
        CredentialErrorKind::Missing => "Credential does not exist",
        CredentialErrorKind::PermissionDenied => "Credential access was denied",
        CredentialErrorKind::PlatformFailure => "Secure credential storage is unavailable",
        CredentialErrorKind::InvalidFormat => "Credential value is invalid",
    }
    .into()
}

fn restore_credential(store: &dyn CredentialStore, id: &str, previous: Option<&str>) {
    let result = match previous {
        Some(secret) => store.set(id, secret),
        None => match store.delete(id) {
            Err(error) if error.kind() == CredentialErrorKind::Missing => Ok(()),
            result => result,
        },
    };
    if let Err(error) = result {
        tracing::warn!(kind = ?error.kind(), "credential rollback failed");
    }
}

fn tray_event(action: TrayAction) -> AppEvent {
    match action {
        TrayAction::OpenMainWindow => AppEvent::MainWindowRequested,
        TrayAction::OpenSettings => AppEvent::SettingsWindowRequested,
        TrayAction::Quit => AppEvent::ExitRequested,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        thread,
        time::{Duration, Instant},
    };

    use lexift_core::{
        TranslationPhase,
        domain::{
            runtime_config::{HotkeyConfig, RuntimeConfig},
            translation::{TranslateRequest, TranslateResult},
        },
        ports::{
            hotkey::{HotkeyHandler, HotkeyPort},
            translator::TranslationFuture,
        },
    };
    use tokio::runtime::Builder;

    use super::*;

    type TextPinViewCommand = (lexift_core::domain::text_pin::Command, Option<Arc<str>>);

    #[derive(Default)]
    struct RecordingView {
        states: Mutex<Vec<AppState>>,
        text_pin_commands: Mutex<Vec<TextPinViewCommand>>,
        popup_shown: AtomicBool,
        main_window_shown: AtomicBool,
        popup_context: Mutex<Option<(Option<Point>, Option<Rect>)>>,
        settings_window_shown: AtomicBool,
        settings_window_hidden: AtomicBool,
        shown_settings: Mutex<Option<Settings>>,
        credential_draft_cleared: AtomicBool,
        presented_secret: Mutex<Option<(CredentialAccessPurpose, u64, String)>>,
        settings_feedback: Mutex<Vec<SettingsFeedback>>,
        quit_calls: AtomicUsize,
    }

    impl ViewPort for RecordingView {
        fn text_pin(
            &self,
            command: lexift_core::domain::text_pin::Command,
            text: Option<Arc<str>>,
        ) {
            self.text_pin_commands.lock().unwrap().push((command, text));
        }

        fn update(&self, state: AppState) {
            self.states
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(state);
        }

        fn show_popup(
            &self,
            _session_id: PopupSessionId,
            anchor: Option<Point>,
            work_area: Option<Rect>,
        ) {
            *self
                .popup_context
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((anchor, work_area));
            self.popup_shown.store(true, Ordering::SeqCst);
        }

        fn hide_popup(&self, _session_id: PopupSessionId) {}

        fn show_main_window(&self) {
            self.main_window_shown.store(true, Ordering::SeqCst);
        }

        fn show_settings_window(&self, settings: Settings) {
            *self
                .shown_settings
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(settings);
            self.settings_window_shown.store(true, Ordering::SeqCst);
        }

        fn hide_settings_window(&self) {
            self.settings_window_hidden.store(true, Ordering::SeqCst);
        }

        fn clear_credential_draft(&self) {
            self.credential_draft_cleared.store(true, Ordering::SeqCst);
        }

        fn present_credential_secret(
            &self,
            purpose: CredentialAccessPurpose,
            generation: u64,
            secret: CredentialSecret,
        ) {
            *self.presented_secret.lock().unwrap() =
                Some((purpose, generation, secret.into_inner()));
        }

        fn show_settings_feedback(&self, feedback: SettingsFeedback) {
            self.settings_feedback.lock().unwrap().push(feedback);
        }

        fn quit(&self) {
            self.quit_calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    struct ReorderingTranslator;

    #[test]
    fn repeated_exit_and_late_events_do_not_restart_shutdown() {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::new(Mutex::new(AppState::default())),
            None,
            None,
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));
        let retained_hotkey = controller.translate_hotkey_handler();
        controller.dispatch(AppEvent::ExitRequested);
        controller.dispatch(AppEvent::ExitRequested);
        controller.dispatch(AppEvent::Started);
        runtime.block_on(async {
            tokio::task::yield_now().await;
        });
        assert_eq!(view.states.lock().unwrap().len(), 1);
        assert_eq!(view.quit_calls.load(Ordering::Relaxed), 1);
        let owner = Arc::downgrade(&controller);
        drop(controller);
        assert!(owner.upgrade().is_none());
        retained_hotkey();
    }

    #[derive(Default)]
    struct RecordingSettingsStore {
        saved: Mutex<Vec<Settings>>,
        failure: Option<String>,
        save_thread: Mutex<Option<thread::ThreadId>>,
    }

    impl SettingsStore for RecordingSettingsStore {
        fn load(&self) -> lexift_core::Result<Settings> {
            Ok(Settings::default())
        }

        fn save(&self, settings: &Settings) -> lexift_core::Result<()> {
            *self
                .save_thread
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(thread::current().id());
            if let Some(error) = &self.failure {
                return Err(lexift_core::Error::new(error.clone()));
            }
            self.saved
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(settings.clone());
            Ok(())
        }
    }

    #[derive(Default)]
    struct RejectingHotkeyPort {
        active: Mutex<Option<HotkeyConfig>>,
        rejected: Mutex<Option<HotkeyConfig>>,
    }

    impl HotkeyPort for RejectingHotkeyPort {
        fn register_translate_hotkey(
            &self,
            config: HotkeyConfig,
            _handler: HotkeyHandler,
        ) -> lexift_core::Result<()> {
            *self.active.lock().unwrap() = Some(config);
            Ok(())
        }

        fn replace_translate_hotkey(
            &self,
            config: HotkeyConfig,
            _handler: HotkeyHandler,
        ) -> lexift_core::Result<()> {
            if *self.rejected.lock().unwrap() == Some(config) {
                return Err(lexift_core::Error::new("hotkey conflict"));
            }
            *self.active.lock().unwrap() = Some(config);
            Ok(())
        }

        fn unregister_translate_hotkey(&self) -> lexift_core::Result<()> {
            *self.active.lock().unwrap() = None;
            Ok(())
        }
    }

    #[derive(Default)]
    struct RecordingCredentialStore {
        values: Mutex<HashMap<String, String>>,
        fail_get: AtomicBool,
        fail_set: AtomicBool,
        fail_delete: AtomicBool,
    }

    impl CredentialStore for RecordingCredentialStore {
        fn get(
            &self,
            id: &str,
        ) -> lexift_core::ports::credential::CredentialResult<Option<String>> {
            if self.fail_get.load(Ordering::SeqCst) {
                return Err(CredentialError::new(
                    CredentialErrorKind::PermissionDenied,
                    "fixture get failure",
                ));
            }
            Ok(self
                .values
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(id)
                .cloned())
        }

        fn set(
            &self,
            id: &str,
            secret: &str,
        ) -> lexift_core::ports::credential::CredentialResult<()> {
            if self.fail_set.load(Ordering::SeqCst) {
                return Err(CredentialError::new(
                    CredentialErrorKind::PlatformFailure,
                    "fixture set failure",
                ));
            }
            self.values
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(id.into(), secret.into());
            Ok(())
        }

        fn delete(&self, id: &str) -> lexift_core::ports::credential::CredentialResult<()> {
            if self.fail_delete.load(Ordering::SeqCst) {
                return Err(CredentialError::new(
                    CredentialErrorKind::PermissionDenied,
                    "fixture delete failure",
                ));
            }
            self.values
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(id);
            Ok(())
        }
    }

    #[derive(Default)]
    struct RecordingClipboard {
        text: Mutex<Option<String>>,
        fail_write: AtomicBool,
    }

    impl ClipboardPort for RecordingClipboard {
        fn read_text(&self) -> lexift_core::Result<Option<String>> {
            Ok(self.text.lock().unwrap().clone())
        }

        fn write_text(&self, text: &str) -> lexift_core::Result<()> {
            if self.fail_write.load(Ordering::SeqCst) {
                return Err(lexift_core::Error::new("fixture clipboard failure"));
            }
            *self.text.lock().unwrap() = Some(text.into());
            Ok(())
        }
    }

    #[test]
    fn text_pin_reads_once_and_copies_only_through_the_sensitive_port() {
        use lexift_core::domain::text_pin::{Command, Event};

        #[derive(Default)]
        struct Clipboard {
            writes: Mutex<Vec<String>>,
            reads: AtomicUsize,
            fail: AtomicBool,
        }
        const BODY: &str = "  字😀\r\nnotes\n ";
        impl ClipboardPort for Clipboard {
            fn read_text(&self) -> lexift_core::Result<Option<String>> {
                self.reads.fetch_add(1, Ordering::SeqCst);
                Ok(Some(BODY.into()))
            }
            fn write_text(&self, _: &str) -> lexift_core::Result<()> {
                panic!("plaintext copy would enter clipboard history")
            }
            fn write_sensitive_text(&self, text: &str) -> lexift_core::Result<()> {
                if self.fail.load(Ordering::SeqCst) {
                    return Err(lexift_core::Error::new("clipboard busy"));
                }
                self.writes.lock().unwrap().push(text.into());
                Ok(())
            }
        }

        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let clipboard = Arc::new(Clipboard::default());
        let mut controller = AppController::new(
            runtime.handle().clone(),
            state.clone(),
            None,
            None,
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        );
        controller.clipboard = Some(clipboard.clone());
        let controller = Arc::new(controller);
        let dispatch = |event| controller.dispatch(AppEvent::TextPin(event));
        let wait = |condition: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !condition() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
        };
        dispatch(Event::Requested(Point::default()));
        wait(&|| !view.text_pin_commands.lock().unwrap().is_empty());
        let id = {
            let commands = view.text_pin_commands.lock().unwrap();
            let [(Command::Present(creation), Some(text))] = commands.as_slice() else {
                panic!("expected prepared clipboard snapshot");
            };
            assert_eq!(text.as_ref(), BODY);
            creation.id
        };
        assert!(clipboard.writes.lock().unwrap().is_empty());
        dispatch(Event::Presented { id, success: true });
        clipboard.fail.store(true, Ordering::SeqCst);
        dispatch(Event::Copy {
            id,
            selection: Some((9, 2)),
        });
        wait(&|| view.text_pin_commands.lock().unwrap().len() == 2);
        assert!(clipboard.writes.lock().unwrap().is_empty());
        clipboard.fail.store(false, Ordering::SeqCst);
        dispatch(Event::Copy {
            id,
            selection: Some((9, 2)),
        });
        wait(&|| state.lock().unwrap().text_pins.pins[&id].copy.is_none());
        dispatch(Event::Copy {
            id,
            selection: None,
        });
        wait(&|| state.lock().unwrap().text_pins.pins[&id].copy.is_none());
        assert_eq!(*clipboard.writes.lock().unwrap(), ["字😀", BODY]);
        assert_eq!(clipboard.reads.load(Ordering::SeqCst), 1);
        dispatch(Event::Closed(id));
        dispatch(Event::Copy {
            id,
            selection: None,
        });
        assert!(state.lock().unwrap().text_pins.pins.is_empty());
        assert_eq!(clipboard.writes.lock().unwrap().len(), 2);
    }

    struct CountingSelection {
        calls: AtomicUsize,
    }

    struct EmptySelection;

    struct MockScreen {
        cursor: Point,
        work_area: Rect,
    }

    impl ScreenPort for MockScreen {
        fn cursor_position(&self) -> lexift_core::Result<Point> {
            Ok(self.cursor)
        }

        fn work_area_for_point(&self, _point: Point) -> lexift_core::Result<Rect> {
            Ok(self.work_area)
        }
    }

    struct SequentialSelection(AtomicUsize);

    impl SelectionPort for SequentialSelection {
        fn selected_text(
            &self,
        ) -> lexift_core::Result<Option<lexift_core::domain::selection::Selection>> {
            let text = if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                "old request"
            } else {
                "new request"
            };
            Ok(Some(lexift_core::domain::selection::Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: text.into(),
                anchor: None,
            }))
        }
    }

    #[test]
    fn missing_pin_runtime_completes_policy_failure_without_committing_flags() {
        use lexift_core::domain::pinned_image::{
            Event as PinEvent, State as PinState, interaction::Policy,
        };
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let providers = lexift_translate::ProviderRegistry::with_mock();
        let state = Arc::new(Mutex::new(AppState::default()));
        state
            .lock()
            .unwrap()
            .pinned_images
            .insert(1, PinState::default());
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            state.clone(),
            None,
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));
        controller.dispatch(AppEvent::PinnedImage(PinEvent::InteractionRequested {
            id: 1,
            policy: Policy {
                locked: true,
                passthrough: true,
                ..Policy::default()
            },
        }));
        let s = state.lock().unwrap();
        assert_eq!(s.pinned_images[&1].interaction.applied, Policy::default());
        assert!(s.pinned_images[&1].interaction.pending.is_none());
        assert!(s.pinned_images[&1].interaction.failed.is_some());
        assert!(!view.states.lock().unwrap().is_empty());
        drop(s);
        controller.dispatch(AppEvent::PinnedImage(PinEvent::WindowVisibility(
            lexift_core::domain::pinned_image::visibility::Event::Requested {
                hidden: true,
                anchor: Default::default(),
            },
        )));
        let s = state.lock().unwrap();
        assert!(s.pin_visibility.pending.is_none());
        assert_eq!(s.pin_visibility.notice.unwrap().failed, 1);
        assert!(!s.pinned_images[&1].user_hidden);
    }
    #[test]
    fn pin_ocr_serializes_latest_request_and_crops_confirmed_base_without_rendering() {
        use lexift_core::{
            domain::{
                annotation::Session,
                annotation_export::{ExportRequest, ExportSnapshot},
                ocr::OcrRecognitionStrategy,
                pinned_image as pin,
            },
            ports::{
                annotation_save::{ImageFilePort, ImageSaveRequest, SaveOutcome},
                ocr::{DownloadProgress, OcrPort, OcrResourceStatus, OcrResources},
                screen_capture::{
                    CapturedRegion, ScreenCaptureFrame, ScreenCapturePort, ScreenCaptureRequest,
                },
            },
        };
        struct Capture;
        impl ScreenCapturePort for Capture {
            fn is_available(&self) -> bool {
                false
            }
            fn request(&self, _: ScreenCaptureRequest) -> lexift_core::Result<()> {
                panic!("frozen source only")
            }
            fn latest(&self) -> lexift_core::Result<Option<Arc<ScreenCaptureFrame>>> {
                panic!("frozen source only")
            }
            fn clear(&self) {}
        }
        struct Save;
        impl ImageFilePort for Save {
            fn is_available(&self) -> bool {
                true
            }
            fn save_image(
                &self,
                _: ImageSaveRequest,
                _: Arc<AtomicBool>,
            ) -> lexift_core::Result<SaveOutcome> {
                panic!("OCR never saves pixels")
            }
        }
        struct Ocr {
            started: AtomicUsize,
            release: AtomicBool,
            calls: Mutex<Vec<(u8, Rect)>>,
        }
        impl OcrPort for Ocr {
            fn resources(&self) -> lexift_core::Result<OcrResources> {
                Ok(OcrResources {
                    ready: true,
                    status: OcrResourceStatus::Ready,
                    download_bytes: 0,
                    version: String::new(),
                    installed_bytes: 0,
                    entries: vec![],
                    korean: None,
                })
            }
            fn remove_resources(&self) -> lexift_core::Result<OcrResources> {
                panic!()
            }
            fn download(&self, _: &AtomicBool, _: DownloadProgress) -> lexift_core::Result<()> {
                panic!()
            }
            fn release(&self) {}
            fn recognize(
                &self,
                image: CapturedRegion,
                _: &OcrRecognitionStrategy,
                _: &AtomicBool,
            ) -> lexift_core::Result<String> {
                self.calls
                    .lock()
                    .unwrap()
                    .push((image.pixels[0], image.bounds));
                if self.started.fetch_add(1, Ordering::SeqCst) == 0 {
                    let until = Instant::now() + Duration::from_secs(5);
                    while !self.release.load(Ordering::SeqCst) {
                        assert!(Instant::now() < until);
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                Ok(format!("pin {}", image.pixels[0]))
            }
        }
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let clipboard = Arc::new(RecordingClipboard::default());
        let screenshot = Arc::new(crate::screenshot::ScreenshotRuntime::new(
            || None,
            Arc::new(Save),
            Arc::new(lexift_ui::SoftwareExportRenderer),
            clipboard.clone(),
        ));
        let full = Rect {
            left: -10,
            top: -20,
            right: 10,
            bottom: 0,
        };
        let crop = Rect {
            left: -5,
            top: -10,
            right: 5,
            bottom: -5,
        };
        for id in [1, 2, 3] {
            screenshot.install_test_pin_source(
                id,
                Arc::new(CapturedRegion {
                    bounds: full,
                    pixels: [id as u8, 0, 0, 255].repeat(400),
                }),
            );
            state.lock().unwrap().pinned_images.insert(
                id,
                pin::State {
                    source: Some(full),
                    revision: 5,
                    document: Some(ExportRequest {
                        session: 1,
                        request: 1,
                        snapshot: Arc::new(ExportSnapshot {
                            cursor: None,
                            session: Arc::new(Session::new()),
                            monitor: crop,
                            scale: 1.,
                            monitors: vec![],
                            excluded: vec![],
                            owner: None,
                            name: String::new(),
                            title: String::new(),
                        }),
                    }),
                    ..Default::default()
                },
            );
        }
        let port = Arc::new(Ocr {
            started: AtomicUsize::new(0),
            release: AtomicBool::new(false),
            calls: Mutex::new(vec![]),
        });
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                state.clone(),
                None,
                None,
                Arc::new(ReorderingTranslator),
                Arc::new(RecordingSettingsStore::default()),
                Arc::new(RecordingView::default()),
            )
            .with_screenshot(Some(screenshot))
            .with_ocr(Some(Arc::new(crate::ocr::OcrRuntime::new(
                port.clone(),
                Arc::new(Capture),
            )))),
        );
        controller.dispatch(AppEvent::PinnedImage(pin::Event::Recognize { id: 1 }));
        let until = Instant::now() + Duration::from_secs(5);
        while port.started.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(1));
        }
        controller.dispatch(AppEvent::PinnedImage(pin::Event::Recognize { id: 2 }));
        controller.dispatch(AppEvent::PinnedImage(pin::Event::Recognize { id: 3 }));
        port.release.store(true, Ordering::SeqCst);
        while state.lock().unwrap().pinned_images[&3].busy {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(&*port.calls.lock().unwrap(), &[(1, crop), (3, crop)]);
        assert_eq!(clipboard.read_text().unwrap().as_deref(), Some("pin 3"));
        let s = state.lock().unwrap();
        assert!(s.pinned_images[&1].ocr_result.is_none());
        assert!(s.pinned_images[&2].ocr_result.is_none());
    }
    #[test]
    fn second_hotkey_during_translation_captures_and_displays_new_selection() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let selection = Arc::new(SequentialSelection(AtomicUsize::new(0)));
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            state.clone(),
            Some(selection.clone()),
            None,
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            Arc::new(RecordingView::default()),
        ));
        let hotkey = controller.translate_hotkey_handler();
        hotkey();
        let deadline = Instant::now() + Duration::from_secs(2);
        while state.lock().unwrap().phase != TranslationPhase::Translating {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        hotkey();
        while state.lock().unwrap().translated_text != "new request" {
            assert!(Instant::now() < deadline, "second selection did not finish");
            thread::sleep(Duration::from_millis(1));
        }
        // Allow the intentionally slower first request to finish too.
        thread::sleep(Duration::from_millis(150));
        let final_state = state.lock().unwrap();
        assert_eq!(selection.0.load(Ordering::SeqCst), 2);
        assert_eq!(final_state.source_text, "new request");
        assert_eq!(final_state.translated_text, "new request");
    }

    impl SelectionPort for CountingSelection {
        fn selected_text(
            &self,
        ) -> lexift_core::Result<Option<lexift_core::domain::selection::Selection>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(80));
            Ok(Some(lexift_core::domain::selection::Selection {
                bounds: Vec::new(),
                gesture_start: None,
                text: "Hello world".into(),
                anchor: None,
            }))
        }
    }

    impl SelectionPort for EmptySelection {
        fn selected_text(
            &self,
        ) -> lexift_core::Result<Option<lexift_core::domain::selection::Selection>> {
            Ok(None)
        }
    }

    impl TranslatorPort for ReorderingTranslator {
        fn translate(&self, request: TranslateRequest) -> TranslationFuture<'_> {
            Box::pin(async move {
                let delay = if request.text == "old request" {
                    100
                } else {
                    10
                };
                tokio::time::sleep(Duration::from_millis(delay)).await;
                Ok(TranslateResult {
                    text: request.text,
                    detected_source_language: None,
                })
            })
        }
    }

    #[test]
    fn streaming_fragments_coalesce_and_cancel_when_superseded() {
        struct PendingTranslator(Arc<AtomicBool>);
        struct Dropped(Arc<AtomicBool>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        impl TranslatorPort for PendingTranslator {
            fn translate(&self, _: TranslateRequest) -> TranslationFuture<'_> {
                Box::pin(std::future::pending())
            }
            fn translate_with_progress(
                &self,
                _: TranslateRequest,
                progress: lexift_core::ports::translator::TranslationProgress,
            ) -> TranslationFuture<'_> {
                Box::pin(async move {
                    let _guard = Dropped(self.0.clone());
                    progress("one".into());
                    progress("two".into());
                    progress("three".into());
                    std::future::pending().await
                })
            }
        }
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let dropped = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            state.clone(),
            None,
            None,
            Arc::new(PendingTranslator(dropped.clone())),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));
        controller.dispatch(AppEvent::InputTranslationRequested {
            text: "input".into(),
        });
        runtime.block_on(async {
            tokio::time::sleep(Duration::from_millis(10)).await;
        });
        assert_eq!(
            state.lock().unwrap().translated_text,
            "one",
            "rapid fragments are coalesced"
        );
        assert!(!dropped.load(Ordering::SeqCst));
        controller.dispatch(AppEvent::InputTranslationRequested { text: "".into() });
        runtime.block_on(async {
            tokio::time::sleep(Duration::from_millis(10)).await;
        });
        assert!(
            dropped.load(Ordering::SeqCst),
            "superseded network futures are dropped"
        );
        assert!(controller.translation_tasks.lock().unwrap().is_empty());
    }

    #[test]
    fn popup_receives_selection_anchor_and_its_monitor_work_area() {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let anchor = Point { x: -640, y: 320 };
        let work_area = Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let view = Arc::new(RecordingView::default());
        let controller = AppController::new(
            runtime.handle().clone(),
            Arc::new(Mutex::new(AppState::default())),
            None,
            Some(Arc::new(MockScreen {
                cursor: Point { x: 10, y: 20 },
                work_area,
            })),
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        );

        controller.show_popup(PopupSessionId::new(1), Some(anchor));

        assert_eq!(
            *view
                .popup_context
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            Some((Some(anchor), Some(work_area)))
        );
    }

    #[test]
    fn popup_uses_current_cursor_when_selection_has_no_anchor() {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let cursor = Point { x: 800, y: 450 };
        let work_area = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let view = Arc::new(RecordingView::default());
        let controller = AppController::new(
            runtime.handle().clone(),
            Arc::new(Mutex::new(AppState::default())),
            None,
            Some(Arc::new(MockScreen { cursor, work_area })),
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        );

        controller.show_popup(PopupSessionId::new(1), None);

        assert_eq!(
            *view
                .popup_context
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            Some((Some(cursor), Some(work_area)))
        );
    }

    #[test]
    fn constructs_without_selection_capability() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let providers = lexift_translate::ProviderRegistry::with_mock();

        let _controller = AppController::new(
            runtime.handle().clone(),
            Arc::new(Mutex::new(AppState::default())),
            None,
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            Arc::new(RecordingView::default()),
        );
    }

    #[test]
    fn missing_selection_only_fails_the_requested_operation() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let providers = lexift_translate::ProviderRegistry::with_mock();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            None,
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));

        controller.dispatch(AppEvent::SelectionTranslationRequested);

        let state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(state.phase, TranslationPhase::Error);
        assert_eq!(state.error_message, "Selection capability is not available");
        assert!(view.popup_shown.load(Ordering::SeqCst));
    }

    #[test]
    fn translate_hotkey_dispatches_the_selection_flow() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let providers = lexift_translate::ProviderRegistry::with_mock();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            None,
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));

        controller.translate_hotkey_handler()();

        let state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(state.phase, TranslationPhase::Error);
        assert_eq!(state.error_message, "Selection capability is not available");
        assert!(view.popup_shown.load(Ordering::SeqCst));
    }

    #[test]
    fn repeated_hotkey_while_capturing_does_not_start_another_capture() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let providers = lexift_translate::ProviderRegistry::with_mock();
        let state = Arc::new(Mutex::new(AppState::default()));
        let selection = Arc::new(CountingSelection {
            calls: AtomicUsize::new(0),
        });
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            Some(selection.clone()),
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            Arc::new(RecordingView::default()),
        ));
        let hotkey = controller.translate_hotkey_handler();

        hotkey();
        hotkey();
        thread::sleep(Duration::from_millis(200));

        assert_eq!(selection.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn empty_selection_opens_a_blank_popup() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let providers = lexift_translate::ProviderRegistry::with_mock();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            Some(Arc::new(EmptySelection)),
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));

        controller.translate_hotkey_handler()();
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            if view.popup_shown.load(Ordering::SeqCst)
                && state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .phase
                    == TranslationPhase::NoSelection
            {
                break;
            }
            assert!(Instant::now() < deadline, "selection capture timed out");
            thread::sleep(Duration::from_millis(5));
        }

        let state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(state.popup_sessions.len(), 1);
        assert!(state.popup_sessions[0].source_text.is_empty());
        assert!(state.popup_sessions[0].translated_text.is_empty());
        assert!(state.popup_sessions[0].error_message.is_empty());
        assert_eq!(state.current_translation_task, None);
    }

    #[test]
    fn runs_mock_translation_without_blocking_the_caller() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let platform = lexift_platform::PlatformCapabilities::mock();
        let providers = lexift_translate::ProviderRegistry::with_mock();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            platform.selection(),
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));

        controller.dispatch(AppEvent::SelectionTranslationRequested);
        assert_ne!(
            state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .phase,
            TranslationPhase::Success,
            "dispatch must return before the delayed translation finishes"
        );

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let phase = state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .phase;
            if phase == TranslationPhase::Success {
                break;
            }
            assert!(Instant::now() < deadline, "mock translation timed out");
            thread::sleep(Duration::from_millis(10));
        }

        let states = view
            .states
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let phases: Vec<_> = states.iter().map(|state| state.phase).collect();
        assert!(phases.contains(&TranslationPhase::Capturing));
        assert!(phases.contains(&TranslationPhase::Translating));
        assert!(phases.contains(&TranslationPhase::Success));
        assert_eq!(
            states.last().expect("a final state").source_text,
            "Hello world"
        );
        assert_eq!(
            states.last().expect("a final state").translated_text,
            "你好，世界"
        );
        assert!(view.popup_shown.load(Ordering::SeqCst));
    }

    #[test]
    fn input_translation_succeeds_without_selection_capability() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let providers = lexift_translate::ProviderRegistry::with_mock();
        let state = Arc::new(Mutex::new(AppState::default()));
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            None,
            None,
            providers.default_translator(),
            Arc::new(RecordingSettingsStore::default()),
            Arc::new(RecordingView::default()),
        ));

        controller.dispatch(AppEvent::InputTranslationRequested {
            text: "Hello world".into(),
        });

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let phase = state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .phase;
            if phase == TranslationPhase::Success {
                break;
            }
            assert!(Instant::now() < deadline, "input translation timed out");
            thread::sleep(Duration::from_millis(10));
        }

        let state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(state.source_text, "Hello world");
        assert_eq!(state.translated_text, "你好，世界");
    }

    #[test]
    fn late_result_does_not_overwrite_the_newest_translation() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("test runtime should start");
        let mut initial_state = AppState::default();
        initial_state.reduce(AppEvent::SelectionTranslationRequested);
        initial_state.reduce(AppEvent::SelectionTranslationRequested);
        let state = Arc::new(Mutex::new(initial_state));
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            None,
            None,
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            Arc::new(RecordingView::default()),
        ));

        controller.translate(
            TranslationTaskId::new(1),
            TranslateRequest {
                text: "old request".into(),
                source_language: None,
                target_language: lexift_core::domain::language::Language("zh-CN".into()),
            },
        );
        controller.translate(
            TranslationTaskId::new(2),
            TranslateRequest {
                text: "new request".into(),
                source_language: None,
                target_language: lexift_core::domain::language::Language("zh-CN".into()),
            },
        );

        thread::sleep(Duration::from_millis(200));
        let state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(state.phase, TranslationPhase::Success);
        assert_eq!(state.translated_text, "new request");
    }

    #[test]
    fn tray_actions_map_to_core_events() {
        assert_eq!(
            tray_event(TrayAction::OpenMainWindow),
            AppEvent::MainWindowRequested
        );
        assert_eq!(
            tray_event(TrayAction::OpenSettings),
            AppEvent::SettingsWindowRequested
        );
        assert_eq!(tray_event(TrayAction::Quit), AppEvent::ExitRequested);
    }

    #[test]
    fn main_window_command_reaches_the_view() {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::new(Mutex::new(AppState::default())),
            None,
            None,
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));

        controller.dispatch(AppEvent::MainWindowRequested);

        assert!(view.main_window_shown.load(Ordering::SeqCst));
    }

    #[test]
    fn settings_window_receives_committed_settings() {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let committed = Settings {
            target_language: lexift_core::domain::language::Language("fr".into()),
            ..Settings::default()
        };
        let view = Arc::new(RecordingView::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::new(Mutex::new(AppState::new(committed.clone()))),
            None,
            None,
            Arc::new(ReorderingTranslator),
            Arc::new(RecordingSettingsStore::default()),
            view.clone(),
        ));

        controller.dispatch(AppEvent::SettingsWindowRequested);

        assert_eq!(
            *view
                .shown_settings
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            Some(committed)
        );
    }

    #[test]
    fn successful_settings_save_commits_from_a_blocking_worker() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let store = Arc::new(RecordingSettingsStore::default());
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            None,
            None,
            Arc::new(ReorderingTranslator),
            store.clone(),
            view.clone(),
        ));
        let requested = Settings {
            target_language: lexift_core::domain::language::Language("ja".into()),
            ..Settings::default()
        };
        let caller_thread = thread::current().id();

        controller.dispatch(AppEvent::SettingsChangeRequested {
            change: SettingsChange::TargetLanguage(requested.target_language.clone()),
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        while state.lock().unwrap().settings != requested {
            assert!(Instant::now() < deadline, "settings save timed out");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*store.saved.lock().unwrap(), vec![requested]);
        assert_ne!(*store.save_thread.lock().unwrap(), Some(caller_thread));
        assert!(!view.settings_window_hidden.load(Ordering::SeqCst));
    }

    #[test]
    fn failed_settings_save_keeps_committed_state_and_window_open() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let committed = Settings {
            target_language: lexift_core::domain::language::Language("de".into()),
            ..Settings::default()
        };
        let state = Arc::new(Mutex::new(AppState::new(committed.clone())));
        let view = Arc::new(RecordingView::default());
        let store = Arc::new(RecordingSettingsStore {
            failure: Some("Could not save settings".into()),
            ..Default::default()
        });
        let controller = Arc::new(AppController::new(
            runtime.handle().clone(),
            Arc::clone(&state),
            None,
            None,
            Arc::new(ReorderingTranslator),
            store,
            view.clone(),
        ));

        controller.dispatch(AppEvent::SettingsChangeRequested {
            change: SettingsChange::TargetLanguage(lexift_core::domain::language::Language(
                "fr".into(),
            )),
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let state = state.lock().unwrap();
            if !state.settings_saving {
                assert_eq!(state.settings, committed);
                assert_eq!(state.settings_error_message, "Could not save settings");
                break;
            }
            drop(state);
            assert!(Instant::now() < deadline, "settings failure timed out");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!view.settings_window_hidden.load(Ordering::SeqCst));
    }

    #[test]
    fn runtime_apply_failure_rolls_back_persistence_and_keeps_the_old_hotkey() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let store = Arc::new(RecordingSettingsStore::default());
        let hotkey = Arc::new(RejectingHotkeyPort::default());
        let rejected: HotkeyConfig = "Ctrl + Shift + 7".parse().unwrap();
        *hotkey.rejected.lock().unwrap() = Some(rejected);
        let manager = Arc::new(crate::runtime::RuntimeManager::testing(
            RuntimeConfig::default(),
            Some(hotkey.clone()),
            Arc::new(ReorderingTranslator),
        ));
        manager.start_hotkey(Arc::new(|| {})).unwrap();
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                Arc::clone(&state),
                None,
                None,
                Arc::new(ReorderingTranslator),
                store.clone(),
                view.clone(),
            )
            .with_runtime_manager(manager),
        );
        let requested = Settings {
            hotkey: rejected,
            ..Settings::default()
        };

        controller.dispatch(AppEvent::SettingsChangeRequested {
            change: SettingsChange::Hotkey(rejected),
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snapshot = state.lock().unwrap().clone();
            if !snapshot.settings_saving {
                assert_eq!(snapshot.settings, Settings::default());
                assert_eq!(snapshot.runtime_config, RuntimeConfig::default());
                assert_eq!(snapshot.runtime_config_error_message, "hotkey conflict");
                break;
            }
            assert!(Instant::now() < deadline, "runtime rollback timed out");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            *store.saved.lock().unwrap(),
            vec![requested, Settings::default()]
        );
        assert_eq!(
            *hotkey.active.lock().unwrap(),
            Some(HotkeyConfig::default())
        );
        assert!(!view.settings_window_hidden.load(Ordering::SeqCst));
    }

    #[test]
    fn llm_credentials_preserve_other_providers_and_roll_back_failed_configuration() {
        use lexift_core::domain::llm::LlmProvider;
        for failure in [false, true] {
            let runtime = Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let mut settings = Settings::default();
            settings
                .llm
                .connections
                .iter_mut()
                .find(|c| c.provider == LlmProvider::DeepSeek)
                .unwrap()
                .credential_id = Some("existing-deepseek-reference".into());
            let original = settings.clone();
            let state = Arc::new(Mutex::new(AppState::new(settings)));
            let credentials = Arc::new(RecordingCredentialStore::default());
            credentials
                .set("existing-deepseek-reference", "old-test-key")
                .unwrap();
            credentials.set("deepl-primary", "other-test-key").unwrap();
            let store = Arc::new(RecordingSettingsStore {
                failure: failure.then(|| "fixture save failure".into()),
                ..Default::default()
            });
            let controller = Arc::new(
                AppController::new(
                    runtime.handle().clone(),
                    state.clone(),
                    None,
                    None,
                    Arc::new(ReorderingTranslator),
                    store.clone(),
                    Arc::new(RecordingView::default()),
                )
                .with_credential_management(
                    credentials.clone(),
                    Arc::new(RwLock::new(None)),
                    None,
                ),
            );
            controller.dispatch(AppEvent::LlmCredentialChangeRequested {
                provider: LlmProvider::DeepSeek,
                secret: None,
            });
            let deadline = Instant::now() + Duration::from_secs(2);
            while state.lock().unwrap().credential_busy {
                assert!(Instant::now() < deadline, "credential worker timed out");
                thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(
                credentials.get("deepl-primary").unwrap().as_deref(),
                Some("other-test-key")
            );
            if failure {
                assert_eq!(
                    credentials
                        .get("existing-deepseek-reference")
                        .unwrap()
                        .as_deref(),
                    Some("old-test-key")
                );
                assert_eq!(state.lock().unwrap().settings, original);
            } else {
                assert!(
                    credentials
                        .get("existing-deepseek-reference")
                        .unwrap()
                        .is_none()
                );
                assert!(
                    state
                        .lock()
                        .unwrap()
                        .settings
                        .llm
                        .connection(LlmProvider::DeepSeek)
                        .credential_id
                        .is_none()
                );
                assert_eq!(store.saved.lock().unwrap().len(), 1);
            }
        }
    }

    #[test]
    fn credential_save_persists_secret_reference_and_updates_runtime() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let view = Arc::new(RecordingView::default());
        let settings_store = Arc::new(RecordingSettingsStore::default());
        let credential_store = Arc::new(RecordingCredentialStore::default());
        let reference = Arc::new(RwLock::new(None));
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                Arc::clone(&state),
                None,
                None,
                Arc::new(ReorderingTranslator),
                settings_store.clone(),
                view.clone(),
            )
            .with_credential_management(
                credential_store.clone(),
                Arc::clone(&reference),
                None,
            ),
        );

        controller.dispatch(AppEvent::CredentialSaveRequested {
            secret: CredentialSecret::new("private-key"),
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        while !state.lock().unwrap().credential_configured {
            assert!(Instant::now() < deadline, "credential save timed out");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            credential_store.get("deepl-primary").unwrap().as_deref(),
            Some("private-key")
        );
        assert_eq!(reference.read().unwrap().as_deref(), Some("deepl-primary"));
        let saved = settings_store.saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(
            saved[0].deepl_credential_id.as_deref(),
            Some("deepl-primary")
        );
        assert!(view.credential_draft_cleared.load(Ordering::SeqCst));
    }

    #[test]
    fn credential_delete_failure_preserves_state_and_reference() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let settings = Settings {
            deepl_credential_id: Some("deepl-primary".into()),
            ..Settings::default()
        };
        let state = Arc::new(Mutex::new(AppState::with_credential_status(settings, true)));
        let credential_store = Arc::new(RecordingCredentialStore::default());
        credential_store
            .set("deepl-primary", "private-key")
            .unwrap();
        credential_store.fail_delete.store(true, Ordering::SeqCst);
        let reference = Arc::new(RwLock::new(Some("deepl-primary".into())));
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                Arc::clone(&state),
                None,
                None,
                Arc::new(ReorderingTranslator),
                Arc::new(RecordingSettingsStore::default()),
                Arc::new(RecordingView::default()),
            )
            .with_credential_management(
                credential_store.clone(),
                Arc::clone(&reference),
                None,
            ),
        );

        controller.dispatch(AppEvent::CredentialRemoveRequested);

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snapshot = state.lock().unwrap();
            if !snapshot.credential_busy {
                assert!(snapshot.credential_configured);
                assert_eq!(
                    snapshot.settings.deepl_credential_id.as_deref(),
                    Some("deepl-primary")
                );
                assert_eq!(
                    snapshot.credential_error_message,
                    "Credential access was denied"
                );
                break;
            }
            drop(snapshot);
            assert!(
                Instant::now() < deadline,
                "credential delete failure timed out"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(reference.read().unwrap().as_deref(), Some("deepl-primary"));
        assert_eq!(
            credential_store.get("deepl-primary").unwrap().as_deref(),
            Some("private-key")
        );
    }

    #[test]
    fn credential_save_failure_does_not_commit_reference_or_status() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let credential_store = Arc::new(RecordingCredentialStore::default());
        credential_store.fail_set.store(true, Ordering::SeqCst);
        let reference = Arc::new(RwLock::new(None));
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                Arc::clone(&state),
                None,
                None,
                Arc::new(ReorderingTranslator),
                Arc::new(RecordingSettingsStore::default()),
                Arc::new(RecordingView::default()),
            )
            .with_credential_management(
                credential_store.clone(),
                Arc::clone(&reference),
                None,
            ),
        );

        controller.dispatch(AppEvent::CredentialSaveRequested {
            secret: CredentialSecret::new("private-key"),
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snapshot = state.lock().unwrap();
            if !snapshot.credential_busy {
                assert!(!snapshot.credential_configured);
                assert_eq!(snapshot.settings.deepl_credential_id, None);
                assert_eq!(
                    snapshot.credential_error_message,
                    "Secure credential storage is unavailable"
                );
                break;
            }
            drop(snapshot);
            assert!(
                Instant::now() < deadline,
                "credential save failure timed out"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*reference.read().unwrap(), None);
        assert_eq!(credential_store.get("deepl-primary").unwrap(), None);
    }

    #[test]
    fn llm_credential_access_uses_each_provider_reference_and_copy_never_exposes_ui_secret() {
        use lexift_core::domain::llm::LlmProvider;
        for provider in LlmProvider::ALL {
            for purpose in [
                CredentialAccessPurpose::Reveal,
                CredentialAccessPurpose::Edit,
                CredentialAccessPurpose::Copy,
            ] {
                let runtime = Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .unwrap();
                let mut settings = Settings::default();
                let id = format!("fixture-{}", provider.id());
                settings
                    .llm
                    .connections
                    .iter_mut()
                    .find(|c| c.provider == provider)
                    .unwrap()
                    .credential_id = Some(id.clone());
                let state = Arc::new(Mutex::new(AppState::new(settings)));
                let view = Arc::new(RecordingView::default());
                let store = Arc::new(RecordingCredentialStore::default());
                store.set(&id, "test-provider-secret").unwrap();
                store.set("deepl-primary", "wrong-provider-secret").unwrap();
                let clipboard = Arc::new(RecordingClipboard::default());
                let controller = Arc::new(
                    AppController::new(
                        runtime.handle().clone(),
                        state.clone(),
                        None,
                        None,
                        Arc::new(ReorderingTranslator),
                        Arc::new(RecordingSettingsStore::default()),
                        view.clone(),
                    )
                    .with_credential_management(
                        store,
                        Arc::new(RwLock::new(Some("deepl-primary".into()))),
                        Some(clipboard.clone()),
                    ),
                );
                controller.dispatch(AppEvent::LlmCredentialAccessRequested {
                    provider,
                    purpose,
                    generation: 27,
                });
                let deadline = Instant::now() + Duration::from_secs(2);
                while state.lock().unwrap().credential_busy {
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(5));
                }
                if purpose == CredentialAccessPurpose::Copy {
                    assert_eq!(
                        clipboard.text.lock().unwrap().as_deref(),
                        Some("test-provider-secret")
                    );
                    assert!(view.presented_secret.lock().unwrap().is_none());
                } else {
                    assert_eq!(
                        *view.presented_secret.lock().unwrap(),
                        Some((purpose, 27, "test-provider-secret".into()))
                    );
                }
                assert!(!format!("{:?}", state.lock().unwrap()).contains("test-provider-secret"));
            }
        }
    }

    #[test]
    fn credential_reveal_and_edit_deliver_one_time_secret_to_the_view() {
        for purpose in [
            CredentialAccessPurpose::Reveal,
            CredentialAccessPurpose::Edit,
        ] {
            let runtime = Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let settings = Settings {
                deepl_credential_id: Some("deepl-primary".into()),
                ..Settings::default()
            };
            let state = Arc::new(Mutex::new(AppState::with_credential_status(settings, true)));
            let view = Arc::new(RecordingView::default());
            let store = Arc::new(RecordingCredentialStore::default());
            store.set("deepl-primary", "private-key").unwrap();
            let controller = Arc::new(
                AppController::new(
                    runtime.handle().clone(),
                    Arc::clone(&state),
                    None,
                    None,
                    Arc::new(ReorderingTranslator),
                    Arc::new(RecordingSettingsStore::default()),
                    view.clone(),
                )
                .with_credential_management(
                    store,
                    Arc::new(RwLock::new(Some("deepl-primary".into()))),
                    None,
                ),
            );

            controller.dispatch(AppEvent::CredentialAccessRequested {
                purpose,
                generation: 17,
            });

            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(presented) = view.presented_secret.lock().unwrap().clone() {
                    assert_eq!(presented, (purpose, 17, "private-key".into()));
                    break;
                }
                assert!(Instant::now() < deadline, "credential access timed out");
                thread::sleep(Duration::from_millis(5));
            }
            assert!(!state.lock().unwrap().credential_busy);
            assert!(!format!("{:?}", state.lock().unwrap().clone()).contains("private-key"));
        }
    }

    #[test]
    fn history_copy_writes_full_text_and_reports_failure_without_pasting() {
        use lexift_core::domain::{
            clipboard_history::{HistoryEntry, HistoryEvent},
            selection::{Selection, SelectionTarget},
        };
        use lexift_core::ports::magnifier::WindowToken;
        for fails in [false, true] {
            let runtime = Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let mut initial = AppState::default();
            initial.toolbar_selection = Some(Selection {
                text: "original selection".into(),
                bounds: vec![],
                anchor: None,
                gesture_start: None,
            });
            initial.toolbar_target = Some(SelectionTarget {
                window: WindowToken(1),
                focus: Some(WindowToken(2)),
                process: 3,
                thread: 4,
            });
            initial.reduce(AppEvent::ClipboardHistory(HistoryEvent::Open {
                generation: 0,
                anchor: Point { x: 0, y: 0 },
            }));
            let entry = HistoryEntry {
                id: 5,
                text: Arc::from("  完整内容\nsecond line\n"),
            };
            initial.clipboard_history.entries.push(entry.clone());
            initial.reduce(AppEvent::ClipboardHistory(HistoryEvent::Copy {
                session: 1,
                entry: 5,
            }));
            let state = Arc::new(Mutex::new(initial));
            let view = Arc::new(RecordingView::default());
            let clipboard = Arc::new(RecordingClipboard::default());
            clipboard.fail_write.store(fails, Ordering::SeqCst);
            let controller = Arc::new(
                AppController::new(
                    runtime.handle().clone(),
                    state.clone(),
                    None,
                    None,
                    Arc::new(ReorderingTranslator),
                    Arc::new(RecordingSettingsStore::default()),
                    view.clone(),
                )
                .with_credential_management(
                    Arc::new(RecordingCredentialStore::default()),
                    Arc::new(RwLock::new(None)),
                    Some(clipboard.clone()),
                ),
            );
            controller.copy_history_entry(1, 1, entry.clone());
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if !state
                    .lock()
                    .unwrap()
                    .clipboard_history
                    .session
                    .as_ref()
                    .unwrap()
                    .copy[&5]
                    .pending
                {
                    break;
                }
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            {
                let state = state.lock().unwrap();
                let session = state.clipboard_history.session.as_ref().unwrap();
                assert_eq!(session.copy[&5].completed, if fails { 0 } else { 1 });
                assert_eq!(!session.error.is_empty(), fails);
                assert!(!session.busy);
            }
            if !fails {
                assert_eq!(
                    clipboard.text.lock().unwrap().as_deref(),
                    Some("  完整内容\nsecond line\n")
                );
            }
            assert!(view.settings_feedback.lock().unwrap().is_empty());
            controller.dispatch(AppEvent::ClipboardHistory(HistoryEvent::Close {
                session: 1,
            }));
            *clipboard.text.lock().unwrap() = None;
            controller.copy_history_entry(1, 1, entry);
            thread::sleep(Duration::from_millis(30));
            assert!(clipboard.text.lock().unwrap().is_none());
        }
    }

    #[test]
    fn credential_copy_bypasses_the_view_and_writes_the_clipboard() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let settings = Settings {
            deepl_credential_id: Some("deepl-primary".into()),
            ..Settings::default()
        };
        let state = Arc::new(Mutex::new(AppState::with_credential_status(settings, true)));
        let view = Arc::new(RecordingView::default());
        let store = Arc::new(RecordingCredentialStore::default());
        store.set("deepl-primary", "private-key").unwrap();
        let clipboard = Arc::new(RecordingClipboard::default());
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                Arc::clone(&state),
                None,
                None,
                Arc::new(ReorderingTranslator),
                Arc::new(RecordingSettingsStore::default()),
                view.clone(),
            )
            .with_credential_management(
                store,
                Arc::new(RwLock::new(Some("deepl-primary".into()))),
                Some(clipboard.clone()),
            ),
        );

        controller.dispatch(AppEvent::CredentialAccessRequested {
            purpose: CredentialAccessPurpose::Copy,
            generation: 23,
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if view
                .settings_feedback
                .lock()
                .unwrap()
                .iter()
                .any(|f| matches!(f, SettingsFeedback::CredentialCopied { generation: 23 }))
            {
                break;
            }
            assert!(Instant::now() < deadline, "credential copy timed out");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            clipboard.text.lock().unwrap().as_deref(),
            Some("private-key")
        );
        assert!(view.presented_secret.lock().unwrap().is_none());
        assert!(!state.lock().unwrap().credential_busy);
    }

    #[test]
    fn credential_copy_failure_is_recoverable_and_does_not_report_success() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let settings = Settings {
            deepl_credential_id: Some("deepl-primary".into()),
            ..Settings::default()
        };
        let state = Arc::new(Mutex::new(AppState::with_credential_status(settings, true)));
        let view = Arc::new(RecordingView::default());
        let store = Arc::new(RecordingCredentialStore::default());
        store.set("deepl-primary", "private-key").unwrap();
        let clipboard = Arc::new(RecordingClipboard::default());
        clipboard.fail_write.store(true, Ordering::SeqCst);
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                Arc::clone(&state),
                None,
                None,
                Arc::new(ReorderingTranslator),
                Arc::new(RecordingSettingsStore::default()),
                view.clone(),
            )
            .with_credential_management(
                store,
                Arc::new(RwLock::new(Some("deepl-primary".into()))),
                Some(clipboard),
            ),
        );

        controller.dispatch(AppEvent::CredentialAccessRequested {
            purpose: CredentialAccessPurpose::Copy,
            generation: 24,
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snapshot = state.lock().unwrap();
            if !snapshot.credential_busy {
                assert_eq!(
                    snapshot.credential_error_message,
                    "Could not copy DeepL API key: fixture clipboard failure"
                );
                break;
            }
            drop(snapshot);
            assert!(
                Instant::now() < deadline,
                "credential copy failure timed out"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            *view.settings_feedback.lock().unwrap(),
            vec![SettingsFeedback::CredentialOperationFailed]
        );
        assert!(view.presented_secret.lock().unwrap().is_none());
    }
    #[test]
    fn imported_file_uses_background_pixels_and_records_only_successful_output() {
        use lexift_core::{
            domain::{
                annotation::Session,
                annotation_export::{ExportRequest, ExportSnapshot},
                image_history::workflow::Event as HistoryEvent,
                image_import::{Event as ImportEvent, Target},
                screenshot::ScreenshotOutput,
            },
            ports::{
                annotation_save::{ImageFilePort, ImageOpenRequest, ImageSaveRequest, SaveOutcome},
                screen_capture::CapturedRegion,
            },
        };
        struct Files;
        fn fixture() -> CapturedRegion {
            CapturedRegion {
                bounds: Rect {
                    left: 0,
                    top: 0,
                    right: 2,
                    bottom: 3,
                },
                pixels: (0..6).flat_map(|n| [10 + n, 20, 30, 255]).collect(),
            }
        }
        impl ImageFilePort for Files {
            fn is_available(&self) -> bool {
                true
            }
            fn open_image(
                &self,
                _: ImageOpenRequest,
                _: Arc<AtomicBool>,
            ) -> lexift_core::Result<Option<CapturedRegion>> {
                Ok(Some(fixture()))
            }
            fn save_image(
                &self,
                _: ImageSaveRequest,
                _: Arc<AtomicBool>,
            ) -> lexift_core::Result<SaveOutcome> {
                panic!("copy does not save")
            }
        }
        #[derive(Default)]
        struct Clipboard(Mutex<Vec<CapturedRegion>>, Mutex<Option<String>>);
        impl ClipboardPort for Clipboard {
            fn read_text(&self) -> lexift_core::Result<Option<String>> {
                Ok(None)
            }
            fn write_text(&self, text: &str) -> lexift_core::Result<()> {
                *self.1.lock().unwrap() = Some(text.to_owned());
                Ok(())
            }
            fn write_image(&self, image: &CapturedRegion) -> lexift_core::Result<()> {
                self.0.lock().unwrap().push(image.clone());
                Ok(())
            }
        }
        #[derive(Default)]
        struct View(AtomicBool);
        impl ViewPort for View {
            fn open_image_editor(
                &self,
                _: u64,
                _: u64,
                image: lexift_core::domain::image_history::ImageSnapshot,
            ) {
                assert_eq!(image.base.pixels, fixture().pixels);
                assert!(image.document.snapshot.session.objects.is_empty());
                self.0.store(true, Ordering::Release);
            }
            fn update(&self, _: AppState) {}
            fn show_popup(&self, _: PopupSessionId, _: Option<Point>, _: Option<Rect>) {}
            fn hide_popup(&self, _: PopupSessionId) {}
            fn show_main_window(&self) {}
            fn show_settings_window(&self, _: Settings) {}
            fn hide_settings_window(&self) {}
            fn show_settings_feedback(&self, _: SettingsFeedback) {}
            fn clear_credential_draft(&self) {}
            fn present_credential_secret(
                &self,
                _: CredentialAccessPurpose,
                _: u64,
                _: CredentialSecret,
            ) {
            }
            fn quit(&self) {}
        }
        struct Ocr(std::sync::atomic::AtomicUsize);
        impl lexift_core::ports::ocr::OcrPort for Ocr {
            fn resources(&self) -> lexift_core::Result<lexift_core::ports::ocr::OcrResources> {
                Ok(lexift_core::ports::ocr::OcrResources {
                    ready: true,
                    status: lexift_core::ports::ocr::OcrResourceStatus::Ready,
                    download_bytes: 0,
                    version: String::new(),
                    installed_bytes: 0,
                    entries: vec![],
                    korean: None,
                })
            }
            fn remove_resources(
                &self,
            ) -> lexift_core::Result<lexift_core::ports::ocr::OcrResources> {
                panic!()
            }
            fn download(
                &self,
                _: &AtomicBool,
                _: lexift_core::ports::ocr::DownloadProgress,
            ) -> lexift_core::Result<()> {
                panic!()
            }
            fn release(&self) {}
            fn recognize(
                &self,
                image: CapturedRegion,
                _: &lexift_core::domain::ocr::OcrRecognitionStrategy,
                _: &AtomicBool,
            ) -> lexift_core::Result<String> {
                let turn = self.0.fetch_add(1, Ordering::AcqRel);
                let gray = (turn / 18) & 1 != 0;
                let invert = (turn / 18) & 2 != 0;
                let brightness = lexift_core::domain::image_color::Brightness::ALL[(turn / 2) % 9];
                let contrast =
                    lexift_core::domain::image_color::Contrast::levels()[((turn / 2) + 3) % 9];
                let filter = |mut pixels: Vec<u8>| {
                    for p in pixels.as_chunks_mut::<4>().0.iter_mut() {
                        let y = ((54 * u32::from(p[0])
                            + 183 * u32::from(p[1])
                            + 19 * u32::from(p[2])
                            + 128)
                            / 256) as u8;
                        if gray {
                            p[..3].fill(y);
                        }
                        if invert {
                            let alpha = p[3];
                            for c in &mut p[..3] {
                                *c = alpha - *c;
                            }
                        }
                        let mid = f64::from(p[3]) / 2.;
                        for c in &mut p[..3] {
                            *c = ((f64::from(*c) - mid) * (1. + f64::from(contrast.value()) / 100.)
                                + mid)
                                .round()
                                .clamp(0., 2. * mid) as u8;
                        }
                        let delta =
                            (f64::from(p[3]) * f64::from(brightness.value()) / 100.).round();
                        let alpha = f64::from(p[3]);
                        for c in &mut p[..3] {
                            *c = (f64::from(*c) + delta).clamp(0., alpha) as u8;
                        }
                    }
                    pixels
                };
                let original = if turn.is_multiple_of(2) {
                    filter(vec![12, 20, 30, 255, 14, 20, 30, 255])
                } else {
                    filter(vec![14, 20, 30, 255, 12, 20, 30, 255])
                };
                let vertical = turn.is_multiple_of(2);
                let (w, h) = if turn < 72 {
                    if vertical { (1, 2) } else { (2, 1) }
                } else if vertical {
                    (2, 4)
                } else {
                    (4, 2)
                };
                assert_eq!(image.bounds.right - image.bounds.left, w);
                assert_eq!(image.bounds.bottom - image.bounds.top, h);
                let expected = if turn < 72 {
                    original
                } else {
                    let mut out = Vec::new();
                    for y in 0..h {
                        for x in 0..w {
                            let i = if vertical { y } else { x };
                            let weight = [0, 1, 3, 4][i as usize];
                            for c in 0..4 {
                                out.push(
                                    ((u32::from(original[c]) * (4 - weight)
                                        + u32::from(original[c + 4]) * weight
                                        + 2)
                                        / 4) as u8,
                                );
                            }
                        }
                    }
                    out
                };
                assert_eq!(image.pixels, expected);
                Ok("EDITOR OCR".into())
            }
        }
        struct Capture;
        impl lexift_core::ports::screen_capture::ScreenCapturePort for Capture {
            fn is_available(&self) -> bool {
                false
            }
            fn request(
                &self,
                _: lexift_core::ports::screen_capture::ScreenCaptureRequest,
            ) -> lexift_core::Result<()> {
                panic!("OCR uses imported pixels")
            }
            fn latest(
                &self,
            ) -> lexift_core::Result<
                Option<Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>>,
            > {
                panic!()
            }
            fn clear(&self) {}
        }
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let state = Arc::new(Mutex::new(AppState::default()));
        let clipboard = Arc::new(Clipboard::default());
        let view = Arc::new(View::default());
        let controller = Arc::new(
            AppController::new(
                runtime.handle().clone(),
                state.clone(),
                None,
                None,
                Arc::new(ReorderingTranslator),
                Arc::new(RecordingSettingsStore::default()),
                view.clone(),
            )
            .with_ocr(Some(Arc::new(crate::ocr::OcrRuntime::new(
                Arc::new(Ocr(std::sync::atomic::AtomicUsize::new(0))),
                Arc::new(Capture),
            ))))
            .with_screenshot(Some(Arc::new(
                crate::screenshot::ScreenshotRuntime::new(
                    || None,
                    Arc::new(Files),
                    Arc::new(lexift_ui::SoftwareExportRenderer),
                    clipboard.clone(),
                ),
            ))),
        );
        controller.dispatch(AppEvent::ImageImport(ImportEvent::Requested {
            target: Target::FileEditor,
            anchor: Point::default(),
            owner: None,
            title: String::new(),
        }));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !view.0.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        let e = state.lock().unwrap().image_history.editor.clone().unwrap();
        assert!(
            state
                .lock()
                .unwrap()
                .image_history
                .cache
                .entries()
                .is_empty()
        );
        assert!(clipboard.0.lock().unwrap().is_empty());
        controller.dispatch(AppEvent::ImageHistory(HistoryEvent::Completed {
            window: e.window,
            operation: e.id,
            result: Ok(SaveOutcome::Cancelled),
        }));
        for (turn, orientation) in (0..72)
            .flat_map(|_| {
                [
                    lexift_core::domain::image_transform::Orientation::identity(),
                    lexift_core::domain::image_transform::Orientation::identity()
                        .action(lexift_core::domain::image_transform::Action::Right),
                ]
            })
            .enumerate()
        {
            controller.dispatch(AppEvent::EditorOcr(
                lexift_core::domain::editor_ocr::Event::Requested {
                    token: 99 + turn as u64,
                    owner: lexift_core::domain::editor_ocr::Owner::Document {
                        window: e.window,
                        editor: e.id,
                    },
                    revision: 99,
                    color: lexift_core::domain::image_color::Color {
                        grayscale: (turn / 18) & 1 != 0,
                        inverted: (turn / 18) & 2 != 0,
                        brightness: lexift_core::domain::image_color::Brightness::ALL
                            [(turn / 2) % 9],
                        contrast: lexift_core::domain::image_color::Contrast::levels()
                            [((turn / 2) + 3) % 9],
                    },
                    orientation,
                    scale: if turn >= 72 {
                        lexift_core::domain::image_resize::ImageScale::new(2, 1).unwrap()
                    } else {
                        Default::default()
                    },
                    source: fixture().bounds,
                    bounds: Rect {
                        left: 0,
                        top: 1,
                        right: 1,
                        bottom: 3,
                    },
                },
            ));
            let deadline = Instant::now() + Duration::from_secs(5);
            while state.lock().unwrap().editor_ocr.result.is_none() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(clipboard.1.lock().unwrap().as_deref(), Some("EDITOR OCR"));
            assert_eq!(
                state.lock().unwrap().editor_ocr.result.unwrap().1,
                lexift_core::domain::ocr::OcrOutcome::Copied
            );
            assert!(
                state
                    .lock()
                    .unwrap()
                    .image_history
                    .cache
                    .entries()
                    .is_empty()
            );
            assert!(
                state
                    .lock()
                    .unwrap()
                    .image_history
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.id == e.id && editor.ready)
            );
        }
        let mut session = Session::new();
        session.image_source = Some(fixture().bounds);
        let request = ExportRequest {
            session: e.id,
            request: 1,
            snapshot: Arc::new(ExportSnapshot {
                cursor: None,
                session: Arc::new(session),
                monitor: fixture().bounds,
                scale: 1.,
                monitors: vec![],
                excluded: vec![],
                owner: None,
                name: String::new(),
                title: String::new(),
            }),
        };
        controller.dispatch(AppEvent::ImageHistory(HistoryEvent::EditorOutput {
            window: e.window,
            editor: e.id,
            operation: 1,
            kind: ScreenshotOutput::Copy,
            document: request,
        }));
        let deadline = Instant::now() + Duration::from_secs(5);
        while state
            .lock()
            .unwrap()
            .image_history
            .cache
            .entries()
            .is_empty()
        {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(clipboard.0.lock().unwrap()[0].pixels, fixture().pixels);
    }
}

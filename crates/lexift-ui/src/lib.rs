mod frozen_capture;
pub use frozen_capture::FrozenCapture;
mod pinned_screenshot;
pub use annotation_export_render::SoftwareExportRenderer;
mod about;
mod ocr;
mod screen_interaction;
pub use about::AboutLink;
mod annotation;
mod binding;
mod bridge;
mod i18n;
mod llm_settings;
mod mapper;
mod usage_guide;
pub use llm_settings::{LlmQueryCancellation, LlmQueryCompletion};
#[cfg(test)]
mod image_history_tests;
mod placement;
#[cfg(test)]
mod settings_theme_tests;
mod theme;
#[cfg(test)]
mod translation_layout_tests;
mod tray_menu;

slint::include_modules!();

pub use bridge::{
    PassiveWindowPreparation, PopupDismissCause, PopupPointerInput, PopupPointerSink,
    PopupResizeEdge, RecordingWindowRole, Ui, UiHandle, WindowLifecycleCallbacks, WindowRole,
};

#[cfg(test)]
mod settings_hint_tests;

#[cfg(test)]
mod ocr_tests;

// Crate-private render aliases keep view adapters independent of the session coordinator.
pub(crate) use annotation::export_render as annotation_export_render;
pub(crate) use annotation::fingerprint as annotation_fingerprint;
pub(crate) use annotation::path as annotation_path;
pub(crate) use annotation::render as annotation_render;
pub(crate) use annotation::scene as annotation_scene;
pub(crate) use annotation::sequence as annotation_sequence;
pub(crate) use annotation::signature as annotation_signature;
pub(crate) use annotation::sticker as annotation_sticker;
pub(crate) use annotation::text as annotation_text;

#[cfg(debug_assertions)]
#[doc(hidden)]
pub type NativePinProbe = std::rc::Rc<dyn Fn(&slint::Window, &str, bool) -> bool>;

/// Presentation context for an original or recalled screenshot frame.
#[derive(Clone, Copy, Default)]
pub struct ScreenshotHistoryView {
    pub transition: Option<u64>,
    pub available: bool,
}
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn start_native_pin_repro(probe: NativePinProbe) -> std::rc::Rc<std::cell::Cell<bool>> {
    annotation::native_repro::start(probe)
}

/// Data and action channel owned by one frozen screenshot output.
pub struct ScreenshotSavePreviewRequest {
    pub owner: (u64, u64),
    pub frame: lexift_core::ports::screen_capture::CapturedRegion,
    pub original: [u32; 2],
    pub choices: lexift_core::ports::annotation_save::SaveSizeChoices,
    pub anchor: lexift_core::domain::geometry::Point,
    pub directory: String,
    pub name: String,
    pub options: lexift_core::ports::annotation_save::ImageSaveOptions,
    pub actions: std::sync::mpsc::Sender<ScreenshotSavePreviewAction>,
}

pub enum ScreenshotSavePreviewAction {
    Cancel,
    Dismiss,
    Native,
    Browse(lexift_core::ports::annotation_save::ImageOpenRequest),
    BrowseTag(lexift_core::ports::annotation_save::ImageOpenRequest),
    UseDirectory(String),
    PasteDestination(Option<String>),
    Save {
        size: [u32; 2],
        name: String,
        format: lexift_core::ports::annotation_save::ImageFormat,
        replace: bool,
    },
}

pub enum ScreenshotSavePreviewUpdate {
    Directory(Option<String>),
    TagDirectory(Option<String>),
    DirectoryUnavailable,
    PastedDestination {
        directory: String,
        name: String,
        format: lexift_core::ports::annotation_save::ImageFormat,
    },
    Conflict,
    InvalidName,
    Failed,
}

/// Localized save-dialog data without Slint or thread-local view access.
pub fn image_save_options(
    language: lexift_core::domain::ui_language::UiLanguage,
) -> lexift_core::ports::annotation_save::ImageSaveOptions {
    i18n::image_save_options(language)
}

pub fn image_save_size_choices(
    language: lexift_core::domain::ui_language::UiLanguage,
    presets: &lexift_core::domain::screenshot_presets::CustomPresets,
    last_size: Option<[u32; 2]>,
) -> lexift_core::ports::annotation_save::SaveSizeChoices {
    i18n::image_save_size_choices(language, presets, last_size)
}

pub fn quick_save_directory_title(
    language: lexift_core::domain::ui_language::UiLanguage,
) -> String {
    i18n::quick_save_directory_title(language)
}

pub use bridge::ocr_result::CopyResultText;

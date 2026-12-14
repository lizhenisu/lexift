pub mod annotation;
pub mod annotation_erase;
pub mod annotation_export;
pub mod geometry;
pub mod language;
pub mod llm;
pub mod message;
pub mod ocr;
pub mod ollama;
pub mod runtime_config;
pub mod selection;
pub mod settings;
pub mod translation;
pub mod ui_language;

pub mod clipboard_history;

pub mod copy_feedback;

pub mod element_candidate;
pub mod region_selection;
pub mod window_candidate;

pub mod screen_snapshot;

pub mod service_provider;

pub mod long_capture;
pub mod pinned_image;
pub mod screenshot;
pub mod screenshot_cursor;
pub mod screenshot_decoration;
pub mod screenshot_presets;
pub mod screenshot_rounding;
pub mod screenshot_save_name;
pub mod screenshot_save_paths;
pub mod text_pin;

pub mod image_crop;
pub mod image_history;

pub mod editor_ocr;
pub mod image_color;
pub mod image_import;
pub mod image_resize;
pub mod image_transform;
pub mod recording_audio;
pub mod recording_clock;
pub mod recording_gif;
pub mod recording_preview;
pub mod recording_trim;
pub mod screen_recording;

pub mod recording_hotkeys;
mod screenshot_area_raster;
pub mod screenshot_combine;
pub mod screenshot_freehand;
pub mod screenshot_mask;
pub mod screenshot_multi;
mod screenshot_outline;
pub mod screenshot_polygon;
pub mod screenshot_windows;

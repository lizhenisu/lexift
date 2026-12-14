//! Saving a frozen annotation image. The caller owns the asynchronous job.
use super::{magnifier::WindowToken, screen_capture::CapturedRegion};
use crate::{Error, Result};
use std::sync::{Arc, atomic::AtomicBool};

/// Supported file encodings. JPEG policy is intentionally fixed, not configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
}
impl ImageFormat {
    pub const JPEG_QUALITY: f32 = 0.95;
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }
    pub fn accepts_extension(self, extension: &str) -> bool {
        match self {
            Self::Png => extension.eq_ignore_ascii_case("png"),
            Self::Jpeg => {
                extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
            }
        }
    }
}

/// A manually entered filename is a single Windows file component. A known
/// image suffix must agree with the displayed format before publication.
pub fn screenshot_save_filename(name: &str, format: ImageFormat) -> Option<String> {
    use ImageFormat::{Jpeg, Png};
    let name = name.trim();
    if name.is_empty()
        || name.ends_with('.')
        || name.encode_utf16().count() > 255
        || name
            .chars()
            .any(|ch| ch.is_control() || "<>:\"/\\|?*".contains(ch))
    {
        return None;
    }
    let device = name.split('.').next()?.trim_end().to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        device
            .strip_prefix(prefix)
            .is_some_and(|suffix| "123456789¹²³".contains(suffix) && suffix.chars().count() == 1)
    }) {
        return None;
    }
    if let Some((_, suffix)) = name.rsplit_once('.') {
        if format.accepts_extension(suffix) {
            return Some(name.into());
        }
        if [Png, Jpeg]
            .iter()
            .any(|format| format.accepts_extension(suffix))
        {
            return None;
        }
    }
    let result = format!("{name}.{}", format.extension());
    (result.encode_utf16().count() <= 255).then_some(result)
}

/// Immutable dialog policy and localized feedback; safe to send to a native worker.
#[derive(Clone, Debug)]
pub struct ImageSaveOptions {
    pub formats: Vec<ImageFormat>,
    pub default_format: ImageFormat,
    pub extension_mismatch_message: String,
}
impl ImageSaveOptions {
    pub fn png_and_jpeg(extension_mismatch_message: String) -> Self {
        Self {
            formats: vec![ImageFormat::Png, ImageFormat::Jpeg],
            default_format: ImageFormat::Png,
            extension_mismatch_message,
        }
    }

    /// Adopt the encoding indicated by a copied filename when it is supported
    /// for this output. Names without a recognized suffix use the default.
    pub fn pasted_file_name(&self, name: &str) -> Option<(String, ImageFormat)> {
        let suffix = name.rsplit_once('.').map(|(_, suffix)| suffix);
        let format = [ImageFormat::Png, ImageFormat::Jpeg]
            .into_iter()
            .find(|format| suffix.is_some_and(|suffix| format.accepts_extension(suffix)))
            .unwrap_or(self.default_format);
        if !self.formats.contains(&format) {
            return None;
        }
        Some((screenshot_save_filename(name, format)?, format))
    }
}

pub struct ImageSaveRequest {
    /// Tight, premultiplied RGBA in physical desktop coordinates.
    pub image: Arc<CapturedRegion>,
    pub owner: Option<WindowToken>,
    pub default_name: String,
    pub title: String,
    pub options: ImageSaveOptions,
}

impl ImageSaveRequest {
    pub fn validate(&self) -> Result<()> {
        if self.options.formats.is_empty()
            || !self.options.formats.contains(&self.options.default_format)
            || self
                .options
                .formats
                .iter()
                .enumerate()
                .any(|(i, format)| self.options.formats[..i].contains(format))
        {
            return Err(Error::new("Invalid image save formats"));
        }
        let width = i64::from(self.image.bounds.right) - i64::from(self.image.bounds.left);
        let height = i64::from(self.image.bounds.bottom) - i64::from(self.image.bounds.top);
        let pixels = width
            .checked_mul(height)
            .filter(|&n| n > 0 && n <= 40_000_000);
        if width <= 0
            || height <= 0
            || pixels.and_then(|n| usize::try_from(n * 4).ok()) != Some(self.image.pixels.len())
        {
            return Err(Error::new("Invalid annotation image"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectSaveOutcome {
    Finished(SaveOutcome),
    Conflict,
}

/// Output dimensions projected from screenshot presets. Capture position and delay
/// are deliberately absent from the save-dialog contract.
pub struct SaveSizeChoices {
    pub label: String,
    pub original: String,
    pub sizes: Vec<SaveSizeChoice>,
}

pub struct SaveSizeChoice {
    pub title: String,
    pub size: [u32; 2],
    pub locked: bool,
}

/// Native file dialogs and image codecs; each call owns its cancellation scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageOpenRequest {
    pub owner: Option<WindowToken>,
    pub title: String,
}

pub trait ImageFilePort: Send + Sync {
    fn default_image_directory(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn save_image_at(
        &self,
        _request: &ImageSaveRequest,
        _path: &std::path::Path,
        _format: ImageFormat,
        _replace: bool,
        _cancelled: &AtomicBool,
    ) -> Result<DirectSaveOutcome> {
        Err(Error::new("Direct image saving is unavailable"))
    }

    fn open_image(
        &self,
        _request: ImageOpenRequest,
        _cancelled: Arc<AtomicBool>,
    ) -> Result<Option<CapturedRegion>> {
        Err(Error::new("Opening image files is unavailable"))
    }

    fn choose_directory(
        &self,
        _request: ImageOpenRequest,
        _cancelled: Arc<AtomicBool>,
    ) -> Result<Option<std::path::PathBuf>> {
        Err(Error::new("Choosing a quick save directory is unavailable"))
    }

    fn quick_save_png(
        &self,
        _request: ImageSaveRequest,
        _directory: &std::path::Path,
        _cancelled: Arc<AtomicBool>,
    ) -> Result<SaveOutcome> {
        Err(Error::new("Quick image saving is unavailable"))
    }

    fn is_available(&self) -> bool;
    /// Blocking on a dedicated worker, never on the UI thread. Cancellation must
    /// close the dialog and release its native resources without touching new jobs.
    /// Return the exact pre-encoding raster for history, or None on cancellation.
    fn save_image_with_sizes(
        &self,
        request: ImageSaveRequest,
        _choices: SaveSizeChoices,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Option<Arc<CapturedRegion>>> {
        let image = request.image.clone();
        Ok((self.save_image(request, cancelled)? == SaveOutcome::Saved).then_some(image))
    }

    fn save_image(
        &self,
        request: ImageSaveRequest,
        cancelled: Arc<AtomicBool>,
    ) -> Result<SaveOutcome>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::geometry::Rect;

    #[test]
    fn screenshot_filename_normalizes_suffix_and_rejects_other_path_components() {
        let name = |value| screenshot_save_filename(value, ImageFormat::Png);
        assert_eq!(name("  合成 2.0  ").as_deref(), Some("合成 2.0.png"));
        assert_eq!(name("Scene.PNG").as_deref(), Some("Scene.PNG"));
        for invalid in [
            "",
            ".",
            "..",
            "../image",
            "C:stream",
            "NUL.png",
            "COM¹",
            "image.",
            "image.jpg",
        ] {
            assert_eq!(name(invalid), None, "{invalid:?}");
        }
        assert_eq!(name(&"a".repeat(252)), None);
    }

    #[test]
    fn pasted_file_suffix_obeys_the_allowed_output_encodings() {
        let mut options = ImageSaveOptions::png_and_jpeg(String::new());
        assert_eq!(
            options.pasted_file_name("abc.JPEG"),
            Some(("abc.JPEG".into(), ImageFormat::Jpeg))
        );
        assert_eq!(
            options.pasted_file_name("abc"),
            Some(("abc.png".into(), ImageFormat::Png))
        );
        options.formats.remove(1);
        assert_eq!(options.pasted_file_name("abc.jpg"), None);
        assert_eq!(
            options.pasted_file_name("abc.PNG"),
            Some(("abc.PNG".into(), ImageFormat::Png))
        );
    }
    #[test]
    fn format_extensions_and_jpeg_policy() {
        assert!(ImageFormat::Png.accepts_extension("PNG"));
        assert!(ImageFormat::Jpeg.accepts_extension("JpEg"));
        assert!(ImageFormat::Jpeg.accepts_extension("JPG"));
        assert!(!ImageFormat::Jpeg.accepts_extension("png"));
        assert_eq!(ImageFormat::JPEG_QUALITY, 0.95);
    }
    #[test]
    fn image_validation_rejects_truncated_and_overflowing_images() {
        let mut request = ImageSaveRequest {
            image: Arc::new(CapturedRegion {
                bounds: Rect {
                    left: -2,
                    top: -1,
                    right: 0,
                    bottom: 0,
                },
                pixels: vec![255; 8],
            }),
            owner: None,
            default_name: String::new(),
            title: String::new(),
            options: ImageSaveOptions::png_and_jpeg(String::new()),
        };
        assert!(request.validate().is_ok());
        request.options.formats.clear();
        assert!(request.validate().is_err());
        request.options = ImageSaveOptions::png_and_jpeg(String::new());
        request.options.formats.push(ImageFormat::Png);
        assert!(request.validate().is_err());
        request.options = ImageSaveOptions::png_and_jpeg(String::new());
        Arc::make_mut(&mut request.image).pixels.pop();
        assert!(request.validate().is_err());
        Arc::make_mut(&mut request.image).bounds.left = i32::MIN;
        Arc::make_mut(&mut request.image).bounds.right = i32::MAX;
        assert!(request.validate().is_err());
    }
}

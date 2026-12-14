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
    pub fn pasted_file_name(&self, name: &str) -> Option<(String, ImageFormat)> {
        let format = ImageFormat::from_name(name.trim()).unwrap_or(self.default_format);
        if !self.formats.contains(&format) {
            return None;
        }
        Some((screenshot_save_filename(name, format)?, format))
    }
}
impl ImageFormat {
    pub fn from_name(name: &str) -> Option<Self> {
        let suffix = name.rsplit_once('.')?.1;
        [Self::Png, Self::Jpeg]
            .into_iter()
            .find(|format| format.accepts_extension(suffix))
    }
    /// Replace a recognized image suffix only when the user switches formats.
    /// A manually typed conflict is rejected by screenshot_save_filename.
    pub fn switch(self, name: &str) -> Option<String> {
        let name = name.trim();
        let mut base = name;
        if let Some(old) = Self::from_name(name)
            && old != self
        {
            base = name.rsplit_once('.')?.0;
        }
        screenshot_save_filename(base, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}

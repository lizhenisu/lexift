//! Local conversions operate on the frozen input only. No native handles,
//! file destinations or clipboard access belong to this crate.
use lexift_commands::{Catalog, Command, CommandId, Intent, RegistrationError, Source};
use unicode_segmentation::UnicodeSegmentation;

pub const COPY_PLAIN: CommandId = CommandId::new("text.copy-plain");
pub const TRIM: CommandId = CommandId::new("text.trim");
pub const COUNT: CommandId = CommandId::new("text.count");
pub const SAVE_PNG: CommandId = CommandId::new("image.save-png");

pub fn register(catalog: &mut Catalog) -> Result<(), RegistrationError> {
    catalog.register(
        Command::new(
            COPY_PLAIN,
            "复制为纯文本",
            "Copy as plain text",
            "copy",
            Intent::CloseOnSuccess,
        )
        .with_aliases(&[
            "纯文本",
            "复制",
            "去除格式",
            "无格式",
            "copy",
            "plain text",
            "copy plain",
            "unformatted",
            "remove formatting",
            "fuzhi",
            "fuzhiweichunwenben",
            "fzwcwb",
            "cwb",
            "quchugeshi",
            "qcgs",
        ])
        .when(|src| matches!(src, Source::Selection(_) | Source::ClipboardText(_))),
    )?;
    catalog.register(
        Command::new(COUNT, "统计字数", "Count words", "hash", Intent::KeepPanel)
            .with_aliases(&[
                "字数",
                "字符数",
                "计数",
                "word count",
                "stats",
                "statistics",
                "count",
                "characters",
                "tongjizishu",
                "tjzs",
                "zishu",
                "zs",
            ])
            .when(|src| matches!(src, Source::Selection(_))),
    )?;
    catalog.register(
        Command::new(
            TRIM,
            "去除首尾空白并复制",
            "Trim and copy",
            "scissors",
            Intent::CloseOnSuccess,
        )
        .with_aliases(&[
            "trim",
            "strip",
            "trim whitespace",
            "copy trimmed",
            "首尾空格",
            "去除空白",
            "quchushouweikongbaibingfuzhi",
            "qcswkbbfz",
            "quchukongbai",
            "qckb",
        ])
        .when(|src| matches!(src, Source::ClipboardText(_))),
    )?;
    catalog.register(
        Command::new(
            SAVE_PNG,
            "另存为 PNG…",
            "Save as PNG…",
            "image-down",
            Intent::CloseOnSuccess,
        )
        .with_aliases(&[
            "另存",
            "另存为",
            "保存图片",
            "导出图片",
            "png",
            "save",
            "save png",
            "export",
            "export png",
            "lingcun",
            "lincun",
            "lingcunwei",
            "lingcunweipng",
            "lcw",
            "lcwpng",
            "lwc",
            "baocuntupian",
            "bctp",
        ])
        .when(|src| matches!(src, Source::ClipboardImage(_))),
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextError {
    InvalidCommand,
    InvalidText,
    EmptyResult,
}

/// CRLF, internal spacing, punctuation and normalization are left untouched.
pub fn transform(id: CommandId, source: Source, text: &str) -> Result<&str, TextError> {
    if text.contains('\0') {
        return Err(TextError::InvalidText);
    }
    let output = match (id, source) {
        (COPY_PLAIN, Source::Selection(_) | Source::ClipboardText(_)) => text,
        (TRIM, Source::ClipboardText(_)) => text.trim(),
        _ => return Err(TextError::InvalidCommand),
    };
    if output.is_empty() {
        return Err(TextError::EmptyResult);
    }
    Ok(output)
}

/// Counts follow UAX #29 word and extended grapheme boundaries. Line breaks
/// are included in characters. CRLF is one grapheme and one line break.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Statistics {
    pub words: usize,
    pub characters: usize,
    pub nonspace: usize,
    pub lines: usize,
}

pub fn characters(text: &str) -> usize {
    text.graphemes(true).count()
}

pub fn statistics(text: &str) -> Statistics {
    let mut result = Statistics {
        words: text.unicode_words().count(),
        lines: usize::from(!text.is_empty()),
        ..Default::default()
    };
    for g in text.graphemes(true) {
        result.characters += 1;
        result.nonspace += usize::from(!g.chars().all(char::is_whitespace));
        result.lines += usize::from(matches!(
            g,
            "\n" | "\r" | "\r\n" | "\u{85}" | "\u{2028}" | "\u{2029}"
        ));
    }
    result
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PngError {
    InvalidFrame,
    Encode,
}

/// Encode full-resolution, straight RGBA. Never feed the scaled BGRA sprite
/// back into export, including for fully transparent pixels with RGB data.
pub fn png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, PngError> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0
        || pixels > 40_000_000
        || width > 32_768
        || height > 32_768
        || pixels * 4 != rgba.len() as u64
    {
        return Err(PngError::InvalidFrame);
    }
    let mut data = Vec::new();
    data.try_reserve_exact(rgba.len().min(1 << 20))
        .map_err(|_| PngError::Encode)?;
    let mut encoder = png::Encoder::new(&mut data, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|_| PngError::Encode)?;
    writer
        .write_image_data(rgba)
        .map_err(|_| PngError::Encode)?;
    writer.finish().map_err(|_| PngError::Encode)?;
    Ok(data)
}

#[cfg(test)]
mod tests;

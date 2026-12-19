//! Explicit controlled inputs only. An absent, malformed or unsupported
//! scenario cannot fall through to the user's clipboard or foreground text.
use super::*;
use std::io::Read as _;
use std::path::Path;

pub(super) const OLD_VERSION: u32 = 81;
pub(super) const NEW_VERSION: u32 = 82;
const RICH: &str = "　  Lexift demo\r\n示例 文本\t42  　";
const SELECTION: &str = "SEL-7K3-ABCD";
const RETIRED_PREVIEW: &str = "HIST-PREVIEW-4BD8";

fn instruction(directory: &Path) -> Option<String> {
    marker(directory, "context")
}

fn marker(directory: &Path, name: &str) -> Option<String> {
    let mut value = String::new();
    std::fs::File::open(directory.join(name))
        .ok()?
        .take(129)
        .read_to_string(&mut value)
        .ok()?;
    (value.len() <= 128 && value.is_ascii()).then_some(value)
}

// The preview has already been computed on the worker. Allow a fixture to
// retire its owner, open an empty replacement panel and then let the result
// return through the normal callback. The signals contain no preview data.
pub(super) fn finish_preview(directory: &Path, result: &Preview) -> Result<(), Msg> {
    if !matches!(result, Preview::Text { text, clipped: false } if text.as_ref() == RETIRED_PREVIEW)
    {
        return Ok(());
    }
    if instruction(directory).as_deref() != Some("history-preview")
        || marker(directory, "history-fixture").as_deref() != Some("commands")
    {
        return Err(Msg::PreviewFailed);
    }
    let signal = |name: &str| {
        std::fs::File::create_new(directory.join(name))
            .map(drop)
            .map_err(|_| Msg::PreviewFailed)
    };
    signal("preview-ready")?;
    let limit = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < limit {
        if marker(directory, "preview-release").as_deref() == Some("go")
            && instruction(directory).as_deref() == Some("empty")
            && marker(directory, "history-fixture").as_deref() == Some("commands")
        {
            return signal("preview-returned");
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    Err(Msg::PreviewFailed)
}

// The launcher has already authorized a short-lived, guarded test process.
// The exact foreground identity and version are required again on every
// invocation. Partial or stale instructions grant no native access.
impl Backend {
    pub(in crate::desktop::context) fn live_source(self) -> Option<(Self, bool)> {
        let Self::Test {
            directory,
            target: Some(target),
            live: true,
            ..
        } = self
        else {
            return None;
        };
        let value = instruction(&directory)?;
        let mut args = value.split_ascii_whitespace();
        let mode = args.next()?;
        let pid = args.next()?.parse::<u32>().ok()?;
        let version = args.next()?.parse::<u32>().ok()?;
        if args.next().is_some() || target.process_id() != pid || version == 0 {
            return None;
        }
        let source = match mode {
            "live-passive" | "live-acquire" => Some(target),
            "live-clipboard" => None,
            _ => return None,
        };
        if clipboard::version() != Some(version) {
            return None;
        }
        Some((
            Self::Native {
                target: source,
                version: Some(version),
            },
            mode == "live-acquire",
        ))
    }
}

/// Each numbered line is 32 UTF-8 bytes or 23 UTF-16 code units, including
/// CRLF. Both variants fit inside the native selection and clipboard limits.
fn pin_sample(oversized: bool) -> Option<String> {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(65_537);
    for i in 1..=2048 {
        write!(text, "文字贴图 · Lexift ID-{i:04}\r\n").ok()?;
    }
    if oversized {
        text.push('!');
    }
    Some(text)
}

fn sample() -> Option<clipboard::Image> {
    use image::ImageEncoder as _;
    let mut png = Vec::new();
    let frame = image::RgbaImage::from_fn(300, 180, |x, y| {
        image::Rgba(if x < 8 {
            [244, 97, 133, 128]
        } else if (110..190).contains(&x) && (50..130).contains(&y) {
            [209, 145, 35, 0]
        } else if x < 150 {
            [59, 107, 216, 255]
        } else {
            [31, 166, 136, 255]
        })
    });
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(frame.as_raw(), 300, 180, image::ExtendedColorType::Rgba8)
        .ok()?;
    clipboard::Image::from_png_for_test(png).ok()
}

pub(super) fn read(
    directory: &Path,
    target: Option<SelectionTarget>,
    lane: Read,
    revision: u64,
) -> Option<Item> {
    let value = instruction(directory)?;
    let mode = value.trim();
    if matches!(
        (lane, mode),
        (Read::Selection, "late-selection" | "late-image") | (Read::Clipboard, "late-clipboard")
    ) {
        std::thread::sleep(Duration::from_millis(700));
    }
    match lane {
        Read::Selection => match mode {
            "history-preview"
                if marker(directory, "history-fixture").as_deref() == Some("commands") =>
            {
                Some(Item::selection(RETIRED_PREVIEW.into(), revision))
            }
            "pin-oversized" => Some(Item::selection(pin_sample(true)?, revision)),
            "long" => {
                use std::fmt::Write as _;
                let mut text = String::from("SEL-7K3-ABCD");
                for i in 1..=40 {
                    write!(text, "\nLine {i:02} ABCDEFGHIJKLMNOPQRSTUVWXYZ").ok()?;
                }
                Some(Item::selection(text, revision))
            }
            "selection" | "dual" | "late-selection" | "late-clipboard" | "late-image" | "rich"
            | "write-busy" | "write-fail" | "write-stale" => {
                Some(Item::selection(SELECTION.into(), revision))
            }
            "mixed" => Some(Item::selection("中英\r\nA\u{301} 👩‍💻　\n".into(), revision)),
            "unavailable" => Some(Item::request(revision)),
            _ => {
                let id = mode
                    .strip_prefix("native-selection ")?
                    .parse::<u32>()
                    .ok()?;
                let target = target.filter(|t| t.process_id() == id)?;
                selection_item(target, revision)
            }
        },
        Read::Clipboard => match mode {
            "pin-exact" => Some(Item::from_clipboard(Snapshot::Text(pin_sample(false)?), 78)),
            "text" | "dual" | "late-clipboard" | "late-selection" | "stale" => {
                Some(Item::from_clipboard(
                    Snapshot::Text("CLIP-8M4-ABCDEFGHI".into()),
                    if mode == "stale" { OLD_VERSION } else { 73 },
                ))
            }
            "image" | "late-image" => Some(Item::from_clipboard(Snapshot::Image(sample()?), 75)),
            "rich" | "write-busy" | "write-fail" | "write-stale" => {
                Some(Item::from_clipboard(Snapshot::Text(RICH.into()), 76))
            }
            "whitespace" => Some(Item::from_clipboard(Snapshot::Text(" \t\r\n　".into()), 77)),
            _ => None,
        },
    }
}

// Never persist a digest from a live, native-selection or unknown source.
pub(super) fn write(
    directory: &Path,
    attempted: &std::sync::atomic::AtomicBool,
    id: CommandId,
    source: Source,
    raw: &str,
    output: &str,
) -> Result<(), Msg> {
    use sha2::{Digest, Sha256};
    let mode = instruction(directory).ok_or(Msg::CopyFailed)?;
    let name = mode.trim();
    if !matches!(
        name,
        "selection" | "text" | "dual" | "rich" | "write-busy" | "write-fail" | "write-stale"
    ) {
        return Err(Msg::CopyFailed);
    }
    let field = match source {
        Source::Selection(_) if raw == SELECTION => "selection",
        Source::ClipboardText(_)
            if matches!(raw, RICH | "CLIP-8M4-ABCDEFGHI" | "CLIP-NEW-123456") =>
        {
            "clipboard"
        }
        _ => return Err(Msg::CopyFailed),
    };
    if !attempted.swap(true, Ordering::AcqRel) {
        match name {
            "write-busy" => return Err(Msg::ClipboardBusy),
            "write-fail" => return Err(Msg::CopyFailed),
            "write-stale" => return Err(Msg::SourceChanged),
            _ => {}
        }
    }
    let data = format!(
        "{} {field} {:X}",
        id.as_str(),
        Sha256::digest(output.as_bytes())
    );
    std::fs::write(directory.join("write-result"), data).map_err(|_| Msg::CopyFailed)
}

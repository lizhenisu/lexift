//! Fixed, non-personal, in-memory test samples. Only opaque case names
//! and success counts can cross the test controller protocol.
use super::{
    super::{Access, Open, restore::unicode},
    *,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Sample {
    Rich,
    Image,
    Private,
    Plain,
}

fn register(value: &str) -> Result<u32, Error> {
    let wide: Vec<_> = value.encode_utf16().chain([0]).collect();
    // SAFETY: Each caller supplies a fixed, terminated synthetic format.
    let id = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
    valid(id >= 0xc000)?;
    Ok(id)
}

fn html() -> Vec<u8> {
    let open = "<html><body><!--StartFragment-->";
    let body = "<strong>Lexift demo</strong><br>示例 文本 42";
    let end = "<!--EndFragment--></body></html>";
    let header = |from: usize, to: usize, first: usize, last: usize| {
        format!(
            "Version:1.0\r\nStartHTML:{from:010}\r\nEndHTML:{to:010}\r\nStartFragment:{first:010}\r\nEndFragment:{last:010}\r\n"
        )
    };
    let from = header(0, 0, 0, 0).len();
    let first = from + open.len();
    let last = first + body.len();
    let header = header(from, last + end.len(), first, last);
    format!("{header}{open}{body}{end}\0").into_bytes()
}

pub(super) fn pixels() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(300 * 180 * 4);
    for y in 0..180 {
        for x in 0..300 {
            pixels.extend(if x < 8 {
                [244, 97, 133, 128]
            } else if (110..190).contains(&x) && (50..130).contains(&y) {
                [209, 145, 35, 0]
            } else if x < 150 {
                [59, 107, 216, 255]
            } else {
                [31, 166, 136, 255]
            });
        }
    }
    pixels
}

fn png() -> Result<Vec<u8>, Error> {
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, 300, 180);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|_| Error::Invalid)?;
    writer
        .write_image_data(&pixels())
        .map_err(|_| Error::Invalid)?;
    writer.finish().map_err(|_| Error::Invalid)?;
    Ok(output)
}

pub(super) fn prepare(
    session: &Mapping,
    sample: Sample,
    round: u32,
) -> Result<Vec<Prepared>, Error> {
    let mut media = markers(session, round)?;
    match sample {
        Sample::Rich => {
            media.push(Prepared::global(register("HTML Format")?, &html())?);
            media.push(Prepared::global(
                register("Rich Text Format")?,
                b"{\\rtf1\\ansi Lexift demo\\par test 42}\0",
            )?);
            media.push(unicode(RICH)?);
        }
        Sample::Image => media.push(Prepared::global(register("PNG")?, &png()?)?),
        Sample::Private => {
            media.push(Prepared::global(
                register("LexiftNext.Test.Opaque.v1")?,
                &[11, 22, 33, 44],
            )?);
            media.push(unicode(RICH)?);
        }
        Sample::Plain => media.push(unicode(SELECTION)?),
    }
    Ok(media)
}

pub(super) fn plain(guard: &Open, session: &Mapping, mode: u32) -> Result<(), Error> {
    valid(matches_lease(session))?;
    marker_matches(guard, session)?;
    let ids = marker_ids()?;
    let formats = guard.formats()?;
    valid(formats.iter().all(|(id, _)| {
        ids.contains(id)
            || [CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT, CF_LOCALE]
                .into_iter()
                .any(|fmt| *id == u32::from(fmt))
    }))?;
    let content = super::super::text_bytes(guard, CF_UNICODETEXT.into())?;
    valid(super::super::decode_text(&content)?.as_deref() == Some(expected_text(mode)?))
}

//! Cancellable software compositor shared by pins, still images and screenshots.
use crate::{
    CaptureFrame, Error, Extra, Frozen, Image, Raster, Rect, Result, Session,
    annotation_render::{self, mosaic, mosaic_lens, mosaic_worker},
    cursor::Cursor,
    image_transform, rounding, snapshot,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(crate) const MAX_REGIONS: usize = 4096;
pub(crate) const MAX_OVERLAY_BYTES: usize = 512 * 1024 * 1024;

pub fn render(
    session: &Session,
    source: &Frozen,
    bounds: Rect,
    cancelled: &AtomicBool,
) -> Result<Image> {
    render_with_cursor(
        session,
        source,
        bounds,
        session.image_cursor.as_deref(),
        cancelled,
    )
}

/// Render the requested source crop with the document transforms.
/// Cursor pixels never enter the texture sampled for a privacy effect.
pub fn render_with_cursor(
    session: &Session,
    source: &Frozen,
    bounds: Rect,
    cursor: Option<&Cursor>,
    cancelled: &AtomicBool,
) -> Result<Image> {
    check(cancelled)?;
    if !source.bounds().contains_rect(bounds)
        || !source
            .frames()
            .iter()
            .any(|f| f.bounds().intersection(bounds).is_some())
    {
        return Err(Error::new("Selection is outside the frozen image"));
    }
    let mut surface = if session.has_content() {
        compose(session, source, bounds, cursor, cancelled)?
    } else {
        let image = source.crop_cancellable(bounds, cancelled)?;
        if cursor.is_none()
            && session.image_mask.is_none()
            && session.image_corner_radius == 0
            && session.screenshot_decoration.is_none()
            && session.image_orientation == image_transform::Orientation::identity()
            && session.image_scale == Default::default()
            && session.image_color == Default::default()
        {
            return Ok(image);
        }
        let mut base = image.into_raster()?;
        prepare_base(session, &mut base, cursor, cancelled)?;
        base
    };
    check(cancelled)?;
    let radius = session.image_corner_radius.min(rounding::limit(bounds));
    rounding::apply(&mut surface.pixels, bounds, bounds, radius, None, cancelled)?;
    if let Some(effect) = session.screenshot_decoration {
        effect.bounds(bounds)?.pixel_bytes()?;
        surface = effect.compose(surface, radius, cancelled)?;
    }
    let full = session.image_source.unwrap_or(surface.bounds);
    surface = image_transform::finish_scaled(
        surface,
        full,
        session.image_orientation,
        session.image_color,
        session.image_scale,
        cancelled,
    )?;
    check(cancelled)?;
    surface.into_image()
}

fn check(cancelled: &AtomicBool) -> Result<()> {
    if cancelled.load(Ordering::Acquire) {
        Err(Error::new("Annotation export cancelled"))
    } else {
        Ok(())
    }
}
fn prepare_base(
    session: &Session,
    surface: &mut Raster,
    cursor: Option<&Cursor>,
    cancelled: &AtomicBool,
) -> Result<()> {
    if let Some(pointer) = cursor {
        pointer.paint(surface.bounds, &mut surface.pixels);
    }
    if let Some(mask) = &session.image_mask {
        mask.clip(&mut surface.pixels, surface.bounds, cancelled)?;
    }
    Ok(())
}

/// A filter margin or a displaced lens can read past the source image edge.
fn sample(source: &Frozen, rect: Rect, cancelled: &AtomicBool) -> Result<Raster> {
    if source.bounds().contains_rect(rect)
        && source
            .frames()
            .iter()
            .any(|f| f.bounds().intersection(rect).is_some())
    {
        return source.crop_cancellable(rect, cancelled)?.into_raster();
    }
    let mut pixels = vec![0; rect.pixel_bytes()?];
    for frame in source.frames() {
        if let Some(shared) = frame.bounds().intersection(rect) {
            let piece = source.crop_cancellable(shared, cancelled)?.into_raster()?;
            copy_rows(&mut pixels, rect, &piece, cancelled)?;
        }
    }
    Ok(Raster {
        bounds: rect,
        pixels,
    })
}
fn copy_rows(
    output: &mut [u8],
    bounds: Rect,
    piece: &Raster,
    cancelled: &AtomicBool,
) -> Result<()> {
    let src = piece.bounds;
    let width = src.width() as usize * 4;
    let target = bounds.width() as usize * 4;
    let start = (src.top - bounds.top) as usize * target + (src.left - bounds.left) as usize * 4;
    for (y, row) in piece.pixels.chunks_exact(width).enumerate() {
        check(cancelled)?;
        let offset = start + y * target;
        output[offset..offset + width].copy_from_slice(row);
    }
    Ok(())
}

fn charge(budget: &mut usize, bytes: usize) -> Result<()> {
    *budget = budget
        .checked_sub(bytes)
        .ok_or(Error::new("Annotation memory budget exceeded"))?;
    Ok(())
}

/// Deduplicate work before reading pixels. A full-screen copy would both retain
/// unrelated content and double the cost of a small selection.
pub fn samples(
    session: &Session,
    source: &Frozen,
    bounds: Rect,
    include_base: bool,
    cancelled: &AtomicBool,
) -> Result<CaptureFrame> {
    let mut budget = MAX_OVERLAY_BYTES;
    let layout = source.layout();
    let mut requested = Vec::new();
    if include_base {
        requested.push(bounds);
        charge(&mut budget, bounds.pixel_bytes()?.saturating_mul(2))?;
    }
    for object in &session.objects {
        check(cancelled)?;
        if matches!(object.extra, Extra::Mosaic(_)) {
            for (_, rect) in mosaic::work_regions(object, &layout) {
                charge(&mut budget, rect.pixel_bytes()?.saturating_mul(2))?;
                requested.push(rect);
                if requested.len() > MAX_REGIONS {
                    return Err(Error::new("Too many effect samples"));
                }
            }
        }
    }
    let mut sources = if include_base {
        Vec::new()
    } else {
        mosaic_lens::sources(&session.objects, bounds)
    };
    for &roi in &requested {
        check(cancelled)?;
        sources.extend(mosaic_lens::sources(&session.objects, roi));
        if requested.len() + sources.len() > MAX_REGIONS {
            return Err(Error::new("Too many lens samples"));
        }
    }
    requested.extend(sources);
    requested
        .sort_unstable_by_key(|r| std::cmp::Reverse(u64::from(r.width()) * u64::from(r.height())));
    let mut regions: Vec<Raster> = Vec::new();
    for area in requested {
        check(cancelled)?;
        if regions.iter().any(|r| r.bounds.contains_rect(area)) {
            continue;
        }
        charge(&mut budget, area.pixel_bytes()?)?;
        regions.push(sample(source, area, cancelled)?);
    }
    Ok(CaptureFrame {
        revision: 1,
        serial: 1,
        regions,
    })
}

fn compose(
    session: &Session,
    source: &Frozen,
    bounds: Rect,
    cursor: Option<&Cursor>,
    cancelled: &AtomicBool,
) -> Result<Raster> {
    if session.objects.len() > crate::MAX_OBJECTS
        || session.image_snapshot_bytes() > crate::MAX_DOCUMENT_BYTES
    {
        return Err(Error::new("Annotation document too large"));
    }
    if super::font_service::document_needs_fonts(session) && !super::font_service::ready() {
        return Err(Error::new("Annotation font directory unavailable"));
    }
    let capture = Arc::new(samples(session, source, bounds, true, cancelled)?);
    let mut visible = session.restored_image();
    if visible.displays.is_empty() {
        visible.displays = vec![bounds];
    }
    let job = mosaic_worker::Job {
        session: Arc::new(visible),
        provisional_index: None,
        monitors: source.monitors(),
        capture,
    };
    let effects = mosaic_worker::process_once(&job, &|| cancelled.load(Ordering::Acquire))
        .ok_or(Error::new("Incomplete or cancelled annotation effects"))?;
    flatten(job, &effects, bounds, cursor, cancelled)
}

fn flatten(
    mut job: mosaic_worker::Job,
    effects: &mosaic_worker::Frame,
    bounds: Rect,
    cursor: Option<&Cursor>,
    cancelled: &AtomicBool,
) -> Result<Raster> {
    check(cancelled)?;
    let partitions = snapshot::render_partitions(bounds, &job.monitors, 1.);
    let bytes = bounds.pixel_bytes()?;
    // A single, exactly covered output already owns its source crop. Lenses
    // and privacy effects must finish sampling the original before the cursor,
    // mask or annotation pixels can modify it. A shared capture stays immutable.
    if let [(area, scale)] = partitions.as_slice()
        && *area == bounds
        && let [only] = job.capture.regions.as_slice()
        && only.bounds == bounds
        && only.pixels.len() == bytes
        && let Some(capture) = Arc::get_mut(&mut job.capture)
    {
        let overlay =
            annotation_render::render_export(&job.session, bounds, *scale, effects.into(), capture)
                .ok_or(Error::new("Incomplete annotation image"))?;
        check(cancelled)?;
        let mut region = capture
            .regions
            .pop()
            .ok_or(Error::new("Missing annotation crop"))?;
        prepare_base(&job.session, &mut region, cursor, cancelled)?;
        paint(&mut region, &overlay, cancelled)?;
        check(cancelled)?;
        return Ok(region);
    }

    let mut result = Raster {
        bounds,
        pixels: vec![
            if job.session.image_mask.is_some() {
                0
            } else {
                255
            };
            bytes
        ],
    };
    for (area, scale) in partitions {
        check(cancelled)?;
        let mut region = snapshot::crop_frames(&job.capture.regions, area)?;
        prepare_base(&job.session, &mut region, cursor, cancelled)?;
        let overlay = annotation_render::render_export(
            &job.session,
            area,
            scale,
            effects.into(),
            &job.capture,
        )
        .ok_or(Error::new("Incomplete annotation image"))?;
        paint(&mut region, &overlay, cancelled)?;
        copy_rows(&mut result.pixels, bounds, &region, cancelled)?;
    }
    Ok(result)
}

fn paint(region: &mut Raster, overlay: &tiny_skia::Pixmap, cancelled: &AtomicBool) -> Result<()> {
    check(cancelled)?;
    let area = region.bounds;
    let mut pixels =
        tiny_skia::PixmapMut::from_bytes(&mut region.pixels, area.width(), area.height())
            .ok_or(Error::new("Invalid annotation pixels"))?;
    pixels.draw_pixmap(
        0,
        0,
        overlay.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );
    Ok(())
}

#[cfg(test)]
mod tests;

//! Reconstitute a static screen selection from only its published rectangle
//! and the additional sample ranges requested by annotation effects.
use super::*;
use lexift_capture::{Frame, Frozen, Rect};

fn envelope(rects: &[Rect]) -> Option<Rect> {
    rects.iter().copied().reduce(|a, b| {
        Rect::new(
            a.left.min(b.left),
            a.top.min(b.top),
            a.right.max(b.right),
            a.bottom.max(b.bottom),
        )
    })
}

fn cropped(
    frame: &Frame,
    parts: &[Rect],
    budget: &mut usize,
    cancel: &AtomicBool,
) -> Result<Frame> {
    let area = envelope(parts).ok_or(Error::Invalid)?;
    if area == frame.bounds() && parts.contains(&area) {
        *budget = budget
            .checked_sub(frame.shared_rgba().capacity())
            .ok_or(Error::TooLarge)?;
        return Ok(frame.clone());
    }
    let length = area.pixel_bytes().map_err(|_| Error::TooLarge)?;
    *budget = budget.checked_sub(length).ok_or(Error::TooLarge)?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(length)
        .map_err(|_| Error::TooLarge)?;
    // When too many effects require packing, intermediate screen pixels must
    // never enter the retained allocation. Leave them transparent instead.
    pixels.resize(length, 0);
    let source = frame.bounds();
    for part in parts {
        let row = part.width() as usize * 4;
        for y in part.top..part.bottom {
            check(cancel)?;
            let src = ((y - source.top) as usize * source.width() as usize
                + (part.left - source.left) as usize)
                * 4;
            let dest = ((y - area.top) as usize * area.width() as usize
                + (part.left - area.left) as usize)
                * 4;
            pixels[dest..dest + row].copy_from_slice(&frame.rgba()[src..src + row]);
        }
    }
    Frame::new(area, frame.dpi(), Arc::new(pixels)).map_err(|_| Error::Invalid)
}

/// Return the non-overlapping portions of a sample that extend past the
/// editable rectangle. Preserve source DPI and the original coordinate system.
fn outside(sample: Rect, inside: Rect, dest: &mut Vec<Rect>) {
    let Some(cut) = sample.intersection(inside) else {
        dest.push(sample);
        return;
    };
    dest.extend(
        [
            Rect::new(sample.left, sample.top, sample.right, cut.top),
            Rect::new(sample.left, cut.bottom, sample.right, sample.bottom),
            Rect::new(sample.left, cut.top, cut.left, cut.bottom),
            Rect::new(cut.right, cut.top, sample.right, cut.bottom),
        ]
        .into_iter()
        .filter(|r| r.valid()),
    );
}

pub(super) fn capture(
    snapshot: &DocumentSnapshot,
    cancel: &AtomicBool,
) -> Result<DocumentSnapshot> {
    let source = snapshot.frozen();
    let bounds = snapshot.visible();
    let mut needed = vec![bounds];
    let session = snapshot.session();
    if !session.objects.is_empty() {
        let samples =
            lexift_annotation::samples(session, source, bounds, false, cancel).map_err(|_| {
                if cancel.load(Ordering::Acquire) {
                    Error::Cancelled
                } else {
                    Error::TooLarge
                }
            })?;
        for area in samples.regions {
            outside(area.bounds, bounds, &mut needed);
        }
    }
    let mut requests = Vec::new();
    for frame in source.frames() {
        let parts = needed
            .iter()
            .filter_map(|r| frame.bounds().intersection(*r))
            .collect::<Vec<_>>();
        if !parts.is_empty() {
            requests.push((frame, parts));
        }
    }
    let mut frames = Vec::new();
    let mut budget = MAX_BYTES;
    let pack = requests
        .iter()
        .map(|(_, pieces)| pieces.len())
        .sum::<usize>()
        > 62;
    for (frame, parts) in requests {
        if pack {
            frames.push(cropped(frame, &parts, &mut budget, cancel)?);
        } else {
            for part in &parts {
                frames.push(cropped(
                    frame,
                    std::slice::from_ref(part),
                    &mut budget,
                    cancel,
                )?);
            }
        }
    }
    // A desktop can be L-shaped. A selected edge may lie entirely in a
    // monitor gap, so the clipped monitor rectangles alone can be narrower
    // than the original selection. Add only the missing white corner pixels,
    // matching Frozen::crop's representation of gaps.
    let union = frames.iter().map(Frame::bounds).collect::<Vec<_>>();
    let extent = envelope(&union).ok_or(Error::Invalid)?;
    for (x, y) in [
        (bounds.left, bounds.top),
        (bounds.right - 1, bounds.bottom - 1),
    ] {
        let corner = Rect::new(x, y, x + 1, y + 1);
        if !extent.contains_rect(corner) {
            frames
                .push(Frame::new(corner, 96, Arc::new(vec![255; 4])).map_err(|_| Error::Invalid)?);
        }
    }
    let source = Frozen::new(frames).map_err(|_| Error::TooLarge)?;
    let mut document = session.restored_image();
    document.image_source = Some(bounds);
    document.image_crop = None;
    check(cancel)?;
    DocumentSnapshot::from_session(source, document, Source::History).map_err(|_| Error::Invalid)
}

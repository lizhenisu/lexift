use super::mosaic::{self, Tile};
use crate::{
    CaptureFrame,
    annotation::{Extra, Session},
    geometry::Rect,
};
use std::sync::Arc;

pub(crate) struct Frame {
    pub tiles: Vec<Tile>,
}

/// Recording retains the two object-index spaces. A lower layer can use
/// upper ordinary marks in a lens, but never an upper effect or a lens.
#[derive(Clone, Copy)]
pub(crate) enum Peer<'a> {
    Solo,
    Desktop(&'a Session, &'a Frame),
    Recording(&'a Session),
}
/// Current drag feedback can reuse a completed sample, never an old callback.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub frame: &'a Frame,
    pub preview: Option<(usize, &'a crate::annotation::Object)>,
    pub remask: bool,
    pub peer: Option<Peer<'a>>,
}
impl<'a> From<&'a Frame> for View<'a> {
    fn from(frame: &'a Frame) -> Self {
        Self {
            frame,
            preview: None,
            remask: false,
            peer: None,
        }
    }
}

pub(crate) struct Job {
    pub session: Arc<Session>,
    pub provisional_index: Option<usize>,
    pub monitors: Vec<(Rect, f32)>,
    pub capture: Arc<CaptureFrame>,
}
pub(crate) fn process_once(job: &Job, cancelled: &dyn Fn() -> bool) -> Option<Frame> {
    process_with_peer(job, cancelled, None)
}

pub(crate) fn process_with_peer(
    job: &Job,
    cancelled: &dyn Fn() -> bool,
    peer: Option<Peer<'_>>,
) -> Option<Frame> {
    let scratch = &mut mosaic::Scratch::default();
    let mut result = Frame { tiles: Vec::new() };
    for (index, object) in job.session.objects.iter().enumerate() {
        if cancelled() {
            return None;
        }
        if matches!(&object.extra,Extra::Mosaic(m) if m.strength > 0) {
            let monitors: Vec<_> = job.monitors.iter().map(|(bounds, _)| *bounds).collect();
            let regions = mosaic::work_regions(object, &monitors);
            let previous_tiles = result.tiles.len();
            let partial = job.provisional_index == Some(index);
            for (body, bounds) in &regions {
                let bounds = *bounds;
                let Some(source) = job
                    .capture
                    .regions
                    .iter()
                    .find(|r| {
                        r.bounds.left <= bounds.left
                            && r.bounds.top <= bounds.top
                            && r.bounds.right >= bounds.right
                            && r.bounds.bottom >= bounds.bottom
                    })
                    .or_else(|| {
                        (job.provisional_index == Some(index))
                            .then(|| {
                                job.capture
                                    .regions
                                    .iter()
                                    .filter_map(|r| {
                                        let overlap = mosaic::intersect(bounds, r.bounds)?;
                                        Some((
                                            r,
                                            (overlap.right as i64 - overlap.left as i64)
                                                * (overlap.bottom as i64 - overlap.top as i64),
                                        ))
                                    })
                                    .max_by_key(|(_, area)| *area)
                                    .map(|(r, _)| r)
                            })
                            .flatten()
                    })
                else {
                    if partial { continue } else { return None }
                };
                let roi = mosaic::intersect(bounds, source.bounds)?;
                let mut overlay = tiny_skia::Pixmap::new(
                    (roi.right - roi.left) as u32,
                    (roi.bottom - roi.top) as u32,
                )?;
                for &(monitor, scale) in &job.monitors {
                    if cancelled() {
                        return None;
                    }
                    if let Some(shared) = mosaic::intersect(roi, monitor) {
                        if let Some(Peer::Desktop(desktop, frame)) = peer {
                            let base = super::render_export(
                                desktop,
                                shared,
                                scale,
                                View {
                                    peer: Some(Peer::Recording(&job.session)),
                                    ..frame.into()
                                },
                                &job.capture,
                            )?;
                            overlay.draw_pixmap(
                                shared.left - roi.left,
                                shared.top - roi.top,
                                base.as_ref(),
                                &tiny_skia::PixmapPaint::default(),
                                tiny_skia::Transform::identity(),
                                None,
                            );
                        }
                        let marks = super::render_captured_effects(
                            &job.session,
                            index,
                            shared,
                            scale,
                            View {
                                peer,
                                ..(&result).into()
                            },
                            &job.capture,
                        )?;
                        overlay.draw_pixmap(
                            shared.left - roi.left,
                            shared.top - roi.top,
                            marks.as_ref(),
                            &tiny_skia::PixmapPaint::default(),
                            tiny_skia::Transform::identity(),
                            None,
                        );
                    }
                }
                let Some(mut tile) =
                    mosaic::prepare(&overlay, object, roi, &job.capture, cancelled, scratch)
                else {
                    if partial { continue } else { return None }
                };
                tile.index = index;
                tile.visible_monitors = job.monitors.iter().map(|(bounds, _)| *bounds).collect();
                if mosaic::clip_output(&mut tile, *body).is_none() {
                    if partial { continue } else { return None }
                }
                // Recording frames are never remasked, dragged or installed
                // in the interactive raster cache.
                if peer.is_none() {
                    mosaic::set_snapshot_feedback(&mut tile, &job.capture, object, &monitors);
                    tile.finalize_raster_key();
                }
                result.tiles.push(tile);
            }
            if !regions.is_empty() && result.tiles.len() == previous_tiles {
                return None;
            }
        }
    }
    (!cancelled()).then_some(result)
}

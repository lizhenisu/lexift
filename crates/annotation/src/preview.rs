//! Transient unpremultiplied RGBA layers for a native transparent surface.
//! An instance belongs to one document revision and one frozen sample.
use crate::{
    CaptureFrame, Error, Extra, Frozen, Image, Kind, Object, ObjectId, Raster, Rect, Result,
    Session,
    annotation_render::{self, mosaic_worker},
    composition,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct PreviewLayer {
    document: Arc<Session>,
    viewport: Rect,
    capture: Arc<CaptureFrame>,
    effects: mosaic_worker::Frame,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    Complete,
    Ink,
    Controls,
}
impl PreviewLayer {
    /// Compile effect dependencies once, even if the view is split across many tiles.
    pub fn new(
        document: Arc<Session>,
        source: Option<&Frozen>,
        viewport: Rect,
        cancelled: &AtomicBool,
    ) -> Result<Self> {
        viewport.pixel_bytes()?;
        if cancelled.load(Ordering::Acquire)
            || document.objects.len() > crate::MAX_OBJECTS
            || document.image_snapshot_bytes() > crate::MAX_DOCUMENT_BYTES
        {
            return Err(Error::new("Cancelled or oversized preview"));
        }
        if crate::font_service::document_needs_fonts(&document) && !crate::font_service::ready() {
            return Err(Error::new("Annotation fonts unavailable"));
        }
        let needs_source = document.objects.iter().any(sampled);
        let (capture, effects) = if needs_source {
            let source = source.ok_or(Error::new("A source frame is required for this effect"))?;
            let capture = Arc::new(composition::samples(
                &document, source, viewport, false, cancelled,
            )?);
            let job = mosaic_worker::Job {
                session: document.clone(),
                provisional_index: None,
                monitors: source.monitors(),
                capture: capture.clone(),
            };
            let effects = mosaic_worker::process_once(&job, &|| cancelled.load(Ordering::Acquire))
                .ok_or(Error::new("Cancelled or incomplete preview effects"))?;
            (capture, effects)
        } else {
            (
                Arc::new(CaptureFrame {
                    serial: 1,
                    revision: 1,
                    regions: Vec::new(),
                }),
                mosaic_worker::Frame { tiles: Vec::new() },
            )
        };
        Ok(Self {
            document,
            viewport,
            capture,
            effects,
        })
    }
    /// Pixels cover only the annotation layer. The caller supplies the physical
    /// scale of this viewport, including for mixed-DPI spans.
    pub fn tile(
        &self,
        bounds: Rect,
        scale: f32,
        hovered: Option<ObjectId>,
        cancel: &AtomicBool,
    ) -> Result<Option<Image>> {
        self.render_tile(bounds, scale, hovered, cancel, Content::Complete)
    }
    /// A clean image for the recording surface. No selection rectangle,
    /// hovered outline or erase interaction is included in an encoded frame.
    pub fn ink(&self, bounds: Rect, scale: f32, cancel: &AtomicBool) -> Result<Option<Image>> {
        self.render_tile(bounds, scale, None, cancel, Content::Ink)
    }
    /// Only interaction marks for a separate capture-excluded window.
    pub fn controls(
        &self,
        bounds: Rect,
        scale: f32,
        hovered: Option<ObjectId>,
        cancel: &AtomicBool,
    ) -> Result<Option<Image>> {
        self.render_tile(bounds, scale, hovered, cancel, Content::Controls)
    }
    fn render_tile(
        &self,
        bounds: Rect,
        scale: f32,
        hovered: Option<ObjectId>,
        cancel: &AtomicBool,
        content: Content,
    ) -> Result<Option<Image>> {
        if !self.viewport.contains_rect(bounds)
            || !(0.25..=16.).contains(&scale)
            || cancel.load(Ordering::Acquire)
        {
            return Err(Error::new("Cancelled or invalid preview tile"));
        }
        if !self.document.has_content() && self.document.rectangle_erase_geometry().is_none() {
            return Ok(None);
        }
        let mut layer = if content == Content::Controls {
            bounds.pixel_bytes()?;
            tiny_skia::Pixmap::new(bounds.width(), bounds.height())
        } else {
            annotation_render::render_export(
                &self.document,
                bounds,
                scale,
                (&self.effects).into(),
                &self.capture,
            )
        }
        .ok_or(Error::new("Incomplete preview tile"))?;
        if content != Content::Ink {
            annotation_render::draw_interaction(
                &mut layer,
                &self.document,
                bounds,
                scale,
                hovered.and_then(|id| self.document.object_index(id)),
            );
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::new("Preview cancelled"));
        }
        if !layer.pixels().iter().any(|p| p.alpha() != 0) {
            return Ok(None);
        }
        Raster {
            bounds,
            pixels: layer.take(),
        }
        .into_image()
        .map(Some)
    }
}

fn sampled(object: &Object) -> bool {
    matches!(object.extra, Extra::Magnifier { .. })
        || matches!(&object.extra,Extra::Mosaic(m) if m.strength>0)
}

/// Conservative union of both old and new ink. Cross-object dependencies and
/// unbounded glyph extents invalidate a full viewport, including erased pixels.
pub fn damage(before: &Session, after: &Session, viewport: Rect, scale: f32) -> Option<Rect> {
    if before.watermark != after.watermark
        || before.watermark_erased != after.watermark_erased
        || before.spotlight_opacity != after.spotlight_opacity
        || before.spotlight_erased != after.spotlight_erased
        || before.rectangle_erase_geometry() != after.rectangle_erase_geometry()
        || before.rectangle_erase_show_handles() != after.rectangle_erase_show_handles()
        || before.displays != after.displays
        || before.image_orientation != after.image_orientation
    {
        return Some(viewport);
    }
    let mut union: Option<Rect> = None;
    let lens = before
        .objects
        .iter()
        .chain(&after.objects)
        .any(|o| o.kind == Kind::Magnifier);
    for i in 0..before.objects.len().max(after.objects.len()) {
        let a = before.objects.get(i);
        let b = after.objects.get(i);
        if a == b && (before.selected == Some(i)) == (after.selected == Some(i)) {
            continue;
        }
        if lens {
            return Some(viewport);
        }
        for object in a.into_iter().chain(b) {
            if object.kind.is_spotlight()
                || matches!(object.kind, Kind::Sequence | Kind::Text | Kind::Magnifier)
                || matches!(object.extra, Extra::Polyline { curved: true, .. })
            {
                return Some(viewport);
            }
            let b = object.bounds;
            let extra = if matches!(object.kind, Kind::Arrow | Kind::Polyline) {
                10.
            } else {
                2.
            };
            let padding = (extra * object.style.width + 24.) * scale;
            let ink = Rect::new(
                (b.left - padding).floor() as i32,
                (b.top - padding).floor() as i32,
                (b.right + padding).ceil() as i32,
                (b.bottom + padding).ceil() as i32,
            );
            if let Some(r) = ink.intersection(viewport) {
                union = Some(union.map_or(r, |u| {
                    Rect::new(
                        u.left.min(r.left),
                        u.top.min(r.top),
                        u.right.max(r.right),
                        u.bottom.max(r.bottom),
                    )
                }));
            }
        }
    }
    union
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Editor, Tool};
    use lexift_capture::Frame;

    #[test]
    fn drawing_is_transparent_outside_ink_and_clip_and_cancellation_are_checked() {
        let bounds = Rect::new(-640, -48, 640, 336);
        let mut editor = Editor::new();
        editor.set_tool(Tool::Rectangle);
        editor.settings_mut().style.fill = true;
        editor.settings_mut().style.rounding = 0.;
        let before = editor.preview();
        editor.begin((-500., 12.), 1.);
        editor.finish((-440., 80.), false);
        let after = editor.preview();
        let ink = damage(&before, &after, bounds, 1.).unwrap();
        assert!(ink.contains_rect(Rect::new(-500, 12, -440, 80)));
        assert!(ink.right < 0);
        assert!(damage(&after, &after, bounds, 1.).is_none());
        let cancel = AtomicBool::new(false);
        let compiled = PreviewLayer::new(Arc::new(after), None, bounds, &cancel).unwrap();
        assert!(
            compiled
                .tile(Rect::new(0, -48, 640, 336), 1.25, None, &cancel)
                .unwrap()
                .is_none()
        );
        let a = compiled.tile(ink, 1., None, &cancel).unwrap().unwrap();
        assert_eq!(a.pixels[3], 0);
        assert!(a.pixels.iter().any(|&v| v > 0));
        assert!(
            compiled
                .tile(Rect::new(-641, -48, -32, 330), 1., None, &cancel)
                .is_err()
        );
        cancel.store(true, Ordering::Release);
        assert!(compiled.tile(ink, 1., None, &cancel).is_err());
    }
    #[test]
    fn recording_ink_does_not_contain_selection_and_controls_do_not_contain_ink() {
        let bounds = Rect::new(-80, -60, 80, 60);
        let mut editor = Editor::new();
        editor.set_tool(Tool::Rectangle);
        editor.settings_mut().style.fill = true;
        editor.begin((-60., -40.), 1.);
        editor.finish((60., 40.), false);
        let mut session = editor.preview();
        session.selected = Some(0);
        let cancel = AtomicBool::new(false);
        let selected = PreviewLayer::new(Arc::new(session.clone()), None, bounds, &cancel).unwrap();
        session.selected = None;
        let plain = PreviewLayer::new(Arc::new(session), None, bounds, &cancel).unwrap();
        let ink = selected.ink(bounds, 1., &cancel).unwrap().unwrap();
        let controls = selected
            .controls(bounds, 1., None, &cancel)
            .unwrap()
            .unwrap();
        assert_eq!(plain.tile(bounds, 1., None, &cancel).unwrap().unwrap(), ink);
        assert_ne!(
            selected.tile(bounds, 1., None, &cancel).unwrap().unwrap(),
            ink
        );
        let center = (60 * 160 + 80) * 4 + 3;
        assert!(ink.pixels[center] > 0);
        assert_eq!(controls.pixels[center], 0);
        assert!(controls.pixels.iter().any(|&x| x != 0));
        assert!(plain.controls(bounds, 1., None, &cancel).unwrap().is_none());
    }
    #[test]
    fn source_is_mandatory_for_sampling_and_never_blitted_to_an_unmarked_tile() {
        let bounds = Rect::new(-120, 0, 120, 80);
        let desktop = Frozen::new(vec![
            Frame::new(bounds, 96, Arc::new([20, 61, 80, 255].repeat(240 * 80))).unwrap(),
        ])
        .unwrap();
        let cancel = AtomicBool::new(false);
        for tool in [Tool::MosaicArea, Tool::Magnifier] {
            let mut editor = Editor::new();
            editor.set_tool(tool);
            editor.begin((-85., 10.), 1.);
            editor.finish((-43., 43.), false);
            let session = Arc::new(editor.snapshot());
            assert!(PreviewLayer::new(session.clone(), None, bounds, &cancel).is_err());
            let prepared = PreviewLayer::new(session, Some(&desktop), bounds, &cancel).unwrap();
            assert!(
                prepared
                    .tile(Rect::new(60, 0, 120, 80), 1., None, &cancel)
                    .unwrap()
                    .is_none()
            );
            let tile = prepared
                .tile(Rect::new(-120, 0, 0, 80), 1., None, &cancel)
                .unwrap()
                .unwrap();
            assert_eq!(
                &tile.pixels[(22 * 120 + 58) * 4..(22 * 120 + 58) * 4 + 4],
                &[20, 61, 80, 255]
            );
        }
    }
}

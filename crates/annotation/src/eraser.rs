//! Eraser capture and visible-target resolution share the document's raster coverage.
use crate::{
    annotation::{Bounds, Extra, Kind, Session},
    annotation_erase::{
        EraseRegion, EraseTarget, ErasedCoverage, RectangleEraseHit, RoundedRectangle,
    },
    geometry::Rect,
};
use tiny_skia::{Paint, Pixmap};

pub(super) struct Press {
    start: (f32, f32),
    last: (f32, f32),
    pub diameter: f32,
    brush: bool,
    edit: Option<(RoundedRectangle, RectangleEraseHit)>,
    scale: f32,
}

pub fn has_coverage(session: &Session) -> bool {
    !session.watermark_erased.is_empty()
        || !session.spotlight_erased.is_empty()
        || session
            .objects
            .iter()
            .any(|object| !object.erased.is_empty())
}
impl Press {
    pub fn begin(
        session: &mut Session,
        point: (f32, f32),
        brush: bool,
        diameter: f32,
        scale: f32,
        views: &[(Rect, f32)],
    ) -> Self {
        let edit = if !brush {
            session
                .rectangle_erase_geometry()
                .and_then(|geometry| geometry.hit(point, scale).map(|hit| (geometry, hit)))
        } else {
            None
        };
        if edit.is_some() {
            session.begin_drag();
        } else {
            session.finish_rectangle_erase();
            if brush {
                session.begin_drag();
            } else {
                session.begin_rectangle_erase(RoundedRectangle {
                    bounds: Bounds::from_corners(point, point),
                    rounding: crate::annotation::Style::default().rounding,
                    creation_scale: scale,
                });
            }
        }
        let mut press = Self {
            start: point,
            last: point,
            diameter,
            brush,
            edit,
            scale,
        };
        press.update(session, point, views);
        press
    }
    pub fn update(&mut self, session: &mut Session, point: (f32, f32), views: &[(Rect, f32)]) {
        let region = if self.brush {
            EraseRegion::Brush {
                points: if point == self.last {
                    vec![point]
                } else {
                    vec![self.last, point]
                },
                diameter: self.diameter,
            }
        } else {
            let Some(mut geometry) = session.rectangle_erase_geometry() else {
                return;
            };
            if let Some((before, hit)) = self.edit {
                geometry = before;
                match hit {
                    RectangleEraseHit::Body => {
                        let (dx, dy) = (point.0 - self.start.0, point.1 - self.start.1);
                        geometry.bounds = Bounds {
                            left: before.bounds.left + dx,
                            top: before.bounds.top + dy,
                            right: before.bounds.right + dx,
                            bottom: before.bounds.bottom + dy,
                        };
                    }
                    RectangleEraseHit::Handle(handle) => {
                        geometry.edit_handle(handle, point, self.scale)
                    }
                }
            } else {
                geometry.bounds = Bounds::from_corners(self.start, point);
            }
            let Some(region) = session.prepare_rectangle_erase(geometry) else {
                return;
            };
            region
        };
        let targets = visible_targets(session, &region, views);
        if self.brush {
            session.erase(region, &targets);
        } else {
            session.apply_rectangle_erase(region, &targets);
        }
        self.last = point;
    }
    #[cfg(test)]
    pub fn edit_hit(&self) -> Option<RectangleEraseHit> {
        self.edit.map(|(_, hit)| hit)
    }
}

/// Compare only the affected physical ROI. This rejects blank and repeated cuts,
/// including shape interiors and transparent text pixels, rather than guessing by bounds.
fn changed(frame: &mut Pixmap, roi: Rect, region: &EraseRegion) -> bool {
    let before = frame.data().to_vec();
    crate::annotation_render::erase_coverage(frame, roi, &[ErasedCoverage::new(region.clone())]);
    before != frame.data()
}
pub(super) fn visible_targets(
    session: &Session,
    region: &EraseRegion,
    views: &[(Rect, f32)],
) -> Vec<EraseTarget> {
    let mut targets = Vec::new();
    let b = region.bounds();
    let roi = Rect {
        left: b.left.floor() as i32,
        top: b.top.floor() as i32,
        right: b.right.ceil() as i32,
        bottom: b.bottom.ceil() as i32,
    };
    for &(view, scale) in views {
        let Some(roi) = crate::annotation_render::mosaic::intersect(roi, view) else {
            continue;
        };
        let Some(mut frame) =
            Pixmap::new((roi.right - roi.left) as u32, (roi.bottom - roi.top) as u32)
        else {
            continue;
        };
        for object in &session.objects {
            if object.kind.is_spotlight() {
                continue;
            }
            frame.fill(tiny_skia::Color::TRANSPARENT);
            match &object.extra {
                Extra::Mosaic(m) if m.strength > 0 => {
                    let mut white = Paint::default();
                    white.set_color_rgba8(255, 255, 255, 255);
                    crate::annotation_render::mosaic::paint_mask(&mut frame, object, roi, &white);
                }
                Extra::Magnifier { .. } => {
                    crate::annotation_render::draw_magnifier_mask(&mut frame, object, roi);
                    crate::annotation_render::draw_magnifier_overlay(
                        &mut frame, object, roi, scale,
                    );
                }
                Extra::Mosaic(_) => continue,
                _ => crate::annotation_render::draw_content_object(
                    &mut frame, object, roi, scale, None,
                ),
            }
            if object.kind != Kind::Magnifier {
                crate::annotation_render::erase_coverage(&mut frame, roi, &object.erased);
            }
            let target = EraseTarget::Object(object.id);
            if !targets.contains(&target) && changed(&mut frame, roi, region) {
                targets.push(target);
            }
        }
        // Independent global targets must not include each other's pixels.
        for (target, enabled) in [
            (EraseTarget::Watermark, session.watermark.is_some()),
            (
                EraseTarget::Spotlight,
                session.objects.iter().any(|o| o.kind.is_spotlight()),
            ),
        ] {
            if !enabled || targets.contains(&target) {
                continue;
            }
            frame.fill(tiny_skia::Color::TRANSPARENT);
            let mut backdrop = Session::new();
            backdrop.displays = if session.displays.is_empty() {
                views.iter().map(|(view, _)| *view).collect()
            } else {
                session.displays.clone()
            };
            if target == EraseTarget::Watermark {
                backdrop.watermark = session.watermark.clone();
                backdrop.watermark_erased = session.watermark_erased.clone();
            } else {
                backdrop.objects = session
                    .objects
                    .iter()
                    .filter(|o| o.kind.is_spotlight())
                    .cloned()
                    .collect();
                backdrop.spotlight_opacity = session.spotlight_opacity;
                backdrop.spotlight_erased = session.spotlight_erased.clone();
            }
            let _ =
                crate::annotation_render::draw_backdrop(&mut frame, &backdrop, roi, scale, None);
            if changed(&mut frame, roi, region) {
                targets.push(target);
            }
        }
    }
    targets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{
        EditScope, Kind, MosaicAnnotation, MosaicEffect, Object, ObjectId, Style,
    };
    pub(super) fn object(kind: Kind, scale: f32) -> Object {
        Object {
            image_basis: Default::default(),
            id: ObjectId::DRAFT,
            erased: Vec::new(),
            kind,
            bounds: Bounds::from_corners((-80., -60.), (80., 60.)),
            points: vec![(-80., 0.), (80., 0.)],
            style: Style {
                fill: !matches!(kind, Kind::Polyline),
                rounding: 0.,
                width: 12.,
                ..Style::default()
            },
            extra: if matches!(kind, Kind::MosaicArea | Kind::MosaicBrush) {
                Extra::Mosaic(MosaicAnnotation::new(
                    MosaicEffect::Blur,
                    100,
                    12. * scale,
                    scale,
                ))
            } else {
                Extra::None
            },
        }
    }
    fn views(scale: f32) -> [(Rect, f32); 1] {
        [(
            Rect {
                left: -120,
                top: -100,
                right: 120,
                bottom: 100,
            },
            scale,
        )]
    }
    #[test]
    fn annotation_erase_rectangle_four_directions_blank_repeat_cancel_and_undo() {
        for scale in [1., 1.25] {
            for (start, end) in [
                ((-20., -20.), (20., 20.)),
                ((20., 20.), (-20., -20.)),
                ((-20., 20.), (20., -20.)),
                ((20., -20.), (-20., 20.)),
            ] {
                let mut s = Session::new();
                s.add(object(Kind::Rectangle, scale));
                s.set_edit_scope(EditScope::None);
                let mut press =
                    Press::begin(&mut s, start, false, 12. * scale, scale, &views(scale));
                press.update(&mut s, end, &views(scale));
                s.finish_drag();
                assert!(s.objects[0].erased[0].contains((0., 0.)));
                s.finish_rectangle_erase();
                let mut again =
                    Press::begin(&mut s, start, false, 12. * scale, scale, &views(scale));
                again.update(&mut s, end, &views(scale));
                s.finish_drag();
                assert_eq!(s.objects[0].erased.len(), 1);
                assert!(s.undo());
                assert!(s.objects[0].erased.is_empty());
                let mut blank = Press::begin(&mut s, (90., 70.), false, 12., scale, &views(scale));
                blank.update(&mut s, (110., 90.), &views(scale));
                s.finish_drag();
                assert!(s.undo());
                assert!(!s.has_content());
            }
        }
    }
    #[test]
    fn annotation_erase_brush_fast_segments_single_point_overlaps_and_later_drawing() {
        for scale in [1., 1.25] {
            let mut s = Session::new();
            for kind in [
                Kind::Pencil,
                Kind::Rectangle,
                Kind::HighlightLine,
                Kind::HighlightRectangle,
                Kind::Arrow,
                Kind::Polyline,
                Kind::MosaicArea,
                Kind::MosaicBrush,
            ] {
                s.add(object(kind, scale));
            }
            s.set_edit_scope(EditScope::None);
            let before = s.objects.clone();
            let mut press =
                Press::begin(&mut s, (-70., 0.), true, 12. * scale, scale, &views(scale));
            press.update(&mut s, (70., 0.), &views(scale));
            s.finish_drag();
            for o in &s.objects {
                assert!(
                    o.erased.iter().any(|c| c.contains((0., 0.))),
                    "{:?}",
                    o.kind
                );
            }
            s.undo();
            assert_eq!(s.objects, before);
            let _press = Press::begin(&mut s, (0., 0.), true, 12. * scale, scale, &views(scale));
            assert!(!s.objects[0].erased.is_empty());
            s.cancel_drag();
            assert_eq!(s.objects, before);
            let _press = Press::begin(&mut s, (0., 0.), true, 12. * scale, scale, &views(scale));
            s.finish_drag();
            s.add(object(Kind::Rectangle, scale));
            assert!(s.objects.last().unwrap().erased.is_empty());
        }
    }

    #[test]
    fn annotation_erase_empty_shape_interiors_have_no_history() {
        let mut s = Session::new();
        let mut o = object(Kind::Rectangle, 1.);
        o.style.fill = false;
        s.add(o);
        s.selected = None;
        let mut press = Press::begin(&mut s, (-10., -10.), false, 12., 1., &views(1.));
        press.update(&mut s, (10., 10.), &views(1.));
        s.finish_drag();
        assert!(s.objects[0].erased.is_empty());
        s.undo();
        assert!(!s.has_content());
    }
}

#[cfg(test)]
mod rectangle_edit_tests {
    use super::*;
    use crate::annotation::{Object, ObjectId, Style};
    fn views(scale: f32) -> [(Rect, f32); 1] {
        [(
            Rect {
                left: -150,
                top: -120,
                right: 150,
                bottom: 120,
            },
            scale,
        )]
    }
    fn document() -> Session {
        let mut s = Session::new();
        s.add(Object {
            image_basis: Default::default(),
            id: ObjectId::DRAFT,
            kind: Kind::Rectangle,
            bounds: Bounds::from_corners((-120., -90.), (120., 90.)),
            points: vec![],
            style: Style {
                fill: true,
                rounding: 0.,
                ..Style::default()
            },
            extra: Extra::None,
            erased: vec![],
        });
        s.selected = None;
        s
    }
    fn create(s: &mut Session, scale: f32) {
        let mut press = Press::begin(s, (-50., -40.), false, 12. * scale, scale, &views(scale));
        press.update(s, (50., 40.), &views(scale));
        s.finish_drag();
    }
    #[test]
    fn rectangle_erase_blank_creation_can_move_into_existing_content() {
        for scale in [1., 1.25] {
            let mut s = document();
            s.objects[0].bounds = Bounds::from_corners((30., 20.), (120., 90.));
            let mut press = Press::begin(&mut s, (-120., -90.), false, 12., scale, &views(scale));
            press.update(&mut s, (-20., -10.), &views(scale));
            s.finish_drag();
            assert!(s.objects[0].erased.is_empty());
            assert!(s.rectangle_erase_show_handles());
            let mut press = Press::begin(&mut s, (-70., -50.), false, 12., scale, &views(scale));
            assert_eq!(press.edit_hit(), Some(RectangleEraseHit::Body));
            press.update(&mut s, (70., 50.), &views(scale));
            s.finish_drag();
            assert!(
                s.objects[0]
                    .erased
                    .iter()
                    .any(|cut| cut.contains((70., 50.)))
            );
            let mut press = Press::begin(&mut s, (70., 50.), false, 12., scale, &views(scale));
            press.update(&mut s, (-70., -50.), &views(scale));
            s.cancel_drag();
            assert!(s.rectangle_erase_show_handles());
            assert!(
                s.objects[0]
                    .erased
                    .iter()
                    .any(|cut| cut.contains((70., 50.)))
            );
            assert!(s.undo());
            assert!(s.objects[0].erased.is_empty());
        }
    }
    #[test]
    fn rectangle_erase_ui_move_resize_round_cancel_and_finalize() {
        for scale in [1., 1.25] {
            let mut s = document();
            create(&mut s, scale);
            let original = s.rectangle_erase_geometry().unwrap();
            let mut press =
                Press::begin(&mut s, (0., 0.), false, 12. * scale, scale, &views(scale));
            assert_eq!(press.edit_hit(), Some(RectangleEraseHit::Body));
            press.update(&mut s, (30., 0.), &views(scale));
            s.finish_drag();
            assert!(!s.objects[0].erased[0].contains((-40., 0.)));
            assert!(s.objects[0].erased[0].contains((60., 0.)));
            let moved = s.rectangle_erase_geometry().unwrap();
            let mut press = Press::begin(
                &mut s,
                moved.handles(scale)[7],
                false,
                12. * scale,
                scale,
                &views(scale),
            );
            assert_eq!(press.edit_hit(), Some(RectangleEraseHit::Handle(7)));
            press.update(&mut s, (100., 70.), &views(scale));
            s.cancel_drag();
            assert_eq!(s.rectangle_erase_geometry(), Some(moved));
            let mut press = Press::begin(
                &mut s,
                moved.handles(scale)[8],
                false,
                12. * scale,
                scale,
                &views(scale),
            );
            press.update(&mut s, (moved.bounds.left, moved.bounds.top), &views(scale));
            s.finish_drag();
            assert_eq!(s.rectangle_erase_geometry().unwrap().rounding, 0.);
            s.finish_rectangle_erase();
            assert!(s.rectangle_erase_geometry().is_none());
            assert_ne!(moved, original);
        }
    }
}

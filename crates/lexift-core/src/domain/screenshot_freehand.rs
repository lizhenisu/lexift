use super::{
    geometry::{Point, Rect},
    screenshot_area_raster,
    screenshot_combine::Mode,
    screenshot_mask::Mask,
    screenshot_outline::{self, Outline},
    screenshot_polygon::{Polygon, append_quadratic, round_clip, stroke_coverage},
};
use crate::{Error, Result};
use std::sync::Arc;

const MAX_POINTS: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stroke {
    pub points: Vec<Point>,
    release: Option<Point>,
    overflow: bool,
}

impl Stroke {
    /// Close the current trace for display without changing the confirmed selection.
    pub fn preview(&self, adjustment: Option<(&Mask, Mode)>, displays: &[Rect]) -> Option<Mask> {
        if self.overflow || self.points.len() < 3 {
            return None;
        }
        let origin = self.points[0];
        let draft = stroke_coverage(
            &build_path(&self.points, origin, PathEnd::Draft, append_curve),
            origin,
            displays,
            true,
        )
        .ok()?;
        match adjustment {
            Some((base, mode)) => base.combine(&draft, mode).ok(),
            None => Some(draft),
        }
    }

    pub fn push(&mut self, p: Point) {
        if self.overflow || self.points.last() == Some(&p) {
            return;
        }
        if self.points.len() == MAX_POINTS {
            self.overflow = true;
        } else {
            self.points.push(p);
        }
    }

    /// The release advances the filter even when it repeats the last move.
    pub fn release_at(&mut self, point: Point) {
        self.release = Some(point);
    }

    pub fn trace_path(&self) -> Vec<(f64, f64)> {
        absolute_path(&self.points, PathEnd::Open)
    }

    pub fn finish(mut self, displays: &[Rect]) -> Result<Polygon> {
        if self.overflow {
            return Err(Error::new("Polygon selection is too complex"));
        }
        if let Some(release) = self.release.or_else(|| self.points.last().copied()) {
            self.points.push(release);
        }
        if self.points.len() < 3 {
            return Err(Error::new("Polygon contains no screen pixels"));
        }
        let origin = self.points[0];
        let path = build_path(&self.points, origin, PathEnd::Confirmed, append_curve);
        let clips = round_clip(&path, origin, displays);
        let flat_path = build_path(
            &self.points,
            origin,
            PathEnd::Confirmed,
            screenshot_area_raster::flatten,
        );
        let coverage = screenshot_area_raster::rasterize(&flat_path, origin, &clips)?;
        let outline = Outline::new(
            build_path(
                &self.points,
                origin,
                PathEnd::Confirmed,
                screenshot_outline::flatten,
            ),
            flat_path,
            &path,
            origin,
            displays,
        )?;
        let mask = stroke_coverage(&path, origin, displays, false)?
            .with_coverage(coverage)?
            .with_outline(outline);
        if mask.is_empty() {
            return Err(Error::new("Polygon contains no screen pixels"));
        }
        Ok(Polygon {
            points: self.points,
            mask: Some(Arc::new(mask)),
        })
    }
}

type Vertex = (f64, f64);

enum PathEnd {
    Open,
    Draft,
    Confirmed,
}

pub fn confirmed_path(points: &[Point]) -> Vec<Vertex> {
    absolute_path(points, PathEnd::Confirmed)
}

fn absolute_path(points: &[Point], end: PathEnd) -> Vec<Vertex> {
    let Some(&origin) = points.first() else {
        return Vec::new();
    };
    let mut path = build_path(points, origin, end, append_curve);
    for point in &mut path {
        point.0 += f64::from(origin.x);
        point.1 += f64::from(origin.y);
    }
    path
}

/// Filter successive samples before joining their midpoints, keeping the live tip under the pointer.
fn build_path(
    points: &[Point],
    origin: Point,
    end: PathEnd,
    append_curve: impl Fn(&mut Vec<Vertex>, Vertex, Vertex),
) -> Vec<Vertex> {
    let relative = |p: Point| {
        (
            f64::from(p.x) - f64::from(origin.x),
            f64::from(p.y) - f64::from(origin.y),
        )
    };
    let mut samples = points.iter().copied().map(relative);
    let first = samples.next().unwrap();
    let mut path = vec![first];
    let Some(mut previous) = samples.next() else {
        return path;
    };
    for (x, y) in samples {
        let next = (0.65 * x + 0.35 * previous.0, 0.65 * y + 0.35 * previous.1);
        append_curve(
            &mut path,
            previous,
            ((previous.0 + next.0) * 0.5, (previous.1 + next.1) * 0.5),
        );
        previous = next;
    }
    if !matches!(end, PathEnd::Confirmed) {
        let tip = relative(*points.last().unwrap());
        append_curve(
            &mut path,
            previous,
            ((previous.0 + tip.0) * 0.5, (previous.1 + tip.1) * 0.5),
        );
        previous = tip;
    }
    match end {
        PathEnd::Open => path.push(previous),
        PathEnd::Draft | PathEnd::Confirmed => append_curve(&mut path, previous, first),
    }
    path
}

fn append_curve(path: &mut Vec<Vertex>, control: Vertex, end: Vertex) {
    let start = *path.last().unwrap();
    let flatness = (start.0 + end.0 - 2. * control.0).hypot(start.1 + end.1 - 2. * control.1) / 4.;
    let steps = (flatness * 16.).sqrt().ceil().clamp(1., 32.) as u32;
    append_quadratic(path, control, end, steps);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(points: &[(i32, i32)]) -> Stroke {
        let mut stroke = Stroke::default();
        for &(x, y) in points {
            stroke.push(Point { x, y });
        }
        stroke
    }

    const DISPLAY: Rect = Rect {
        left: -10,
        top: -10,
        right: 10,
        bottom: 10,
    };

    #[test]
    fn adjustment_preview_combines_the_live_contour_and_keeps_the_base() {
        let original = Arc::new(Mask::from(vec![Rect {
            left: -4,
            top: -4,
            right: 4,
            bottom: 4,
        }]));
        let held = stroke(&[(0, -2), (8, -2), (8, 2), (0, 2)]);
        let live = held.preview(None, &[DISPLAY]).unwrap();
        for mode in [Mode::Add, Mode::Remove] {
            let provisional = held.preview(Some((&original, mode)), &[DISPLAY]).unwrap();
            assert_eq!(provisional, original.combine(&live, mode).unwrap());
        }
        assert_eq!(held.points.len(), 4);
        assert_eq!(original.len(), 1);
    }

    #[test]
    fn cancelling_held_adjustment_clears_selection_but_leaves_freehand_session_active() {
        use super::super::{
            screenshot::{ScreenshotEvent, ScreenshotPhase},
            screenshot_polygon::Adjustment,
        };
        let mut state = crate::AppState::default();
        state.screenshot.session = 7;
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.freehand = true;
        state.screenshot.layout = vec![DISPLAY];
        state.screenshot.polygon = Some(
            stroke(&[(-4, -4), (4, -4), (4, 4), (-4, 4)])
                .finish(&[DISPLAY])
                .unwrap(),
        );
        state.screenshot.shape_adjustment = Some(Adjustment::new(Mode::Remove));
        let cancel =
            |id| crate::AppEvent::Screenshot(ScreenshotEvent::CancelHeldFreehandAdjustment(id));
        state.reduce(cancel(6));
        assert!(state.screenshot.confirmed_mask().is_some());
        state.reduce(cancel(7));
        assert!(state.screenshot.confirmed_mask().is_none());
        assert!(state.screenshot.shape_adjustment.is_none());
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert!(state.screenshot.freehand);
    }

    #[test]
    fn same_direction_double_wrap_keeps_the_interior() {
        let outline = [(-8, -8), (8, -8), (8, 8), (-8, 8)];
        let points = outline.repeat(2);
        let selected = stroke(&points).finish(&[DISPLAY]).unwrap().mask.unwrap();
        assert!(
            selected
                .iter()
                .any(|r| r.left <= 0 && r.right > 0 && r.top <= 0 && r.bottom > 0)
        );
    }

    #[test]
    fn final_curve_and_subtraction_preserve_complementary_edge_coverage() {
        use std::sync::atomic::AtomicBool;

        let held = stroke(&[(-4, -4), (4, -4), (4, 4)]);
        let committed = held.finish(&[DISPLAY]).unwrap().mask.unwrap();
        assert_eq!(
            committed.combine(&committed, Mode::Add).unwrap(),
            *committed
        );
        assert!(
            committed
                .combine(&committed, Mode::Remove)
                .unwrap()
                .is_empty()
        );
        let base = Mask::from(vec![DISPLAY]);
        let hole = base.combine(&committed, Mode::Remove).unwrap();
        let desktop = crate::ports::screen_capture::CapturedRegion {
            bounds: DISPLAY,
            pixels: vec![255; 20 * 20 * 4],
        };
        let cancelled = AtomicBool::new(false);
        let selected = committed
            .compose(std::slice::from_ref(&desktop), &cancelled)
            .unwrap();
        let remaining = hole.compose(&[desktop], &cancelled).unwrap();
        let mut saw_partial = false;
        let width = (selected.bounds.right - selected.bounds.left) as usize;
        for (i, pixel) in selected.pixels.as_chunks::<4>().0.iter().enumerate() {
            let x = selected.bounds.left - DISPLAY.left + (i % width) as i32;
            let y = selected.bounds.top - DISPLAY.top + (i / width) as i32;
            let removed = u16::from(remaining.pixels[((y * 20 + x) * 4 + 3) as usize]);
            let alpha = u16::from(pixel[3]);
            saw_partial |= (1..255).contains(&alpha);
            assert!((255..=256).contains(&(alpha + removed)));
        }
        assert!(saw_partial);
    }

    #[test]
    fn confirmed_freehand_matches_reference_clipboard_alpha() {
        use std::sync::atomic::AtomicBool;

        // Actual clipboard Alpha from four independently replayed Windows strokes.
        let square = [(94, 82), (256, 82), (256, 222), (94, 222), (94, 82)];
        let angled = [
            (94, 82),
            (257, 98),
            (231, 232),
            (166, 185),
            (87, 198),
            (94, 82),
        ];
        let display = Rect {
            left: 0,
            top: 0,
            right: 400,
            bottom: 400,
        };
        let desktop = crate::ports::screen_capture::CapturedRegion {
            bounds: display,
            pixels: vec![255; 400 * 400 * 4],
        };
        let mut repeated = vec![square[0]];
        for _ in 0..2 {
            for pair in square.windows(2) {
                let [(x, y), (next_x, next_y)] = [pair[0], pair[1]];
                for step in 1..=8 {
                    let at = |start, end| {
                        (f64::from(start) + f64::from((end - start) * step) / 8.0).round_ties_even()
                            as i32
                    };
                    repeated.push((at(x, next_x), at(y, next_y)));
                }
            }
        }
        let cases = [
            (square.as_slice(), (162, 111), 0x67ab_acf4_236c_8593),
            (&angled, (155, 108), 0x4163_0dfd_21bf_032d),
            (&square[..4], (162, 129), 0x4aa3_9308_a136_341d),
            (&repeated, (162, 140), 0x7569_cd47_9706_b79b),
        ];
        for (points, size, expected) in cases {
            let mask = stroke(points).finish(&[display]).unwrap().mask.unwrap();
            let frame = mask
                .compose(std::slice::from_ref(&desktop), &AtomicBool::new(false))
                .unwrap();
            assert_eq!(
                (
                    frame.bounds.right - frame.bounds.left,
                    frame.bounds.bottom - frame.bounds.top
                ),
                size
            );
            let hash = frame
                .pixels
                .iter()
                .skip(3)
                .step_by(4)
                .fold(0xcbf2_9ce4_8422_2325u64, |hash, &alpha| {
                    (hash ^ u64::from(alpha)).wrapping_mul(0x100_0000_01b3)
                });
            assert_eq!(hash, expected, "{points:?}");
        }
    }

    #[test]
    fn confirmed_adjustments_match_reference_clipboard_alpha() {
        for origin in [
            Point { x: 0, y: 0 },
            Point { x: 655, y: 295 },
            Point { x: 2895, y: 115 },
            Point { x: 5135, y: 375 },
            Point { x: -4800, y: -900 },
        ] {
            assert_reference_adjustments(origin);
        }
    }

    fn assert_reference_adjustments(origin: Point) {
        use std::sync::atomic::AtomicBool;

        let display = Rect {
            left: origin.x,
            top: origin.y,
            right: origin.x + 600,
            bottom: origin.y + 500,
        };
        let desktop = crate::ports::screen_capture::CapturedRegion {
            bounds: display,
            pixels: vec![255; 600 * 500 * 4],
        };
        let traced = |points: &[(i32, i32)]| {
            let mut trace = stroke(&[(points[0].0 + origin.x, points[0].1 + origin.y)]);
            for pair in points.windows(2) {
                let [(x, y), (next_x, next_y)] = [pair[0], pair[1]];
                for step in 1..=13 {
                    trace.push(Point {
                        x: origin.x + x + ((next_x - x) * step).div_euclid(13),
                        y: origin.y + y + ((next_y - y) * step).div_euclid(13),
                    });
                }
            }
            trace.finish(&[display]).unwrap().mask.unwrap()
        };
        let base = traced(&[(375, 275), (530, 275), (530, 427), (375, 427)]);
        let cross = traced(&[(350, 310), (439, 262), (503, 345), (399, 396), (350, 310)]);
        let inside = traced(&[(410, 317), (470, 315), (490, 364), (431, 388), (410, 317)]);
        let outside = traced(&[(280, 302), (342, 298), (351, 381), (283, 410), (280, 302)]);
        let outside_twice = traced(&[
            (280, 302),
            (342, 298),
            (351, 381),
            (283, 410),
            (280, 302),
            (342, 298),
            (351, 381),
            (283, 410),
            (280, 302),
        ]);
        let cut = base.combine(&cross, Mode::Remove).unwrap();
        let hole = base.combine(&inside, Mode::Remove).unwrap();
        for (original, edit, mode, size, expected) in [
            (
                base.as_ref(),
                &cross,
                Mode::Add,
                (180, 162),
                0xc12b_89f4_252f_dd81,
            ),
            (
                &base,
                &cross,
                Mode::Remove,
                (155, 152),
                0x724c_4fed_6f2b_f4b6,
            ),
            (&base, &inside, Mode::Add, (155, 152), 0x794c_2865_e7f3_323f),
            (
                &base,
                &inside,
                Mode::Remove,
                (155, 152),
                0xe72a_5438_c113_28e9,
            ),
            (
                &base,
                &outside,
                Mode::Add,
                (250, 152),
                0x5168_ef20_800c_70a9,
            ),
            (&cut, &cross, Mode::Add, (180, 162), 0xc12b_89f4_252f_dd81),
            (
                &hole,
                &outside_twice,
                Mode::Add,
                (250, 152),
                0x4b92_2c7e_044d_1167,
            ),
            (
                &hole,
                &outside,
                Mode::Add,
                (250, 152),
                0x4b92_2c7e_044d_1167,
            ),
        ] {
            let merged = original
                .combine(edit, mode)
                .unwrap_or_else(|error| panic!("{origin:?} {mode:?} {size:?}: {error}"));
            let frame = merged
                .compose(std::slice::from_ref(&desktop), &AtomicBool::new(false))
                .unwrap();
            assert_eq!(
                (
                    frame.bounds.right - frame.bounds.left,
                    frame.bounds.bottom - frame.bounds.top
                ),
                size
            );
            let hash = frame
                .pixels
                .iter()
                .skip(3)
                .step_by(4)
                .fold(0xcbf2_9ce4_8422_2325u64, |hash, &alpha| {
                    (hash ^ u64::from(alpha)).wrapping_mul(0x100_0000_01b3)
                });
            assert_eq!(hash, expected, "{origin:?} {mode:?} {size:?}");
        }
        let restored = hole.combine(&inside, Mode::Add).unwrap();
        let frame = restored
            .compose(&[desktop], &AtomicBool::new(false))
            .unwrap();
        let offset = ((origin.y + 340 - frame.bounds.top)
            * (frame.bounds.right - frame.bounds.left)
            + origin.x
            + 438
            - frame.bounds.left) as usize
            * 4;
        assert_eq!(&frame.pixels[offset..offset + 4], &[255; 4]);
    }

    #[test]
    fn sampling_preserves_reversal_and_bounds_retained_points() {
        let sample = stroke(&[(0, 0), (1, 0), (2, 0), (2, 0), (1, 0), (1, 1)]);
        assert_eq!(
            sample.points,
            [(0, 0), (1, 0), (2, 0), (1, 0), (1, 1)].map(|(x, y)| Point { x, y })
        );
        assert!(stroke(&[(0, 0), (2, 0)]).finish(&[DISPLAY]).is_err());
        let mut oversized = Stroke::default();
        for i in 0..=MAX_POINTS {
            oversized.push(Point {
                x: i as i32,
                y: (i % 2) as i32,
            });
        }
        assert_eq!(oversized.points.len(), MAX_POINTS);
        assert!(oversized.finish(&[DISPLAY]).is_err());
    }

    #[test]
    fn sparse_and_dense_strokes_with_the_same_corners_have_distinct_geometry() {
        let display = Rect {
            left: 0,
            top: 0,
            right: 400,
            bottom: 400,
        };
        let corners = [(94, 82), (256, 82), (256, 222), (94, 222), (94, 82)];
        let sparse = stroke(&corners).finish(&[display]).unwrap().mask.unwrap();
        let mut dense = Stroke::default();
        dense.push(Point { x: 94, y: 82 });
        for edge in corners.windows(2) {
            let (a, b) = (edge[0], edge[1]);
            for step in 1..=20 {
                dense.push(Point {
                    x: a.0 + (b.0 - a.0) * step / 20,
                    y: a.1 + (b.1 - a.1) * step / 20,
                });
            }
        }
        let dense = dense.finish(&[display]).unwrap().mask.unwrap();
        let sparse = super::super::screenshot_polygon::bounds(&sparse).unwrap();
        let dense = super::super::screenshot_polygon::bounds(&dense).unwrap();
        assert_eq!((sparse.left, sparse.top, sparse.right), (94, 82, 256));
        assert_eq!(sparse.bottom - sparse.top, 111);
        assert_eq!(
            dense,
            Rect {
                left: 94,
                top: 82,
                right: 256,
                bottom: 222
            }
        );
    }

    #[test]
    fn invalid_redraw_preserves_confirmed_mask_and_stale_save_is_ignored() {
        use crate::{
            AppEvent, AppState,
            domain::screenshot::{ScreenshotEvent, ScreenshotPhase},
            ports::annotation_save::SaveOutcome,
        };
        let mut state = AppState::default();
        state.screenshot.session = 1;
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.freehand = true;
        state.screenshot.layout = vec![DISPLAY];
        let run = |s: &mut AppState, e| s.reduce(AppEvent::Screenshot(e));
        run(
            &mut state,
            ScreenshotEvent::FreehandStroke(1, stroke(&[(-2, -2), (2, -2), (2, 2), (-2, 2)])),
        );
        let confirmed = state.screenshot.polygon.clone();
        assert!(confirmed.is_some());
        run(
            &mut state,
            ScreenshotEvent::FreehandStroke(1, stroke(&[(0, 0)])),
        );
        assert_eq!(state.screenshot.polygon, confirmed);
        run(
            &mut state,
            ScreenshotEvent::OutputMask(
                1,
                crate::domain::screenshot::MaskTarget::Save {
                    owner: None,
                    title: String::new(),
                },
            ),
        );
        run(
            &mut state,
            ScreenshotEvent::MaskedOutputFinished(1, 1, Ok(SaveOutcome::Cancelled)),
        );
        assert_eq!(state.screenshot.polygon, confirmed);
        run(
            &mut state,
            ScreenshotEvent::OutputMask(
                1,
                crate::domain::screenshot::MaskTarget::Save {
                    owner: None,
                    title: String::new(),
                },
            ),
        );
        run(
            &mut state,
            ScreenshotEvent::MaskedOutputFinished(1, 1, Ok(SaveOutcome::Saved)),
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Output);
    }
}

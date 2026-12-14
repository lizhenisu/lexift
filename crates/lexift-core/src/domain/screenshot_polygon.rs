use super::geometry::{Point, Rect};
use super::screenshot_area_raster;
use super::screenshot_mask::{Mask, push_span};
use super::screenshot_outline::{self, Outline};
use crate::{Error, Result};
use std::sync::Arc;

pub const DEFAULT_RADIUS: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CornerRadius(u8);

impl CornerRadius {
    pub const fn new(value: u8) -> Self {
        Self(if value > 10 { 10 } else { value })
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

impl Default for CornerRadius {
    fn default() -> Self {
        Self(DEFAULT_RADIUS)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Polygon {
    pub points: Vec<Point>,
    pub mask: Option<Arc<Mask>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Add(Point),
    DoubleClick(Point),
    Close,
    FinishDrawing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adjustment {
    pub mode: super::screenshot_combine::Mode,
    pub draft: Polygon,
}

impl Adjustment {
    pub fn new(mode: super::screenshot_combine::Mode) -> Self {
        Self {
            mode,
            draft: Polygon::default(),
        }
    }

    pub(super) fn apply(self, confirmed: &mut Polygon, mask: &Mask) -> Result<()> {
        let Some(base) = &confirmed.mask else {
            return Ok(());
        };
        confirmed.mask = Some(Arc::new(base.combine(mask, self.mode)?));
        confirmed.points.clear();
        Ok(())
    }
}

pub(super) fn side(a: Point, b: Point, c: Point) -> i128 {
    (i128::from(b.x) - i128::from(a.x)) * (i128::from(c.y) - i128::from(a.y))
        - (i128::from(b.y) - i128::from(a.y)) * (i128::from(c.x) - i128::from(a.x))
}

fn on(a: Point, b: Point, p: Point) -> bool {
    side(a, b, p) == 0
        && (a.x.min(b.x)..=a.x.max(b.x)).contains(&p.x)
        && (a.y.min(b.y)..=a.y.max(b.y)).contains(&p.y)
}

fn validate_edge(a: Point, b: Point, c: Point) -> Result<()> {
    if on(a, b, c) || on(b, c, a) {
        return Err(Error::new("Polygon edges overlap"));
    }
    Ok(())
}

impl Polygon {
    pub fn edit(&mut self, edit: Edit, displays: &[Rect]) -> Result<()> {
        self.edit_rounded(edit, displays, 0)
    }

    pub(super) fn edit_rounded(&mut self, edit: Edit, displays: &[Rect], radius: u8) -> Result<()> {
        let edit = match edit {
            Edit::DoubleClick(point) if self.mask.is_none() => {
                if !self.points.contains(&point)
                    && self
                        .edit_rounded(Edit::Add(point), displays, radius)
                        .is_ok()
                {
                    if self.edit_rounded(Edit::Close, displays, radius).is_ok() {
                        return Ok(());
                    }
                    // Keep the last valid draft if the extra point folds back
                    // along an edge or leaves no covered pixels.
                    self.points.pop();
                }
                Edit::Close
            }
            Edit::FinishDrawing if self.mask.is_none() && self.points.len() < 3 => {
                self.points.clear();
                return Ok(());
            }
            Edit::FinishDrawing => Edit::Close,
            edit => edit,
        };
        match edit {
            Edit::Add(p) if self.mask.is_none() => {
                if self.points.contains(&p) || self.points.len() >= 512 {
                    return Err(Error::new("Invalid polygon vertex"));
                }
                if let [.., prev, last] = self.points.as_slice() {
                    validate_edge(*prev, *last, p)?;
                }
                self.points.push(p);
            }
            Edit::Close if self.mask.is_none() && self.points.len() >= 3 => {
                let p = &self.points;
                let last = p[p.len() - 1];
                validate_edge(p[p.len() - 2], last, p[0])?;
                validate_edge(last, p[0], p[1])?;
                let mask = coverage(p, displays, radius)?;
                if mask.is_empty() {
                    return Err(Error::new("Polygon contains no screen pixels"));
                }
                self.mask = Some(Arc::new(mask));
            }
            _ => {}
        }
        Ok(())
    }
}

type Vertex = (f64, f64);

/// Each corner shares one tangent distance on both sides. Limit it to half
/// the shorter segment so nearby corners cannot cross.
pub fn rounded_path(points: &[Point], radius: u8) -> Vec<Vertex> {
    let Some(&origin) = points.first() else {
        return Vec::new();
    };
    relative_path(points, radius, origin, append_quadratic)
        .into_iter()
        .map(|(x, y)| (x + f64::from(origin.x), y + f64::from(origin.y)))
        .collect()
}

fn relative_path(
    points: &[Point],
    radius: u8,
    origin: Point,
    append: impl Fn(&mut Vec<Vertex>, Vertex, Vertex, u32),
) -> Vec<Vertex> {
    let points: Vec<_> = points
        .iter()
        .map(|p| {
            (
                f64::from(p.x) - f64::from(origin.x),
                f64::from(p.y) - f64::from(origin.y),
            )
        })
        .collect();
    if radius == 0 {
        return points;
    }
    let mut path = Vec::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        let previous = points[(i + points.len() - 1) % points.len()];
        let next = points[(i + 1) % points.len()];
        let a = (previous.0 - x, previous.1 - y);
        let b = (next.0 - x, next.1 - y);
        let a_length = a.0.hypot(a.1);
        let b_length = b.0.hypot(b.1);
        let cosine = ((a.0 * b.0 + a.1 * b.1) / (a_length * b_length)).clamp(-1., 1.);
        // The tangent distance grows at an acute corner. A fixed distance
        // would leave a pointed tip even with a large configured radius.
        let tangent = (f64::from(radius) * ((1. + cosine) / (1. - cosine)).sqrt())
            .min(a_length.min(b_length) * 0.5);
        let a = (a.0 * (tangent / a_length), a.1 * (tangent / a_length));
        let b = (b.0 * (tangent / b_length), b.1 * (tangent / b_length));
        let deviation = (a.0 + b.0).hypot(a.1 + b.1) / 4.;
        let mut steps = 1;
        while steps < 32 && deviation > 0.125 * f64::from(steps * steps) {
            steps *= 2;
        }
        path.push((x + a.0, y + a.1));
        append(&mut path, (x, y), (x + b.0, y + b.1), steps);
    }
    path
}

/// Preserve exact axis extrema when flattening a curve so the pixel bounds
/// cannot depend on the subdivision count.
pub(super) fn append_quadratic(path: &mut Vec<Vertex>, control: Vertex, end: Vertex, steps: u32) {
    let start = *path.last().unwrap();
    let extreme = |a, b, c| (a - b) / (a + c - 2. * b);
    let mut extrema = [
        extreme(start.0, control.0, end.0),
        extreme(start.1, control.1, end.1),
    ];
    extrema.sort_unstable_by(f64::total_cmp);
    let mut extrema = extrema
        .into_iter()
        .filter(|t| *t > 0. && *t < 1.)
        .peekable();
    let sample = |t: f64| {
        let u = 1. - t;
        (
            u * u * start.0 + 2. * u * t * control.0 + t * t * end.0,
            u * u * start.1 + 2. * u * t * control.1 + t * t * end.1,
        )
    };
    for i in 1..=steps {
        let t = f64::from(i) / f64::from(steps);
        while extrema.peek().is_some_and(|&extreme| extreme <= t) {
            let extreme = extrema.next().unwrap();
            if extreme < t {
                path.push(sample(extreme));
            }
        }
        path.push(sample(t));
    }
}

const MAX_COVERAGE_WORK: usize = 4_194_304;
const MAX_PREVIEW_WORK: usize = 250_000;

/// Close the live polyline through the pointer for display only.
pub fn preview(
    points: &[Point],
    hover: Option<Point>,
    adjustment: Option<(&Mask, super::screenshot_combine::Mode)>,
    displays: &[Rect],
) -> Option<Mask> {
    let origin = *points.first()?;
    let path: Vec<_> = points
        .iter()
        .copied()
        .chain(hover.filter(|point| points.last() != Some(point)))
        .map(|point| {
            (
                f64::from(point.x) - f64::from(origin.x),
                f64::from(point.y) - f64::from(origin.y),
            )
        })
        .collect();
    if path.len() < 3 {
        return None;
    }
    let draft = rasterize(&path, origin, displays, MAX_PREVIEW_WORK).ok()?;
    if draft.is_empty() {
        return None;
    }
    match adjustment {
        Some((base, mode)) => base.combine(&draft, mode).ok(),
        None => Some(draft),
    }
}

pub(super) fn coverage(points: &[Point], displays: &[Rect], radius: u8) -> Result<Mask> {
    let origin = points[0];
    let path = relative_path(points, radius, origin, append_quadratic);
    let clips = round_clip(&path, origin, displays);
    let mut paint_path = relative_path(points, radius, origin, |path, control, end, _| {
        screenshot_area_raster::flatten(path, control, end);
    });
    paint_path.push(paint_path[0]);
    let coverage = screenshot_area_raster::rasterize(&paint_path, origin, &clips)?;
    let mut outline_path = relative_path(points, radius, origin, |path, control, end, _| {
        screenshot_outline::flatten(path, control, end);
    });
    outline_path.push(outline_path[0]);
    let outline = Outline::new(outline_path, paint_path, &path, origin, displays)?;
    Ok(rasterize(&path, origin, &clips, MAX_COVERAGE_WORK)?
        .with_coverage(coverage)?
        .with_frame(bounds(&clips))?
        .with_outline(outline))
}

pub(super) fn stroke_coverage(
    path: &[Vertex],
    origin: Point,
    displays: &[Rect],
    draft: bool,
) -> Result<Mask> {
    if draft {
        rasterize(path, origin, displays, MAX_PREVIEW_WORK)
    } else {
        rasterize(
            path,
            origin,
            &round_clip(path, origin, displays),
            MAX_COVERAGE_WORK,
        )
    }
}

pub(super) fn round_clip(path: &[Vertex], origin: Point, displays: &[Rect]) -> Vec<Rect> {
    let start = path[0];
    let (left, top, right, bottom) = path.iter().fold(
        (start.0, start.1, start.0, start.1),
        |(left, top, right, bottom), &(x, y)| {
            (left.min(x), top.min(y), right.max(x), bottom.max(y))
        },
    );
    let round = |offset: f64, origin: i32| (offset + f64::from(origin) + 0.5).floor() as i32;
    let area = Rect {
        left: round(left, origin.x),
        top: round(top, origin.y),
        right: round(right, origin.x),
        bottom: round(bottom, origin.y),
    };
    displays
        .iter()
        .filter_map(|display| {
            let rect = Rect {
                left: display.left.max(area.left),
                top: display.top.max(area.top),
                right: display.right.min(area.right),
                bottom: display.bottom.min(area.bottom),
            };
            (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
        })
        .collect()
}

fn rasterize(path: &[Vertex], origin: Point, displays: &[Rect], budget: usize) -> Result<Mask> {
    const SAMPLES: i64 = 8;
    let min_y = path
        .iter()
        .map(|p| (p.1.floor() + f64::from(origin.y)) as i32)
        .min()
        .unwrap();
    let max_y = path
        .iter()
        .map(|p| (p.1.ceil() + f64::from(origin.y)) as i32)
        .max()
        .unwrap();
    let mut edges: Vec<_> = path
        .iter()
        .copied()
        .zip(path.iter().copied().cycle().skip(1))
        .filter(|(a, b)| a.1 != b.1)
        .map(|(a, b)| if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) })
        .collect();
    edges.sort_unstable_by(|(a, _, _), (b, _, _)| a.1.total_cmp(&b.1));
    let mut spans = Vec::new();
    let mut crossings = Vec::with_capacity(edges.len());
    let mut toggles = Vec::new();
    let mut work = 0usize;
    for display in displays {
        let mut pending = edges.iter().peekable();
        let mut active = Vec::new();
        let clamp_x = |x: f64| {
            ((x * SAMPLES as f64 - 0.5).ceil() as i64 + i64::from(origin.x) * SAMPLES).clamp(
                i64::from(display.left) * SAMPLES,
                i64::from(display.right) * SAMPLES,
            )
        };
        for y in min_y.max(display.top)..max_y.min(display.bottom) {
            toggles.clear();
            for sample in 0..SAMPLES {
                let sample_y =
                    f64::from(y) - f64::from(origin.y) + (sample as f64 + 0.5) / SAMPLES as f64;
                active.retain(|&(_, b, _): &(Vertex, Vertex, i32)| sample_y < b.1);
                while pending.peek().is_some_and(|(a, _, _)| a.1 <= sample_y) {
                    let &(a, b, direction) = pending.next().unwrap();
                    if sample_y < b.1 {
                        active.push((a, b, direction));
                    }
                }
                work += active.len();
                if work > budget {
                    return Err(Error::new("Polygon selection is too complex"));
                }
                crossings.clear();
                for &(a, b, direction) in &active {
                    crossings.push((
                        a.0 + (sample_y - a.1) * (b.0 - a.0) / (b.1 - a.1),
                        direction,
                    ));
                }
                crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0;
                for (&(left, direction), &(right, _)) in
                    crossings.iter().zip(crossings.iter().skip(1))
                {
                    winding += direction;
                    if winding == 0 {
                        continue;
                    }
                    let mut x = clamp_x(left);
                    let right = clamp_x(right);
                    // At most two partial pixels and one run of full horizontal lanes.
                    while x < right {
                        let column = x.div_euclid(SAMPLES);
                        let offset = x.rem_euclid(SAMPLES);
                        let (end, bits) = if offset == 0 && right - x >= SAMPLES {
                            (right.div_euclid(SAMPLES) * SAMPLES, 0xff)
                        } else {
                            let length = (SAMPLES - offset).min(right - x);
                            (x + length, ((1u64 << length) - 1) << offset)
                        };
                        let lane = bits << (sample * SAMPLES);
                        toggles.push((column as i32, lane));
                        toggles.push(((end + SAMPLES - 1).div_euclid(SAMPLES) as i32, lane));
                        x = end;
                    }
                }
            }
            toggles.sort_unstable_by_key(|entry| entry.0);
            let mut samples = 0;
            let mut previous = None;
            for group in toggles.chunk_by(|a, b| a.0 == b.0) {
                let right = group[0].0;
                if let Some(left) = previous.filter(|_| samples != 0) {
                    push_span(
                        &mut spans,
                        Rect {
                            left,
                            right,
                            top: y,
                            bottom: y + 1,
                        },
                        samples,
                    )?;
                }
                for &(_, change) in group {
                    samples ^= change;
                }
                previous = Some(right);
            }
        }
    }
    if spans.is_empty() {
        return Err(Error::new("Polygon contains no screen pixels"));
    }
    Mask::from_spans(spans)
}

pub fn bounds(mask: &[Rect]) -> Option<Rect> {
    mask.iter().copied().reduce(|a, b| Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::screen_capture::CapturedRegion;

    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }

    fn alpha_hash(frame: &CapturedRegion) -> u64 {
        frame
            .pixels
            .iter()
            .skip(3)
            .step_by(4)
            .fold(0xcbf2_9ce4_8422_2325u64, |hash, &alpha| {
                (hash ^ u64::from(alpha)).wrapping_mul(0x100_0000_01b3)
            })
    }

    #[test]
    fn confirmed_polygons_match_reference_clipboard_alpha() {
        let convex = [p(0, 0), p(120, 0), p(155, 152), p(0, 135)];
        let concave = [
            p(0, 0),
            p(155, 0),
            p(119, 40),
            p(155, 150),
            p(90, 168),
            p(70, 78),
            p(0, 150),
        ];
        let short = [
            p(94, 82),
            p(230, 82),
            p(232, 90),
            p(257, 221),
            p(179, 172),
            p(105, 216),
        ];
        let acute = [p(0, 0), p(255, 25), p(259, 29)];
        let display = r(-20, -20, 300, 250);
        let desktop = CapturedRegion {
            bounds: display,
            pixels: vec![255; 320 * 270 * 4],
        };
        let cases = [
            (convex.as_slice(), 0, (155, 152), 0xe35e_e408_72ad_b8df),
            (&convex, 5, (154, 151), 0xda5c_3b7a_8593_510a),
            (&convex, 10, (152, 151), 0xe01d_6878_c11d_7227),
            (&concave, 0, (155, 168), 0x125d_a733_0969_048e),
            (&concave, 5, (154, 167), 0xfd8a_4737_f96b_7445),
            (&concave, 10, (153, 166), 0x7008_9813_7e17_84e9),
            (&short, 5, (161, 135), 0x6d23_b27d_c64e_d195),
            (&acute, 5, (194, 22), 0x5175_8293_ba8b_1290),
        ];
        for (points, radius, size, expected) in cases {
            let mask = coverage(points, &[display], radius).unwrap();
            let frame = mask
                .compose(std::slice::from_ref(&desktop), &Default::default())
                .unwrap();
            assert_eq!(
                (
                    frame.bounds.right - frame.bounds.left,
                    frame.bounds.bottom - frame.bounds.top
                ),
                size
            );
            assert_eq!(alpha_hash(&frame), expected, "{radius} {size:?}");
        }
    }

    #[test]
    fn crossed_polygons_match_reference_clipboard_alpha() {
        let bow = [p(0, 0), p(235, 170), p(225, 2), p(13, 185)];
        let star = [p(114, 0), p(185, 193), p(0, 73), p(229, 69), p(41, 187)];
        for (points, size, expected) in [
            (bow.as_slice(), (233, 177), 0x1689_cfa9_82c4_d243),
            (&star, (214, 182), 0x569c_44a1_4bca_f54c),
        ] {
            for shift in [0, -600] {
                let display = r(shift - 10, -10, shift + 250, 210);
                let frames = [CapturedRegion {
                    bounds: display,
                    pixels: vec![255; 260 * 220 * 4],
                }];
                let mut polygon = Polygon::default();
                for &point in points {
                    polygon
                        .edit(Edit::Add(point.offset(p(shift, 0))), &[display])
                        .unwrap();
                }
                polygon
                    .edit_rounded(Edit::Close, &[display], DEFAULT_RADIUS)
                    .unwrap();
                let frame = polygon
                    .mask
                    .unwrap()
                    .compose(&frames, &Default::default())
                    .unwrap();
                let width = frame.bounds.right - frame.bounds.left;
                let height = frame.bounds.bottom - frame.bounds.top;
                assert_eq!((width, height), size);
                assert_eq!(alpha_hash(&frame), expected);
            }
        }
    }

    #[test]
    fn crossed_adjustments_match_reference_clipboard_alpha() {
        use super::super::screenshot_combine::Mode;

        let display = r(-20, -20, 250, 200);
        let base = coverage(&[p(0, 0), p(200, 0), p(200, 140), p(0, 140)], &[display], 5).unwrap();
        let frames = [CapturedRegion {
            bounds: display,
            pixels: vec![255; 270 * 220 * 4],
        }];
        let add = [p(103, -15), p(174, 178), p(-11, 58), p(218, 54), p(30, 172)];
        let remove = [p(95, 18), p(139, 120), p(33, 60), p(163, 58), p(56, 118)];
        for (points, mode, size, expected) in [
            (add, Mode::Add, (214, 182), 0xb344_0a28_5858_12b3),
            (remove, Mode::Remove, (200, 140), 0xcad6_3535_5127_33c0),
        ] {
            let edit = coverage(&points, &[display], 5).unwrap();
            let image = base
                .combine(&edit, mode)
                .unwrap()
                .compose(&frames, &Default::default())
                .unwrap();
            let width = image.bounds.right - image.bounds.left;
            let height = image.bounds.bottom - image.bounds.top;
            assert_eq!((width, height), size);
            assert_eq!(alpha_hash(&image), expected);
        }
    }

    #[test]
    fn live_preview_uses_pointer_for_fill_and_leaves_the_confirmed_mask_alone() {
        use super::super::screenshot_combine::Mode;

        let displays = [r(-12, 0, -1, 12), r(1, 0, 12, 12)];
        let base = Mask::from(vec![r(-8, 1, -3, 11), r(2, 1, 6, 11)]);
        let points = [p(-10, 2), p(10, 2)];
        let pointer = Some(p(0, 11));
        let contains = |mask: &Mask, point| mask.iter().any(|span| span.contains(point));

        assert!(preview(&points, Some(p(5, 2)), None, &displays).is_none());
        let draft = preview(&points, pointer, None, &displays).unwrap();
        assert!(contains(&draft, p(-6, 4)));
        assert!(!contains(&draft, p(0, 4)));
        let removed = preview(&points, pointer, Some((&base, Mode::Remove)), &displays).unwrap();
        assert!(!contains(&removed, p(-6, 4)));
        assert!(contains(&removed, p(-6, 9)));
        let added = preview(&points, pointer, Some((&base, Mode::Add)), &displays).unwrap();
        assert!(contains(&added, p(7, 3)));
        assert!(!contains(&base, p(7, 3)));
        assert!(contains(&base, p(-6, 4)));
    }

    #[test]
    fn double_click_keeps_a_short_draft_and_can_place_its_closing_vertex() {
        let displays = [r(0, 0, 360, 240)];
        let first = p(30, 25);
        let second = p(285, 50);
        let third = p(289, 54);
        let mut polygon = Polygon::default();

        for point in [first, second] {
            polygon.edit(Edit::Add(point), &displays).unwrap();
            let before = polygon.clone();
            polygon.edit(Edit::DoubleClick(point), &displays).unwrap();
            assert_eq!(polygon, before);
        }

        polygon
            .edit_rounded(Edit::DoubleClick(third), &displays, DEFAULT_RADIUS)
            .unwrap();
        assert_eq!(polygon.points, [first, second, third]);
        assert!(polygon.mask.is_some());
    }

    #[test]
    fn confirmed_polygon_adjustments_match_reference_clipboard_alpha() {
        use super::super::screenshot_combine::Mode;

        for shift in [0, -600] {
            let display = r(shift, 0, 600 + shift, 500);
            let desktop = CapturedRegion {
                bounds: display,
                pixels: vec![255; 600 * 500 * 4],
            };
            let close = |vertices: [(i32, i32); 4]| {
                let mut polygon = Polygon::default();
                for (x, y) in vertices {
                    polygon
                        .edit_rounded(Edit::Add(p(x + shift, y)), &[display], 5)
                        .unwrap();
                }
                polygon.edit_rounded(Edit::Close, &[display], 5).unwrap();
                polygon
            };
            let base = close([(375, 275), (495, 275), (530, 427), (375, 410)]);
            let edit = close([(350, 310), (439, 262), (503, 345), (399, 396)]);
            for (mode, expected_bounds, expected) in [
                (
                    Mode::Add,
                    r(352 + shift, 263, 529 + shift, 426),
                    0xcddb_1138_8b4e_0b5c,
                ),
                (
                    Mode::Remove,
                    r(375 + shift, 275, 529 + shift, 426),
                    0xc215_f0f6_d3f9_e4f7,
                ),
            ] {
                let mut result = base.clone();
                Adjustment {
                    draft: Polygon::default(),
                    mode,
                }
                .apply(&mut result, edit.mask.as_ref().unwrap())
                .unwrap();
                let frame = result
                    .mask
                    .unwrap()
                    .compose(std::slice::from_ref(&desktop), &Default::default())
                    .unwrap();
                assert_eq!(frame.bounds, expected_bounds);
                assert_eq!(alpha_hash(&frame), expected, "{mode:?} {shift}");
            }
        }
    }

    #[test]
    fn rounded_output_quantizes_the_curve_bounds_on_both_axes() {
        let convex = [p(0, 0), p(120, 0), p(155, 152), p(0, 135)];
        let concave = [
            p(0, 0),
            p(155, 0),
            p(119, 40),
            p(155, 150),
            p(90, 168),
            p(70, 78),
            p(0, 150),
        ];
        let short_edge = [
            p(94, 82),
            p(230, 82),
            p(232, 90),
            p(257, 221),
            p(179, 172),
            p(105, 216),
        ];
        let cases = [
            (convex.as_slice(), 0, r(0, 0, 155, 152)),
            (&convex, 5, r(0, 0, 154, 151)),
            (&convex, 10, r(0, 0, 152, 151)),
            (&concave, 0, r(0, 0, 155, 168)),
            (&concave, 5, r(0, 0, 154, 167)),
            (&concave, 10, r(0, 0, 153, 166)),
            (&short_edge, 5, r(94, 82, 255, 217)),
        ];
        for (points, radius, expected) in cases {
            for offset in [0, -320] {
                let points: Vec<_> = points
                    .iter()
                    .map(|point| p(point.x + offset, point.y))
                    .collect();
                let selection =
                    coverage(&points, &[r(offset, 0, offset + 320, 300)], radius).unwrap();
                assert_eq!(
                    bounds(&selection),
                    Some(r(
                        expected.left + offset,
                        expected.top,
                        expected.right + offset,
                        expected.bottom
                    ))
                );
            }
        }
    }
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn finishing_a_short_draft_clears_it_and_finishing_a_triangle_keeps_its_mask() {
        let displays = [r(0, 0, 10, 10)];
        let mut polygon = Polygon::default();
        polygon.edit(Edit::Add(p(1, 1)), &displays).unwrap();
        polygon.edit(Edit::Add(p(7, 1)), &displays).unwrap();
        polygon.edit(Edit::FinishDrawing, &displays).unwrap();
        assert_eq!(polygon, Polygon::default());

        for vertex in [p(1, 1), p(7, 1), p(1, 7)] {
            polygon.edit(Edit::Add(vertex), &displays).unwrap();
        }
        polygon.edit(Edit::FinishDrawing, &displays).unwrap();
        let confirmed = polygon.clone();
        assert!(confirmed.mask.as_ref().is_some_and(|mask| !mask.is_empty()));
        polygon.edit(Edit::FinishDrawing, &displays).unwrap();
        assert_eq!(polygon, confirmed);
    }

    #[test]
    fn adjusting_a_shape_preserves_a_hole_in_the_confirmed_mask() {
        use crate::domain::screenshot_combine::Mode;
        let mut polygon = Polygon {
            points: vec![p(0, 0), p(6, 0), p(6, 6), p(0, 6)],
            mask: Some(Arc::new(vec![r(0, 0, 6, 6)].into())),
        };
        Adjustment::new(Mode::Remove)
            .apply(&mut polygon, &vec![r(2, 2, 4, 4)].into())
            .unwrap();
        let mask = polygon.mask.as_ref().unwrap();
        assert_eq!(mask.len(), 4);
        assert!(
            !mask
                .iter()
                .any(|b| b.left <= 3 && b.right > 3 && b.top <= 3 && b.bottom > 3)
        );
        Adjustment::new(Mode::Add)
            .apply(&mut polygon, &vec![r(2, 2, 4, 4)].into())
            .unwrap();
        assert_eq!(
            polygon.mask.as_deref().unwrap().as_slice(),
            &[r(0, 0, 6, 6)]
        );
    }

    #[test]
    fn antialiasing_and_rounding_are_distinct_and_used_in_mask_arithmetic() {
        use super::super::screenshot_combine::Mode;
        let display = r(-12, -16, 30, 28);
        let points = [p(-8, -10), p(10, -10), p(14, 12), p(-8, 10)];
        let sharp = coverage(&points, &[display], 0).unwrap();
        let rounded = coverage(&points, &[display], DEFAULT_RADIUS).unwrap();
        let frame = crate::ports::screen_capture::CapturedRegion {
            bounds: display,
            pixels: [32, 64, 96, 255].repeat(42 * 44),
        };
        let cancel = Default::default();
        let sharp_image = sharp
            .compose(std::slice::from_ref(&frame), &cancel)
            .unwrap();
        let round_image = rounded
            .compose(std::slice::from_ref(&frame), &cancel)
            .unwrap();
        assert_eq!(&sharp_image.pixels[..4], &[32, 64, 96, 255]);
        assert_eq!(&round_image.pixels[..4], &[0, 0, 0, 0]);
        assert!(sharp.partial_coverage().next().is_some());
        assert!(rounded.combine(&rounded, Mode::Remove).unwrap().is_empty());
        let filled = Mask::from(vec![display]);
        let with_hole = filled.combine(&rounded, Mode::Remove).unwrap();
        let restored = with_hole.combine(&rounded, Mode::Add).unwrap();
        let restored_image = restored
            .compose(std::slice::from_ref(&frame), &cancel)
            .unwrap();
        assert_eq!(restored_image.pixels, frame.pixels);
        let hole = with_hole
            .compose(std::slice::from_ref(&frame), &cancel)
            .unwrap();
        let (edge, alpha) = rounded.partial_coverage().next().unwrap();
        let offset = ((edge.top - display.top) * 42 + edge.left - display.left) as usize * 4;
        assert!(hole.pixels[offset + 3].abs_diff(255 - alpha) <= 1);
    }

    #[test]
    fn rounded_mask_has_identical_coverage_after_translating_to_another_display() {
        let points = [p(0, 0), p(120, 0), p(155, 152), p(0, 135)];
        for radius in [0, 5, 10] {
            let display = r(0, 0, 200, 200);
            let baseline = coverage(&points, &[display], radius).unwrap();
            for (x, y) in [(700, 320), (3300, 760), (-2600, -720)] {
                let moved = coverage(
                    &points.map(|a| p(a.x + x, a.y + y)),
                    &[r(x, y, x + 200, y + 200)],
                    radius,
                )
                .unwrap();
                let samples: Vec<_> = moved
                    .partial_coverage()
                    .map(|(a, alpha)| (r(a.left - x, a.top - y, a.right - x, a.bottom - y), alpha))
                    .collect();
                assert_eq!(samples, baseline.partial_coverage().collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn concave_mask_preserves_negative_coordinates_and_transparent_gap() {
        let displays = [r(-3, 0, -1, 4), r(0, 0, 4, 4)];
        let mut polygon = Polygon::default();
        for point in [p(-3, 0), p(4, 0), p(4, 2), p(1, 2), p(1, 4), p(-3, 4)] {
            polygon.edit(Edit::Add(point), &displays).unwrap();
        }
        polygon.edit(Edit::Close, &displays).unwrap();
        let frames = displays.map(|bounds| CapturedRegion {
            bounds,
            pixels: (bounds.top..bounds.bottom)
                .flat_map(|y| {
                    (bounds.left..bounds.right)
                        .flat_map(move |x| [(x + 20) as u8, y as u8, 71, 255])
                })
                .collect(),
        });
        let result =
            super::super::screenshot_windows::compose(&frames, polygon.mask.as_ref().unwrap())
                .unwrap();
        let expected: Vec<_> = (0..4)
            .flat_map(|y| {
                (-3..4).flat_map(move |x| {
                    if x == -1 || (y >= 2 && x >= 1) {
                        [0; 4]
                    } else {
                        [(x + 20) as u8, y as u8, 71, 255]
                    }
                })
            })
            .collect();
        assert_eq!(result.bounds, r(-3, 0, 4, 4));
        assert_eq!(result.pixels, expected);
    }

    #[test]
    fn save_retry_is_bound_to_current_operation_and_preserves_r() {
        use crate::{
            AppEvent, AppState,
            domain::screenshot::{LastRegion, ScreenshotEvent, ScreenshotPhase},
            ports::annotation_save::SaveOutcome,
        };
        let layout = vec![r(0, 0, 8, 8)];
        let mut state = AppState::default();
        state.screenshot.session = 1;
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.layout = layout.clone();
        state.screenshot.polygon = Some(Polygon::default());
        let last = LastRegion {
            bounds: r(1, 1, 2, 2),
            layout,
        };
        state.screenshot.last_region = Some(last.clone());
        let run = |s: &mut AppState, e| s.reduce(AppEvent::Screenshot(e));
        for point in [p(0, 0), p(4, 0), p(0, 4)] {
            run(
                &mut state,
                ScreenshotEvent::PolygonEdit(1, Edit::Add(point)),
            );
        }
        run(&mut state, ScreenshotEvent::PolygonEdit(1, Edit::Close));
        let save = ScreenshotEvent::OutputMask(
            1,
            crate::domain::screenshot::MaskTarget::Save {
                owner: None,
                title: String::new(),
            },
        );
        assert_eq!(run(&mut state, save.clone()).len(), 1);
        assert!(run(&mut state, save.clone()).is_empty());
        run(
            &mut state,
            ScreenshotEvent::MaskedOutputFinished(1, 1, Err(Error::new("write failure"))),
        );
        assert!(state.screenshot.polygon.as_ref().unwrap().mask.is_some());
        assert_eq!(run(&mut state, save).len(), 1);
        run(
            &mut state,
            ScreenshotEvent::MaskedOutputFinished(1, 1, Ok(SaveOutcome::Saved)),
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Output);
        run(
            &mut state,
            ScreenshotEvent::MaskedOutputFinished(1, 2, Ok(SaveOutcome::Saved)),
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert_eq!(state.screenshot.last_region, Some(last));
    }

    #[test]
    fn diagonal_covers_half_of_each_boundary_pixel_and_rejects_invalid_vertices() {
        let display = [r(0, 0, 8, 8)];
        let mut polygon = Polygon::default();
        for point in [p(0, 0), p(4, 0), p(0, 4)] {
            polygon.edit(Edit::Add(point), &display).unwrap();
        }
        assert!(polygon.edit(Edit::Add(p(0, 0)), &display).is_err());
        assert!(polygon.edit(Edit::Add(p(2, 2)), &display).is_err());
        polygon.edit(Edit::Close, &display).unwrap();
        let mask = polygon.mask.as_ref().unwrap();
        assert_eq!(
            mask.as_slice(),
            [r(0, 0, 4, 1), r(0, 1, 3, 2), r(0, 2, 2, 3), r(0, 3, 1, 4)]
        );
        assert_eq!(
            mask.partial_coverage().collect::<Vec<_>>(),
            [
                (r(3, 0, 4, 1), 128),
                (r(2, 1, 3, 2), 128),
                (r(1, 2, 2, 3), 128),
                (r(0, 3, 1, 4), 128)
            ]
        );
    }
}

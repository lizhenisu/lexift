use super::{
    geometry::{Point, Rect},
    screenshot_area_raster::rasterize_edges,
    screenshot_combine::Mode,
    screenshot_mask::Coverage,
    screenshot_polygon::round_clip,
};
use crate::{Error, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    mem::size_of,
    sync::Arc,
};

type Vertex = (f64, f64);
type Key = (i64, i64);
const MAX_EDGES: usize = 65_536;
const MAX_WORK: usize = 8_388_608;
const ENDPOINT_EPSILON: f64 = 1e-9;

/// Keep the flattened boolean geometry separate from the raster used to show
/// a standalone curve. A committed edit retains its contours for the next edit.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Outline {
    origin: Point,
    contours: Vec<Arc<Vec<Vertex>>>,
    paint: Option<Vec<Arc<Vec<Vertex>>>>,
    bounds: Option<Bounds>,
    displays: Vec<Rect>,
}

// Vertices are finite and derive from physical integer input and bounded operations.
impl Eq for Outline {}

pub(super) enum Merge {
    Unchanged,
    Rebuilt(Outline, Coverage),
}

impl Outline {
    pub(super) fn display_edges(&self) -> impl Iterator<Item = (Vertex, Vertex)> + '_ {
        let origin = self.origin;
        let global = move |(x, y): Vertex| (x + f64::from(origin.x), y + f64::from(origin.y));
        self.paint
            .as_ref()
            .unwrap_or(&self.contours)
            .iter()
            .flat_map(move |path| {
                path.windows(2)
                    .map(move |pair| (global(pair[0]), global(pair[1])))
            })
    }

    pub(super) fn offset(&mut self, delta: Point) {
        self.origin = self.origin.offset(delta);
    }

    pub(super) fn new(
        path: Vec<Vertex>,
        paint: Vec<Vertex>,
        extent: &[Vertex],
        origin: Point,
        displays: &[Rect],
    ) -> Result<Self> {
        if path.len() > MAX_EDGES {
            return Err(too_complex());
        }
        Ok(Self {
            origin,
            contours: vec![Arc::new(path)],
            paint: Some(vec![Arc::new(paint)]),
            bounds: Bounds::for_points(extent.iter().copied()),
            displays: displays.to_vec(),
        })
    }

    fn edges(&self) -> impl Iterator<Item = Segment> + '_ {
        self.contours.iter().flat_map(|path| {
            path.windows(2)
                .filter(|pair| pair[0] != pair[1])
                .map(|pair| Segment {
                    start: pair[0],
                    end: pair[1],
                })
        })
    }

    pub(super) fn owned_bytes(&self) -> usize {
        self.contours.capacity() * size_of::<Arc<Vec<Vertex>>>()
            + self
                .contours
                .iter()
                .map(|path| path.capacity() * size_of::<Vertex>())
                .sum::<usize>()
            + self.displays.capacity() * size_of::<Rect>()
            + self.paint.as_ref().map_or(0, |paths| {
                paths.capacity() * size_of::<Arc<Vec<Vertex>>>()
                    + paths
                        .iter()
                        .map(|p| p.capacity() * size_of::<Vertex>())
                        .sum::<usize>()
            })
    }

    pub(super) fn combine(&self, edit: &Self, mode: Mode) -> Result<Merge> {
        let (Some(a), Some(b)) = (self.bounds, edit.bounds) else {
            if self.bounds.is_none() && mode == Mode::Add {
                return edit.clone().render();
            }
            return Ok(Merge::Unchanged);
        };
        let delta = (
            f64::from(edit.origin.x) - f64::from(self.origin.x),
            f64::from(edit.origin.y) - f64::from(self.origin.y),
        );
        let b = b.translated(delta);
        if !a.intersects(b) && mode == Mode::Remove {
            return Ok(Merge::Unchanged);
        }
        let edit = &edit.rebased(self.origin, delta, b);
        if !a.intersects(b) {
            return self.append_disjoint(edit, a, b)?.render();
        }
        let edges = [
            self.edges().collect::<Vec<_>>(),
            edit.edges().collect::<Vec<_>>(),
        ];
        let contours = arrange(&edges, mode)?;
        let bounds = Bounds::for_points(contours.iter().flatten().copied());
        Self {
            origin: self.origin,
            contours: contours.into_iter().map(Arc::new).collect(),
            paint: None,
            bounds,
            displays: self.displays.clone(),
        }
        .render()
    }

    /// Keep the shared integer desktop offset outside geometric predicates.
    /// Translating both strokes then leaves intersection and raster decisions identical.
    fn rebased(&self, origin: Point, delta: Vertex, bounds: Bounds) -> Self {
        if self.origin == origin {
            return self.clone();
        }
        let translate = |paths: &[Arc<Vec<Vertex>>]| {
            paths
                .iter()
                .map(|path| {
                    Arc::new(
                        path.iter()
                            .map(|&(x, y)| (x + delta.0, y + delta.1))
                            .collect(),
                    )
                })
                .collect()
        };
        Self {
            origin,
            contours: translate(&self.contours),
            paint: self.paint.as_deref().map(translate),
            bounds: Some(bounds),
            displays: self.displays.clone(),
        }
    }

    fn append_disjoint(&self, edit: &Self, a: Bounds, b: Bounds) -> Result<Self> {
        let (contours, paint) = match (&self.paint, &edit.paint) {
            (Some(a), Some(b)) => (
                self.contours
                    .iter()
                    .chain(&edit.contours)
                    .cloned()
                    .collect(),
                Some(a.iter().chain(b).cloned().collect()),
            ),
            (None, None) => (
                self.contours
                    .iter()
                    .chain(&edit.contours)
                    .cloned()
                    .collect(),
                None,
            ),
            // Normalize only the winding operand in a mixed union. The already
            // edited contours retain their geometry and alternating fill.
            _ => {
                let (winding, alternating) = if self.paint.is_some() {
                    (self, edit)
                } else {
                    (edit, self)
                };
                let normalized = arrange(&[winding.edges().collect(), Vec::new()], Mode::Add)?;
                let contours: Vec<_> = alternating
                    .contours
                    .iter()
                    .cloned()
                    .chain(normalized.into_iter().map(Arc::new))
                    .collect();
                return Ok(Self {
                    origin: self.origin,
                    bounds: Bounds::for_points(contours_vertices(&contours)),
                    contours,
                    paint: None,
                    displays: self.displays.clone(),
                });
            }
        };
        Ok(Self {
            origin: self.origin,
            contours,
            paint,
            bounds: Some(a.union(b)),
            displays: self.displays.clone(),
        })
    }

    fn render(self) -> Result<Merge> {
        let Some(bounds) = self.bounds else {
            return Ok(Merge::Rebuilt(self, Coverage::default()));
        };
        if self
            .contours
            .iter()
            .map(|contour| contour.len())
            .sum::<usize>()
            > MAX_EDGES
        {
            return Err(too_complex());
        }
        let clips = round_clip(
            &[(bounds.left, bounds.top), (bounds.right, bounds.bottom)],
            self.origin,
            &self.displays,
        );
        let (paths, even_odd) = self
            .paint
            .as_ref()
            .map_or((&self.contours, true), |paths| (paths, false));
        let edges = paths.iter().flat_map(|path| {
            // Paint boolean results with the same quantization direction for
            // exterior rings and holes, while keeping signed geometry for edits.
            let anchor = path[0];
            let reverse = even_odd
                && path
                    .windows(2)
                    .map(|p| cross(difference(p[0], anchor), difference(p[1], anchor)))
                    .sum::<f64>()
                    < 0.0;
            path.windows(2)
                .map(move |p| if reverse { (p[1], p[0]) } else { (p[0], p[1]) })
        });
        let coverage = rasterize_edges(edges, self.origin, &clips, even_odd)?;
        Ok(Merge::Rebuilt(self, coverage))
    }
}

fn contours_vertices(paths: &[Arc<Vec<Vertex>>]) -> impl Iterator<Item = Vertex> + '_ {
    paths.iter().flat_map(|path| path.iter().copied())
}

/// Use evenly spaced subdivisions for boolean geometry. This keeps intersections
/// stable across both operands, independently of the adaptive paint flattening.
pub(super) fn flatten(path: &mut Vec<Vertex>, control: Vertex, end: Vertex) {
    let start = *path.last().unwrap();
    let cubic = |p: Vertex| ((p.0 + 2.0 * control.0) / 3.0, (p.1 + 2.0 * control.1) / 3.0);
    let (b, c) = (cubic(start), cubic(end));
    let bounds = Bounds::for_points([start, b, c, end].into_iter()).unwrap();
    let extent = (bounds.right - bounds.left).max(bounds.bottom - bounds.top);
    let subdivisions = ((extent * (314.0 / 300.0)) as usize).clamp(3, 64) - 1;
    for index in 1..subdivisions {
        let t = index as f64 / subdivisions as f64;
        let s = 1.0 - t;
        let coordinate =
            |a, b, c, d| a * s.powi(3) + 3.0 * b * s * s * t + 3.0 * c * s * t * t + d * t.powi(3);
        path.push((
            coordinate(start.0, b.0, c.0, end.0),
            coordinate(start.1, b.1, c.1, end.1),
        ));
    }
    path.push(end);
}

#[derive(Clone, Copy)]
struct Segment {
    start: Vertex,
    end: Vertex,
}

impl Segment {
    fn bounds(self) -> Bounds {
        Bounds {
            left: self.start.0.min(self.end.0),
            right: self.start.0.max(self.end.0),
            top: self.start.1.min(self.end.1),
            bottom: self.start.1.max(self.end.1),
        }
    }

    fn direction(self) -> Vertex {
        difference(self.end, self.start)
    }

    fn at(self, t: f64) -> Vertex {
        let (x, y) = self.direction();
        (self.start.0 + x * t, self.start.1 + y * t)
    }

    fn parameter(self, p: Vertex) -> f64 {
        let (x, y) = self.direction();
        if x.abs() >= y.abs() {
            (p.0 - self.start.0) / x
        } else {
            (p.1 - self.start.1) / y
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Bounds {
    fn translated(self, (x, y): Vertex) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    fn for_points(mut points: impl Iterator<Item = Vertex>) -> Option<Self> {
        let (x, y) = points.next()?;
        Some(points.fold(
            Self {
                left: x,
                right: x,
                top: y,
                bottom: y,
            },
            |b, (x, y)| Self {
                left: b.left.min(x),
                right: b.right.max(x),
                top: b.top.min(y),
                bottom: b.bottom.max(y),
            },
        ))
    }

    fn intersects(self, other: Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            right: self.right.max(other.right),
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn overlaps(self, other: Self) -> bool {
        self.left <= other.right
            && other.left <= self.right
            && self.top <= other.bottom
            && other.top <= self.bottom
    }
}

fn difference(a: Vertex, b: Vertex) -> Vertex {
    (a.0 - b.0, a.1 - b.1)
}

fn cross(a: Vertex, b: Vertex) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn key(p: Vertex) -> Key {
    ((p.0 * 1e9).round() as i64, (p.1 * 1e9).round() as i64)
}

fn too_complex() -> Error {
    Error::new("Selection is too complex")
}

fn add_split(a: Segment, b: Segment, a_cuts: &mut Vec<f64>, b_cuts: &mut Vec<f64>) {
    let (va, vb) = (a.direction(), b.direction());
    let between = difference(b.start, a.start);
    let denominator = cross(va, vb);
    if denominator.abs() > 1e-12 {
        let (ta, tb) = (
            cross(between, vb) / denominator,
            cross(between, va) / denominator,
        );
        let range = -ENDPOINT_EPSILON..=1.0 + ENDPOINT_EPSILON;
        if range.contains(&ta) && range.contains(&tb) {
            a_cuts.push(ta.clamp(0.0, 1.0));
            b_cuts.push(tb.clamp(0.0, 1.0));
        }
    } else if cross(between, va).abs() <= 1e-12 {
        // Split both coincident edges at the other's endpoints so that their
        // classifications and keys refer to the same atomic pieces.
        for (edge, other, cuts) in [(a, b, a_cuts), (b, a, b_cuts)] {
            for point in [other.start, other.end] {
                let t = edge.parameter(point);
                if (0.0..1.0).contains(&t) {
                    cuts.push(t);
                }
            }
        }
    }
}

struct ScanBands {
    top: f64,
    height: f64,
    bands: Vec<Vec<Segment>>,
}

impl ScanBands {
    fn new(edges: &[Segment]) -> Result<Self> {
        let mut index = Self {
            top: 0.0,
            height: 1.0,
            bands: Vec::new(),
        };
        let Some(bounds) = Bounds::for_points(edges.iter().flat_map(|e| [e.start, e.end])) else {
            return Ok(index);
        };
        let height = bounds.bottom - bounds.top;
        let count = ((height / 16.0).ceil() as usize).clamp(1, 1024);
        index.top = bounds.top;
        index.height = (height / count as f64).max(1.0);
        index.bands.resize_with(count, Vec::new);
        let mut entries = 0;
        for &edge in edges {
            let bounds = edge.bounds();
            if bounds.top == bounds.bottom {
                continue;
            }
            let first = index.band(bounds.top);
            let last = index.band(bounds.bottom);
            entries += last - first + 1;
            if entries > 8 * MAX_EDGES {
                return Err(too_complex());
            }
            for band in &mut index.bands[first..=last] {
                band.push(edge);
            }
        }
        Ok(index)
    }

    fn band(&self, y: f64) -> usize {
        (((y - self.top) / self.height) as usize).min(self.bands.len().saturating_sub(1))
    }

    fn at(&self, y: f64) -> &[Segment] {
        self.bands.get(self.band(y)).map_or(&[], Vec::as_slice)
    }

    fn near(&self, y: f64, margin: f64) -> impl Iterator<Item = &Segment> {
        let first = self.band(y - margin);
        let last = self.band(y + margin);
        self.bands
            .iter()
            .skip(first)
            .take(last - first + 1)
            .flatten()
    }
}

fn inside(p: Vertex, edges: &[Segment]) -> bool {
    let mut winding = 0;
    for &edge in edges {
        if (edge.start.1 > p.1) != (edge.end.1 > p.1)
            && edge.at((p.1 - edge.start.1) / edge.direction().1).0 > p.0
        {
            winding += if edge.start.1 < edge.end.1 { 1 } else { -1 };
        }
    }
    winding != 0
}

/// Enumerate intersecting segments in sorted order, then retain only pieces
/// with a different boolean result on either side. Interior lies to the left.
fn arrange(operands: &[Vec<Segment>; 2], mode: Mode) -> Result<Vec<Vec<Vertex>>> {
    let edges: Vec<_> = operands.iter().flatten().copied().collect();
    if edges.len() > MAX_EDGES {
        return Err(too_complex());
    }
    let mut sweep: Vec<_> = edges
        .iter()
        .copied()
        .enumerate()
        .map(|(i, e)| (i, e.bounds()))
        .collect();
    sweep.sort_by(|a, b| a.1.left.total_cmp(&b.1.left));
    let mut cuts = vec![vec![0.0, 1.0]; edges.len()];
    let mut work = 0usize;
    let mut cut_count = edges.len() * 2;
    for (slot, &(i, bounds)) in sweep.iter().enumerate() {
        for &(j, other) in sweep[slot + 1..]
            .iter()
            .take_while(|(_, b)| b.left <= bounds.right)
        {
            work += 1;
            if work > MAX_WORK {
                return Err(too_complex());
            }
            if bounds.overlaps(other) {
                let (first, second) = if i < j { (i, j) } else { (j, i) };
                let (head, tail) = cuts.split_at_mut(second);
                let a = &mut head[first];
                let b = &mut tail[0];
                let previous = a.len() + b.len();
                add_split(edges[first], edges[second], a, b);
                cut_count += a.len() + b.len() - previous;
                if cut_count > 4 * MAX_EDGES {
                    return Err(too_complex());
                }
            }
        }
    }
    let mut nodes = BTreeMap::new();
    let mut boundary = BTreeSet::new();
    let bands = [ScanBands::new(&operands[0])?, ScanBands::new(&operands[1])?];
    for (edge, mut cuts) in edges.iter().zip(cuts) {
        cuts.sort_unstable_by(f64::total_cmp);
        for cut in cuts.windows(2) {
            let start = edge.at(cut[0]);
            let end = edge.at(cut[1]);
            let (x, y) = difference(end, start);
            let length = x.hypot(y);
            if length <= ENDPOINT_EPSILON {
                continue;
            }
            let (cx, cy) = ((start.0 + end.0) * 0.5, (start.1 + end.1) * 0.5);
            let normal = (-y / length, x / length);
            let mut offset = (1e-6_f64).min(length * 0.01);
            // A second pass around a shape can run very close to the first.
            // Sample each side before crossing any nearby, distinct segment.
            let margin = 2.0 * offset;
            for edge in bands.iter().flat_map(|band| band.near(cy, margin)) {
                work += 1;
                if work > MAX_WORK {
                    return Err(too_complex());
                }
                let direction = edge.direction();
                let denominator = cross(normal, direction);
                if denominator.abs() < 1e-14 {
                    continue;
                }
                let vector = difference(edge.start, (cx, cy));
                let along_edge = cross(vector, normal) / denominator;
                let depth = (cross(vector, direction) / denominator).abs();
                if (0.0..=1.0).contains(&along_edge) && depth > 1e-11 && depth < 2.0 * offset {
                    offset = depth * 0.25;
                }
            }
            let mut contains = |point: Vertex| {
                let [a, b] = [&bands[0], &bands[1]].map(|band| band.at(point.1));
                work += a.len() + b.len() + 1;
                if work > MAX_WORK {
                    return Err(too_complex());
                }
                let a = inside(point, a);
                let b = inside(point, b);
                Ok(match mode {
                    Mode::Add => a || b,
                    Mode::Remove => a && !b,
                })
            };
            let left = contains((cx + normal.0 * offset, cy + normal.1 * offset))?;
            let right = contains((cx - normal.0 * offset, cy - normal.1 * offset))?;
            if left == right {
                continue;
            }
            let (a, b) = (key(start), key(end));
            if a != b {
                nodes.entry(a).or_insert(start);
                nodes.entry(b).or_insert(end);
                boundary.insert(if left { (a, b) } else { (b, a) });
            }
        }
    }
    stitch(boundary, &nodes)
}

fn stitch(
    boundary: BTreeSet<(Key, Key)>,
    nodes: &BTreeMap<Key, Vertex>,
) -> Result<Vec<Vec<Vertex>>> {
    let mut outgoing: BTreeMap<Key, BTreeSet<Key>> = BTreeMap::new();
    for (a, b) in boundary {
        outgoing.entry(a).or_default().insert(b);
    }
    let angle = |a, b| {
        let (x, y) = difference(nodes[&a], nodes[&b]);
        y.atan2(x)
    };
    let mut result = Vec::new();
    while let Some((&start, _)) = outgoing.first_key_value() {
        let mut contour = vec![nodes[&start]];
        let (mut previous, mut current) = (start, start);
        loop {
            let options = outgoing.get_mut(&current).ok_or_else(too_complex)?;
            let back = angle(previous, current);
            let turn = |end| (back - angle(end, current)).rem_euclid(std::f64::consts::TAU);
            let next = *options
                .iter()
                .min_by(|&&a, &&b| turn(a).total_cmp(&turn(b)))
                .ok_or_else(too_complex)?;
            options.remove(&next);
            if options.is_empty() {
                outgoing.remove(&current);
            }
            let p = nodes[&next];
            if let [.., first, middle] = contour.as_mut_slice()
                && {
                    let chord = difference(p, *first);
                    // Compare the perpendicular distance in pixels. An area
                    // threshold changes with segment length and can retain an
                    // extra vertex after a desktop-coordinate translation.
                    cross(chord, difference(*middle, *first)).abs()
                        <= ENDPOINT_EPSILON * chord.0.hypot(chord.1)
                }
            {
                *middle = p;
            } else {
                contour.push(p);
            }
            (previous, current) = (current, next);
            if current == start {
                break;
            }
        }
        if contour.len() > 3 {
            result.push(contour);
        }
    }
    Ok(result)
}

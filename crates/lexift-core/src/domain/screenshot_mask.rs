use super::{
    geometry::{Point, Rect},
    screenshot_combine::Mode,
    screenshot_outline::{Merge, Outline},
    screenshot_polygon::bounds,
    screenshot_windows::{clip_pixels, compose_in_bounds, intersection},
};
use crate::{Error, Result, ports::screen_capture::CapturedRegion};
use std::{
    collections::BTreeMap,
    ops::Deref,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) const FULL: u64 = u64::MAX;
const MAX_SPANS: usize = 262_144;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub bounds: Rect,
    pub samples: u64,
}

/// A sparse selection. Whole pixels use the existing rectangle representation;
/// only edge pixels need a mask of the 8×8 samples inside them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mask {
    parts: Arc<Vec<Rect>>,
    edges: Vec<Span>,
    coverage: Option<Arc<Coverage>>,
    outline: Option<Arc<Outline>>,
    frame: Option<Rect>,
}

/// Renderable coverage of the physical pixels, separate from the samples used
/// to resolve where two fractional edges overlap during selection edits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Coverage {
    parts: Arc<Vec<Rect>>,
    edges: Vec<(Rect, u8)>,
}

impl Coverage {
    pub(super) fn push(&mut self, y: i32, left: i32, right: i32, alpha: u8) -> Result<()> {
        self.push_rect(
            Rect {
                left,
                right,
                top: y,
                bottom: y + 1,
            },
            alpha,
        )
    }

    fn push_rect(&mut self, rect: Rect, alpha: u8) -> Result<()> {
        if alpha == 0 || rect.left >= rect.right {
            return Ok(());
        }
        let parts = Arc::make_mut(&mut self.parts);
        let adjacent = |last: &Rect| {
            last.top == rect.top && last.bottom == rect.bottom && last.right == rect.left
        };
        if let Some(last) = parts.last_mut().filter(|last| adjacent(last)) {
            last.right = rect.right;
        } else {
            parts.push(rect);
        }
        if alpha != 255 {
            if let Some((last, _)) = self
                .edges
                .last_mut()
                .filter(|(last, previous)| *previous == alpha && adjacent(last))
            {
                last.right = rect.right;
            } else {
                self.edges.push((rect, alpha));
            }
        }
        if parts.len() > MAX_SPANS || self.edges.len() > MAX_SPANS {
            return Err(Error::new("Polygon selection is too complex"));
        }
        Ok(())
    }
}

impl Deref for Mask {
    type Target = Vec<Rect>;

    fn deref(&self) -> &Self::Target {
        self.coverage
            .as_ref()
            .map_or(&self.parts, |coverage| &coverage.parts)
    }
}

impl From<Arc<Vec<Rect>>> for Mask {
    fn from(parts: Arc<Vec<Rect>>) -> Self {
        Self {
            parts,
            edges: Vec::new(),
            coverage: None,
            outline: None,
            frame: None,
        }
    }
}

impl From<Vec<Rect>> for Mask {
    fn from(parts: Vec<Rect>) -> Self {
        Arc::new(parts).into()
    }
}

impl Mask {
    /// The selection frame may include a fully transparent edge of a rounded path.
    pub fn bounds(&self) -> Option<Rect> {
        bounds(self).map(|covered| self.frame.unwrap_or(covered))
    }

    pub(super) fn with_frame(mut self, frame: Option<Rect>) -> Result<Self> {
        if let Some(frame) = frame {
            let width = i64::from(frame.right) - i64::from(frame.left);
            let height = i64::from(frame.bottom) - i64::from(frame.top);
            if width.checked_mul(height).is_none_or(|n| n > 40_000_000) {
                return Err(Error::new("Polygon selection is too large"));
            }
        }
        self.frame = frame;
        Ok(self)
    }

    /// Translate the confirmed stencil without resampling its coverage.
    pub(super) fn offset(&mut self, delta: Point) {
        self.frame = self.frame.map(|frame| frame.offset(delta));
        for part in Arc::make_mut(&mut self.parts) {
            *part = part.offset(delta);
        }
        for edge in &mut self.edges {
            edge.bounds = edge.bounds.offset(delta);
        }
        if let Some(coverage) = self.coverage.as_mut().map(Arc::make_mut) {
            for part in Arc::make_mut(&mut coverage.parts) {
                *part = part.offset(delta);
            }
            for (edge, _) in &mut coverage.edges {
                *edge = edge.offset(delta);
            }
        }
        if let Some(outline) = self.outline.as_mut().map(Arc::make_mut) {
            outline.offset(delta);
        }
    }

    /// Preserve contour coverage while translating desktop coordinates by whole pixels.
    pub fn translated(&self, delta: Point) -> Self {
        let mut result = self.clone();
        result.offset(delta);
        result
    }

    /// The original display contour, when the mask was drawn as a vector path.
    pub fn outline_edges(&self) -> Option<impl Iterator<Item = ((f64, f64), (f64, f64))> + '_> {
        self.outline.as_deref().map(Outline::display_edges)
    }

    pub(super) fn parts_arc(&self) -> Arc<Vec<Rect>> {
        self.coverage
            .as_ref()
            .map_or(&self.parts, |coverage| &coverage.parts)
            .clone()
    }

    pub(super) fn with_coverage(mut self, coverage: Coverage) -> Result<Self> {
        if let Some(b) = bounds(&coverage.parts) {
            let width = i64::from(b.right) - i64::from(b.left);
            let height = i64::from(b.bottom) - i64::from(b.top);
            if width.checked_mul(height).is_none_or(|n| n > 40_000_000) {
                return Err(Error::new("Polygon selection is too large"));
            }
        }
        self.coverage = Some(Arc::new(coverage));
        Ok(self)
    }

    pub(super) fn with_outline(mut self, outline: Outline) -> Self {
        self.outline = Some(Arc::new(outline));
        self
    }

    pub(super) fn from_spans(spans: Vec<Span>) -> Result<Self> {
        let mut parts: Vec<Rect> = Vec::new();
        let mut edges = Vec::new();
        for span in spans {
            let rect = span.bounds;
            if let Some(last) = parts.last_mut().filter(|last| {
                last.top == rect.top && last.bottom == rect.bottom && last.right == rect.left
            }) {
                last.right = rect.right;
            } else {
                parts.push(rect);
            }
            if span.samples != FULL {
                edges.push(span);
            }
        }
        if let Some(b) = bounds(&parts) {
            let width = i64::from(b.right) - i64::from(b.left);
            let height = i64::from(b.bottom) - i64::from(b.top);
            if width.checked_mul(height).is_none_or(|n| n > 40_000_000) {
                return Err(Error::new("Polygon selection is too large"));
            }
        }
        Ok(Self {
            parts: Arc::new(parts),
            edges,
            coverage: None,
            outline: None,
            frame: None,
        })
    }

    pub fn partial_coverage(&self) -> impl Iterator<Item = (Rect, u8)> + '_ {
        self.edges
            .iter()
            .filter(move |_| self.coverage.is_none())
            .map(|span| (span.bounds, sample_alpha(span.samples)))
            .chain(
                self.coverage
                    .iter()
                    .flat_map(|coverage| coverage.edges.iter().copied()),
            )
    }

    pub fn compose(
        &self,
        frames: &[CapturedRegion],
        cancelled: &AtomicBool,
    ) -> Result<CapturedRegion> {
        let mut image = self.compose_frozen_pixels(frames, cancelled)?;
        self.apply_edges(&mut image.pixels, image.bounds, cancelled)?;
        Ok(image)
    }

    /// Copy the covered source pixels before applying fractional edge alpha.
    /// Cursor compositing uses this so the resulting image is clipped once.
    pub fn compose_frozen_pixels(
        &self,
        frames: &[CapturedRegion],
        cancelled: &AtomicBool,
    ) -> Result<CapturedRegion> {
        let bounds = self
            .bounds()
            .ok_or_else(|| Error::new("Select a visible window"))?;
        compose_in_bounds(frames, self, bounds, cancelled)
    }

    pub fn clip(&self, pixels: &mut [u8], bounds: Rect, cancelled: &AtomicBool) -> Result<()> {
        clip_pixels(pixels, bounds, self, cancelled)?;
        self.apply_edges(pixels, bounds, cancelled)
    }

    fn apply_edges(&self, pixels: &mut [u8], bounds: Rect, cancelled: &AtomicBool) -> Result<()> {
        let stride = (i64::from(bounds.right) - i64::from(bounds.left)) as usize * 4;
        for (edge, alpha) in self.partial_coverage() {
            let Some(edge) = intersection(edge, bounds) else {
                continue;
            };
            for y in edge.top..edge.bottom {
                if cancelled.load(Ordering::Acquire) {
                    return Err(Error::new("Screenshot cancelled"));
                }
                let row = (y - bounds.top) as usize * stride;
                let left = row + (edge.left - bounds.left) as usize * 4;
                let right = row + (edge.right - bounds.left) as usize * 4;
                for channel in &mut pixels[left..right] {
                    *channel = ((u16::from(*channel) * u16::from(alpha) + 127) / 255) as u8;
                }
            }
        }
        Ok(())
    }

    pub(super) fn owned_bytes(&self) -> usize {
        self.parts.capacity() * std::mem::size_of::<Rect>()
            + self.edges.capacity() * std::mem::size_of::<Span>()
            + self.coverage.as_ref().map_or(0, |coverage| {
                coverage.parts.capacity() * std::mem::size_of::<Rect>()
                    + coverage.edges.capacity() * std::mem::size_of::<(Rect, u8)>()
            })
            + self
                .outline
                .as_ref()
                .map_or(0, |outline| outline.owned_bytes())
    }

    pub(super) fn combine(&self, edit: &Self, mode: Mode) -> Result<Self> {
        if self == edit {
            return Ok(match mode {
                Mode::Add => self.clone(),
                Mode::Remove => Self::default(),
            });
        }
        match self.outline.as_ref().zip(edit.outline.as_ref()) {
            Some((a, b)) => match a.combine(b, mode)? {
                Merge::Unchanged => Ok(self.clone()),
                Merge::Rebuilt(outline, coverage) => Ok(self
                    .combine_samples(edit, mode, false)?
                    .with_coverage(coverage)?
                    .with_outline(outline)),
            },
            None => self.combine_samples(edit, mode, true),
        }
    }

    fn combine_samples(&self, edit: &Self, mode: Mode, retain_coverage: bool) -> Result<Self> {
        let exact = retain_coverage && (self.coverage.is_some() || edit.coverage.is_some());
        if !exact && self.edges.is_empty() && edit.edges.is_empty() {
            return super::screenshot_combine::combine_masks(self, edit, mode).map(Self::from);
        }
        let mut events = Vec::new();
        for (source, mask) in [self, edit].into_iter().enumerate() {
            let spans = mask
                .parts
                .iter()
                .map(|&rect| (rect, FULL))
                .chain(mask.edges.iter().map(|span| (span.bounds, !span.samples)));
            for (rect, samples) in spans {
                events.push((rect.top, rect.left, rect.right, source, samples, 0u8));
                events.push((rect.bottom, rect.left, rect.right, source, samples, 0u8));
            }
            if exact && let Some(coverage) = &mask.coverage {
                let rects = coverage
                    .parts
                    .iter()
                    .map(|&rect| (rect, 255))
                    .chain(coverage.edges.iter().map(|&(rect, alpha)| (rect, !alpha)));
                for (rect, alpha) in rects {
                    events.push((rect.top, rect.left, rect.right, source, 0, alpha));
                    events.push((rect.bottom, rect.left, rect.right, source, 0, alpha));
                }
            }
        }
        events.sort_unstable_by_key(|e| e.0);
        let mut active = BTreeMap::<(i32, usize), (u64, u8)>::new();
        let mut groups = events.chunk_by(|a, b| a.0 == b.0).peekable();
        let mut spans = Vec::new();
        let mut coverage = Coverage::default();
        let mut work = 0;
        while let Some(group) = groups.next() {
            for &(_, left, right, source, samples, alpha) in group {
                for x in [left, right] {
                    let key = (x, source);
                    let changed = active.entry(key).or_default();
                    changed.0 ^= samples;
                    changed.1 ^= alpha;
                    if *changed == (0, 0) {
                        active.remove(&key);
                    }
                }
            }
            let Some(next) = groups.peek() else { break };
            work += active.len();
            if work > 4_194_304 {
                return Err(Error::new("Selection is too complex"));
            }
            let mut samples = [0, 0];
            let mut alpha = [0, 0];
            let mut previous = None;
            for (&(x, source), &(toggle, change_alpha)) in &active {
                let inside = match mode {
                    Mode::Add => samples[0] | samples[1],
                    Mode::Remove => samples[0] & !samples[1],
                };
                if let Some(left) = previous.filter(|&left| left < x) {
                    let rect = Rect {
                        left,
                        right: x,
                        top: group[0].0,
                        bottom: next[0].0,
                    };
                    if inside != 0 {
                        push_span(&mut spans, rect, inside)?;
                    }
                    if exact {
                        let a = self
                            .coverage
                            .as_ref()
                            .map_or_else(|| sample_alpha(samples[0]), |_| alpha[0]);
                        let b = edit
                            .coverage
                            .as_ref()
                            .map_or_else(|| sample_alpha(samples[1]), |_| alpha[1]);
                        let result = match (mode, a, b) {
                            (Mode::Add, 0, b) | (Mode::Add, b, 0) => b,
                            (Mode::Add, 255, _) | (Mode::Add, _, 255) => 255,
                            (Mode::Remove, a, 0) => a,
                            (Mode::Remove, 0, _) | (Mode::Remove, _, 255) => 0,
                            (Mode::Remove, 255, b) => 255 - b,
                            // Two partial edges need positional intersection information.
                            _ => sample_alpha(inside),
                        };
                        coverage.push_rect(rect, result)?;
                    }
                }
                samples[source] ^= toggle;
                alpha[source] ^= change_alpha;
                previous = Some(x);
            }
        }
        let mask = Self::from_spans(spans)?;
        if exact {
            mask.with_coverage(coverage)
        } else {
            Ok(mask)
        }
    }
}

fn sample_alpha(samples: u64) -> u8 {
    ((samples.count_ones() * 255 + 32) / 64) as u8
}

pub(super) fn push_span(spans: &mut Vec<Span>, bounds: Rect, samples: u64) -> Result<()> {
    if let Some(last) = spans.last_mut().filter(|s| {
        s.samples == samples
            && s.bounds.top == bounds.top
            && s.bounds.bottom == bounds.bottom
            && s.bounds.right == bounds.left
    }) {
        last.bounds.right = bounds.right;
    } else if spans.len() == MAX_SPANS {
        return Err(Error::new("Polygon selection is too complex"));
    } else {
        spans.push(Span { bounds, samples });
    }
    Ok(())
}

use super::{
    geometry::{Point, Rect},
    screenshot_combine::{Mode, combine_masks},
    window_candidate::WindowCandidate,
};
use crate::{Error, Result, ports::screen_capture::CapturedRegion};

/// Frozen front-to-back layer. Uncertain layers occlude but cannot supply pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub candidate: WindowCandidate,
    pub coverage: Vec<Rect>,
    pub selectable: bool,
}

pub(super) fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let r = Rect {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    (r.left < r.right && r.top < r.bottom).then_some(r)
}

pub(super) fn subtract(a: Rect, b: Rect, out: &mut Vec<Rect>) {
    let Some(i) = intersection(a, b) else {
        out.push(a);
        return;
    };
    for r in [
        Rect { bottom: i.top, ..a },
        Rect { top: i.bottom, ..a },
        Rect {
            top: i.top,
            bottom: i.bottom,
            right: i.left,
            ..a
        },
        Rect {
            top: i.top,
            bottom: i.bottom,
            left: i.right,
            ..a
        },
    ] {
        if r.left < r.right && r.top < r.bottom {
            out.push(r);
        }
    }
}

/// Compare selectable windows and the layers that can occlude them.
pub fn stable(before: &[Layer], after: &[Layer]) -> bool {
    if before == after {
        return true;
    }
    // An animated taskbar or tooltip outside the selectable windows cannot
    // change pixel ownership. Keep it in the original snapshot for hit testing.
    fn relevant(layers: &[Layer]) -> Vec<&Layer> {
        layers
            .iter()
            .enumerate()
            .filter_map(|(index, layer)| {
                (layer.selectable
                    || layers[index + 1..].iter().any(|behind| {
                        behind.selectable
                            && intersection(layer.candidate.bounds, behind.candidate.bounds)
                                .is_some()
                    }))
                .then_some(layer)
            })
            .collect()
    }
    let before = relevant(before);
    let after = relevant(after);
    if before.len() != after.len() {
        return false;
    }
    let mut ranks = Vec::with_capacity(before.len());
    for layer in &before {
        let Some(rank) = after.iter().position(|current| {
            current.candidate.window == layer.candidate.window
                && current.candidate.process_id == layer.candidate.process_id
                && current.candidate.bounds == layer.candidate.bounds
                && current.selectable == layer.selectable
                && current.coverage == layer.coverage
        }) else {
            return false;
        };
        ranks.push(rank);
    }
    before.iter().enumerate().all(|(i, a)| {
        before[..i].iter().enumerate().all(|(j, b)| {
            ranks[j] < ranks[i] || intersection(a.candidate.bounds, b.candidate.bounds).is_none()
        })
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub layers: Vec<Layer>,
    pub selected: Vec<u32>,
    pub mask: Vec<Rect>,
    pub adjustment: Option<Mode>,
}

/// The physical target of an output shortcut while an adjustment is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftOutput {
    Window(usize),
    Rectangle(Rect),
}

/// Captures the side or corner chosen by a press outside a confirmed window mask.
#[derive(Clone, Copy)]
pub struct OutsideDrag {
    original: Rect,
    pressed: Point,
    desktop: Rect,
    rectangular: bool,
}

impl OutsideDrag {
    /// A shaped selection stays visible while dragging. On release it returns to its bounds.
    pub fn preview(self, point: Point) -> Option<Rect> {
        self.rectangular.then(|| {
            fn axis(min: i32, max: i32, pressed: i32, current: i32) -> (i32, i32) {
                let fixed = if pressed < min {
                    max
                } else if pressed >= max {
                    min
                } else {
                    return (min, max);
                };
                if current < fixed {
                    (current, fixed)
                } else {
                    (fixed, current.saturating_add(1))
                }
            }
            let x = point.x.clamp(self.desktop.left, self.desktop.right - 1);
            let y = point.y.clamp(self.desktop.top, self.desktop.bottom - 1);
            let (left, right) = axis(self.original.left, self.original.right, self.pressed.x, x);
            let (top, bottom) = axis(self.original.top, self.original.bottom, self.pressed.y, y);
            Rect {
                left,
                top,
                right,
                bottom,
            }
        })
    }
}

impl Selection {
    pub fn begin_outside_drag(&self, pressed: Point, layout: &[Rect]) -> Option<OutsideDrag> {
        use super::screenshot_polygon::bounds;
        let original = bounds(&self.mask)?;
        if self.adjustment.is_some() || original.contains(pressed) {
            return None;
        }
        Some(OutsideDrag {
            original,
            pressed,
            desktop: bounds(layout)?,
            rectangular: self.covers_rectangle(original, layout, Point { x: 0, y: 0 }),
        })
    }

    /// Test physical coverage after a pending move without splitting or copying the mask.
    pub(super) fn covers_rectangle(&self, rect: Rect, layout: &[Rect], offset: Point) -> bool {
        fn area(rect: Rect) -> u64 {
            (i64::from(rect.right) - i64::from(rect.left)) as u64
                * (i64::from(rect.bottom) - i64::from(rect.top)) as u64
        }
        // Check each display separately so gaps do not count as holes.
        layout.iter().all(|&display| {
            let expected = intersection(display, rect).map_or(0, area);
            let actual: u64 = self
                .mask
                .iter()
                .filter_map(|part| intersection(display, part.offset(offset)))
                .map(area)
                .sum();
            actual == expected
        })
    }

    pub(super) fn nudge_rectangle(
        &mut self,
        rect: Rect,
        action: super::region_selection::RegionNudge,
        layout: &[Rect],
    ) -> Result<()> {
        let Some(desktop) = super::screenshot_polygon::bounds(layout) else {
            return Ok(());
        };
        if !self.covers_rectangle(rect, layout, Point { x: 0, y: 0 }) {
            return Ok(());
        }
        if let Some(next) = action.resize_edges(rect, desktop)
            && next != rect
        {
            self.replace_with_rectangle(next, layout)?;
        }
        Ok(())
    }

    pub fn finish_outside_drag(
        &mut self,
        from: Rect,
        pressed: Point,
        released: Point,
        layout: &[Rect],
        preserve_shape: bool,
    ) -> Result<bool> {
        let Some(drag) = self
            .begin_outside_drag(pressed, layout)
            .filter(|drag| drag.original == from)
        else {
            return Ok(false);
        };
        if let Some(rect) = drag.preview(released) {
            self.replace_with_rectangle(rect, layout)
        } else if preserve_shape {
            // A save during the gesture uses the visible mask. Mouse-up restores its box.
            Ok(true)
        } else {
            self.replace_with_rectangle(from, layout)
        }
    }

    pub(super) fn replace_with_rectangle(&mut self, rect: Rect, layout: &[Rect]) -> Result<bool> {
        let portions: Vec<_> = layout
            .iter()
            .filter_map(|&display| intersection(rect, display))
            .collect();
        let mask = combine_masks(&[], &portions, Mode::Add)?;
        if mask.is_empty() {
            return Ok(false);
        }
        self.mask = mask;
        self.selected.clear();
        Ok(true)
    }

    /// The first frozen layer owning this pixel, if it can be selected.
    pub fn candidate_at(&self, point: Point) -> Option<(usize, &Layer)> {
        self.layers
            .iter()
            .enumerate()
            .find(|(_, layer)| {
                layer.coverage.iter().any(|r| {
                    r.left <= point.x && point.x < r.right && r.top <= point.y && point.y < r.bottom
                })
            })
            .filter(|(_, layer)| layer.selectable)
    }

    pub fn pick(&mut self, point: Point, layout: &[Rect]) -> Result<()> {
        if self.mask.is_empty() || self.adjustment.is_some() {
            self.toggle(point, layout)?;
        }
        Ok(())
    }

    /// A drag selects physical pixels, whether it starts a selection or adjusts one.
    pub fn preview_rect(&self, rect: Rect, layout: &[Rect]) -> Result<Option<Vec<Rect>>> {
        let Some(mode) = self
            .adjustment
            .or_else(|| self.mask.is_empty().then_some(Mode::Add))
        else {
            return Ok(None);
        };
        let portions: Vec<_> = layout
            .iter()
            .filter_map(|&display| intersection(rect, display))
            .collect();
        combine_masks(&self.mask, &portions, mode).map(Some)
    }

    pub fn adjust_rect(&mut self, rect: Rect, layout: &[Rect]) -> Result<()> {
        if let Some(mask) = self.preview_rect(rect, layout)? {
            self.mask = mask;
            self.adjustment = None;
        }
        Ok(())
    }

    pub fn toggle(&mut self, point: Point, layout: &[Rect]) -> Result<()> {
        let pixel = Rect {
            left: point.x,
            top: point.y,
            right: point.x.saturating_add(1),
            bottom: point.y.saturating_add(1),
        };
        if !layout.iter().any(|r| intersection(*r, pixel).is_some()) {
            return Ok(());
        }
        let Some((index, layer)) = self.candidate_at(point) else {
            return Ok(());
        };
        let order = layer.candidate.order;
        let mode = self.adjustment.unwrap_or_else(|| {
            if self.selected.contains(&order) && !self.mask.is_empty() {
                Mode::Remove
            } else {
                Mode::Add
            }
        });
        self.mask = self.combine_window(index, mode, layout)?;
        match mode {
            Mode::Add if !self.selected.contains(&order) => self.selected.push(order),
            Mode::Remove => self.selected.retain(|&value| value != order),
            Mode::Add => {}
        }
        self.adjustment = None;
        Ok(())
    }

    /// Highlight the current candidate using the same ownership mask as a click.
    pub fn preview_window(&self, index: usize, layout: &[Rect]) -> Result<Option<Vec<Rect>>> {
        let Some(mode) = self
            .adjustment
            .or_else(|| self.mask.is_empty().then_some(Mode::Add))
        else {
            return Ok(None);
        };
        if !self.layers.get(index).is_some_and(|layer| layer.selectable) {
            return Ok(None);
        }
        self.combine_window(index, mode, layout).map(Some)
    }

    /// Output the adjustment target by itself, regardless of the selected add/remove mode.
    pub(super) fn output_target(&self, target: DraftOutput, layout: &[Rect]) -> Result<Vec<Rect>> {
        match target {
            DraftOutput::Window(index) if self.layers.get(index).is_some_and(|w| w.selectable) => {
                self.visible_window(index, layout)
            }
            DraftOutput::Window(_) => Ok(Vec::new()),
            DraftOutput::Rectangle(rect) => Ok(layout
                .iter()
                .filter_map(|&display| intersection(rect, display))
                .collect()),
        }
    }

    fn combine_window(&self, index: usize, mode: Mode, layout: &[Rect]) -> Result<Vec<Rect>> {
        combine_masks(&self.mask, &self.visible_window(index, layout)?, mode)
    }

    fn visible_window(&self, index: usize, layout: &[Rect]) -> Result<Vec<Rect>> {
        let mut window = Vec::new();
        for &r in &self.layers[index].coverage {
            let mut visible: Vec<_> = layout.iter().filter_map(|&b| intersection(r, b)).collect();
            for front in &self.layers[..index] {
                for &b in &front.coverage {
                    let mut rest = Vec::new();
                    for part in visible {
                        subtract(part, b, &mut rest);
                    }
                    if rest.len() > 16384 {
                        return Err(Error::new("Window selection is too complex"));
                    }
                    visible = rest;
                }
            }
            window.extend(visible);
            if window.len() > 16384 {
                return Err(Error::new("Window selection is too complex"));
            }
        }
        Ok(window)
    }
}

/// Clear unselected pixels in a source-coordinate raster, without copying its backing buffer.
pub fn clip_pixels(
    pixels: &mut [u8],
    bounds: Rect,
    mask: &[Rect],
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<()> {
    use std::sync::atomic::Ordering;
    let stride = usize::try_from(i64::from(bounds.right) - i64::from(bounds.left))
        .ok()
        .and_then(|width| width.checked_mul(4))
        .filter(|&n| n != 0)
        .ok_or_else(|| Error::new("Invalid masked image"))?;
    if !pixels.len().is_multiple_of(stride)
        || i64::try_from(pixels.len() / stride).ok()
            != Some(i64::from(bounds.bottom) - i64::from(bounds.top))
    {
        return Err(Error::new("Invalid masked image"));
    }
    let mut pending: Vec<_> = mask
        .iter()
        .filter_map(|&part| intersection(bounds, part))
        .collect();
    pending.sort_unstable_by_key(|part| part.top);
    let mut pending = pending.into_iter().peekable();
    let mut active: Vec<Rect> = Vec::new();
    for (y, row) in (bounds.top..bounds.bottom).zip(pixels.chunks_exact_mut(stride)) {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::new("Annotation export cancelled"));
        }
        active.retain(|part| part.bottom > y);
        while pending.peek().is_some_and(|part| part.top == y) {
            let part = pending.next().unwrap();
            let at = active.partition_point(|old| old.left < part.left);
            active.insert(at, part);
        }
        let mut left = 0;
        for part in &active {
            let start = (i64::from(part.left) - i64::from(bounds.left)) as usize * 4;
            let end = (i64::from(part.right) - i64::from(bounds.left)) as usize * 4;
            if start > left {
                row[left..start].fill(0);
            }
            left = left.max(end);
        }
        row[left..].fill(0);
    }
    Ok(())
}

pub fn compose(frames: &[CapturedRegion], mask: &[Rect]) -> Result<CapturedRegion> {
    compose_cancellable(frames, mask, &Default::default())
}

/// Compose only confirmed pixels, polling cancellation at row boundaries.
pub fn compose_cancellable(
    frames: &[CapturedRegion],
    mask: &[Rect],
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<CapturedRegion> {
    let bounds = mask
        .iter()
        .copied()
        .reduce(|a, b| Rect {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        })
        .ok_or_else(|| Error::new("Select a visible window"))?;
    compose_in_bounds(frames, mask, bounds, cancelled)
}

pub(super) fn compose_in_bounds(
    frames: &[CapturedRegion],
    mask: &[Rect],
    bounds: Rect,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<CapturedRegion> {
    let width = i64::from(bounds.right) - i64::from(bounds.left);
    let height = i64::from(bounds.bottom) - i64::from(bounds.top);
    let size = width
        .checked_mul(height)
        .filter(|&n| n > 0 && n <= 40_000_000)
        .ok_or_else(|| Error::new("Window selection is too large"))? as usize
        * 4;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(size)
        .map_err(|_| Error::new("Window selection is too large"))?;
    pixels.resize(size, 0);
    for frame in frames {
        let fw = (frame.bounds.right - frame.bounds.left) as usize;
        let fh = (frame.bounds.bottom - frame.bounds.top) as usize;
        if fw.checked_mul(fh).and_then(|n| n.checked_mul(4)) != Some(frame.pixels.len()) {
            return Err(Error::new("Invalid frozen image"));
        }
        for part in mask.iter().filter_map(|&r| intersection(r, frame.bounds)) {
            for y in part.top..part.bottom {
                if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                    return Err(Error::new("Screenshot cancelled"));
                }
                let src = ((y - frame.bounds.top) as usize * fw
                    + (part.left - frame.bounds.left) as usize)
                    * 4;
                let dst = ((y - bounds.top) as usize * width as usize
                    + (part.left - bounds.left) as usize)
                    * 4;
                let len = (part.right - part.left) as usize * 4;
                pixels[dst..dst + len].copy_from_slice(&frame.pixels[src..src + len]);
            }
        }
    }
    Ok(CapturedRegion { bounds, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::magnifier::WindowToken;

    fn span(left: i32, right: i32) -> Rect {
        Rect {
            left,
            right,
            top: 0,
            bottom: 1,
        }
    }

    fn layer(order: u32, left: i32, right: i32, selectable: bool) -> Layer {
        Layer {
            candidate: WindowCandidate {
                window: WindowToken(order as _),
                process_id: 1,
                bounds: span(left, right),
                order,
            },
            coverage: vec![span(left, right)],
            selectable,
        }
    }

    #[test]
    fn annotation_clip_matches_frozen_composite_for_holes_and_negative_origin() {
        let bounds = Rect {
            left: -3,
            top: -2,
            right: 3,
            bottom: 2,
        };
        let original = CapturedRegion {
            bounds,
            pixels: [9, 27, 81, 255].repeat(24),
        };
        let mask = [
            Rect {
                right: -1,
                ..bounds
            },
            Rect { left: 1, ..bounds },
            Rect {
                bottom: -1,
                ..bounds
            },
            Rect { top: 1, ..bounds },
        ];
        let expected = compose(std::slice::from_ref(&original), &mask).unwrap();
        let mut actual = original;
        clip_pixels(&mut actual.pixels, bounds, &mask, &Default::default()).unwrap();
        assert_eq!(actual, expected);
        assert!(actual.pixels.as_chunks::<4>().0.contains(&[0; 4]));
    }

    #[test]
    fn visible_layers_share_preview_and_output_mask_across_desktop_gap() {
        let mut selection = Selection {
            layers: vec![
                layer(1, -2, -1, false),
                layer(2, -1, 2, true),
                layer(3, -4, 5, true),
            ],
            ..Default::default()
        };
        let layout = [span(-4, 0), span(1, 5)];
        let frames = layout.map(|bounds| CapturedRegion {
            bounds,
            pixels: (bounds.left..bounds.right)
                .flat_map(|x| [(x + 10) as u8, 25, 73, 255])
                .collect(),
        });
        selection.toggle(Point { x: -2, y: 0 }, &layout).unwrap();
        assert!(selection.selected.is_empty());
        selection.toggle(Point { x: -3, y: 0 }, &layout).unwrap();
        assert_eq!(selection.mask, [span(-4, -2), span(2, 5)]);
        selection.toggle(Point { x: 1, y: 0 }, &layout).unwrap();
        let image = compose(&frames, &selection.mask).unwrap();
        assert_eq!(image.bounds, span(-4, 5));
        let expected: Vec<_> = (-4..5)
            .flat_map(|x| {
                if matches!(x, -2 | 0) {
                    [0; 4]
                } else {
                    [(x + 10) as u8, 25, 73, 255]
                }
            })
            .collect();
        assert_eq!(image.pixels, expected);
    }

    #[test]
    fn initial_drag_keeps_desktop_inside_display_and_skips_only_display_gaps() {
        let layout = [span(-4, 1), span(3, 10)];
        let mut selection = Selection {
            layers: vec![layer(0, -4, -1, true), layer(1, 6, 10, true)],
            ..Default::default()
        };
        let drag = span(-2, 8);
        let expected = vec![span(-2, 1), span(3, 8)];
        assert_eq!(
            selection.preview_rect(drag, &layout).unwrap(),
            Some(expected.clone())
        );
        assert!(selection.mask.is_empty());
        selection.adjust_rect(drag, &layout).unwrap();
        assert_eq!(selection.mask, expected);
        assert!(selection.selected.is_empty());
        selection.adjust_rect(span(5, 10), &layout).unwrap();
        assert_eq!(selection.mask, expected);
        selection.adjustment = Some(Mode::Remove);
        let preview = selection
            .preview_rect(span(-1, 5), &layout)
            .unwrap()
            .unwrap();
        assert_eq!(preview, [span(-2, -1), span(5, 8)]);
        assert_eq!(selection.mask, expected);
    }

    #[test]
    fn choosing_windows_and_rectangles_consumes_only_explicit_adjustments() {
        let mut selection = Selection {
            layers: vec![layer(0, 0, 3, true), layer(1, 5, 8, true)],
            ..Default::default()
        };
        let layout = [span(0, 8)];
        let pick = |x| Point { x, y: 0 };
        assert_eq!(
            selection.preview_window(0, &layout).unwrap(),
            Some(vec![span(0, 3)])
        );
        assert!(selection.mask.is_empty());
        selection.pick(pick(0), &layout).unwrap();
        selection.pick(pick(5), &layout).unwrap();
        assert_eq!(selection.mask, [span(0, 3)]);
        selection.adjustment = Some(Mode::Add);
        assert_eq!(
            selection.preview_window(1, &layout).unwrap(),
            Some(vec![span(0, 3), span(5, 8)])
        );
        assert_eq!(selection.mask, [span(0, 3)]);
        selection.pick(pick(5), &layout).unwrap();
        assert_eq!(selection.mask, [span(0, 3), span(5, 8)]);
        assert_eq!(selection.adjustment, None);
        selection.adjustment = Some(Mode::Remove);
        selection.adjust_rect(span(2, 6), &layout).unwrap();
        assert_eq!(selection.mask, [span(0, 2), span(6, 8)]);
        selection.adjustment = Some(Mode::Remove);
        selection.pick(pick(7), &layout).unwrap();
        assert_eq!(selection.mask, [span(0, 2)]);
    }

    #[test]
    fn cancelled_save_preserves_selection_and_stale_success_cannot_close_retry() {
        use crate::{
            AppEvent, AppState,
            domain::screenshot::{ScreenshotEvent, ScreenshotPhase},
            ports::annotation_save::SaveOutcome,
        };
        let mut state = AppState::default();
        state.screenshot.session = 1;
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.layout = vec![span(0, 8)];
        state.screenshot.windows = Some(Selection {
            layers: vec![layer(0, 1, 7, true)],
            ..Default::default()
        });
        let run = |s: &mut AppState, e| s.reduce(AppEvent::Screenshot(e));
        run(
            &mut state,
            ScreenshotEvent::ToggleWindow(1, Point { x: 3, y: 0 }),
        );
        let last = state.screenshot.last_region.clone();
        assert_eq!(
            run(
                &mut state,
                ScreenshotEvent::OutputMask(
                    1,
                    crate::domain::screenshot::MaskTarget::Save {
                        owner: None,
                        title: String::new()
                    }
                )
            )
            .len(),
            1
        );
        assert!(
            run(
                &mut state,
                ScreenshotEvent::OutputMask(
                    1,
                    crate::domain::screenshot::MaskTarget::Save {
                        owner: None,
                        title: String::new()
                    }
                )
            )
            .is_empty()
        );
        run(
            &mut state,
            ScreenshotEvent::MaskedOutputFinished(1, 1, Ok(SaveOutcome::Cancelled)),
        );
        assert_eq!(
            state.screenshot.windows.as_ref().unwrap().mask,
            [span(1, 7)]
        );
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
        run(
            &mut state,
            ScreenshotEvent::MaskedOutputFinished(1, 2, Ok(SaveOutcome::Saved)),
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert_eq!(state.screenshot.last_region, last);
    }

    #[test]
    fn only_disjoint_reordering_preserves_frozen_visibility() {
        let a = layer(1, 0, 4, true);
        let b = layer(2, 5, 8, true);
        let overlap = layer(3, 3, 7, false);
        assert!(stable(&[a.clone(), b.clone()], &[b, a.clone()]));
        assert!(!stable(&[a.clone(), overlap.clone()], &[overlap, a]));
    }

    #[test]
    fn unrelated_occluder_motion_does_not_disable_window_mode() {
        let window = layer(1, 0, 4, true);
        let before = [layer(2, 5, 8, false), window.clone()];
        assert!(stable(&before, &[layer(2, 6, 9, false), window.clone()]));
        assert!(stable(&before, std::slice::from_ref(&window)));
        assert!(!stable(&before, &[layer(2, 3, 8, false), window.clone()]));
        assert!(!stable(
            &before,
            &[layer(2, 5, 8, false), layer(1, 1, 4, true)]
        ));
    }

    #[test]
    fn rejects_empty_or_excessive_output_before_allocating() {
        assert!(compose(&[], &[]).is_err());
        assert!(
            compose(
                &[],
                &[Rect {
                    bottom: 40_000,
                    ..span(0, 40_000)
                }]
            )
            .is_err()
        );
    }
}

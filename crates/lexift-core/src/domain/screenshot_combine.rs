use super::{
    geometry::Rect,
    screenshot_polygon::bounds,
    screenshot_windows::{intersection, subtract},
};
use crate::{Error, Result};
use std::sync::Arc;

const MAX_PARTS: usize = 4096;
const MAX_UNDO: usize = 64;

/// Combine scanline masks without comparing every source rectangle to every target rectangle.
pub(super) fn combine_masks(base: &[Rect], edit: &[Rect], mode: Mode) -> Result<Vec<Rect>> {
    use std::collections::BTreeMap;
    let mut events = Vec::new();
    for (source, mask) in [base, edit].into_iter().enumerate() {
        for &r in mask {
            if r.left < r.right && r.top < r.bottom {
                events.push((r.top, source, r.left, r.right, 1i32));
                events.push((r.bottom, source, r.left, r.right, -1i32));
            }
        }
    }
    events.sort_unstable_by_key(|e| e.0);
    let mut active = BTreeMap::<(i32, usize), i32>::new();
    let mut rows = events.chunk_by(|a, b| a.0 == b.0).peekable();
    let mut result = Vec::new();
    let mut work = 0usize;
    let mut previous_start = 0;
    while let Some(group) = rows.next() {
        let y = group[0].0;
        for &(_, source, left, right, delta) in group {
            for (x, change) in [(left, delta), (right, -delta)] {
                let entry = active.entry((x, source)).or_default();
                *entry += change;
                if *entry == 0 {
                    active.remove(&(x, source));
                }
            }
        }
        let Some(next) = rows.peek() else { break };
        let bottom = next[0].0;
        work += active.len();
        if work > 4_194_304 {
            return Err(Error::new("Selection is too complex"));
        }
        let mut counts = [0, 0];
        let mut start = None;
        let mut edges = active.iter().peekable();
        let mut spans = Vec::new();
        while let Some((&(x, source), &delta)) = edges.next() {
            counts[source] += delta;
            if edges.peek().is_some_and(|(key, _)| key.0 == x) {
                continue;
            }
            let inside = match mode {
                Mode::Add => counts[0] > 0 || counts[1] > 0,
                Mode::Remove => counts[0] > 0 && counts[1] == 0,
            };
            match (start, inside) {
                (None, true) => start = Some(x),
                (Some(left), false) => {
                    spans.push(Rect {
                        left,
                        right: x,
                        top: y,
                        bottom,
                    });
                    start = None;
                }
                _ => {}
            }
        }
        let previous: &mut [Rect] = &mut result[previous_start..];
        if previous.len() == spans.len()
            && previous
                .iter()
                .zip(&spans)
                .all(|(a, b)| a.bottom == b.top && a.left == b.left && a.right == b.right)
        {
            for piece in previous {
                piece.bottom = bottom;
            }
        } else {
            previous_start = result.len();
            result.extend(spans);
        }
        if result.len() > 262_144 {
            return Err(Error::new("Selection is too complex"));
        }
    }
    if let Some(b) = bounds(&result) {
        let width = i64::from(b.right) - i64::from(b.left);
        let height = i64::from(b.bottom) - i64::from(b.top);
        if width.checked_mul(height).is_none_or(|n| n > 40_000_000) {
            return Err(Error::new("Polygon selection is too large"));
        }
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Add,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Mode(Mode),
    Apply(Rect),
    Undo,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub mode: Mode,
    pub mask: Arc<Vec<Rect>>,
    undo: Vec<Arc<Vec<Rect>>>,
}

impl Selection {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn edit(&mut self, edit: Edit, displays: &[Rect]) -> Result<()> {
        match edit {
            Edit::Mode(mode) => self.mode = mode,
            Edit::Undo => {
                if let Some(mask) = self.undo.pop() {
                    self.mask = mask;
                }
            }
            Edit::Apply(rect) => self.apply(rect, displays)?,
        }
        Ok(())
    }

    fn apply(&mut self, rect: Rect, displays: &[Rect]) -> Result<()> {
        let mut next = Vec::new();
        match self.mode {
            Mode::Add => {
                next.extend_from_slice(&self.mask);
                for part in displays
                    .iter()
                    .filter_map(|&display| intersection(rect, display))
                {
                    let mut pending = vec![part];
                    for &covered in &next {
                        let mut rest = Vec::new();
                        for piece in pending {
                            subtract(piece, covered, &mut rest);
                        }
                        check_parts(next.len() + rest.len())?;
                        pending = rest;
                        if pending.is_empty() {
                            break;
                        }
                    }
                    next.extend(pending);
                    check_parts(next.len())?;
                }
            }
            Mode::Remove => {
                if rect.left >= rect.right || rect.top >= rect.bottom {
                    return Ok(());
                }
                for &part in self.mask.iter() {
                    subtract(part, rect, &mut next);
                    check_parts(next.len())?;
                }
            }
        }
        if next == *self.mask {
            return Ok(());
        }
        if let Some(b) = bounds(&next) {
            let w = i64::from(b.right) - i64::from(b.left);
            let h = i64::from(b.bottom) - i64::from(b.top);
            if w.checked_mul(h).is_none_or(|n| n > 40_000_000) {
                return Err(Error::new("Polygon selection is too large"));
            }
        }
        if self.undo.len() == MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo
            .push(std::mem::replace(&mut self.mask, Arc::new(next)));
        Ok(())
    }
}

fn check_parts(parts: usize) -> Result<()> {
    if parts > MAX_PARTS {
        Err(Error::new("Selection is too complex"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::screen_capture::CapturedRegion;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn ordered_edits_keep_gaps_and_holes_transparent() {
        let displays = [rect(-3, 0, 0, 4), rect(1, 0, 5, 4)];
        let mut selection = Selection::default();
        for b in [rect(-3, 0, 3, 4), rect(2, 0, 5, 4), rect(2, 0, 5, 4)] {
            selection.edit(Edit::Apply(b), &displays).unwrap();
        }
        assert_eq!(selection.undo.len(), 2);
        selection.edit(Edit::Mode(Mode::Remove), &displays).unwrap();
        selection
            .edit(Edit::Apply(rect(-1, 1, 3, 3)), &displays)
            .unwrap();
        selection
            .edit(Edit::Apply(rect(0, 0, 0, 3)), &displays)
            .unwrap();
        assert_eq!(selection.undo.len(), 3);
        let frames = displays.map(|bounds| CapturedRegion {
            bounds,
            pixels: (0..4)
                .flat_map(|y| {
                    (bounds.left..bounds.right).flat_map(move |x| [(x + 10) as u8, y, 90, 255])
                })
                .collect(),
        });
        let image = super::super::screenshot_windows::compose(&frames, &selection.mask).unwrap();
        let expected: Vec<_> = (0..4)
            .flat_map(|y| {
                (-3..5).flat_map(move |x| {
                    if x == 0 || ((1..3).contains(&y) && (-1..3).contains(&x)) {
                        [0; 4]
                    } else {
                        [(x + 10) as u8, y, 90, 255]
                    }
                })
            })
            .collect();
        assert_eq!(image.bounds, rect(-3, 0, 5, 4));
        assert_eq!(image.pixels, expected);
        let cut = selection.mask.clone();
        selection.edit(Edit::Mode(Mode::Add), &displays).unwrap();
        selection
            .edit(Edit::Apply(rect(-1, 1, 3, 3)), &displays)
            .unwrap();
        assert_ne!(selection.mask, cut);
        selection.edit(Edit::Undo, &displays).unwrap();
        assert_eq!(selection.mask, cut);
        selection.edit(Edit::Mode(Mode::Remove), &displays).unwrap();
        selection
            .edit(Edit::Apply(rect(-3, 0, 5, 4)), &displays)
            .unwrap();
        assert!(selection.mask.is_empty());
        selection.edit(Edit::Undo, &displays).unwrap();
        assert_eq!(selection.mask, cut);
    }

    #[test]
    fn oversized_addition_does_not_change_mask_or_history() {
        let display = [rect(0, 0, 10000, 10000)];
        let mut selection = Selection::default();
        selection
            .edit(Edit::Apply(rect(0, 0, 1, 1)), &display)
            .unwrap();
        let prior = selection.clone();
        assert!(selection.edit(Edit::Apply(display[0]), &display).is_err());
        assert_eq!(selection, prior);
    }
}

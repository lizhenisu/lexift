//! Locale-neutral, reversible geometry draft shared by the new and existing
//! capture flows. Ratio arithmetic always uses the original reduced fraction.
use lexift_capture::{AspectRatio, CustomCapture, CustomPreferences, Point, SizeAxis};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Applied {
    pub data: CustomPreferences,
    pub ratio: Option<AspectRatio>,
    pub axis: SizeAxis,
}

#[derive(Clone)]
pub(super) struct Draft {
    baseline: CustomPreferences,
    pub(super) fields: [String; 4],
    pub(super) fixed_size: bool,
    pub(super) fixed_position: bool,
    pub(super) delay: u32,
    pub(super) ratio: Option<AspectRatio>,
    axis: SizeAxis,
}
fn unsigned(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|v| *v > 0)
}
fn signed(s: &str) -> Option<i32> {
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}
impl Draft {
    pub(super) fn new(data: CustomPreferences, ratio: Option<AspectRatio>) -> Self {
        let (w, h) = data.size;
        let values = [
            w.to_string(),
            h.to_string(),
            data.position.x.to_string(),
            data.position.y.to_string(),
        ];
        let locked = ratio.or_else(|| data.locked.then(|| AspectRatio::new(w.into(), h.into())));
        Self {
            baseline: data,
            fields: values,
            fixed_size: data.fixed_size,
            fixed_position: data.fixed_position,
            delay: data.delay_ms,
            ratio: locked,
            axis: SizeAxis::Width,
        }
    }
    pub(super) fn size(&self) -> Option<(u32, u32)> {
        Some((unsigned(&self.fields[0])?, unsigned(&self.fields[1])?))
    }
    fn position(&self) -> Option<Point> {
        Some(Point {
            x: signed(&self.fields[2])?,
            y: signed(&self.fields[3])?,
        })
    }
    pub(super) fn submit(&self) -> Option<Applied> {
        let size = if self.fixed_size {
            self.size()?
        } else {
            self.size().unwrap_or(self.baseline.size)
        };
        let position = if self.fixed_position {
            self.position()?
        } else {
            self.position().unwrap_or(self.baseline.position)
        };
        let data = CustomPreferences {
            size,
            position,
            fixed_size: self.fixed_size,
            fixed_position: self.fixed_position,
            delay_ms: self.delay,
            locked: self.ratio.is_some(),
        };
        if !data.valid() || !CustomCapture::DELAYS.contains(&self.delay) {
            return None;
        }
        Some(Applied {
            data,
            ratio: self.ratio,
            axis: self.axis,
        })
    }
    pub(super) fn lock(&mut self) {
        self.ratio = if self.ratio.is_some() {
            None
        } else {
            self.size()
                .map(|(w, h)| AspectRatio::new(w.into(), h.into()))
        }
    }
    pub(super) fn swap(&mut self) {
        self.fields.swap(0, 1);
        self.ratio = self.ratio.map(AspectRatio::swapped);
        self.axis = match self.axis {
            SizeAxis::Width => SizeAxis::Height,
            SizeAxis::Height => SizeAxis::Width,
        };
    }
    pub(super) fn edit(&mut self, i: usize, value: String) -> Option<usize> {
        let field = self.fields.get_mut(i)?;
        if *field == value {
            return None;
        }
        *field = value;
        if i > 1 {
            self.fixed_position = true;
            return None;
        }
        self.fixed_size = true;
        self.axis = if i == 0 {
            SizeAxis::Width
        } else {
            SizeAxis::Height
        };
        let ratio = self.ratio?;
        let (w, h) = ratio.dimensions(self.axis, unsigned(&self.fields[i])?.into());
        let other = 1 - i;
        self.fields[other] = if other == 0 { w } else { h }.to_string();
        Some(other)
    }
    pub(super) fn invalid(&self, i: usize) -> bool {
        if i < 2 {
            self.fixed_size && unsigned(&self.fields[i]).is_none()
        } else {
            self.fixed_position && signed(&self.fields[i]).is_none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_positions_and_invalid_disabled_fields_are_not_committed() {
        let mut draft = Draft::new(CustomPreferences::default(), None);
        for bad in ["0", "-1", "0.5", "4294967296", " 2", "", "１"] {
            draft.edit(0, bad.into());
            assert!(draft.submit().is_none());
        }
        draft.fixed_size = false;
        draft.edit(2, "-1920".into());
        draft.edit(3, "+350".into());
        let data = draft.submit().unwrap().data;
        assert_eq!(data.position, Point { x: -1920, y: 350 });
        assert_eq!(data.size, (500, 500));
        draft.edit(3, "-2147483649".into());
        assert!(draft.submit().is_none());
        draft.edit(3, "-2147483648".into());
        assert_eq!(draft.submit().unwrap().data.position.y, i32::MIN);
    }
    #[test]
    fn linking_preserves_the_original_ratio_and_respects_last_axis() {
        let mut draft = Draft::new(
            CustomPreferences {
                size: (1600, 900),
                fixed_size: true,
                locked: true,
                ..Default::default()
            },
            None,
        );
        for i in 1..400 {
            draft.edit(0, i.to_string());
        }
        draft.edit(1, "1080".into());
        assert_eq!(draft.submit().unwrap().data.size, (1920, 1080));
        draft.swap();
        draft.edit(0, "900".into());
        assert_eq!(draft.submit().unwrap().data.size, (900, 1600));
        draft.lock();
        draft.edit(1, "45".into());
        assert_eq!(draft.submit().unwrap().data.size, (900, 45));
        for delay in CustomCapture::DELAYS {
            draft.delay = delay;
            assert_eq!(draft.submit().unwrap().data.delay_ms, delay)
        }
        draft.delay = 999;
        assert!(draft.submit().is_none());
    }
}

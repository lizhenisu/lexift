use super::*;
use crate::parameters::Applied;
use lexift_capture::{AspectRatio, CustomPreferences, SizeAxis, presets};

fn place(data: CustomPreferences, point: Physical, layout: &[Rect]) -> Option<Rect> {
    if data.fixed_size && data.fixed_position {
        let p = data.position;
        let right = i32::try_from(i64::from(p.x) + i64::from(data.size.0)).ok()?;
        let bottom = i32::try_from(i64::from(p.y) + i64::from(data.size.1)).ok()?;
        let bounds = Rect::new(p.x, p.y, right, bottom);
        if presets::covers(bounds, layout) {
            return Some(bounds);
        }
    }
    data.capture().initial_bounds(layout, point)
}

impl Board {
    pub fn initialize_area(&mut self, data: CustomPreferences, cx: &mut Context<Self>) -> bool {
        if self.active || !data.valid() {
            return false;
        }
        let layout = self.selection.frozen().layout();
        if !data.fixed_size {
            self.anchor = data
                .fixed_position
                .then_some(data.position)
                .filter(|point| layout.iter().any(|r| r.contains(*point)));
            if self.anchor.is_some() {
                self.selection.set_mode(Mode::Rectangle);
            }
            return true;
        }
        let Some(r) = place(data, self.pointer, &layout) else {
            return false;
        };
        if !self.selection.select(r) {
            return false;
        }
        if data.locked {
            let bounds = self.selection.frozen().bounds();
            if let Some(editor) = self.selection.editor_mut() {
                let (w, h) = (u64::from(r.width()), u64::from(r.height()));
                editor.apply_size(w, h, Some(AspectRatio::new(w, h)), SizeAxis::Width, bounds);
            }
        }
        if let Some(index) = layout.iter().position(|s| {
            s.contains(Physical {
                x: r.left,
                y: r.top,
            })
        }) {
            self.host = index;
        }
        cx.notify();
        true
    }
    pub fn parameters(&self) -> Option<(CustomPreferences, Option<AspectRatio>)> {
        if self.selection.mode() != Mode::Rectangle {
            return None;
        }
        let area = self.selection.confirmed()?;
        let ratio = self.selection.editor().aspect();
        Some((
            CustomPreferences {
                size: (area.width(), area.height()),
                position: Physical {
                    x: area.left,
                    y: area.top,
                },
                fixed_size: true,
                fixed_position: true,
                locked: ratio.is_some(),
                delay_ms: 0,
            },
            ratio,
        ))
    }
    pub fn apply_geometry(&mut self, value: Applied, cx: &mut Context<Self>) -> bool {
        let Some(area) = self.selection.confirmed() else {
            return false;
        };
        if self.active || self.selection.dragging() || self.selection.busy() {
            return false;
        }
        let bounds = self.selection.frozen().bounds();
        let data = value.data;
        let (w, h) = if data.fixed_size {
            data.size
        } else {
            (area.width(), area.height())
        };
        let Some(editor) = self.selection.editor_mut() else {
            return false;
        };
        editor.finish_keyboard();
        let mut candidate = lexift_capture::RegionEditor::new(area);
        candidate.apply_geometry(
            (w.into(), h.into()),
            data.fixed_position.then_some(data.position),
            value.ratio,
            value.axis,
            bounds,
        );
        let Some(target) = candidate.bounds() else {
            return false;
        };
        if !self
            .selection
            .frozen()
            .layout()
            .iter()
            .any(|r| r.intersection(target).is_some())
        {
            return false;
        }
        let Some(editor) = self.selection.editor_mut() else {
            return false;
        };
        *editor = candidate;
        self.bars = true;
        self.notice = None;
        cx.notify();
        true
    }
    pub(super) fn change_lock(&mut self, cx: &mut Context<Self>) {
        let Some((data, ratio)) = self.parameters() else {
            return;
        };
        if self.selection.dragging() || self.selection.busy() {
            return;
        }
        let bounds = self.selection.frozen().bounds();
        let (w, h) = (u64::from(data.size.0), u64::from(data.size.1));
        if let Some(editor) = self.selection.editor_mut() {
            editor.finish_keyboard();
            editor.apply_size(
                w,
                h,
                ratio.is_none().then(|| AspectRatio::new(w, h)),
                SizeAxis::Width,
                bounds,
            );
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::place;
    use lexift_capture::{CustomPreferences, Point, Rect};
    #[test]
    fn exact_position_can_span_displays_while_size_alone_fits_the_pointer_display() {
        let left = Rect::new(-1600, 0, 0, 900);
        let right = Rect::new(0, 0, 1920, 1080);
        let mut data = CustomPreferences {
            fixed_size: true,
            fixed_position: true,
            size: (640, 480),
            position: Point { x: -320, y: 14 },
            ..Default::default()
        };
        assert_eq!(
            place(data, Point::default(), &[left, right]),
            Some(Rect::new(-320, 14, 320, 494))
        );
        data.fixed_position = false;
        data.size = (3840, 2160);
        assert_eq!(
            place(data, Point { x: -200, y: 400 }, &[left, right]),
            Some(left)
        );
    }
}

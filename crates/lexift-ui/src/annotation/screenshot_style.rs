//! Selection-side shadow and border controls, rendered into the owned screenshot canvas.
use super::*;
use crate::screen_interaction::size_label;
use lexift_core::domain::screenshot_decoration::{Decoration, Kind, MAX_STRENGTH, Preference};

#[path = "screenshot_style_color.rs"]
pub(super) mod picker;

pub(super) struct State {
    pub open: bool,
    enabled: bool,
    automatic: bool,
    selected: usize,
    strength: Option<u8>,
    drag: Option<(Rect, u8)>,
    colors: [[u8; 3]; 2],
    pub(super) pending_color: Option<(usize, Rect)>,
    pub(super) pending_remember: Option<Rect>,
    picker: Option<picker::Popup>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            enabled: false,
            automatic: false,
            selected: 0,
            strength: None,
            drag: None,
            colors: [[160; 3], [255; 3]],
            pending_color: None,
            pending_remember: None,
            picker: None,
        }
    }
}

impl State {
    pub(super) fn start(&mut self, saved: Preference) {
        self.enabled = saved.automatic && saved.enabled;
        self.load(saved);
    }

    pub(super) fn load(&mut self, saved: Preference) {
        self.automatic = saved.automatic;
        self.selected = usize::from(saved.kind == Kind::Border);
        self.strength = Some(saved.strength);
        self.colors = [saved.shadow_rgb, saved.border_rgb];
    }

    fn preference(&self, automatic: bool) -> Preference {
        Preference {
            automatic,
            enabled: automatic && self.enabled,
            kind: if self.selected == 0 {
                Kind::Shadow
            } else {
                Kind::Border
            },
            strength: self.strength.unwrap_or(MAX_STRENGTH),
            shadow_rgb: self.colors[0],
            border_rgb: self.colors[1],
        }
    }

    pub(super) fn nudge(&mut self, step: i32) -> bool {
        if !self.open || self.drag.is_some() {
            return false;
        }
        let value = self.strength.unwrap_or(MAX_STRENGTH);
        self.strength = Some((i32::from(value) + step).clamp(0, i32::from(MAX_STRENGTH)) as u8);
        true
    }

    pub(super) fn select(&mut self, index: usize) -> bool {
        if !self.open || self.drag.is_some() {
            return false;
        }
        self.selected = index;
        true
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn effect(&self) -> Option<Decoration> {
        let strength = self.strength.unwrap_or(MAX_STRENGTH);
        (self.enabled && strength != 0).then_some(Decoration {
            kind: if self.selected == 0 {
                Kind::Shadow
            } else {
                Kind::Border
            },
            strength,
            rgb: self.colors[self.selected],
        })
    }

    pub(super) fn toggle(&mut self) {
        self.enabled = !self.enabled;
        if self.enabled {
            self.open = true;
        } else {
            self.close();
        }
    }

    pub(super) fn close(&mut self) -> bool {
        self.pending_color = None;
        self.pending_remember = None;
        if let Some((_, strength)) = self.drag.take() {
            self.strength = Some(strength);
        }
        std::mem::take(&mut self.open)
    }
}

/// Settle only complete changes. Slider moves remain local until release.
pub(super) fn remember(toggle: bool) {
    let update = FLOW.with(|f| {
        let f = f.borrow();
        let s = &f.rounding.style;
        if (!toggle && !s.automatic) || f.state.decoration_pending.is_some() {
            return None;
        }
        let wanted = s.preference(s.automatic ^ toggle);
        (wanted != f.state.decoration).then_some((f.state.session, wanted))
    });
    if let Some((session, preference)) = update {
        slint::Timer::single_shot(Duration::ZERO, move || {
            emit(ScreenshotEvent::RememberDecoration {
                session,
                preference,
            });
        });
    }
}

#[derive(Clone)]
pub(super) struct Layout {
    pub button: Rect,
    panel: Option<Panel>,
    selected: usize,
    strength: u8,
    colors: [[u8; 3]; 2],
    automatic: bool,
    enabled: bool,
}

#[derive(Clone)]
struct Panel {
    bounds: Rect,
    tabs: [Rect; 2],
    swatches: [Rect; 2],
    track: Rect,
    value: Rect,
    remember: Rect,
}

impl Layout {
    pub(super) fn controls(&self) -> impl Iterator<Item = (Rect, i32, bool, i32, i32)> {
        std::iter::once((self.button, 2, false, 0, 0)).chain(self.panel.iter().flat_map(|p| {
            [
                (p.tabs[0], 3, false, 0, 0),
                (p.tabs[1], 4, false, 0, 0),
                (p.swatches[0], 6, false, 0, 0),
                (p.swatches[1], 7, false, 0, 0),
                (p.remember, 8, false, i32::from(self.automatic), 0),
                (
                    Rect {
                        left: p.track.left,
                        right: p.track.right,
                        ..p.value
                    },
                    5,
                    true,
                    i32::from(self.strength),
                    i32::from(MAX_STRENGTH),
                ),
            ]
        }))
    }

    pub(super) fn place(
        button: Rect,
        crop: Rect,
        area: Rect,
        avoid: Rect,
        state: &State,
    ) -> Option<Self> {
        let side = button.bottom - button.top;
        let gap = (side * 2 / 7).max(1);
        let rect = |x, y, w, h| Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let clear = |b: &Rect| {
            b.left >= area.left
                && b.right <= area.right
                && b.top >= area.top
                && b.bottom <= area.bottom
                && crate::annotation_path::intersect(*b, avoid).is_none()
        };
        let panel = if state.open {
            let height = 3 * side + 4 * gap;
            let width = (9 * side).min(area.right - area.left);
            if width < 7 * side || height > area.bottom - area.top {
                return None;
            }
            let top = button.top.clamp(area.top, area.bottom - height);
            let left = button.left.clamp(area.left, area.right - width);
            let stack = Rect {
                top: button.top - 2 * (side + gap),
                bottom: button.bottom + side + gap,
                ..button
            };
            let outer = [
                (button.right + gap, top),
                (button.left - gap - width, top),
                (left, stack.bottom + gap),
                (left, stack.top - gap - height),
                (left, crop.bottom + gap),
            ]
            .into_iter()
            .map(|(x, y)| rect(x, y, width, height))
            .find(|b| clear(b) && crate::annotation_path::intersect(*b, stack).is_none())?;
            let tab_width = (width - 3 * gap) / 2;
            let tabs = [outer.left + gap, outer.left + tab_width + 2 * gap]
                .map(|x| rect(x, outer.top + gap, tab_width, side));
            let row = outer.top + 2 * gap + side;
            Some(Panel {
                bounds: outer,
                tabs,
                swatches: tabs
                    .map(|b| rect(b.left + gap / 2, b.top + side / 4, side / 2, side / 2)),
                track: rect(
                    outer.left + side / 2,
                    row + side / 2 - 2,
                    width - 3 * side,
                    4,
                ),
                value: rect(outer.right - 2 * side, row, 2 * side - gap, side),
                remember: rect(outer.left + gap, row + side + gap, width - 2 * gap, side),
            })
        } else {
            None
        };
        Some(Self {
            button,
            panel,
            selected: state.selected,
            strength: state.strength.unwrap_or(MAX_STRENGTH),
            colors: state.colors,
            automatic: state.automatic,
            enabled: state.enabled,
        })
    }

    pub(super) fn paint(&self, frame: &mut tiny_skia::Pixmap, label: &size_label::Feedback) {
        let fill = |frame: &mut tiny_skia::Pixmap, bounds, radius, color| {
            size_label::paint_rounded(frame, label.host, bounds, radius, color);
        };
        let side = (self.button.bottom - self.button.top) as f32;
        let radius = side * 0.23;
        fill(
            frame,
            self.button,
            radius,
            label.action_background(self.enabled),
        );
        label.paint_action(frame, self.button, 3, false);
        let Some(p) = &self.panel else { return };
        fill(frame, p.bounds, radius, label.action_background(false));
        for (i, tab) in p.tabs.into_iter().enumerate() {
            fill(
                frame,
                tab,
                radius,
                label.action_background(i == self.selected),
            );
            label.paint_decoration_label(frame, tab, i);
            let swatch = p.swatches[i];
            let [r, g, b] = self.colors[i];
            fill(frame, swatch, 3., label.action_outline(false));
            fill(
                frame,
                Rect {
                    left: swatch.left + 1,
                    top: swatch.top + 1,
                    right: swatch.right - 1,
                    bottom: swatch.bottom - 1,
                },
                2.,
                slint::Color::from_rgb_u8(r, g, b),
            );
        }
        fill(frame, p.track, 2., label.action_background(true));
        let x = p.track.left
            + (p.track.right - p.track.left) * i32::from(self.strength) / i32::from(MAX_STRENGTH);
        let ink = label.action_outline(false);
        fill(
            frame,
            Rect {
                right: x,
                ..p.track
            },
            2.,
            ink,
        );
        let y = (p.track.top + p.track.bottom) / 2;
        let r = (side / 5.).round() as i32;
        fill(
            frame,
            Rect {
                left: x - r,
                top: y - r,
                right: x + r,
                bottom: y + r,
            },
            r as f32,
            ink,
        );
        let mut value = label.clone();
        value.bounds = p.value;
        value.text = format!("{} px", self.strength);
        value.paint_action_text(frame, label.host);
        let check = Rect {
            left: p.remember.left + 1,
            right: p.remember.left + side as i32 * 5 / 7,
            top: p.remember.top + side as i32 / 6,
            bottom: p.remember.bottom - side as i32 / 6,
        };
        fill(frame, check, 4., label.action_outline(false));
        fill(
            frame,
            Rect {
                left: check.left + 1,
                right: check.right - 1,
                top: check.top + 1,
                bottom: check.bottom - 1,
            },
            3.,
            label.action_background(self.automatic),
        );
        if self.automatic {
            label.paint_action(frame, check, 4, false);
        }
        label.paint_decoration_label(
            frame,
            Rect {
                left: check.right + 8,
                ..p.remember
            },
            2,
        );
    }

    pub(super) fn pointer(&self, state: &mut State, event: i32, x: i32, y: i32) -> bool {
        let inside = |b: Rect| x >= b.left && x < b.right && y >= b.top && y < b.bottom;
        let set = |state: &mut State, t: Rect| {
            let width = t.right - t.left;
            state.strength =
                Some(((x - t.left).clamp(0, width) * i32::from(MAX_STRENGTH) / width) as u8);
        };
        if let Some((track, before)) = state.drag {
            if matches!(event, 1 | 2) {
                set(state, track);
            }
            if event == 3 {
                state.strength = Some(before);
            }
            if matches!(event, 2 | 3) {
                state.drag = None;
            }
            return true;
        }
        if matches!(event, 1 | 4) {
            if event == 1 && state.enabled && !state.open && inside(self.button) {
                state.open = true;
                return true;
            }
            if let Some(p) = self.panel.as_ref() {
                // Keep the panel reachable over the gap between it and its trigger.
                let corridor = Rect {
                    left: p.bounds.left.min(self.button.left),
                    right: p.bounds.right.max(self.button.right),
                    top: p.bounds.top.min(self.button.top),
                    bottom: p.bounds.bottom.max(self.button.bottom),
                };
                if event == 4 || !inside(corridor) {
                    state.close();
                }
                return true;
            }
        }
        if event != 0 {
            return false;
        }
        if inside(self.button) {
            state.toggle();
            return true;
        }
        let Some(p) = self.panel.as_ref().filter(|_| state.open) else {
            return false;
        };
        if let Some(i) = p.swatches.iter().position(|&swatch| inside(swatch)) {
            state.pending_color = Some((i, p.swatches[i]));
        } else if inside(p.remember) {
            state.pending_remember = Some(p.remember);
        } else if let Some(i) = p.tabs.iter().position(|&tab| inside(tab)) {
            state.selected = i;
        } else if inside(p.bounds)
            && y >= p.tabs[0].bottom
            && y < p.remember.top
            && x < p.value.left
        {
            state.drag = Some((p.track, self.strength));
            set(state, p.track);
        } else if !inside(p.bounds) {
            state.close();
        }
        true
    }

    pub(super) fn swatch(&self, index: usize) -> Option<Rect> {
        self.panel.as_ref()?.swatches.get(index).copied()
    }

    pub(super) fn remember_button(&self) -> Option<Rect> {
        self.panel.as_ref().map(|p| p.remember)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn style_drag_reverts_and_toggling_off_restores_plain_output() {
        let mut state = State::default();
        let round = rect(175, 38, 203, 66);
        let crop = rect(-90, 38, 167, 198);
        let area = rect(-100, 0, 510, 230);
        let label = rect(-90, 0, 18, 28);
        let closed = Layout::place(round, crop, area, label, &state).unwrap();
        assert!(state.effect().is_none());
        assert!(closed.pointer(&mut state, 0, closed.button.left + 1, closed.button.top + 1));
        let open = Layout::place(round, crop, area, label, &state).unwrap();
        let panel = open.panel.as_ref().unwrap();
        assert_eq!(state.effect().unwrap().kind, Kind::Shadow);
        let swatch = panel.swatches[1];
        assert!(open.pointer(&mut state, 0, swatch.left, swatch.top));
        assert_eq!(state.pending_color.take(), Some((1, swatch)));
        assert_eq!(state.effect().unwrap().kind, Kind::Shadow);
        let border = panel.tabs[1];
        assert!(open.pointer(&mut state, 0, border.left + 1, border.top + 1));
        assert_eq!(state.effect().unwrap().kind, Kind::Border);
        let track = panel.track;
        assert!(open.pointer(&mut state, 0, (track.left + track.right) / 2, track.top));
        assert_eq!(state.effect().unwrap().strength, 25);
        assert!(open.pointer(&mut state, 3, 0, 0));
        assert_eq!(state.effect().unwrap().strength, MAX_STRENGTH);
        assert!(open.pointer(&mut state, 0, open.button.left + 1, open.button.top + 1));
        assert!(state.effect().is_none());
        assert!(closed.pointer(&mut state, 0, closed.button.left + 1, closed.button.top + 1));
        assert_eq!(state.effect().unwrap().kind, Kind::Border);
    }

    #[test]
    fn leaving_panel_keeps_output_enabled_until_explicitly_switched_off() {
        let mut state = State::default();
        state.start(Preference {
            automatic: true,
            enabled: true,
            ..Default::default()
        });
        let round = rect(175, 38, 203, 66);
        let crop = rect(-90, 38, 167, 198);
        let area = rect(-100, 0, 510, 230);
        let label = rect(-90, 0, 18, 28);
        let closed = Layout::place(round, crop, area, label, &state).unwrap();
        assert!(!state.open);
        assert!(state.effect().is_some());
        assert!(closed.pointer(&mut state, 1, closed.button.left + 1, closed.button.top + 1));
        assert!(state.open);
        let open = Layout::place(round, crop, area, label, &state).unwrap();
        assert!(open.pointer(&mut state, 1, crop.left, crop.top));
        assert!(!state.open);
        assert!(state.effect().is_some());
        assert!(closed.pointer(&mut state, 0, closed.button.left + 1, closed.button.top + 1));
        let disabled = state.preference(true);
        assert!(disabled.automatic);
        assert!(!disabled.enabled);
        state.start(disabled);
        assert!(state.effect().is_none());
    }
}

use super::*;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Page {
    #[default]
    Closed,
    Radius,
    Decoration,
    Colour(Kind),
}
#[derive(Clone, Copy)]
pub(super) enum Axis {
    Radius,
    Strength,
}

pub struct State {
    pub(super) radius: u32,
    pub(super) selected: Preference,
    pub(super) page: Page,
    pub(super) enabled: bool,
    pub(super) drag: Option<(Axis, u32)>,
    confirmed: Preference,
    pending: Option<Preference>,
    queued: Option<Preference>,
}
impl State {
    pub fn new(saved: Preference) -> Self {
        let saved = if saved.valid() {
            saved
        } else {
            Preference::default()
        };
        Self {
            radius: 0,
            selected: saved,
            page: Page::Closed,
            enabled: saved.initial_effect().is_some(),
            drag: None,
            confirmed: saved,
            pending: None,
            queued: None,
        }
    }
    pub fn expanded(&self) -> bool {
        self.page != Page::Closed
    }
    pub fn editing_color(&self) -> bool {
        matches!(self.page, Page::Colour(_))
    }
    pub fn apply(&self, session: &mut lexift_annotation::Session, selection: &Selection) {
        if let Some(rect) = selection.confirmed()
            && selection.mode() == Mode::Rectangle
            && selection.mask().is_none()
        {
            session.image_corner_radius = self.radius.min(rounding::limit(rect));
            session.screenshot_decoration = self.effect();
        } else {
            session.image_corner_radius = 0;
            session.screenshot_decoration = None;
        }
    }
    pub(super) fn colour(&self, kind: Kind) -> [u8; 3] {
        match kind {
            Kind::Border => self.selected.border_rgb,
            Kind::Shadow => self.selected.shadow_rgb,
        }
    }
    pub(super) fn effect(&self) -> Option<Decoration> {
        (self.enabled && self.selected.strength > 0).then(|| Decoration {
            kind: self.selected.kind,
            strength: self.selected.strength,
            rgb: self.colour(self.selected.kind),
        })
    }
    pub(super) fn value(&self, axis: Axis) -> u32 {
        match axis {
            Axis::Radius => self.radius,
            Axis::Strength => self.selected.strength.into(),
        }
    }
    pub(super) fn set(&mut self, axis: Axis, value: u32) {
        match axis {
            Axis::Radius => self.radius = value.min(256),
            Axis::Strength => self.selected.strength = value.min(MAX_STRENGTH.into()) as u8,
        }
    }
    pub fn close(&mut self) {
        if let Some((axis, before)) = self.drag.take() {
            self.set(axis, before)
        }
        self.page = Page::Closed;
    }
    pub(super) fn preference(&self) -> Preference {
        Preference {
            enabled: self.selected.automatic && self.enabled,
            ..self.selected
        }
    }
    fn request(&mut self, explicit: bool) -> Option<Preference> {
        if !explicit && !self.selected.automatic {
            return None;
        }
        let desired = self.preference();
        if let Some(pending) = self.pending {
            // Preserve the last committed edit, not a later drag preview.
            self.queued = (desired != pending).then_some(desired);
            return None;
        }
        if desired == self.confirmed {
            return None;
        }
        self.pending = Some(desired);
        Some(desired)
    }
    fn finish(&mut self, which: Preference, ok: bool) -> Option<Preference> {
        if self.pending != Some(which) {
            return None;
        }
        self.pending = None;
        if ok {
            self.confirmed = which
        }
        if let Some(next) = self.queued.take() {
            if next != self.confirmed {
                self.pending = Some(next);
                return Some(next);
            }
            return None;
        }
        if !ok {
            self.selected.automatic = self.confirmed.automatic
        }
        None
    }
}
impl Board {
    pub(super) fn remember_style(&mut self, explicit: bool, cx: &mut Context<Self>) {
        if let Some(next) = self.style.request(explicit) {
            cx.emit(Event::Decoration(next))
        }
    }
    pub fn decoration_saved(&mut self, which: Preference, ok: bool, cx: &mut Context<Self>) {
        if self.style.pending != Some(which) {
            return;
        }
        if let Some(next) = self.style.finish(which, ok) {
            cx.emit(Event::Decoration(next));
        } else if !ok {
            self.note(
                "未能保存样式，请重试",
                "Couldn’t save the style. Try again.",
                cx,
            );
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Axis, Page, Preference, State};
    #[test]
    fn an_inflight_write_never_commits_a_later_unreleased_preview() {
        let mut s = State::new(Preference::default());
        s.enabled = true;
        s.selected.automatic = true;
        let first = s.request(true).unwrap();
        s.set(Axis::Strength, 17);
        assert!(s.request(false).is_none());
        s.drag = Some((Axis::Strength, 17));
        s.set(Axis::Strength, 23);
        let next = s.finish(first, true).unwrap();
        assert_eq!(next.strength, 17);
        s.close();
        assert_eq!(s.selected.strength, next.strength);
        assert!(s.finish(next, true).is_none());
    }
    #[test]
    fn automatic_keeps_only_latest_complete_edit_and_rejects_retired_replies() {
        let mut s = State::new(Preference::default());
        s.enabled = true;
        assert!(s.request(false).is_none());
        s.selected.automatic = true;
        let first = s.request(true).unwrap();
        for strength in 0..40 {
            s.selected.strength = strength;
            assert!(s.request(false).is_none())
        }
        assert!(s.finish(Preference::default(), true).is_none());
        let second = s.finish(first, true).unwrap();
        assert_eq!(second.strength, 39);
        assert!(s.finish(second, true).is_none());
        s.enabled = false;
        let off = s.request(false).unwrap();
        assert!(off.automatic && !off.enabled);
        assert!(State::new(off).effect().is_none());
        assert_eq!(off.strength, 39);
    }
    #[test]
    fn unfinished_gesture_rolls_back_and_failed_opt_in_never_survives_restart() {
        let mut s = State::new(Preference::default());
        s.page = Page::Radius;
        s.drag = Some((Axis::Radius, 14));
        s.set(Axis::Radius, 241);
        s.close();
        assert_eq!(s.radius, 14);
        s.page = Page::Decoration;
        s.drag = Some((Axis::Strength, 7));
        s.set(Axis::Strength, 51);
        assert_eq!(s.selected.strength, 50);
        s.close();
        assert_eq!(s.selected.strength, 7);
        s.enabled = true;
        s.selected.automatic = true;
        let attempted = s.request(true).unwrap();
        s.finish(attempted, false);
        assert!(!s.selected.automatic);
        assert_eq!(s.effect().unwrap().strength, 7);
    }
}

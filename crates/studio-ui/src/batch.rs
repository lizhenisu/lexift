//! One region editor for the active rectangle. Completed slots only store
//! geometry. No image is cropped before the user chooses a destination.
use super::*;
use lexift_capture::batch::{Area, Batch, Status};

pub struct Work {
    pub revision: u64,
    pub items: Vec<(usize, Area)>,
    pub source: Frozen,
    pub cursor: Option<lexift_capture::Cursor>,
}

#[derive(Default)]
pub(super) struct Multiple {
    pub data: Batch,
    pub stopping: bool,
    pub history_failed: bool,
}

impl Board {
    pub(super) fn batch_locked(&self) -> bool {
        self.multiple
            .as_ref()
            .is_some_and(|state| state.data.running || state.data.sealed)
    }

    pub fn start_multiple(&mut self, cx: &mut Context<Self>) {
        if self.picking
            || self.multiple.is_some()
            || self.historical
            || self.selection.busy()
            || self.selection.dragging()
            || self.selection.confirmed().is_some()
        {
            return;
        }
        self.targets.invalidate();
        self.drawn = None;
        self.selection.reset();
        self.selection.set_mode(Mode::Rectangle);
        self.menu = None;
        self.notice = None;
        self.anchor = None;
        self.multiple = Some(Multiple::default());
        cx.notify();
    }

    pub fn begin_batch(&mut self, cx: &mut Context<Self>) -> Option<Work> {
        if !self.active() || self.selection.dragging() {
            return None;
        }
        let state = self.multiple.as_mut()?;
        let (revision, items) = state.data.begin()?;
        self.notice = None;
        state.stopping = false;
        cx.notify();
        Some(Work {
            revision,
            items,
            source: self.selection.frozen().clone(),
            cursor: self.cursor.clone().filter(|_| self.cursor_visible),
        })
    }
    pub fn batch_item(
        &mut self,
        revision: u64,
        id: u64,
        written: bool,
        history_failed: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(state) = self.multiple.as_mut() else {
            return false;
        };
        if !state.data.complete(revision, id, written) {
            return false;
        }
        state.history_failed |= history_failed;
        cx.notify();
        true
    }
    pub fn batch_finished(
        &mut self,
        revision: u64,
        failed: bool,
        cx: &mut Context<Self>,
    ) -> Option<(bool, bool)> {
        let state = self.multiple.as_mut()?;
        if !state.data.running || state.data.request != revision {
            return None;
        }
        state.stopping = false;
        state.data.finish(revision);
        let all = state.data.areas.iter().all(|a| a.status == Status::Saved);
        let history = state.history_failed;
        if failed && !all {
            self.note(
                "部分区域未保存，请重新选择目录",
                "Some areas were not saved. Choose a folder and retry.",
                cx,
            );
        }
        cx.notify();
        Some((all, history))
    }
    pub(super) fn batch_press(&mut self, p: Physical, scale: f32, cx: &mut Context<Self>) {
        let Some(state) = self.multiple.as_mut() else {
            return;
        };
        if state.data.running || state.data.sealed || self.selection.dragging() {
            return;
        }
        self.notice = None;
        self.selection.reset();
        let hit = state.data.hit(p, scale).map(|a| (a.id, a.bounds));
        state.data.selected = hit.map(|(id, _)| id);
        if let Some((_, bounds)) = hit {
            self.selection.select(bounds);
        }
        self.selection.begin(p, None, scale);
        cx.notify();
    }
    pub(super) fn batch_release(&mut self, p: Physical, cx: &mut Context<Self>) {
        let Some(state) = self.multiple.as_mut() else {
            return;
        };
        let id = state.data.selected;
        if matches!(self.selection.finish(p), Ok(true))
            && let Some(r) = self.selection.confirmed()
        {
            let ok = state.data.put(id, r, &self.selection.frozen().layout());
            if !ok {
                self.selection.reset();
                if let Some(item) = state.data.areas.iter().find(|a| Some(a.id) == id) {
                    self.selection.select(item.bounds);
                }
                self.note(
                    "请避开屏幕空隙，最多 256 个区域",
                    "Avoid display gaps. Up to 256 regions are supported.",
                    cx,
                );
            }
        }
        self.follow(p);
        self.space = false;
        cx.emit(Event::Activate(self.host));
        cx.notify();
    }

    pub(super) fn batch_remove(&mut self, cx: &mut Context<Self>) {
        if let Some(state) = self.multiple.as_mut()
            && !state.data.running
            && !state.data.sealed
            && !self.selection.dragging()
        {
            state.data.delete();
            self.selection.reset();
            self.notice = None;
            cx.notify();
        }
    }
    pub(super) fn batch_back(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.multiple.as_mut() else {
            return;
        };
        if state.data.running {
            if !state.stopping {
                state.stopping = true;
                cx.emit(Event::Requested(Action::StopBatch));
            }
        } else if self.selection.dragging() {
            self.selection.cancel();
        } else {
            self.cancel(cx)
        }
        cx.notify();
    }
    pub(super) fn batch_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        if e.is_held {
            return;
        }
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        let Some(state) = self.multiple.as_ref() else {
            return;
        };
        if key == "escape" || (key == "w" && m.control) {
            self.batch_back(cx);
            return;
        }
        if state.data.running {
            return;
        }
        if (key == "enter" || key == "s" && m.control)
            && !self.selection.dragging()
            && !state.data.areas.is_empty()
        {
            cx.emit(Event::Requested(Action::SaveBatch));
            return;
        }
        if state.data.sealed {
            return;
        }
        match key {
            "delete" | "backspace" => self.batch_remove(cx),
            "`" => self.toggle_cursor(cx),
            "space" if self.selection.dragging() => self.space = true,
            _ => {}
        }
    }

    pub(super) fn batch_rects(&self) -> Vec<Rect> {
        let Some(state) = &self.multiple else {
            return Vec::new();
        };
        state
            .data
            .areas
            .iter()
            .filter(|a| Some(a.id) != state.data.selected)
            .map(|a| a.bounds)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Physical, Rect};
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn frozen_slots_follow_overlap_and_retry_only_unpublished_rectangles(cx: &mut TestAppContext) {
        let view = crate::tests::setup(cx);
        view.update(cx, |board, cx| {
            board.start_multiple(cx);
            let draw = |l, t, r, b| (Physical { x: l, y: t }, Physical { x: r, y: b });
            for (start, end) in [
                draw(-56, 20, 10, 78),
                draw(48, 8, -22, 50),
                draw(62, 25, 115, 68),
            ] {
                board.press(start, 1., false, cx);
                board.release(end, Default::default(), cx);
            }
            let overlap = Physical { x: -12, y: 35 };
            board.press(overlap, 1., false, cx);
            board.release(overlap, Default::default(), cx);
            board.batch_remove(cx);
            let initial = board.begin_batch(cx).unwrap();
            assert_eq!(initial.items.len(), 2);
            assert_eq!(initial.items[0].1.bounds, Rect::new(-56, 20, 11, 79));
            assert_eq!(initial.items[1].1.bounds, Rect::new(62, 25, 116, 69));
            let rev = initial.revision;
            assert!(board.batch_item(rev, initial.items[0].1.id, true, false, cx));
            assert!(board.batch_item(rev, initial.items[1].1.id, false, false, cx));
            assert_eq!(board.batch_finished(rev, true, cx), Some((false, false)));
            board.batch_remove(cx);
            let retry = board.begin_batch(cx).unwrap();
            assert_eq!(retry.items.len(), 1);
            assert_eq!(retry.items[0].0, 2);
            assert!(!board.batch_item(rev, retry.items[0].1.id, true, false, cx));
            assert!(board.batch_item(retry.revision, retry.items[0].1.id, true, false, cx));
            assert_eq!(
                board.batch_finished(retry.revision, false, cx),
                Some((true, false))
            );
            assert!(board.begin_batch(cx).is_none());
        });
    }
}

use super::*;

pub enum FrameUpdate {
    Refresh,
    Recall {
        bounds: Rect,
        mask: Option<Arc<lexift_capture::Mask>>,
        mode: Mode,
        show_cursor: bool,
    },
    Live,
}

impl Board {
    pub fn can_change_frame(&self, cx: &App) -> bool {
        self.active()
            && !self.selection.busy()
            && !self.selection.dragging()
            && self.menu.is_none()
            && self.selection.adjustment().is_none()
            && self.selection.contour().is_empty()
            && !self.confirm_reset
            && !self.canvas.read(cx).dragging()
            && !self.canvas.read(cx).text_editing()
    }
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.active = false;
        self.targets.invalidate();
        self.space = false;
        self.alt_only = false;
        self.shift_only = false;
        cx.notify()
    }
    pub fn reframe(&mut self, scene: Scene, update: FrameUpdate, cx: &mut Context<Self>) -> bool {
        if self.done || self.active || !self.selection.frozen().same_layout(&scene.frozen) {
            return false;
        }
        let was_history = self.historical;
        match update {
            FrameUpdate::Refresh => {
                if was_history || !self.selection.refresh(&scene.frozen, scene.layers) {
                    return false;
                }
            }
            _ => {
                let mut selection = Selection::new(&scene.frozen);
                selection.set_radius(self.selection.radius());
                if !selection.set_layers(scene.layers) {
                    return false;
                }
                self.historical = matches!(update, FrameUpdate::Recall { .. });
                if let FrameUpdate::Recall {
                    bounds,
                    mask,
                    mode,
                    show_cursor,
                } = update
                {
                    if !selection.restore(bounds, mask, mode) {
                        self.historical = was_history;
                        return false;
                    }
                    self.cursor_visible = show_cursor;
                } else {
                    self.cursor_visible = false;
                }
                self.selection = selection;
                self.canvas.update(cx, |v, cx| {
                    v.restore(Default::default(), cx);
                    v.set_tool(Tool::Select, cx);
                });
                if !was_history {
                    self.targets.leave_live();
                }
                self.bars = true;
            }
        }
        self.cursor = scene.cursor;
        self.cursor_visible &= self.cursor.is_some();
        self.targets = targets::Targets::new(
            scene.id,
            scene.windows,
            scene.elements,
            scene.frozen.bounds(),
        );
        self.drawn = None;
        self.pointer = scene.point;
        self.canvas
            .update(cx, |v, cx| v.replace_source(Some(scene.frozen), cx));
        self.notice = None;
        cx.notify();
        true
    }
}

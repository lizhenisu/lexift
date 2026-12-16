use super::*;
fn axis(i: usize) -> SizeAxis {
    [SizeAxis::Width, SizeAxis::Height][i]
}
impl SavePreview {
    fn sync_side(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.values[i] = self.dimensions.text(axis(i));
        self.sides[i].update(cx, |field, cx| {
            field.set_value(self.values[i].clone(), w, cx)
        });
    }
    pub(super) fn sync_sides(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.sync_side(0, w, cx);
        self.sync_side(1, w, cx);
    }
    pub(super) fn resize(
        &mut self,
        i: usize,
        value: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() || self.values[i] == value {
            return;
        }
        self.dimensions.edit(axis(i), &value);
        self.values[i] = value;
        if self.dimensions.locked() {
            self.sync_side(1 - i, w, cx)
        }
        self.selected = None;
        self.sizes
            .update(cx, |state, cx| state.set_selected_index(None, w, cx));
        self.notice = None;
        cx.notify();
    }
    pub(super) fn unit(&mut self, percent: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.editable()
            && self.dimensions.percent() != percent
            && self.dimensions.size().is_some()
        {
            self.dimensions.toggle_unit();
            self.sync_sides(w, cx);
            cx.notify();
        }
    }
    pub(super) fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(cx) || w.has_active_dialog(cx) {
            return;
        }
        let key = &event.keystroke;
        if (key.key == "insert"
            && key.modifiers
                == (Modifiers {
                    shift: true,
                    ..Default::default()
                }))
            || (key.key == "v"
                && key.modifiers
                    == (Modifiers {
                        control: true,
                        ..Default::default()
                    }))
        {
            self.paste(w, cx);
        }
    }
    pub(super) fn escape(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !self.composing(cx) && !w.has_active_dialog(cx) {
            cx.stop_propagation();
            if !event.is_held {
                self.back(w, cx)
            }
        }
    }
}

use crate::{labels::Label, *};
use gpui_kit::{
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollEvent,
    component::input::{InputEvent, InputState, TextareaState},
};
use lexift_annotation::TextRequest;
use lexift_picture::{Axis, ResizeDraft, image_crop::Crop};

pub(super) enum Gesture {
    Pan { reading: bool, original: [f64; 2] },
    Draw,
    Crop,
    Move { start: [f64; 2] },
}
pub(super) struct EditInput {
    pub field: Entity<TextareaState>,
    pub request: TextRequest,
}
mod resize;
pub use resize::DimensionClipboard;
use resize::Resize;
pub(super) enum Draft {
    Crop { model: Crop, before: Box<Layout> },
    Resize(Box<Resize>),
}
impl PictureEditor {
    fn menu_client(&self, point: [f64; 2]) -> lexift_capture::Point {
        lexift_capture::Point {
            x: (point[0] + f64::from(self.layout.left * self.layout.dpi)).round() as i32,
            y: (point[1] + f64::from(self.layout.top * self.layout.dpi)).round() as i32,
        }
    }
    pub(super) fn open_menu(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (self.navigation_blocked() && self.passive_copy().is_none())
            || self.gesture.is_some()
            || self.draft.is_some()
            || self.confirm_close
            || self.edit_input.is_some()
        {
            return;
        }
        if self.pin.is_some() {
            self.release_gesture(cx);
            let at = self.layout.local(event.position);
            cx.emit(PictureEvent::Menu {
                client: self.menu_client(at),
            });
            cx.stop_propagation();
        }
    }
    pub(super) fn down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.navigation_blocked()
            || self.confirm_close
            || self.gesture.is_some()
            || !self.ready()
        {
            return;
        }
        let point = self.layout.local(event.position);
        if !self.layout.stage_point(point) {
            return;
        }
        if self.edit_input.is_some() {
            self.close_text(true, cx);
            if self.edit_input.is_none() {
                self.focus.focus(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if let Some(pin) = self.passive_state() {
            if pin.policy.locked {
                return;
            }
            self.gesture = Some(Gesture::Move { start: point });
            return;
        }
        self.focus.focus(window, cx);
        let p = self.layout.source(point);
        if let Some(Draft::Crop { model, .. }) = &mut self.draft {
            let tolerance = 7. * f64::from(self.layout.dpi) / self.layout.view.scale;
            model.begin(p, tolerance);
            self.gesture = Some(Gesture::Crop);
            cx.notify();
        } else if self.draft.is_none() {
            let tool = self.canvas.read(cx).tool();
            if tool == Tool::Select || !self.tools || self.recognizing() {
                self.start_pan(point);
            } else if self.layout.view.contains(point) {
                let at = (p[0] as f32, p[1] as f32);
                let scale = self.layout.units();
                if event.click_count > 1
                    && matches!(tool, Tool::Text | Tool::Sequence)
                    && let Some(lexift_annotation::Hit::Object(index)) =
                        self.canvas.read(cx).editor().session().hit(at, scale)
                {
                    let id = self.canvas.read(cx).editor().session().objects[index].id;
                    self.canvas
                        .update(cx, |canvas, cx| canvas.edit_text(id, scale, cx));
                    return;
                }
                if self
                    .canvas
                    .update(cx, |canvas, cx| canvas.begin(at, scale, cx))
                {
                    self.gesture = Some(Gesture::Draw);
                }
            }
        }
    }
    pub(super) fn cursor_at(
        &self,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        cx: &App,
    ) -> gpui_kit::CursorStyle {
        use gpui_kit::CursorStyle::*;
        use lexift_annotation::PointerRole;
        if self.navigation_blocked() || self.confirm_close || self.edit_input.is_some() {
            return Arrow;
        }
        if matches!(
            self.gesture,
            Some(Gesture::Pan { .. } | Gesture::Move { .. })
        ) {
            return ClosedHand;
        }
        if let Some(state) = self.passive_state() {
            return if state.policy.locked { Arrow } else { OpenHand };
        }
        let local = self.layout.local(at);
        let source = self.layout.source(local);
        let orientation = self.layout.projection.orientation;
        let role = match &self.draft {
            Some(Draft::Resize(_)) => return Arrow,
            Some(Draft::Crop { model, .. }) => {
                let tolerance = 7. * f64::from(self.layout.dpi) / self.layout.view.scale;
                PointerRole::axes(model.pointer_axes(source, tolerance))
            }
            None => {
                let canvas = self.canvas.read(cx);
                if !self.tools || self.browsing_during_ocr() || canvas.tool() == Tool::Select {
                    return OpenHand;
                }
                if !canvas.dragging() && !self.layout.view.contains(local) {
                    return Arrow;
                }
                canvas
                    .editor()
                    .pointer_role((source[0] as f32, source[1] as f32), self.layout.units())
            }
        };
        lexift_annotation_ui::pointer_style(role.oriented(orientation), self.gesture.is_some())
    }
    pub(super) fn moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.navigation_blocked() || self.confirm_close || self.edit_input.is_some() {
            return;
        }
        if self.gesture.is_some() && event.pressed_button != Some(MouseButton::Left) {
            self.release_gesture(cx);
            return;
        }
        if self.gesture.is_none() {
            let cursor = self.cursor_at(event.position, cx);
            if self.stage_cursor != cursor {
                self.stage_cursor = cursor;
                cx.notify();
            }
        }
        let point = self.layout.local(event.position);
        match self.gesture {
            Some(Gesture::Move { start }) => {
                let [dx, dy] = std::array::from_fn(|i| (point[i] - start[i]).round() as i32);
                if let Some(screen) = self.screen
                    && (dx != 0 || dy != 0)
                {
                    cx.emit(PictureEvent::PinAction(PinAction::Move { dx, dy, screen }));
                }
            }
            Some(Gesture::Pan { .. }) => {
                self.layout.view.pan_to(point);
                self.update_viewport(cx);
            }
            Some(Gesture::Crop) => {
                let p = self.layout.source(point);
                if let Some(Draft::Crop { model, .. }) = &mut self.draft {
                    model.update(p);
                    cx.notify();
                }
            }
            Some(Gesture::Draw) | None
                if self.tools && !self.recognizing() && self.draft.is_none() =>
            {
                let p = self.layout.source(point);
                self.canvas.update(cx, |canvas, cx| {
                    canvas.update((p[0] as f32, p[1] as f32), event.modifiers.shift, cx)
                });
            }
            _ => {}
        }
    }
    pub(super) fn up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let point = self.layout.local(event.position);
        let p = self.layout.source(point);
        match self.gesture.take() {
            Some(Gesture::Pan { original, .. }) => {
                self.layout.view.pan_to(point);
                self.layout.finish_pan(original);
                self.update_viewport(cx);
            }
            Some(Gesture::Crop) => {
                if let Some(Draft::Crop { model, .. }) = &mut self.draft {
                    model.update(p);
                    model.finish();
                    cx.notify();
                }
            }
            Some(Gesture::Draw) => {
                self.canvas.update(cx, |canvas, cx| {
                    canvas.finish((p[0] as f32, p[1] as f32), event.modifiers.shift, cx)
                });
            }
            _ => {}
        }
    }
    pub(super) fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.navigation_blocked()
            || self.gesture.is_some()
            || self.confirm_close
            || self.edit_input.is_some()
            || matches!(self.draft, Some(Draft::Resize(_)))
        {
            return;
        }
        // Match the capture surface's three-line / 48 pixel unit. Font and
        // toolbar changes must not alter the wheel's accumulated zoom.
        let delta = match event.delta {
            ScrollDelta::Lines(lines) => f64::from(lines.y) * 20.,
            ScrollDelta::Pixels(px) => f64::from(px.y.as_f32()) * 1.25,
        };
        if delta == 0. {
            return;
        }
        let point = self.layout.local(event.position);
        if let Some(pin) = self.passive_state() {
            if !pin.policy.locked {
                cx.emit(PictureEvent::PinAction(PinAction::Wheel {
                    point: pin_anchor(pin, point),
                    delta,
                }));
            }
        } else if self.layout.wheel(point, delta) {
            self.update_viewport(cx);
        } else if self.layout.view.limited {
            self.fail(Error::TooLarge, cx);
        }
        cx.stop_propagation();
    }
    pub(super) fn zoom(&mut self, scale: f64, cx: &mut Context<Self>) {
        if self.navigation_blocked() || self.gesture.is_some() {
            return;
        }
        if !self.layout.zoom(scale) {
            self.fail(Error::TooLarge, cx);
        } else {
            self.update_viewport(cx);
        }
    }
    pub(super) fn fit_view(&mut self, cx: &mut Context<Self>) {
        self.layout.fit();
        self.update_viewport(cx);
    }
    // A recognition request can finish or be cancelled while the user
    // is still dragging. Keep the gesture in browse mode until mouse-up.
    pub(super) fn start_pan(&mut self, at: [f64; 2]) {
        self.layout.view.begin_pan(at);
        self.gesture = Some(Gesture::Pan {
            reading: self.recognizing(),
            original: self.layout.view.offset,
        });
    }
    pub(super) fn release_gesture(&mut self, cx: &mut Context<Self>) {
        if let Some(Gesture::Pan { original, .. }) = self.gesture {
            self.gesture = None;
            self.layout.finish_pan(original);
            cx.notify();
        } else {
            self.cancel_gesture(cx);
        }
    }
    pub(super) fn cancel_gesture(&mut self, cx: &mut Context<Self>) -> bool {
        match self.gesture.take() {
            Some(Gesture::Pan { .. }) => {
                self.layout.view.cancel_pan();
                self.update_viewport(cx);
            }
            Some(Gesture::Crop) => {
                if let Some(Draft::Crop { model, .. }) = &mut self.draft {
                    model.cancel_drag();
                    cx.notify();
                }
            }
            Some(Gesture::Draw) => {
                self.canvas.update(cx, |canvas, cx| canvas.cancel(cx));
            }
            Some(Gesture::Move { .. }) => {}
            None => return false,
        }
        true
    }
    pub(super) fn start_crop(&mut self, cx: &mut Context<Self>) {
        if self.blocked() || self.locked() || self.draft.is_some() {
            return;
        }
        self.cancel_gesture(cx);
        self.sync_document(cx);
        self.draft = Some(Draft::Crop {
            model: self.document.crop_draft(),
            before: Box::new(self.layout.clone()),
        });
        self.show_full_crop(cx);
        cx.notify();
    }
    pub(super) fn apply_draft(&mut self, cx: &mut Context<Self>) {
        let action = match &self.draft {
            Some(Draft::Crop { model, .. }) if !model.dragging() => Change::Crop(model.bounds),
            Some(Draft::Resize(form)) if form.can_apply(cx) => Change::Resize(form.model.scale()),
            _ => return,
        };
        if !self.change(action, cx) && self.error.is_none() {
            self.dismiss_draft(cx);
        }
    }
    pub(super) fn dismiss_draft(&mut self, cx: &mut Context<Self>) -> bool {
        if self.proposed {
            return false;
        }
        match self.draft.take() {
            None => return false,
            Some(Draft::Crop { before, .. }) => {
                self.layout = *before;
                self.request_frame(cx);
            }
            Some(Draft::Resize(_)) => {}
        }
        self.error = None;
        cx.notify();
        true
    }
    pub(super) fn mount_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.canvas.read(cx).text_request() else {
            return;
        };
        let placeholder = Label::Text.get(cx);
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .soft_wrap(true)
                .default_value(request.text.content.clone())
                .placeholder(placeholder)
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        self.edit_input = Some(EditInput { field, request });
        cx.notify();
    }
    pub(super) fn close_text(&mut self, apply: bool, cx: &mut Context<Self>) {
        if self
            .edit_input
            .as_ref()
            .is_some_and(|e| e.field.read(cx).is_composing())
        {
            return;
        }
        let Some(form) = self.edit_input.take() else {
            return;
        };
        let mut text = form.request.text.clone();
        text.content = form.field.read(cx).value().to_string();
        let success = self.canvas.update(cx, |canvas, cx| {
            if apply && (!text.content.is_empty() || form.request.target.is_some()) {
                canvas.commit_text(&form.request, text, cx)
            } else {
                canvas.cancel(cx)
            }
        });
        if !success && self.canvas.read(cx).text_editing() {
            self.edit_input = Some(form);
            self.fail(Error::InvalidSize, cx);
        }
        cx.notify();
    }

    pub(super) fn shortcuts(window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        let id = window.window_handle();
        let owner = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            // The Kit popup is part of this window. Its own Escape and
            // navigation actions take precedence over the canvas bindings.
            if window.window_handle() != id
                || event
                    .context_stack
                    .iter()
                    .any(|context| context.contains("PopupMenu"))
            {
                return;
            }
            let key = &event.keystroke;
            let _ = owner.update(cx, |this, cx| {
                if this.shortcut(
                    &key.key,
                    key.modifiers.control,
                    key.modifiers.shift,
                    key.modifiers.alt,
                    window,
                    cx,
                ) {
                    cx.stop_propagation();
                }
            });
        })
    }
    fn shortcut(
        &mut self,
        key: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pin_state.is_some_and(|p| !p.interactive()) {
            return false;
        }
        if let Some(form) = &self.edit_input {
            if form.field.read(cx).is_composing() {
                return false;
            }
            if key == "escape" || key == "enter" && ctrl {
                self.close_text(key == "enter", cx);
                self.focus.focus(window, cx);
                return true;
            }
            return false;
        }
        if self.confirm_close {
            if key == "escape" {
                self.confirm_close = false;
                self.focus.focus(window, cx);
                cx.notify();
                return true;
            }
            return false;
        }
        if let Some(Draft::Resize(form)) = &mut self.draft {
            if form.composing(cx) {
                return false;
            }
            if !alt && (ctrl && key == "v" || shift && key == "insert") {
                self.paste_dimension(window, cx);
                return true;
            }
            if key == "tab" && !ctrl && !alt {
                form.cycle(window, cx);
                return true;
            }
            if key == "escape" && form.cancel_drag() {
                cx.notify();
                return true;
            }
        }
        if self.draft.is_some() {
            if key == "escape" {
                if !self.cancel_gesture(cx) {
                    self.dismiss_draft(cx);
                }
                self.focus.focus(window, cx);
                return true;
            }
            if key == "enter" && matches!(self.draft, Some(Draft::Crop { .. })) {
                self.apply_draft(cx);
                return true;
            }
            return false;
        }
        if self.toolbar.read(cx).input_active(cx) {
            return false;
        }
        if key == "escape" {
            if self.pending.is_some() {
                self.stop_output(cx);
                cx.notify();
                return true;
            }
            if self.toolbar.update(cx, |bar, cx| bar.cancel(cx)) || self.cancel_gesture(cx) {
                return true;
            }
            if self
                .canvas
                .update(cx, |canvas, cx| canvas.key(Key::Escape, cx))
            {
                return true;
            }
            if self.editing {
                cx.emit(PictureEvent::EndEdit);
            } else if self.tools {
                self.toggle_tools(cx);
            } else {
                self.request_close(window, cx);
            }
            return true;
        }
        let menu =
            !ctrl && !alt && ((shift && key == "f10") || matches!(key, "menu" | "contextmenu"));
        let browse = !alt && ctrl && matches!(key, "0" | "=" | "+" | "-");
        if self.blocked() && !(self.recognizing() && self.gesture.is_none() && (browse || menu)) {
            return false;
        }
        if menu {
            self.release_gesture(cx);
            if self.pin.is_some() {
                cx.emit(PictureEvent::Menu {
                    client: self.menu_client(self.layout.center()),
                });
            } else {
                self.focus.focus(window, cx);
                window.dispatch_action(Box::new(gpui_kit::component::menu::ShowContextMenu), cx);
            }
            return true;
        }
        if alt {
            return false;
        }
        if ctrl {
            match key {
                "c" => return self.output(OutputKind::Copy, cx),
                "s" => {
                    return self.output(
                        if shift && self.document.origin() == lexift_picture::Origin::LongCapture {
                            OutputKind::Quick
                        } else if shift {
                            OutputKind::SaveAs
                        } else {
                            OutputKind::Save
                        },
                        cx,
                    );
                }
                "0" => {
                    if self.passive_state().is_some() {
                        cx.emit(PictureEvent::PinAction(PinAction::Fit))
                    } else {
                        self.fit_view(cx)
                    }
                }
                "z" | "y" => {
                    self.history(key == "y" || shift, cx);
                }
                "=" | "+" if self.passive_state().is_none() => {
                    self.zoom(self.layout.view.next_scale(true), cx)
                }
                "-" if self.passive_state().is_none() => {
                    self.zoom(self.layout.view.next_scale(false), cx)
                }
                _ => return false,
            }
            return true;
        }
        if self.passive_state().is_some() {
            return false;
        }
        if matches!(key, "space" | " ") {
            if self.canvas.read(cx).editor().has_draft() {
                return false;
            }
            if !self.tools {
                self.toggle_tools(cx)
            } else if self.canvas.read(cx).tool() == Tool::Select {
                self.set_tool(self.selected_tool, cx)
            } else {
                self.set_tool(Tool::Select, cx)
            }
            return true;
        }
        if shift
            && key.chars().count() == 1
            && let Some(tool) = key.chars().next().and_then(Tool::shortcut)
        {
            if self.canvas.read(cx).editor().has_draft() {
                return false;
            }
            self.tools = true;
            self.set_tool(tool, cx);
            return true;
        }
        let edit = match key {
            "backspace" => Key::Backspace,
            "delete" => Key::Delete,
            "left" => Key::Nudge(-1, 0),
            "right" => Key::Nudge(1, 0),
            "up" => Key::Nudge(0, -1),
            "down" => Key::Nudge(0, 1),
            _ => return false,
        };
        self.canvas.update(cx, |canvas, cx| canvas.key(edit, cx))
    }
    pub(super) fn history(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.canvas.read(cx).editor().has_draft() {
            self.canvas.update(cx, |canvas, cx| canvas.cancel(cx));
            return;
        }
        self.change(if redo { Change::Redo } else { Change::Undo }, cx);
    }
    pub(super) fn toggle_tools(&mut self, cx: &mut Context<Self>) {
        if self.blocked() || self.draft.is_some() {
            return;
        }
        self.tools = !self.tools;
        self.set_tool(
            if self.tools {
                self.selected_tool
            } else {
                Tool::Select
            },
            cx,
        );
        cx.notify();
    }
}
fn pin_anchor(pin: PinState, p: [f64; 2]) -> [f64; 2] {
    let b = pin.placement.bounds();
    [f64::from(b.left) + p[0], f64::from(b.top) + p[1]]
}

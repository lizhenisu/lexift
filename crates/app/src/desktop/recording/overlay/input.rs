//! Only this capture-excluded surface receives drawing input. Its HWND is
//! clipped to the physical recording rectangle, including negative origins.
use super::*;
use gpui_kit::prelude::FluentBuilder as _;
use lexift_annotation_ui::Key;

pub(super) struct Plane {
    pub(super) controls: Entity<AnnotationView>,
    pub(super) active: bool,
    document: Entity<Canvas>,
    bounds: Region,
    scale: f32,
    focus: FocusHandle,
    send: SendEvent,
    _blur: Subscription,
    _layout: Subscription,
}
impl Plane {
    pub(super) fn new(
        document: Entity<Canvas>,
        bounds: Region,
        scale: f32,
        send: SendEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let controls = cx.new(|cx| {
            let mut layer = AnnotationView::new(document.clone(), bounds, w, cx);
            layer.set_recording_layer(RecordingLayer::Controls, cx);
            layer.set_scale(scale, cx);
            layer
        });
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let blur = cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() && this.active {
                // Windows raises the activated topmost input surface above
                // its siblings. Restore the tools without taking key focus.
                let _ = this.send.try_send(Message::PlaneActivated);
            } else if !w.is_window_active() && this.document.read(cx).dragging() {
                this.document.update(cx, |doc, cx| doc.cancel(cx));
            }
        });
        let layout = cx.observe_window_bounds(w, |this, w, _| {
            if NativeWindow::from_window(w)
                .and_then(|n| n.bounds())
                .ok()
                .is_some_and(|b| b != placement::native(this.bounds))
            {
                let _ = this.send.try_send(Message::Lost);
            }
        });
        Self {
            controls,
            document,
            bounds,
            scale,
            focus,
            send,
            active: false,
            _blur: blur,
            _layout: layout,
        }
    }
    fn point(&self, p: Point<Pixels>) -> (f32, f32) {
        let r = self.bounds;
        (
            (r.left as f32 + p.x.as_f32() * self.scale).clamp(r.left as f32, (r.right - 1) as f32),
            (r.top as f32 + p.y.as_f32() * self.scale).clamp(r.top as f32, (r.bottom - 1) as f32),
        )
    }
    fn down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.active || self.document.read(cx).text_editing() {
            return;
        }
        self.focus.focus(w, cx);
        self.document.update(cx, |doc, cx| {
            if e.click_count >= 2 && doc.finish_polyline(cx) {
                return;
            }
            doc.begin(self.point(e.position), self.scale, cx);
        });
    }
    fn up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.active && self.document.read(cx).dragging() {
            self.document.update(cx, |doc, cx| {
                doc.finish(self.point(e.position), e.modifiers.shift, cx)
            });
        }
    }
    fn back(&mut self, cx: &mut Context<Self>) {
        if !self.document.update(cx, |doc, cx| doc.key(Key::Escape, cx)) {
            let _ = self
                .send
                .try_send(Message::Toolbar(bar::ToolbarEvent::Drawing(false)));
        }
    }
    fn keyboard(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.active || self.document.read(cx).text_editing() {
            return;
        }
        let stroke = &event.keystroke;
        let m = stroke.modifiers;
        if m.alt || m.platform {
            return;
        }
        let key = match (m.control, stroke.key.as_str()) {
            (false, "escape") => {
                self.back(cx);
                cx.stop_propagation();
                return;
            }
            (true, "z") if m.shift => Key::ShiftUndo,
            (true, "z") => Key::Undo,
            (true, "y") => Key::Redo,
            (false, "backspace") => Key::Backspace,
            (false, "delete") => Key::Delete,
            (false, "left") => Key::Nudge(-1, 0),
            (false, "right") => Key::Nudge(1, 0),
            (false, "up") => Key::Nudge(0, -1),
            (false, "down") => Key::Nudge(0, 1),
            _ => return,
        };
        if self.document.update(cx, |doc, cx| doc.key(key, cx)) {
            cx.stop_propagation();
        }
    }
}
impl Render for Plane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = cx.global::<Appearance>().language();
        let color = if self.active {
            cx.theme().primary
        } else {
            cx.theme().danger
        };
        div()
            .id("record-boundary")
            .test_support()
            .accessibility_id("record-boundary")
            .role(Role::Group)
            .aria_label(language.text("录制区域", "Recording area"))
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor(CursorStyle::Crosshair)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::keyboard))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.back(cx)),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if !this.active || this.document.read(cx).text_editing() {
                    return;
                }
                let p = this.point(e.position);
                this.document.update(cx, |doc, cx| {
                    if doc.dragging() && e.pressed_button != Some(MouseButton::Left) {
                        doc.cancel(cx);
                    } else {
                        doc.update(p, e.modifiers.shift, cx);
                    }
                });
            }))
            .when(self.active, |r| r.child(self.controls.clone()))
            .child(div().absolute().inset_0().border_2().border_color(color))
    }
}

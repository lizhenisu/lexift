//! A physical display is one viewport into the shared desktop document.
//! The application owns native hit testing and the lifetime of all planes.
use crate::{AnnotationView, Canvas, Key, Tool, ViewEvent};
use gpui_kit::*;
use lexift_annotation::{Hit, Kind, Session};
use lexift_capture::Rect;
use lexift_ui::Appearance;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DesktopEvent {
    View(ViewEvent),
    Save,
    ReturnToPointer,
}

/// The origin and scale belong to the window that received the press.
/// A drag beyond its edge keeps physical coordinates on adjacent monitors.
pub struct DesktopPlane {
    canvas: Entity<Canvas>,
    view: Entity<AnnotationView>,
    display: Rect,
    scale: f32,
    focus: FocusHandle,
    held: Option<CursorStyle>,
    cursor: CursorStyle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DesktopEvent> for DesktopPlane {}

impl DesktopPlane {
    pub fn new(
        canvas: Entity<Canvas>,
        display: Rect,
        scale: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = cx.new(|cx| {
            let mut ink = AnnotationView::new(canvas.clone(), display, w, cx);
            ink.set_scale(scale, cx);
            ink
        });
        let ready = cx.subscribe(&view, |_, _, event: &ViewEvent, cx| {
            cx.emit(DesktopEvent::View(*event))
        });
        let blur = cx.observe_window_activation(w, |this, w, cx| {
            if !w.is_window_active() {
                this.cancel_held(cx);
                this.canvas.update(cx, |v, cx| v.pointer_left(cx));
            }
        });
        let tool = cx.subscribe(&canvas, |this, _, event: &crate::CanvasEvent, cx| {
            if let crate::CanvasEvent::ToolChanged(_) = event {
                this.held = None;
                this.cursor = CursorStyle::Crosshair;
                cx.notify();
            }
        });
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        Self {
            canvas,
            view,
            display,
            scale,
            focus,
            held: None,
            cursor: CursorStyle::Crosshair,
            _subscriptions: vec![ready, blur, tool],
        }
    }
    pub fn revision(&self, cx: &App) -> Option<u64> {
        self.view.read(cx).revision()
    }
    pub fn pause(&self, cx: &mut App) {
        self.view.update(cx, |v, cx| v.cancel(cx));
    }
    pub fn resume(&self, cx: &mut App) {
        self.view.update(cx, |v, cx| v.refresh(cx));
    }
    pub fn draft_snapshot(&self, cx: &App) -> Option<Session> {
        self.view.read(cx).draft_snapshot(cx)
    }
    pub fn commit_input(&self, cx: &mut App) -> bool {
        self.view.update(cx, |v, cx| v.commit_input(cx))
    }
    fn point(&self, p: Point<Pixels>) -> (f32, f32) {
        (
            self.display.left as f32 + p.x.as_f32() * self.scale,
            self.display.top as f32 + p.y.as_f32() * self.scale,
        )
    }
    fn cancel_held(&mut self, cx: &mut Context<Self>) {
        if self.held.take().is_some() && self.canvas.read(cx).dragging() {
            self.canvas.update(cx, |c, cx| c.cancel(cx));
            cx.notify();
        }
    }
    fn down(&mut self, event: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let canvas = self.canvas.read(cx);
        if canvas.text_editing() {
            self.canvas
                .update(cx, |canvas, cx| canvas.accept_inline(cx));
            cx.stop_propagation();
            return;
        }
        if canvas.tool() == Tool::Select || canvas.dragging() {
            return;
        }
        let at = self.point(event.position);
        let cursor = canvas.pointer_style(at, self.scale);
        self.focus.focus(w, cx);
        if self.canvas.update(cx, |c, cx| {
            if event.click_count >= 2 && c.finish_polyline(cx) {
                return false;
            }
            c.begin(at, self.scale, cx)
        }) {
            self.held = Some(if cursor == CursorStyle::OpenHand {
                CursorStyle::ClosedHand
            } else {
                cursor
            });
            cx.notify();
        }
    }
    fn motion(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.held.is_some() && event.pressed_button != Some(MouseButton::Left) {
            self.cancel_held(cx);
            return;
        }
        let canvas = self.canvas.read(cx);
        if canvas.tool() == Tool::Select
            || canvas.text_editing()
            || (self.held.is_none() && canvas.dragging())
        {
            return;
        }
        let at = self.point(event.position);
        let cursor = self
            .held
            .unwrap_or_else(|| canvas.pointer_style(at, self.scale));
        if self.cursor != cursor {
            self.cursor = cursor;
            cx.notify();
        }
        self.canvas
            .update(cx, |c, cx| c.update(at, event.modifiers.shift, cx));
    }
    fn release(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.held.take().is_none() {
            return;
        }
        let at = self.point(event.position);
        self.cursor = self.canvas.update(cx, |c, cx| {
            if c.dragging() {
                c.finish(at, event.modifiers.shift, cx);
            }
            c.pointer_style(at, self.scale)
        });
        cx.notify();
    }
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.canvas.read(cx).text_editing() {
            return;
        }
        self.held = None;
        if !self.canvas.update(cx, |c, cx| c.key(Key::Escape, cx)) {
            cx.emit(DesktopEvent::ReturnToPointer)
        }
    }
    fn keyboard(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = k.modifiers;
        if m.alt || m.platform {
            return;
        }
        if m.control && !m.shift && k.key == "s" {
            if !e.is_held {
                cx.emit(DesktopEvent::Save);
            }
            cx.stop_propagation();
            return;
        }
        if self.canvas.read(cx).text_editing() {
            return;
        }
        let key = match (m.control, k.key.as_str()) {
            (false, "escape") if !e.is_held => {
                self.back(cx);
                cx.stop_propagation();
                return;
            }
            (true, "z") if m.shift => Key::ShiftUndo,
            (true, "z") => Key::Undo,
            (true, "y") => Key::Redo,
            (false, "delete") => Key::Delete,
            (false, "backspace") => Key::Backspace,
            (false, "up") => Key::Nudge(0, -1),
            (false, "down") => Key::Nudge(0, 1),
            (false, "left") => Key::Nudge(-1, 0),
            (false, "right") => Key::Nudge(1, 0),
            _ => return,
        };
        if self.canvas.update(cx, |c, cx| c.key(key, cx)) {
            cx.stop_propagation();
        }
    }
}
impl Render for DesktopPlane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        div()
            .id("annotation-plane")
            .test_support()
            .accessibility_id("annotation-plane")
            .role(Role::Group)
            .aria_label(lang.text("屏幕标注", "Screen annotations"))
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .cursor(self.held.unwrap_or(self.cursor))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_down(MouseButton::Right, cx.listener(|s, _, _, cx| s.back(cx)))
            .on_mouse_move(cx.listener(Self::motion))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release))
            .on_key_down(cx.listener(Self::keyboard))
            .child(self.view.clone())
    }
}

impl Canvas {
    pub fn pointer_style(&self, at: (f32, f32), scale: f32) -> CursorStyle {
        use CursorStyle::*;
        if self.tool() == Tool::Select {
            return Arrow;
        }
        if self.editor.has_draft()
            || matches!(self.tool(), Tool::EraserBrush | Tool::EraserRectangle)
        {
            return Crosshair;
        }
        let handle = match self.editor.session().hit(at, scale) {
            Some(Hit::Object(_)) => return OpenHand,
            Some(Hit::Handle(i)) => i,
            None => return Crosshair,
        };
        let Some(item) = self.editor.selected() else {
            return Crosshair;
        };
        match item.kind {
            Kind::Text if handle == 3 => ResizeUpLeftDownRight,
            Kind::Text | Kind::Sequence => PointingHand,
            Kind::Arrow | Kind::Polyline | Kind::HighlightLine => ClosedHand,
            _ if handle >= 8 && item.kind != Kind::Magnifier => PointingHand,
            _ => match handle % 8 {
                1 | 6 => ResizeUpDown,
                3 | 4 => ResizeLeftRight,
                0 | 7 => ResizeUpLeftDownRight,
                _ => ResizeUpRightDownLeft,
            },
        }
    }
}

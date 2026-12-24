use super::*;
use crate::scene::{Paint, Space, pointer_image};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        kbd::Kbd,
        v_flex,
    },
    prelude::FluentBuilder as _,
};
use lexift_annotation_ui::{Action as Edit, AnnotationView, Toolbar, ToolbarEvent, ViewEvent};
use lexift_screen_ui::Surface;

mod controls;
mod options;
pub struct Viewport {
    index: usize,
    board: Entity<Board>,
    focus: FocusHandle,
    tab_held: bool,
    surface: Surface,
    cursor: Option<(Rect, Arc<RenderImage>)>,
    tools: Entity<Toolbar>,
    style: Entity<style::Controls>,
    ink: Entity<AnnotationView>,
    shift: Point<Pixels>,
    _subscriptions: Vec<Subscription>,
}

impl Viewport {
    pub fn new(
        index: usize,
        board: Entity<Board>,
        surface: Surface,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let display = surface.bounds();
        let canvas = board.read(cx).canvas.clone();
        let cursor = pointer_image(board.read(cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let ink = cx.new(|cx| AnnotationView::new(canvas.clone(), display, window, cx));
        let tools = cx.new(|cx| {
            let mut tools = Toolbar::new(canvas, window, cx);
            tools.set_max_width(display.width() as f32 / surface.scale() - 24., cx);
            tools.set_actions(
                &[
                    Edit::Back,
                    Edit::Ocr,
                    Edit::LongCapture,
                    Edit::Record,
                    Edit::Pin,
                    Edit::Save,
                    Edit::Copy,
                ],
                cx,
            );
            let weak = board.downgrade();
            let target = focus.clone();
            tools.set_overflow(
                move |menu, _, cx| options::menu(menu, weak.clone(), index, target.clone(), cx),
                cx,
            );
            tools
        });
        let style = cx.new(|cx| {
            style::Controls::new(board.clone(), index, display, focus.clone(), window, cx)
        });
        let watch = cx.observe(&board, |this, board, cx| {
            let selected = board.read(cx).selection.confirmed();
            let dragging = board.read(cx).selection.dragging();
            if !dragging {
                this.ink.update(cx, |ink, cx| ink.set_clip(selected, cx));
            }
            if selected.is_none() {
                this.shift = point(px(0.), px(0.));
            }
            cx.notify();
        });
        let canvas_events = cx.subscribe(&ink, |this, _, event: &ViewEvent, cx| {
            let b = this.board.read(cx);
            let active = b.canvas.read(cx).revision();
            match *event {
                ViewEvent::Failed { revision } if active == revision => {
                    this.board.update(cx, |b, cx| {
                        b.note(
                            "标注预览失败，请撤销后重试",
                            "Annotation preview failed. Undo and retry.",
                            cx,
                        )
                    });
                }
                ViewEvent::FrameRequired { revision }
                    if active == revision && b.canvas.read(cx).source().is_none() =>
                {
                    let source = b.selection.frozen().clone();
                    b.canvas
                        .clone()
                        .update(cx, |c, cx| c.replace_source(Some(source), cx));
                }
                _ => {}
            }
        });
        let toolbar = cx.subscribe_in(
            &tools,
            window,
            |this, _, event: &ToolbarEvent, window, cx| {
                if this.board.read(cx).host != this.index {
                    return;
                }
                match *event {
                    ToolbarEvent::MoveBy(delta) => {
                        this.shift += delta;
                        cx.notify();
                    }
                    ToolbarEvent::Resized(_) => cx.notify(),
                    ToolbarEvent::Action(edit) => {
                        this.focus.focus(window, cx);
                        let action = match edit {
                            Edit::Back => Action::Back,
                            Edit::Copy => Action::Copy,
                            Edit::Pin => Action::Pin,
                            Edit::Record => Action::Record,
                            Edit::Save => Action::Save,
                            Edit::Ocr => Action::Recognize,
                            Edit::OutputOptions => Action::Options,
                            Edit::LongCapture => Action::Scroll,
                            Edit::ClipboardPin => Action::ClipboardPin,
                            Edit::OpenImage => Action::OpenImage,
                            Edit::Close => {
                                this.board.update(cx, |b, cx| b.cancel(cx));
                                return;
                            }
                        };
                        this.board.update(cx, |b, cx| b.request(action, cx));
                    }
                }
            },
        );
        let released = cx.on_release(|this, cx| {
            this.surface.retire(cx);
            if let Some((_, image)) = this.cursor.take() {
                cx.drop_image(image, None);
            }
        });
        // The Kit root binds plain Tab to focus traversal before on_key_down.
        // Claim it only on the focused, unconfirmed rectangle canvas. Editors,
        // toolbar buttons and siblings keep their normal traversal semantics.
        let owner = cx.weak_entity();
        let handle = window.window_handle();
        let tab = cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle() != handle
                || event.keystroke.key != "tab"
                || event.keystroke.modifiers != Modifiers::default()
            {
                return;
            }
            let _ = owner.update(cx, |this, cx| {
                if !this.focus.is_focused(w) || this.typing(cx) {
                    return;
                }
                if this.tab_held || this.board.update(cx, |b, cx| b.toggle_targets(cx)) {
                    this.tab_held = true;
                    cx.stop_propagation();
                }
            });
        });
        let blur = cx.on_blur(&focus, window, |this, _, _| this.tab_held = false);
        let activation = cx.observe_window_activation(window, |this, w, cx| {
            if !w.is_window_active() {
                this.tab_held = false;
            }
            if !w.is_window_active() && this.board.read(cx).active() {
                this.board.update(cx, |_, cx| cx.emit(Event::Focus));
            }
        });
        let resize = cx.observe_window_bounds(window, |this, w, cx| {
            let scale = w.scale_factor();
            this.ink.update(cx, |ink, cx| ink.set_scale(scale, cx));
            if !this.board.read(cx).active() {
                return;
            }
            let s = w.viewport_size();
            let bounds = this.surface.bounds();
            if ((s.width.as_f32() * scale).round() as u32).abs_diff(bounds.width()) > 1
                || ((s.height.as_f32() * scale).round() as u32).abs_diff(bounds.height()) > 1
                || (this.surface.scale() - scale).abs() > 0.01
            {
                this.board
                    .update(cx, |_, cx| cx.emit(Event::ChangedDisplay));
            }
        });
        Self {
            index,
            board,
            surface,
            cursor,
            focus,
            tab_held: false,
            ink,
            tools,
            style,
            shift: point(px(0.), px(0.)),
            _subscriptions: vec![
                watch,
                canvas_events,
                toolbar,
                released,
                activation,
                resize,
                tab,
                blur,
            ],
        }
    }
    /// Staging happens only while the entire native window group is hidden.
    /// Do not retire the old textures until every sibling reports a first paint.
    pub fn swap_surface(&mut self, surface: Surface, cx: &mut Context<Self>) -> Surface {
        cx.notify();
        std::mem::replace(&mut self.surface, surface)
    }
    pub fn sync_pointer(&mut self, cx: &mut Context<Self>) {
        if let Some((_, image)) = self.cursor.take() {
            cx.drop_image(image, None);
        }
        self.cursor = pointer_image(self.board.read(cx));
        cx.notify();
    }
    pub fn painted(&self) -> bool {
        self.surface.presented()
    }
    pub fn focus_canvas(&self, window: &mut Window, cx: &mut App) {
        if !self.typing(cx) {
            self.focus.focus(window, cx);
        }
    }
    fn typing(&self, cx: &App) -> bool {
        let board = self.board.read(cx);
        board.style.editing_color()
            || self.tools.read(cx).input_active(cx)
            || board.canvas.read(cx).text_editing()
    }
    fn image(&self, space: Space, cx: &App) -> impl IntoElement + use<> {
        let board = self.board.read(cx);
        let selection = &board.selection;
        let trace = match selection.mode() {
            Mode::Freehand => selection.trace().points.clone(),
            Mode::Polygon => selection.contour().to_owned(),
            _ => Vec::new(),
        };
        let shown = board.candidate();
        let mask = if selection.mode() != Mode::Rectangle {
            selection.preview_mask()
        } else {
            None
        };
        let rect = mask
            .as_ref()
            .and_then(|m| m.bounds())
            .or_else(|| selection.bounds())
            .or(shown);
        let cursor = self.cursor.clone().filter(|_| board.cursor_visible);
        let paint = Paint {
            surface: self.surface.clone(),
            pointer: board.pointer,
            guides: board.guides,
            rect,
            additional: board.batch_rects(),
            mask,
            trace,
            handles: !board.batch_locked()
                && selection.mode() == Mode::Rectangle
                && selection.confirmed().is_some()
                && !selection.dragging()
                && board.canvas.read(cx).tool() == Tool::Select,
            edge: cx.theme().primary,
            scale: space.scale,
            cursor: cursor.as_ref().map(|v| v.1.clone()),
            cursor_bounds: cursor.map(|v| v.0),
        };
        let weak = self.board.downgrade();
        let index = self.index;
        canvas(
            |_, _, _| {},
            move |bounds, _, w, cx| {
                paint.render(bounds, w);
                let _ = weak.update(cx, |board, _| {
                    if index == board.host {
                        board.drawn = shown.map(|r| (index, r));
                    }
                });
                // The first client keeps the pointer capture outside its own
                // bounds, including the physically different scale of a neighbour.
                let moves = weak.clone();
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && e.pressed_button == Some(MouseButton::Left) {
                        let _ = moves.update(cx, |b, cx| {
                            if b.selection.dragging() || b.canvas.read(cx).dragging() {
                                b.motion(space.physical(e.position), e.modifiers, cx);
                            }
                        });
                    }
                });
                let release = weak.clone();
                w.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && e.button == MouseButton::Left {
                        let _ = release.update(cx, |b, cx| {
                            b.release(space.physical(e.position), e.modifiers, cx)
                        });
                    }
                });
            },
        )
        .size_full()
    }
}

impl Render for Viewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let space = Space {
            bounds: self.surface.bounds(),
            scale: window.scale_factor(),
        };
        let lang = cx.global::<Appearance>().language();
        let b = self.board.read(cx);
        let editing = b.selection.confirmed().is_some();
        let canvas = b.canvas.read(cx);
        let drawing =
            editing && b.selection.adjustment().is_none() && canvas.tool() != Tool::Select;
        let cursor = if b.batch_locked() {
            CursorStyle::Arrow
        } else if drawing {
            if canvas.dragging()
                || b.selection
                    .confirmed()
                    .is_some_and(|r| r.contains(b.pointer))
            {
                canvas.pointer_style((b.pointer.x as f32, b.pointer.y as f32), space.scale)
            } else {
                CursorStyle::Arrow
            }
        } else {
            match b.selection.editor().hit(b.pointer, space.scale, true) {
                Some(lexift_capture::RegionAdjustment::Move) => CursorStyle::ClosedHand,
                Some(lexift_capture::RegionAdjustment::Resize(index)) => match index {
                    1 | 6 => CursorStyle::ResizeUpDown,
                    3 | 4 => CursorStyle::ResizeLeftRight,
                    0 | 7 => CursorStyle::ResizeUpLeftDownRight,
                    _ => CursorStyle::ResizeUpRightDownLeft,
                },
                None => CursorStyle::Crosshair,
            }
        };
        let image = self.image(space, cx);
        let controls = self.controls(space, lang, window, cx);
        let plane = div()
            .absolute()
            .inset_0()
            .id("capture-plane")
            .cursor(cursor)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    if this.board.read(cx).canvas.read(cx).text_editing() {
                        let canvas = this.board.read(cx).canvas.clone();
                        canvas.update(cx, |canvas, cx| canvas.accept_inline(cx));
                        cx.stop_propagation();
                        return;
                    }
                    this.focus.focus(w, cx);
                    this.board.update(cx, |b, cx| {
                        b.press(
                            space.physical(e.position),
                            space.scale,
                            e.click_count == 2,
                            cx,
                        )
                    });
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.board
                        .update(cx, |b, cx| b.secondary(space.physical(e.position), cx));
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.board.update(cx, |b, cx| {
                        if b.selection.filled(space.physical(e.position)) {
                            b.request(Action::Pin, cx)
                        }
                    });
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button.is_none() {
                    this.board.update(cx, |b, cx| {
                        b.motion(space.physical(e.position), e.modifiers, cx)
                    });
                }
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let ticks = match e.delta {
                    ScrollDelta::Lines(lines) => lines.y / 3.,
                    ScrollDelta::Pixels(p) => p.y.as_f32() / 48.,
                };
                this.board.update(cx, |b, cx| b.wheel(ticks, cx));
            }))
            .child(image)
            .when(editing, |plane| {
                plane.child(div().absolute().inset_0().child(self.ink.clone()))
            });
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .id("capture-screen")
            .accessibility_id("capture-screen")
            .role(Role::Group)
            .aria_label(lang.text("截图选区", "Screen selection"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if this.style.update(cx, |s, cx| s.key_down(e, w, cx)) {
                    cx.stop_propagation();
                    return;
                }
                if this.typing(cx) {
                    return;
                }
                if e.keystroke.key == "escape" && this.tools.update(cx, |t, cx| t.cancel(cx)) {
                    this.focus.focus(w, cx);
                    cx.stop_propagation();
                    return;
                }
                this.board
                    .update(cx, |b, cx| b.key(e, w.modifiers().shift, cx));
                cx.stop_propagation();
            }))
            .on_key_up(cx.listener(|this, e: &KeyUpEvent, w, cx| {
                if e.keystroke.key == "tab" {
                    this.tab_held = false;
                }
                if this.style.update(cx, |s, cx| s.key_up(e, w, cx)) {
                    cx.stop_propagation();
                    return;
                }
                if !this.typing(cx) {
                    this.board
                        .update(cx, |b, cx| b.key_up(&e.keystroke.key, cx));
                }
            }))
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                if !this.typing(cx) {
                    this.board.update(cx, |b, cx| b.modifiers(e.modifiers, cx));
                }
            }))
            .child(plane)
            .child(self.style.clone())
            .children(controls)
    }
}

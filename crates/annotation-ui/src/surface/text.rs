//! A single native input entity, mounted only on the screen that owns the anchor.
use super::*;
use crate::labels::Label;
use gpui_kit::{
    AnyElement, Focusable as _, InteractiveElement as _, MouseButton, Role,
    StatefulInteractiveElement as _, TestSupportExt as _, WeakFocusHandle,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Textarea, TextareaState},
        v_flex,
    },
    prelude::FluentBuilder as _,
};
use lexift_annotation::{Kind, TextRequest};

pub(super) struct Inline {
    request: TextRequest,
    input: Entity<TextareaState>,
    previous: Option<WeakFocusHandle>,
    _keys: Subscription,
    _locale: Subscription,
    error: bool,
}

impl AnnotationView {
    pub(super) fn edit_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.inline.take();
        let Some(request) = self.canvas.read(cx).text_request() else {
            // A removed text input otherwise leaves no path for the next
            // canvas shortcut. A later click or another display owns its
            // own focus and must never be redirected by this retirement.
            if let Some(field) = old
                && field.input.read(cx).focus_handle(cx).is_focused(window)
                && let Some(previous) = field.previous.and_then(|handle| handle.upgrade())
            {
                previous.focus(window, cx);
            }
            cx.notify();
            return;
        };
        let at = lexift_capture::Point {
            x: request.at.0.floor() as i32,
            y: request.at.1.floor() as i32,
        };
        let owner = self
            .canvas
            .read(cx)
            .monitors
            .iter()
            .map(|(r, _)| *r)
            .find(|r| r.contains(at))
            .or_else(|| {
                self.canvas
                    .read(cx)
                    .monitors
                    .iter()
                    .min_by_key(|(r, _)| {
                        u64::from(at.x.abs_diff(at.x.clamp(r.left, r.right - 1)))
                            + u64::from(at.y.abs_diff(at.y.clamp(r.top, r.bottom - 1)))
                    })
                    .map(|(r, _)| *r)
            });
        if owner.is_some_and(|r| {
            r != self.viewport.display && self.viewport.display.intersection(r).is_none()
        }) {
            return;
        }
        let previous = window.focused(cx).map(|handle| handle.downgrade());
        let label = Label::EditText.get(cx);
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .soft_wrap(true)
                .placeholder(label)
                .default_value(request.text.content.clone())
        });
        let id = window.window_handle();
        let weak = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |stroke, window, cx| {
            if id != window.window_handle() {
                return;
            }
            let key = &stroke.keystroke;
            let commit = key.key == "enter"
                && key.modifiers.control
                && !key.modifiers.alt
                && !key.modifiers.shift
                && !key.modifiers.platform;
            let cancel = key.key == "escape" && key.modifiers == Default::default();
            if !(commit || cancel) {
                return;
            }
            let _ = weak.update(cx, |this, cx| {
                if this
                    .inline
                    .as_ref()
                    .is_none_or(|form| form.input.read(cx).is_composing())
                {
                    return;
                }
                cx.stop_propagation();
                this.submit(commit, cx);
            });
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        // Mount this observer only while this particular display owns the
        // editor. A language change must never reconstruct a composing field.
        let locale = cx.observe_global_in::<lexift_ui::Appearance>(window, |view, window, cx| {
            if let Some(form) = &view.inline {
                let hint = Label::EditText.get(cx);
                form.input
                    .update(cx, |state, cx| state.set_placeholder(hint, window, cx));
                cx.notify();
            }
        });
        self.inline = Some(Inline {
            previous,
            input,
            request,
            error: false,
            _keys: keys,
            _locale: locale,
        });
        cx.notify();
    }
    /// Only the display that owns the draft may snapshot it for desktop export.
    pub fn draft_snapshot(&self, cx: &App) -> Option<Session> {
        let field = self.inline.as_ref()?;
        let input = field.input.read(cx);
        if input.is_composing() {
            return None;
        }
        self.canvas
            .read(cx)
            .editor()
            .snapshot_with_text(&field.request, &input.value())
    }
    pub fn commit_input(&mut self, cx: &mut Context<Self>) -> bool {
        if self.inline.is_some() {
            self.submit(true, cx);
        }
        !self.canvas.read(cx).text_editing()
    }
    fn submit(&mut self, commit: bool, cx: &mut Context<Self>) {
        let Some(field) = self.inline.as_mut() else {
            return;
        };
        if field.input.read(cx).is_composing() {
            return;
        }
        let mut text = field.request.text.clone();
        text.content = field.input.read(cx).value().to_string();
        if !commit || (field.request.target.is_none() && text.content.is_empty()) {
            self.canvas.update(cx, |doc, cx| doc.cancel(cx));
        } else if !self
            .canvas
            .update(cx, |doc, cx| doc.commit_text(&field.request, text, cx))
        {
            field.error = true;
            cx.notify();
        }
    }
    pub(super) fn inline_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.inline.as_ref()?;
        let origin = self.viewport.display;
        let factor = self.viewport.scale;
        let width = origin.width() as f32 / factor;
        let height = origin.height() as f32 / factor;
        let panel_w = width.clamp(1., 348.);
        let panel_h = height.min(if field.error { 180. } else { 150. });
        let x = ((field.request.at.0 - origin.left as f32) / factor - 9.)
            .clamp(0., (width - panel_w).max(0.));
        let y = ((field.request.at.1 - origin.top as f32) / factor - 9.)
            .clamp(0., (height - panel_h).max(0.));
        Some(
            v_flex()
                .id("anno-text-editor")
                .test_support()
                .accessibility_id("anno-text-editor")
                .role(Role::Group)
                .aria_label(Label::EditText.get(cx))
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(panel_w))
                .h(px(panel_h))
                .p_2()
                .gap_2()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().primary)
                .bg(cx.theme().background)
                .shadow_md()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    Textarea::new(&field.input)
                        .appearance(false)
                        .w_full()
                        .h(px(88.))
                        .aria_label(Label::Text.get(cx))
                        .accessibility_id("anno-text-input"),
                )
                .when(field.error, |view| {
                    view.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(Label::TextError.get(cx)),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .justify_end()
                        .child(
                            Button::new("anno-text-cancel")
                                .small()
                                .ghost()
                                .label(Label::Cancel.get(cx))
                                .accessibility_id("anno-text-cancel")
                                .on_click(cx.listener(|this, _, _, cx| this.submit(false, cx))),
                        )
                        .child(
                            Button::new("anno-text-done")
                                .small()
                                .primary()
                                .label(Label::Done.get(cx))
                                .accessibility_id("anno-text-done")
                                .tooltip("Ctrl+Enter")
                                .on_click(cx.listener(|this, _, _, cx| this.submit(true, cx))),
                        ),
                )
                .into_any_element(),
        )
    }
    pub(super) fn handles(&self, cx: &App) -> Vec<AnyElement> {
        let Some(frame) = &self.shown else {
            return vec![];
        };
        let Some(item) = frame
            .session
            .selected
            .and_then(|i| frame.session.objects.get(i))
        else {
            return vec![];
        };
        if self.inline.is_some() {
            return vec![];
        }
        let mut controls = Vec::new();
        let scale = self.viewport.scale;
        let origin = self.viewport.display;
        let Some(viewport) = self.viewport.visible() else {
            return vec![];
        };
        for (i, (x, y)) in item.edit_handles(scale).into_iter().enumerate() {
            let (symbol, label) = match (item.kind, i) {
                (Kind::Text, 0) => (IconName::RotateCw, Label::Rotate),
                (Kind::Text, 1) | (Kind::Sequence, 2) => (IconName::Trash, Label::Delete),
                (Kind::Text, 2) | (Kind::Sequence, 3) => (IconName::Link2, Label::Link),
                (Kind::Text, 3) => (IconName::MoveDiagonal, Label::Resize),
                (Kind::Sequence, 0) => (IconName::Plus, Label::Increment),
                (Kind::Sequence, 1) => (IconName::Minus, Label::Decrement),
                (Kind::Sequence, 4) => (IconName::Type, Label::Caption),
                _ => continue,
            };
            if !viewport.contains(lexift_capture::Point {
                x: x.floor() as i32,
                y: y.floor() as i32,
            }) {
                continue;
            }
            let danger = label == Label::Delete;
            controls.push(
                div()
                    .id(("anno-handle", i))
                    .role(Role::Group)
                    .aria_label(label.get(cx))
                    .absolute()
                    .left(px((x - origin.left as f32) / scale - 9.))
                    .top(px((y - origin.top as f32) / scale - 9.))
                    .size(px(18.))
                    .flex()
                    .justify_center()
                    .items_center()
                    .rounded_sm()
                    .shadow_sm()
                    .bg(if danger {
                        cx.theme().danger
                    } else {
                        cx.theme().primary
                    })
                    .text_color(if danger {
                        cx.theme().danger_foreground
                    } else {
                        cx.theme().primary_foreground
                    })
                    .child(Icon::default().path(symbol.path()).size(px(13.)))
                    .into_any_element(),
            );
        }
        controls
    }
}

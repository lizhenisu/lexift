//! A single native input entity, mounted only on the screen that owns the anchor.
use super::*;
use crate::{EditInput, TextSurface, labels::Label};
use gpui_kit::{
    AnyElement, Focusable as _, InteractiveElement as _, Role, StatefulInteractiveElement as _,
    WeakFocusHandle,
    assets::IconName,
    component::{ActiveTheme as _, Icon},
};
use lexift_annotation::Kind;

pub(super) struct Inline {
    draft: EditInput,
    previous: Option<WeakFocusHandle>,
    _keys: Subscription,
}

impl AnnotationView {
    pub(super) fn edit_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.inline.take();
        let Some(request) = self.canvas.read(cx).text_request() else {
            // A removed text input otherwise leaves no path for the next
            // canvas shortcut. A later click or another display owns its
            // own focus and must never be redirected by this retirement.
            if let Some(field) = old
                && field
                    .draft
                    .field
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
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
        let draft = EditInput::new(request, window, cx, |view| {
            view.inline.as_mut().map(|form| &mut form.draft)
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
                    .is_none_or(|form| form.draft.field.read(cx).is_composing())
                {
                    return;
                }
                cx.stop_propagation();
                this.submit(commit, cx);
            });
        });
        self.inline = Some(Inline {
            previous,
            draft,
            _keys: keys,
        });
        cx.notify();
    }
    /// Only the display that owns the draft may snapshot it for desktop export.
    pub fn draft_snapshot(&self, cx: &App) -> Option<Session> {
        let draft = &self.inline.as_ref()?.draft;
        let input = draft.field.read(cx);
        if input.is_composing() || draft.too_long(cx) {
            return None;
        }
        self.canvas
            .read(cx)
            .editor()
            .snapshot_with_text(&draft.request, &input.value())
    }
    pub fn commit_input(&mut self, cx: &mut Context<Self>) -> bool {
        if self.inline.is_some() {
            self.submit(true, cx);
        }
        !self.canvas.read(cx).text_editing()
    }
    fn submit(&mut self, commit: bool, cx: &mut Context<Self>) {
        if let Some(field) = self.inline.as_mut() {
            field.draft.finish(commit, &self.canvas, cx);
        }
    }
    pub(super) fn inline_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let draft = &self.inline.as_ref()?.draft;
        let origin = self.viewport.display;
        let factor = self.viewport.scale;
        let anchor = draft.request.at;
        Some(draft.view(
            TextSurface::Screen,
            [
                (anchor.0 - origin.left as f32) / factor - 9.,
                (anchor.1 - origin.top as f32) / factor - 9.,
                origin.width() as f32 / factor,
                origin.height() as f32 / factor,
            ],
            cx,
            |view, commit, _, cx| view.submit(commit, cx),
        ))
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

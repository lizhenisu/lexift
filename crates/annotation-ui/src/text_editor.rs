//! Shared in-place editor for screen, picture and pin annotations.
//! Keep the same Kit field through validation, relabeling and composition.
use crate::{Canvas, labels::Label};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Role, StatefulInteractiveElement, Styled, Subscription, TestSupportExt, Window,
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        kbd::Kbd,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use lexift_annotation::{MAX_TEXT_BYTES, TextRequest};
use lexift_ui::Appearance;

#[derive(Clone, Copy)]
pub enum TextSurface {
    Screen,
    Picture,
}

pub struct EditInput {
    pub field: Entity<TextareaState>,
    pub request: TextRequest,
    problem: Option<Label>,
    _subscriptions: [Subscription; 2],
}

impl EditInput {
    pub fn new<T: 'static>(
        request: TextRequest,
        window: &mut Window,
        cx: &mut Context<T>,
        current: fn(&mut T) -> Option<&mut Self>,
    ) -> Self {
        let placeholder = Label::EditText.get(cx);
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .soft_wrap(true)
                .placeholder(placeholder)
                .default_value(request.text.content.clone())
        });
        let id = field.entity_id();
        let changes = cx.subscribe(&field, move |owner, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(draft) = current(owner)
                && draft.field.entity_id() == id
            {
                let problem =
                    (input.read(cx).text().len() > MAX_TEXT_BYTES).then_some(Label::TextLimit);
                if problem != draft.problem {
                    draft.problem = problem;
                    cx.notify();
                }
            }
        });
        let locale = cx.observe_global_in::<Appearance>(window, move |owner, window, cx| {
            if let Some(draft) = current(owner)
                && draft.field.entity_id() == id
            {
                let label = Label::EditText.get(cx);
                draft
                    .field
                    .update(cx, |input, cx| input.set_placeholder(label, window, cx));
                cx.notify();
            }
        });
        field.update(cx, |value, cx| value.focus(window, cx));
        Self {
            field,
            request,
            problem: None,
            _subscriptions: [changes, locale],
        }
    }

    pub fn too_long(&self, cx: &App) -> bool {
        self.field.read(cx).text().len() > MAX_TEXT_BYTES
    }

    /// A later keyboard command may arrive before the Change notification.
    /// Check the live UTF-8 length before allocating a copy or touching history.
    pub fn finish<T: 'static>(
        &mut self,
        apply: bool,
        canvas: &Entity<Canvas>,
        cx: &mut Context<T>,
    ) -> bool {
        let input = self.field.read(cx);
        if input.is_composing() {
            return false;
        }
        if !canvas.read(cx).editor().owns_text(&self.request) {
            return true;
        }
        if !apply || (input.text().len() == 0 && self.request.target.is_none()) {
            canvas.update(cx, |doc, cx| doc.cancel(cx));
            return true;
        }
        if self.too_long(cx) {
            self.problem = Some(Label::TextLimit);
            cx.notify();
            return false;
        }
        let mut text = self.request.text.clone();
        text.content = input.text().to_string();
        if canvas.update(cx, |doc, cx| doc.commit_text(&self.request, text, cx))
            || !canvas.read(cx).text_editing()
        {
            return true;
        }
        self.problem = Some(Label::TextError);
        cx.notify();
        false
    }

    /// Anchor and viewport are in client DIPs. The window owner handles
    /// focus restoration and document actions after a successful dismissal.
    pub fn view<T: 'static>(
        &self,
        surface: TextSurface,
        [x, y, width, height]: [f32; 4],
        cx: &mut Context<T>,
        finish: fn(&mut T, bool, &mut Window, &mut Context<T>),
    ) -> AnyElement {
        let (group, input, error, cancel, done) = match surface {
            TextSurface::Screen => (
                "anno-text-editor",
                "anno-text-input",
                "anno-text-error",
                "anno-text-cancel",
                "anno-text-done",
            ),
            TextSurface::Picture => (
                "picture-text-editor",
                "picture-text-input",
                "picture-text-error",
                "picture-text-cancel",
                "picture-text-apply",
            ),
        };
        let w = width.clamp(1., 348.);
        let h = height.min(if self.problem.is_some() { 180. } else { 150. });
        let label = Label::EditText.get(cx);
        let theme = cx.theme();
        v_flex()
            .id(group)
            .test_support()
            .accessibility_id(group)
            .role(Role::Group)
            .aria_label(label)
            .absolute()
            .left(px(x.clamp(0., (width - w).max(0.))))
            .top(px(y.clamp(0., (height - h).max(0.))))
            .w(px(w))
            .h(px(h))
            .p_2()
            .gap_2()
            .justify_between()
            .rounded_lg()
            .border_1()
            .border_color(if self.problem.is_some() {
                theme.danger
            } else {
                theme.primary
            })
            .bg(theme.background)
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Textarea::new(&self.field)
                    .appearance(false)
                    .w_full()
                    .h(px(88.))
                    .aria_label(label)
                    .accessibility_id(input),
            )
            .when_some(self.problem, |body, problem| {
                let message = problem.get(cx);
                body.child(
                    h_flex()
                        .id(error)
                        .test_support()
                        .accessibility_id(error)
                        .role(Role::Alert)
                        .aria_label(message)
                        .gap_2()
                        .px_2()
                        .text_xs()
                        .text_color(theme.danger)
                        .child(Icon::default().path(IconName::CircleAlert.path()).size_4())
                        .child(message),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .px_1()
                    .h_8()
                    .when(w >= 284., |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(Kbd::label("Ctrl+Enter")),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new(cancel)
                            .small()
                            .ghost()
                            .label(Label::Cancel.get(cx))
                            .accessibility_label(Label::Cancel.get(cx))
                            .accessibility_id(cancel)
                            .on_click(
                                cx.listener(move |owner, _, w, cx| finish(owner, false, w, cx)),
                            ),
                    )
                    .child(
                        Button::new(done)
                            .small()
                            .primary()
                            .label(Label::Done.get(cx))
                            .accessibility_label(Label::Done.get(cx))
                            .accessibility_id(done)
                            .disabled(self.problem == Some(Label::TextLimit))
                            .tooltip("Ctrl+Enter")
                            .on_click(
                                cx.listener(move |owner, _, w, cx| finish(owner, true, w, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

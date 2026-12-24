//! Single-line properties and multi-line watermark text have different
//! Enter semantics. Keep exactly one input entity alive for the open field.
use super::{
    fields::{FontStep, Form},
    *,
};
use gpui_kit::{
    AnyElement, IntoElement as _, SharedString, Styled as _,
    component::{
        Sizable as _,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
};

pub(super) const TEMPLATE_BYTES: usize = 4096;
const TEMPLATE_ROWS: usize = 4;
// Small GPUI Kit textarea: 20 DIP per row, 2 DIP top and bottom
// insets, and a one-pixel border. Avoid a half-visible first row.
pub(super) const TEMPLATE_HEIGHT: f32 = TEMPLATE_ROWS as f32 * 20. + 6.;

#[derive(Clone)]
pub(super) enum FieldInput {
    Line(Entity<InputState>),
    Template(Entity<TextareaState>),
}

impl FieldInput {
    pub(super) fn create(
        form: Form,
        initial: String,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Toolbar>,
    ) -> (Self, Vec<Subscription>) {
        if form == Form::Template {
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(TEMPLATE_ROWS)
                    .soft_wrap(true)
                    .default_value(initial)
                    .placeholder(placeholder)
            });
            let event =
                cx.subscribe_in(&state, window, |this, entity, event: &InputEvent, _, cx| {
                    let Some(field) = this
                        .field
                        .as_mut()
                        .filter(|f| matches!(&f.input, Self::Template(input) if input == entity))
                    else {
                        return;
                    };
                    match event {
                        InputEvent::Change => {
                            this.error = None;
                            this.resize(cx);
                        }
                        InputEvent::Focus => field.focus = true,
                        InputEvent::Blur => field.focus = false,
                        _ => {}
                    }
                });
            let owner = window.window_handle();
            let weak = cx.weak_entity();
            let keys = cx.intercept_keystrokes(move |event, window, cx| {
                let key = &event.keystroke;
                if window.window_handle() != owner || key.key != "enter"
                    || !key.modifiers.control || key.modifiers.alt || key.modifiers.shift
                    || key.modifiers.platform {
                    return;
                }
                let _ = weak.update(cx, |this, cx| {
                    let Some(field) = this.field.as_ref() else {return};
                    if !matches!(&field.input, Self::Template(input) if input.read(cx).focus_handle(cx).is_focused(window))
                        || field.input.composing(cx) {
                        return;
                    }
                    cx.stop_propagation();
                    this.accept_field(window, cx);
                });
            });
            return (Self::Template(state), vec![event, keys]);
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial)
                .placeholder(placeholder)
                .validate(|s, _| s.len() <= 256 && !s.chars().any(char::is_control))
        });
        let event = cx.subscribe_in(&input, window, |this, entity, event, window, cx| {
            let Some(field) = this
                .field
                .as_mut()
                .filter(|field| matches!(&field.input, Self::Line(input) if input == entity))
            else {
                return;
            };
            match event {
                InputEvent::Change => {
                    if field.form == Form::Font {
                        field.font_cursor = None;
                    }
                    this.error = None;
                    this.resize(cx);
                }
                InputEvent::PressEnter { .. } if !entity.read(cx).is_composing() => {
                    this.accept_field(window, cx)
                }
                InputEvent::Focus => field.focus = true,
                InputEvent::Blur => {
                    field.focus = false;
                    if matches!(field.form, Form::Numeric | Form::Color)
                        && !entity.read(cx).is_composing()
                    {
                        this.commit_input(window, cx);
                    }
                }
                _ => {}
            }
        });
        let mut events = vec![event];
        if form == Form::Font {
            let owner = window.window_handle();
            let weak = cx.weak_entity();
            let field_id = input.entity_id();
            events.push(cx.intercept_keystrokes(move |stroke, window, cx| {
                let key = &stroke.keystroke;
                if window.window_handle() != owner || key.modifiers != Default::default() {
                    return;
                }
                let step = match key.key.as_str() {
                    "pageup" => FontStep::Page(false),
                    "pagedown" => FontStep::Page(true),
                    "home" => FontStep::First,
                    "end" => FontStep::Last,
                    "up" => FontStep::Previous,
                    "down" => FontStep::Next,
                    _ => return,
                };
                let _ = weak.update(cx, |this, cx| {
                    let Some(field) = this.field.as_ref() else {return};
                    if !matches!(&field.input, Self::Line(state)
                        if state.entity_id() == field_id && state.read(cx).focus_handle(cx).is_focused(window))
                        || field.input.composing(cx)
                    {
                        return;
                    }
                    cx.stop_propagation();
                    this.move_font(step, window, cx);
                });
            }));
        }
        (Self::Line(input), events)
    }
    pub(super) fn element(&self, width: f32, label: &'static str) -> AnyElement {
        match self {
            Self::Line(input) => Input::new(input)
                .small()
                .w(px(width))
                .aria_label(label)
                .accessibility_id("anno-value")
                .into_any_element(),
            Self::Template(input) => Textarea::new(input)
                .small()
                .w(px(width))
                .h(px(TEMPLATE_HEIGHT))
                .aria_label(label)
                .accessibility_id("anno-value")
                .into_any_element(),
        }
    }
    pub(super) fn value(&self, cx: &App) -> SharedString {
        match self {
            Self::Line(input) => input.read(cx).value(),
            Self::Template(input) => input.read(cx).value(),
        }
    }
    pub(super) fn composing(&self, cx: &App) -> bool {
        match self {
            Self::Line(input) => input.read(cx).is_composing(),
            Self::Template(input) => input.read(cx).is_composing(),
        }
    }
    pub(super) fn select_all(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Line(input) => input.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx)
            }),
            Self::Template(input) => input.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx)
            }),
        }
    }
    pub(super) fn set_line(&self, text: String, window: &mut Window, cx: &mut App) {
        if let Self::Line(input) = self {
            input.update(cx, |state, cx| state.set_value(text, window, cx));
        }
    }
    pub(super) fn insert_time(&self, token: &'static str, window: &mut Window, cx: &mut App) {
        if let Self::Template(input) = self {
            input.update(cx, |state, cx| {
                if !state.is_composing()
                    && state
                        .value()
                        .len()
                        .saturating_sub(state.selected_range().len())
                        + token.len()
                        <= TEMPLATE_BYTES
                {
                    state.replace(token, window, cx);
                }
                state.focus(window, cx);
            });
        }
    }
}

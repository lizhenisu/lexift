use super::*;
use controls::{button, note};

pub(super) struct Prompt {
    value: Entity<TextareaState>,
    original: SharedString,
    undo: Option<SharedString>,
    _changed: Subscription,
}
impl Prompt {
    pub(super) fn new(raw: &str, window: &mut Window, cx: &mut Context<ServiceSettings>) -> Self {
        let original = SharedString::from(raw.to_owned());
        let value = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(8)
                .default_value(original.clone())
        });
        let changed = cx.subscribe(&value, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(form) = &mut this.prompt
                    && entity == form.value
                    && form.value.read(cx).value().as_ref() != DEFAULT_TRANSLATION_PROMPT
                {
                    form.undo = None;
                }
                cx.notify();
            }
        });
        Self {
            value,
            original,
            undo: None,
            _changed: changed,
        }
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.original != self.value.read(cx).value()
    }
}

impl ServiceSettings {
    pub(super) fn prompt_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.prompt else {
            return div().into_any_element();
        };
        let value = form.value.read(cx).value();
        let invalid = validate_prompt(&value).err();
        let busy = self.pending.is_some();
        let undo = form.undo.is_some();
        let reset = button(
            "services-prompt-reset",
            text(cx, if undo { Label::Undo } else { Label::Reset }),
        )
        .ghost()
        .disabled(busy || (!undo && value.as_ref() == DEFAULT_TRANSLATION_PROMPT))
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(form) = &mut this.prompt {
                let next = if let Some(previous) = form.undo.take() {
                    previous
                } else {
                    form.undo = Some(form.value.read(cx).value());
                    SharedString::from(DEFAULT_TRANSLATION_PROMPT)
                };
                form.value
                    .update(cx, |input, cx| input.set_value(next, window, cx));
                cx.notify();
            }
        }));
        let mut area = v_flex()
            .gap_3()
            .w_full()
            .min_w_0()
            .child(note(text(cx, Label::PromptNote), cx))
            .child(
                Textarea::new(&form.value)
                    .accessibility_id("services-prompt-input")
                    .aria_label(text(cx, Label::Prompt))
                    .disabled(busy)
                    .h(rems(14.)),
            );
        if let Some(error) = invalid {
            area = area.child(note(problem(cx, error), cx).text_color(cx.theme().danger));
        }
        area.child(
            h_flex()
                .w_full()
                .justify_between()
                .flex_wrap()
                .gap_2()
                .child(reset)
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            button("services-prompt-cancel", text(cx, Label::Cancel))
                                .ghost()
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
                        )
                        .child(
                            button("services-prompt-apply", text(cx, Label::Apply))
                                .primary()
                                .disabled(busy || invalid.is_some() || !form.changed(cx))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(form) = &this.prompt {
                                        let value = form.value.read(cx).value();
                                        if let Err(e) = validate_prompt(&value) {
                                            this.fail(e, cx);
                                            return;
                                        }
                                        this.save(Change::Prompt(value.to_string()), window, cx);
                                    }
                                })),
                        ),
                ),
        )
        .into_any_element()
    }
}

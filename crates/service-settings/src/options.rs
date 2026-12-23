use super::*;
use controls::{button, field, note};
use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};

const MAX_DRAFTS: usize = 16;

pub(super) struct Draft {
    reasoning: String,
    streaming: bool,
    temperature: Option<String>,
    top_p: Option<String>,
}

impl Draft {
    fn saved(item: &CatalogModel) -> Self {
        Self {
            reasoning: item.parameters.reasoning.clone(),
            streaming: item.streaming,
            temperature: item.parameters.temperature.map(decimal),
            top_p: item.parameters.top_p.map(decimal),
        }
    }
}

// Discovery already restricts the list to the active protocol. An empty
// list means no reasoning field, while a model can require a non-off mode.
fn supported_mode(mode: String, choices: &[String]) -> String {
    if choices.contains(&mode) {
        return mode;
    }
    choices
        .iter()
        .find(|id| id.as_str() == "off")
        .or_else(|| choices.first())
        .cloned()
        .unwrap_or_else(|| "off".into())
}

fn decimal(v: u16) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}

fn parse(raw: &str) -> Result<u16> {
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty()
        || whole.len() > 1
        || fraction.len() > 2
        || raw.ends_with('.')
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(Error::InvalidParameters);
    }
    let whole = whole.parse::<u16>().map_err(|_| Error::InvalidParameters)?;
    let fraction = match fraction.len() {
        0 => 0,
        1 => u16::from(fraction.as_bytes()[0] - b'0') * 10,
        _ => fraction.parse().map_err(|_| Error::InvalidParameters)?,
    };
    Ok(whole * 100 + fraction)
}

fn reasoning(id: &str, cx: &App) -> SharedString {
    let lang = language(cx);
    match id {
        "off" => lang.text("关闭", "Off"),
        "on" => lang.text("开启", "On"),
        "low" => lang.text("低", "Low"),
        "medium" => lang.text("中", "Medium"),
        "high" => lang.text("高", "High"),
        "max" => lang.text("最高", "Maximum"),
        _ => return id.to_string().into(),
    }
    .into()
}

struct Number {
    field: Field,
    slider: Entity<SliderState>,
    _events: Subscription,
    enabled: bool,
    range: Option<(u16, u16)>,
}

impl Number {
    fn new(
        value: Option<String>,
        range: Option<(u16, u16)>,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) -> Self {
        let enabled = range.is_some() && value.is_some();
        let (min, max) = range.unwrap_or((0, 100));
        let default = value.unwrap_or_else(|| decimal(100));
        let initial = parse(&default).unwrap_or(100).clamp(min, max);
        let slider = cx.new(|_| {
            SliderState::new()
                .min(min as f32)
                .max(max as f32)
                .step(1.)
                .default_value(initial as f32)
        });
        let field = Field::new(&default, false, "", window, cx);
        let events = cx.subscribe_in(&slider, window, |this, slider, event, window, cx| {
            if let SliderEvent::Change(position) = event
                && let Some(form) = &this.options
            {
                for number in [&form.temperature, &form.top_p] {
                    if &number.slider == slider && number.enabled && number.range.is_some() {
                        let next = decimal(position.start().round() as u16);
                        if number.field.value(cx).as_ref() != next {
                            number
                                .field
                                .state
                                .update(cx, |value, cx| value.set_value(next, window, cx));
                        }
                        cx.notify();
                        break;
                    }
                }
            }
        });
        Self {
            field,
            slider,
            _events: events,
            enabled,
            range,
        }
    }

    fn update_range(
        &mut self,
        range: Option<(u16, u16)>,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) {
        self.range = range;
        if let Some((min, max)) = range {
            self.slider.update(cx, |slider, cx| {
                slider.set_min(min as f32, window, cx);
                slider.set_max(max as f32, window, cx);
            });
        }
    }

    fn value(&self, cx: &App) -> Result<Option<u16>> {
        let Some((min, max)) = self.range else {
            return Ok(None);
        };
        if !self.enabled {
            return Ok(None);
        }
        let value = parse(&self.field.value(cx))?;
        if !(min..=max).contains(&value) {
            return Err(Error::InvalidParameters);
        }
        Ok(Some(value))
    }

    fn render(
        &self,
        id: &'static str,
        label: Label,
        disabled: bool,
        cx: &mut Context<ServiceSettings>,
    ) -> Div {
        let enabled = self.enabled && self.range.is_some();
        let invalid = self.value(cx).is_err();
        // Kit's input frame is presentational. A disabled editor can still
        // publish an enabled inner textbox. Keep the draft in InputState and
        // expose one inert readout until manual sampling is supported.
        let editable = enabled && !disabled;
        let number = if editable {
            self.field.input(id, label, false, cx).into_any_element()
        } else {
            let value = self.field.value(cx);
            h_flex()
                .id(id)
                .test_support()
                .role(Role::TextInput)
                .accessibility_id(id)
                .aria_label(text(cx, label))
                .aria_value(value.clone())
                .w_full()
                .h_8()
                .px(px(10.))
                .border_1()
                .border_color(cx.theme().input)
                .rounded(cx.theme().radius)
                .bg(cx.theme().input.opacity(0.2))
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .overflow_hidden()
                .child(value)
                .a11y_disabled(true)
                .into_any_element()
        };
        let mut part = v_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .child(div().flex_1().text_sm().child(text(cx, label)))
                    .child(
                        Checkbox::new(SharedString::from(format!("{id}-default")))
                            .label(text(cx, Label::ModelDefault))
                            .accessibility_label(format!(
                                "{} · {}",
                                text(cx, label),
                                text(cx, Label::ModelDefault)
                            ))
                            .checked(!enabled)
                            .disabled(disabled || self.range.is_none())
                            .on_change(cx.listener(move |this, default: &bool, _, cx| {
                                if let Some(form) = &mut this.options {
                                    let number = if label == Label::Temperature {
                                        &mut form.temperature
                                    } else {
                                        &mut form.top_p
                                    };
                                    number.enabled = !*default;
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .w_full()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .opacity(if editable { 1. } else { 0.45 })
                            .child(
                                Slider::new(&self.slider)
                                    .accessibility_label(text(cx, label))
                                    .disabled(!editable),
                            ),
                    )
                    .child(div().w_20().child(number)),
            );
        if let Some((min, max)) = self.range
            && invalid
        {
            part = part.child(
                note(format!("{} – {}", decimal(min), decimal(max)), cx)
                    .text_color(cx.theme().danger),
            );
        }
        part
    }
}

pub(super) struct Options {
    pub model: Model,
    provider: Provider,
    original: Parameters,
    original_streaming: bool,
    pub reasoning: Option<Picker>,
    mode: String,
    streaming: bool,
    temperature: Number,
    top_p: Number,
}

impl Options {
    fn new(
        item: &CatalogModel,
        draft: Draft,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) -> Self {
        let p = item.provider;
        // A draft kept via Back can predate the latest catalog sync too.
        // Reconcile before deriving the sampling ranges, but keep the
        // original parameters intact until the user explicitly applies.
        let params = Parameters {
            reasoning: supported_mode(draft.reasoning, &item.model.reasoning),
            ..Default::default()
        };
        let temperature = Number::new(
            draft.temperature,
            params.temperature_max(p).map(|max| (0, max)),
            window,
            cx,
        );
        let top_p = Number::new(
            draft.top_p,
            params.top_p_min_for(p, &item.model).map(|min| (min, 100)),
            window,
            cx,
        );
        let mut form = Self {
            model: item.model.clone(),
            provider: p,
            original: item.parameters.clone(),
            original_streaming: item.streaming,
            reasoning: None,
            mode: params.reasoning,
            streaming: draft.streaming,
            temperature,
            top_p,
        };
        form.sync_picker(window, cx);
        form
    }

    pub(super) fn sync_picker(&mut self, window: &mut Window, cx: &mut Context<ServiceSettings>) {
        if !self.model.reasoning.is_empty() {
            let items = self
                .model
                .reasoning
                .iter()
                .map(|id| Entry::new(id.clone(), reasoning(id, cx)))
                .collect();
            self.reasoning = Some(Picker::new(Pick::Reasoning, items, &self.mode, window, cx));
        }
    }

    pub(super) fn pick_reasoning(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) {
        if !self.model.reasoning.iter().any(|v| v == id) {
            return;
        }
        self.mode = id.to_owned();
        let params = Parameters {
            reasoning: id.to_owned(),
            ..Default::default()
        };
        self.temperature.update_range(
            params.temperature_max(self.provider).map(|max| (0, max)),
            window,
            cx,
        );
        self.top_p.update_range(
            params
                .top_p_min_for(self.provider, &self.model)
                .map(|min| (min, 100)),
            window,
            cx,
        );
    }

    fn snapshot(&self, cx: &App) -> Draft {
        let number = |input: &Number| {
            (input.enabled && input.range.is_some()).then(|| input.field.value(cx).to_string())
        };
        Draft {
            reasoning: self.mode.clone(),
            streaming: self.streaming,
            temperature: number(&self.temperature),
            top_p: number(&self.top_p),
        }
    }

    fn parameters(&self, cx: &App) -> Result<Parameters> {
        let value = Parameters {
            reasoning: self.mode.clone(),
            temperature: self.temperature.value(cx)?,
            top_p: self.top_p.value(cx)?,
        };
        value.validate(self.provider, &self.model)?;
        Ok(value)
    }

    pub(super) fn changed(&self, cx: &App) -> bool {
        self.streaming != self.original_streaming
            || self.parameters(cx).as_ref() != Ok(&self.original)
    }
}

impl ServiceSettings {
    pub(super) fn on_number_changed(
        &self,
        entity: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = &self.options {
            for number in [&form.temperature, &form.top_p] {
                if &number.field.state == entity
                    && let Ok(Some(v)) = number.value(cx)
                {
                    number
                        .slider
                        .update(cx, |slider, cx| slider.set_value(v as f32, window, cx));
                }
            }
        }
    }

    pub(super) fn retain_options(&mut self, cx: &App) {
        if let Some(form) = self.options.take()
            && form.changed(cx)
        {
            let draft = form.snapshot(cx);
            self.drafts.insert((form.provider, form.model.id), draft);
        }
    }

    pub(super) fn edit_options(
        &mut self,
        p: Provider,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.saved.as_deref().and_then(|config| config.model(p, id)) else {
            return;
        };
        let draft = match self.drafts.remove(&(p, id.to_owned())) {
            Some(draft) => draft,
            None if self.drafts.len() >= MAX_DRAFTS => {
                self.notice = Some(Notice::Info(Label::PageLimit));
                cx.notify();
                return;
            }
            None => Draft::saved(model),
        };
        self.options = Some(Options::new(model, draft, window, cx));
        self.navigate(Page::Options, window, cx);
    }

    pub(super) fn options_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.options else {
            return div().into_any_element();
        };
        let busy = self.pending.is_some();
        let invalid = form.parameters(cx).err();
        let mut page = v_flex().gap_4().min_w_0().w_full().child(
            Checkbox::new("model-stream")
                .label(text(cx, Label::Streaming))
                .disabled(busy)
                .on_change(cx.listener(|this, value, _, cx| {
                    if let Some(form) = &mut this.options {
                        form.streaming = *value;
                        cx.notify();
                    }
                }))
                .checked(form.streaming),
        );
        if let Some(reason) = &form.reasoning {
            page = page.child(field(
                Label::Reasoning,
                reason.render("model-reasoning", Label::Reasoning, busy, cx),
                cx,
            ));
        } else if form.original.reasoning != "off" {
            let hint = text(cx, Label::ReasoningUnavailable);
            page = page.child(
                note(hint, cx)
                    .id("model-reasoning-unavailable")
                    .test_support()
                    .role(Role::Status)
                    .accessibility_id("model-reasoning-unavailable")
                    .aria_label(hint),
            );
        }
        page = page
            .child(
                form.temperature
                    .render("model-temperature", Label::Temperature, busy, cx),
            )
            .child(form.top_p.render("model-top-p", Label::TopP, busy, cx));
        if let Some(err) = invalid {
            page = page.child(note(problem(cx, err), cx).text_color(cx.theme().danger));
        }
        page.child(
            h_flex()
                .justify_end()
                .gap_2()
                .child(
                    button("model-options-cancel", text(cx, Label::Cancel))
                        .ghost()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.options = None;
                            this.navigate(Page::Models, window, cx);
                        })),
                )
                .child(
                    button("model-options-apply", text(cx, Label::Apply))
                        .primary()
                        .disabled(busy || invalid.is_some() || !form.changed(cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(form) = &this.options
                                && let Ok(parameters) = form.parameters(cx)
                            {
                                let change = Change::Options(
                                    form.provider,
                                    form.model.id.clone(),
                                    parameters,
                                    form.streaming,
                                );
                                this.save(change, window, cx);
                            }
                        })),
                ),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mode_uses_latest_capabilities_without_inventing_off_for_required_reasoning() {
        for (mode, choices, expected) in [
            ("high", &["low", "off", "high"][..], "high"),
            ("high", &["low", "off"], "off"),
            ("high", &[], "off"),
            ("off", &["medium", "high"], "medium"),
            ("high", &["on"], "on"),
        ] {
            let allowed: Vec<_> = choices.iter().map(|s| (*s).to_owned()).collect();
            assert_eq!(super::supported_mode(mode.into(), &allowed), expected);
        }
    }

    #[test]
    fn numbers_are_exact_hundredths() {
        for (sample, expected) in [("0", 0), ("0.1", 10), ("0.95", 95), ("2.00", 200)] {
            assert_eq!(super::parse(sample), Ok(expected));
        }
        for sample in ["-1", "2.", "0.000", "1e-1", "NaN", ".", ""] {
            assert!(super::parse(sample).is_err());
        }
    }
}

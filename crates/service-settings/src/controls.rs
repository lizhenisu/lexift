use super::*;
use lexift_ui::Confirmation;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Source,
    Target,
    Protocol,
    Authentication,
    Filter,
    Reasoning,
}

#[derive(Clone)]
pub(super) struct Entry {
    id: String,
    label: SharedString,
}

impl Entry {
    pub(super) fn new(id: impl Into<String>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}
impl SelectItem for Entry {
    type Value = String;
    fn title(&self) -> SharedString {
        self.label.clone()
    }
    fn value(&self) -> &String {
        &self.id
    }
}

pub(super) struct Picker {
    state: Entity<SelectState<Vec<Entry>>>,
    _events: Subscription,
}

impl Picker {
    fn sync(
        slot: &mut Option<Self>,
        kind: Pick,
        entries: Vec<Entry>,
        selected: &str,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) {
        if let Some(control) = slot {
            control.state.update(cx, |state, cx| {
                state.set_items(entries, window, cx);
                if state.selected_value().map(String::as_str) != Some(selected) {
                    state.set_selected_value(&selected.to_owned(), window, cx);
                }
            });
        } else {
            *slot = Some(Self::new(kind, entries, selected, window, cx));
        }
    }

    pub(super) fn new(
        kind: Pick,
        entries: Vec<Entry>,
        selected: &str,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) -> Self {
        let state = cx.new(|cx| {
            let mut state = SelectState::new(entries, None, window, cx);
            state.set_selected_value(&selected.to_string(), window, cx);
            state
        });
        let events = cx.subscribe_in(&state, window, move |this, entity, event, window, cx| {
            let SelectEvent::Confirm(Some(value)) = event else {
                return;
            };
            if this.owns_picker(kind, entity) {
                this.pick(kind, value, window, cx);
            }
        });
        Self {
            state,
            _events: events,
        }
    }

    pub(super) fn render(
        &self,
        id: &'static str,
        label: Label,
        disabled: bool,
        cx: &App,
    ) -> Select<Vec<Entry>> {
        Select::new(&self.state)
            .id(id)
            .accessibility_label(text(cx, label))
            .disabled(disabled)
            .menu_max_h(rems(16.))
            .w_full()
    }
}

pub(super) struct Field {
    pub state: Entity<InputState>,
    _events: Subscription,
}

impl Field {
    pub(super) fn new(
        value: &str,
        secret: bool,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) -> Self {
        let state = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value.to_string())
                .placeholder(placeholder)
                .masked(secret)
                .validate(move |s, _| {
                    s.len() <= if secret { 2560 } else { 2048 } && !s.chars().any(char::is_control)
                })
        });
        let events = cx.subscribe_in(
            &state,
            window,
            |this, entity, event, window, cx| match event {
                InputEvent::Change => {
                    if &this.catalog.query.state == entity {
                        this.catalog.page = 0;
                    }
                    this.on_number_changed(entity, window, cx);
                    if !matches!(this.notice, Some(Notice::Failure(Error::Conflict))) {
                        this.notice = None;
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } if this.credential.editing(entity) => {
                    this.save_key(window, cx)
                }
                _ => {}
            },
        );
        Self {
            state,
            _events: events,
        }
    }

    pub(super) fn value(&self, cx: &App) -> SharedString {
        self.state.read(cx).value()
    }

    pub(super) fn input(
        &self,
        id: impl Into<SharedString>,
        label: Label,
        disabled: bool,
        cx: &App,
    ) -> Input {
        let id = id.into();
        Input::new(&self.state)
            .id(id.clone())
            .accessibility_id(id)
            .aria_label(text(cx, label))
            .disabled(disabled)
    }
}

pub(super) fn field(label: Label, element: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap_2()
        .min_w_0()
        .flex_1()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(text(cx, label)),
        )
        .child(element)
}

pub(super) fn button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Button {
    let id = id.into();
    let label = label.into();
    Button::new(id.clone())
        .accessibility_id(id)
        .accessibility_label(label.clone())
        .label(label)
}

pub(super) fn icon_button(
    id: impl Into<SharedString>,
    icon: IconName,
    label: impl Into<SharedString>,
) -> Button {
    let id = id.into();
    let label = label.into();
    Button::new(id.clone())
        .accessibility_id(id)
        .ghost()
        .icon(icon)
        .accessibility_label(label.clone())
        .tooltip(label)
}

pub(super) fn note(label: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w_0()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(label.into())
}

pub(super) fn box_group(cx: &App) -> Div {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .p_4()
        .rounded(cx.theme().radius_lg)
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().group_box)
}

impl ServiceSettings {
    /// GPUI Kit routes an unhandled Enter to AlertDialog::on_ok. That action
    /// must be harmless, even while a held key is repeating. Only activating
    /// the named action can delete credentials, discard work or send requests.
    pub(super) fn confirm(
        &self,
        title: impl Into<SharedString>,
        description: Option<&'static str>,
        action: Label,
        window: &mut Window,
        cx: &mut Context<Self>,
        approved: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let title = title.into();
        let owner = cx.weak_entity();
        let identity = (self.page, self.provider, self.epoch);
        let cancel = if action == Label::Discard {
            Label::Keep
        } else {
            Label::Cancel
        };
        Confirmation::open(
            window,
            cx,
            move |cx| Confirmation {
                title: title.clone(),
                description: description.map(Into::into),
                accept: text(cx, action).into(),
                cancel: text(cx, cancel).into(),
                cancel_id: "service-dialog-cancel",
                accept_id: "service-dialog-approve",
                destructive: action != Label::RunTests,
            },
            move |window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    if identity == (this.page, this.provider, this.epoch) && this.pending.is_none()
                    {
                        approved(this, window, cx);
                    }
                });
            },
        );
    }

    fn owns_picker(&self, kind: Pick, entity: &Entity<SelectState<Vec<Entry>>>) -> bool {
        let control = match kind {
            Pick::Source => self.source.as_ref(),
            Pick::Target => self.target.as_ref(),
            Pick::Protocol => self.connection.as_ref().map(|m| &m.protocol_picker),
            Pick::Authentication => self.connection.as_ref().map(|m| &m.auth_picker),
            Pick::Filter => Some(&self.catalog.filter_picker),
            Pick::Reasoning => self.options.as_ref().and_then(|m| m.reasoning.as_ref()),
        };
        control.is_some_and(|control| &control.state == entity)
    }

    pub(super) fn sync_pickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lang = language(cx);
        if let Some(config) = self.saved.as_deref() {
            let entries = SourceLanguage::ALL
                .into_iter()
                .map(|v| Entry::new(v.code(), lang.text(v.zh(), v.en())))
                .collect();
            Picker::sync(
                &mut self.source,
                Pick::Source,
                entries,
                config.source.code(),
                window,
                cx,
            );
            let entries = TargetLanguage::ALL
                .into_iter()
                .map(|v| Entry::new(v.code(), lang.text(v.zh(), v.en())))
                .collect();
            Picker::sync(
                &mut self.target,
                Pick::Target,
                entries,
                config.target.code(),
                window,
                cx,
            );
        }
        if let Some(form) = &mut self.connection {
            form.sync_pickers(window, cx)
        }
        if let Some(form) = &mut self.options {
            form.sync_picker(window, cx)
        }
        self.catalog.sync_picker(window, cx);
    }

    fn pick(&mut self, kind: Pick, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let Some(config) = self.saved.as_deref() else {
            return;
        };
        self.notice = None;
        match kind {
            Pick::Source => {
                if let Some(src) = SourceLanguage::ALL.into_iter().find(|v| v.code() == id)
                    && src != config.source
                {
                    self.save(Change::Languages(src, config.target), window, cx);
                }
            }
            Pick::Target => {
                if let Some(dst) = TargetLanguage::ALL.into_iter().find(|v| v.code() == id)
                    && dst != config.target
                {
                    self.save(Change::Languages(config.source, dst), window, cx);
                }
            }
            Pick::Protocol | Pick::Authentication => {
                if let Some(form) = &mut self.connection {
                    form.pick(kind, id, window, cx);
                }
            }
            Pick::Filter => {
                if let Some(filter) = Filter::ALL.into_iter().find(|v| v.id() == id) {
                    self.catalog.filter = filter;
                    self.catalog.page = 0;
                }
            }
            Pick::Reasoning => {
                if let Some(form) = &mut self.options {
                    form.pick_reasoning(id, window, cx);
                }
            }
        }
        cx.notify();
    }
}

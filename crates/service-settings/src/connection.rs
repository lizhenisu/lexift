use super::*;
use controls::{button, field, icon_button};
use lexift_translation::ProfileDraft;

struct Header {
    serial: u64,
    original: Option<String>,
    name: Field,
    value: Field,
}
struct Profile {
    url: Field,
    auth: Authentication,
    headers: Vec<Header>,
    serial: u64,
}

pub(super) struct Connection {
    pub provider: Provider,
    original: ConnectionDraft,
    active: Protocol,
    profiles: [Profile; 3],
    pub protocol_picker: Picker,
    pub auth_picker: Picker,
}

impl Profile {
    fn push(
        &mut self,
        saved: Option<&str>,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) {
        if self.headers.len() >= 16 {
            return;
        }
        self.serial += 1;
        let hint = if saved.is_some() {
            Label::StoredValue
        } else {
            Label::HeaderValue
        };
        let header = Header {
            serial: self.serial,
            original: saved.map(str::to_owned),
            name: Field::new(
                saved.unwrap_or_default(),
                false,
                text(cx, Label::HeaderName),
                window,
                cx,
            ),
            value: Field::new("", true, text(cx, hint), window, cx),
        };
        if saved.is_none() {
            header
                .name
                .state
                .update(cx, |input, cx| input.focus(window, cx));
        }
        self.headers.push(header);
    }
    fn new(profile: &ProfileDraft, window: &mut Window, cx: &mut Context<ServiceSettings>) -> Self {
        let mut this = Self {
            url: Field::new(&profile.base_url, false, "", window, cx),
            auth: profile.authentication,
            headers: vec![],
            serial: 0,
        };
        for header in &profile.headers {
            this.push(Some(&header.name), window, cx);
        }
        this
    }
    fn changed(&self, original: &ProfileDraft, cx: &App) -> bool {
        self.url.value(cx).as_ref() != original.base_url
            || self.auth != original.authentication
            || self.headers.len() != original.headers.len()
            || self
                .headers
                .iter()
                .zip(&original.headers)
                .any(|(row, old)| {
                    row.name.value(cx).as_ref() != old.name
                        || !row.value.value(cx).is_empty()
                        || row.original.as_deref() != Some(old.name.as_str())
                })
    }
}

fn protocols(current: Protocol, window: &mut Window, cx: &mut Context<ServiceSettings>) -> Picker {
    let lang = language(cx);
    let items = Protocol::ALL
        .into_iter()
        .map(|p| Entry::new(p.id(), lang.text(p.zh(), p.en())))
        .collect();
    Picker::new(Pick::Protocol, items, current.id(), window, cx)
}
fn authentication(
    current: Authentication,
    window: &mut Window,
    cx: &mut Context<ServiceSettings>,
) -> Picker {
    let lang = language(cx);
    let items = Authentication::ALL
        .into_iter()
        .map(|p| Entry::new(p.id(), lang.text(p.zh(), p.en())))
        .collect();
    Picker::new(Pick::Authentication, items, current.id(), window, cx)
}

impl Connection {
    pub(super) fn new(
        original: ConnectionDraft,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) -> Self {
        Self {
            provider: original.provider,
            active: original.protocol,
            protocol_picker: protocols(original.protocol, window, cx),
            auth_picker: authentication(original.current().authentication, window, cx),
            profiles: original
                .profiles
                .each_ref()
                .map(|p| Profile::new(p, window, cx)),
            original,
        }
    }
    pub(super) fn sync_pickers(&mut self, window: &mut Window, cx: &mut Context<ServiceSettings>) {
        self.protocol_picker = protocols(self.active, window, cx);
        self.auth_picker = authentication(self.profiles[self.active as usize].auth, window, cx);
        for header in self.profiles.iter().flat_map(|profile| &profile.headers) {
            let hint = if header.original.is_some() {
                Label::StoredValue
            } else {
                Label::HeaderValue
            };
            header.name.state.update(cx, |input, cx| {
                input.set_placeholder(text(cx, Label::HeaderName), window, cx)
            });
            header.value.state.update(cx, |input, cx| {
                input.set_placeholder(text(cx, hint), window, cx)
            });
        }
    }
    pub(super) fn pick(
        &mut self,
        kind: Pick,
        id: &str,
        window: &mut Window,
        cx: &mut Context<ServiceSettings>,
    ) {
        if kind == Pick::Protocol {
            if let Some(selected) = Protocol::ALL.into_iter().find(|v| v.id() == id) {
                self.active = selected;
                self.auth_picker =
                    authentication(self.profiles[selected as usize].auth, window, cx);
            }
        } else if let Some(auth) = Authentication::ALL.into_iter().find(|v| v.id() == id) {
            self.profiles[self.active as usize].auth = auth;
        }
    }
    fn profile_mut(&mut self) -> &mut Profile {
        &mut self.profiles[self.active as usize]
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.active != self.original.protocol
            || self
                .profiles
                .iter()
                .zip(&self.original.profiles)
                .any(|(field, profile)| field.changed(profile, cx))
    }
    pub(super) fn draft(&self, cx: &App) -> Result<ConnectionDraft> {
        let mut draft = self.original.clone();
        draft.protocol = self.active;
        for (form, profile) in self.profiles.iter().zip(&mut draft.profiles) {
            profile.base_url = form.url.value(cx).to_string();
            profile.authentication = form.auth;
            profile.headers.clear();
            for row in &form.headers {
                let name = row.name.value(cx).to_string();
                let value = row.value.value(cx);
                let value = if value.is_empty() {
                    if row
                        .original
                        .as_ref()
                        .is_none_or(|old| !name.eq_ignore_ascii_case(old))
                    {
                        return Err(Error::InvalidHeader);
                    }
                    None
                } else {
                    Some(Arc::new(
                        Secret::new(value.as_bytes().to_vec()).map_err(|_| Error::InvalidHeader)?,
                    ))
                };
                profile.headers.push(HeaderDraft { name, value });
            }
        }
        draft.validate()?;
        Ok(draft)
    }
}

impl ServiceSettings {
    fn connection_input(&self, form: &Connection, cx: &mut Context<Self>) -> Div {
        let busy = self.pending.is_some();
        let current = &form.profiles[form.active as usize];
        let mut area = v_flex()
            .w_full()
            .min_w_0()
            .gap_4()
            .child(
                h_flex()
                    .w_full()
                    .gap_4()
                    .items_stretch()
                    .child(field(
                        Label::Protocol,
                        form.protocol_picker
                            .render("service-protocol", Label::Protocol, busy, cx),
                        cx,
                    ))
                    .child(field(
                        Label::Auth,
                        form.auth_picker
                            .render("service-auth", Label::Auth, busy, cx),
                        cx,
                    )),
            )
            .child(field(
                Label::Address,
                current.url.input("service-url", Label::Address, busy, cx),
                cx,
            ))
            .child(
                h_flex()
                    .gap_2()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(text(cx, Label::Headers)),
                    )
                    .child(
                        button("service-add-header", text(cx, Label::AddHeader))
                            .icon(IconName::Plus)
                            .ghost()
                            .small()
                            .disabled(busy || current.headers.len() >= 16)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(form) = &mut this.connection {
                                    form.profile_mut().push(None, window, cx);
                                    cx.notify();
                                }
                            })),
                    ),
            );
        for row in &current.headers {
            let serial = row.serial;
            let prefix = format!("service-header-{}-{serial}", form.active.id());
            area = area.child(
                h_flex()
                    .gap_2()
                    .min_w_0()
                    .w_full()
                    .child(div().min_w_0().flex_1().child(row.name.input(
                        format!("{prefix}-name"),
                        Label::HeaderName,
                        busy,
                        cx,
                    )))
                    .child(div().min_w_0().flex_1().child(row.value.input(
                        format!("{prefix}-value"),
                        Label::HeaderValue,
                        busy,
                        cx,
                    )))
                    .child(
                        icon_button(
                            format!("{prefix}-remove"),
                            IconName::X,
                            text(cx, Label::RemoveHeader),
                        )
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(form) = &mut this.connection {
                                form.profile_mut().headers.retain(|r| r.serial != serial);
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        area
    }

    pub(super) fn connection_page(&self, config: &Config, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.connection else {
            return div().into_any_element();
        };
        let mut page = v_flex()
            .w_full()
            .min_w_0()
            .gap_4()
            .child(self.key_area(config, cx));
        if self.provider == Provider::DeepL {
            return page.into_any_element();
        }
        let busy = self.pending.is_some();
        let dirty = form.changed(cx);
        let enabled = config.enabled(self.provider);
        let mut actions = h_flex()
            .w_full()
            .flex_wrap()
            .gap_2()
            .justify_between()
            .child(
                button("service-check", text(cx, Label::Check))
                    .disabled(busy || !enabled)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.probe(Probe::Check, window, cx)),
                    ),
            );
        if dirty {
            actions = actions.child(
                h_flex()
                    .gap_2()
                    .child(
                        button("service-cancel", text(cx, Label::Cancel))
                            .ghost()
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(config) = &this.saved {
                                    this.connection = Some(Connection::new(
                                        config.draft(this.provider),
                                        window,
                                        cx,
                                    ));
                                    this.notice = None;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        button("service-apply", text(cx, Label::Apply))
                            .primary()
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(form) = &this.connection {
                                    match form.draft(cx) {
                                        Ok(value) => {
                                            this.save(Change::Connection(value), window, cx)
                                        }
                                        Err(e) => this.fail(e, cx),
                                    }
                                }
                            })),
                    ),
            );
        }
        page = page
            .child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_4()
                    .child(self.connection_input(form, cx)),
            )
            .child(actions);
        page.into_any_element()
    }
}

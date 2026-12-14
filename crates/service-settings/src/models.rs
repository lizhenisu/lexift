use super::*;
use controls::{button, icon_button, note};
use lexift_translation::PreparedConnection;
use std::collections::VecDeque;

mod probes;
pub(crate) use probes::Probe;

const PAGE_SIZE: usize = 8;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Filter {
    All,
    Text,
    Embedding,
    Unknown,
    Unavailable,
}
impl Filter {
    pub(super) const ALL: [Self; 5] = [
        Self::All,
        Self::Text,
        Self::Embedding,
        Self::Unknown,
        Self::Unavailable,
    ];
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Text => "text",
            Self::Embedding => "embedding",
            Self::Unknown => "unknown",
            Self::Unavailable => "unavailable",
        }
    }
    fn label(self) -> Label {
        match self {
            Self::All => Label::All,
            Self::Text => Label::Text,
            Self::Embedding => Label::Embedding,
            Self::Unknown => Label::Unknown,
            Self::Unavailable => Label::Unavailable,
        }
    }
    fn matches(self, item: &CatalogModel) -> bool {
        match self {
            Self::All => true,
            Self::Text => item.model.issue.is_none(),
            Self::Embedding => item.model.issue == Some(ModelIssue::Embedding),
            Self::Unknown => item.model.issue == Some(ModelIssue::Unknown),
            Self::Unavailable => {
                !item.available
                    || matches!(
                        item.model.issue,
                        Some(ModelIssue::Cloud | ModelIssue::Unsupported)
                    )
            }
        }
    }
}

fn picker(active: Filter, window: &mut Window, cx: &mut Context<ServiceSettings>) -> Picker {
    let values = Filter::ALL
        .into_iter()
        .map(|v| Entry::new(v.id(), text(cx, v.label())))
        .collect();
    Picker::new(Pick::Filter, values, active.id(), window, cx)
}

pub(super) enum TestState {
    Queued,
    Running,
    Skipped,
    Done(Result<Duration>, Duration),
}

pub(super) struct Catalog {
    pub query: Field,
    pub filter: Filter,
    pub filter_picker: Picker,
    pub page: usize,
    pub results: BTreeMap<String, TestState>,
    queue: VecDeque<Model>,
    connection: Option<Arc<PreparedConnection>>,
    running: Option<String>,
    pub skipping: bool,
}

impl Catalog {
    pub(super) fn new(window: &mut Window, cx: &mut Context<ServiceSettings>) -> Self {
        Self {
            query: Field::new("", false, text(cx, Label::Search), window, cx),
            filter: Filter::All,
            filter_picker: picker(Filter::All, window, cx),
            page: 0,
            results: Default::default(),
            queue: Default::default(),
            connection: None,
            running: None,
            skipping: false,
        }
    }

    pub(super) fn sync_picker(&mut self, window: &mut Window, cx: &mut Context<ServiceSettings>) {
        self.filter_picker = picker(self.filter, window, cx);
        self.query.state.update(cx, |input, cx| {
            input.set_placeholder(text(cx, Label::Search), window, cx)
        });
    }
    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<ServiceSettings>) {
        self.page = 0;
        self.filter = Filter::All;
        self.query
            .state
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.sync_picker(window, cx);
        self.stop();
        self.results.clear();
    }
    pub(super) fn stop(&mut self) {
        self.connection = None;
        self.running = None;
        self.queue.clear();
        self.skipping = false;
        self.results
            .retain(|_, state| matches!(state, TestState::Skipped | TestState::Done(..)));
    }
    fn test_status(&self, id: &str, cx: &App) -> Option<String> {
        self.results.get(id).map(|state| match state {
            TestState::Skipped => text(cx, Label::Skipped).to_owned(),
            TestState::Queued => text(cx, Label::Pending).to_owned(),
            TestState::Running => text(cx, Label::Testing).to_owned(),
            TestState::Done(Ok(time), _) => format!("{} ms", time.as_millis()),
            TestState::Done(Err(error), duration) => {
                format!("{}  {} ms", problem(cx, *error), duration.as_millis())
            }
        })
    }
}

fn matches(item: &CatalogModel, needle: &str) -> bool {
    needle.is_empty()
        || item.model.id.to_lowercase().contains(needle)
        || item.provider.name().to_lowercase().contains(needle)
        || item
            .model
            .aliases
            .iter()
            .any(|name| name.to_lowercase().contains(needle))
}

fn availability(config: &Config, item: &CatalogModel, cx: &App) -> Option<&'static str> {
    if !config.enabled(item.provider) {
        return Some(text(cx, Label::Inactive));
    }
    if let Some(issue) = item.model.issue {
        return Some(language(cx).text(issue.zh(), issue.en()));
    }
    if !item.available {
        return Some(text(cx, Label::Unavailable));
    }
    None
}

impl ServiceSettings {
    fn query(&self, cx: &App) -> Input {
        self.catalog
            .query
            .input("services-model-search", Label::Search, false, cx)
            .prefix(
                Icon::new(IconName::Search)
                    .small()
                    .text_color(cx.theme().muted_foreground),
            )
            .cleanable(true)
    }

    fn pagination(&self, len: usize, cx: &mut Context<Self>) -> AnyElement {
        if len <= PAGE_SIZE {
            return div().into_any_element();
        }
        let count = len.div_ceil(PAGE_SIZE);
        let page = self.catalog.page.min(count - 1);
        h_flex()
            .w_full()
            .justify_end()
            .gap_2()
            .child(
                icon_button(
                    "models-previous",
                    IconName::ArrowLeft,
                    text(cx, Label::Previous),
                )
                .disabled(page == 0)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.catalog.page = page.saturating_sub(1);
                    this.scroll.set_offset(Default::default());
                    cx.notify();
                })),
            )
            .child(note(format!("{} / {count}", page + 1), cx))
            .child(
                icon_button("models-next", IconName::ArrowRight, text(cx, Label::Next))
                    .disabled(page + 1 >= count)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.catalog.page = page + 1;
                        this.scroll.set_offset(Default::default());
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    pub(super) fn choose_page(&self, config: &Config, cx: &mut Context<Self>) -> AnyElement {
        let query = self.catalog.query.value(cx).trim().to_lowercase();
        let mut candidates = Vec::new();
        for provider in Provider::ALL {
            if provider == Provider::DeepL && provider.name().to_lowercase().contains(&query) {
                candidates.push((provider, None));
            }
            candidates.extend(
                config
                    .models(provider)
                    .filter(|item| item.enabled && matches(item, &query))
                    .map(|item| (provider, Some(item))),
            );
        }
        let mut page = v_flex().w_full().min_w_0().gap_2().child(self.query(cx));
        let mut previous = None;
        let offset = self
            .catalog
            .page
            .min(candidates.len().saturating_sub(1) / PAGE_SIZE)
            * PAGE_SIZE;
        for &(provider, candidate) in candidates.iter().skip(offset).take(PAGE_SIZE) {
            if previous != Some(provider) && provider != Provider::DeepL {
                page = page.child(note(provider.name(), cx).mt_2());
            }
            previous = Some(provider);
            let issue = match candidate {
                _ if !config.enabled(provider) => Some(text(cx, Label::Inactive)),
                _ if overview::missing_key(config, provider) => Some(text(cx, Label::Missing)),
                Some(item) => availability(config, item, cx).or_else(|| {
                    item.parameters
                        .validate(provider, &item.model)
                        .err()
                        .map(|_| text(cx, Label::Unavailable))
                }),
                None => None,
            };
            let id = candidate.map(|item| item.model.id.clone());
            let selected =
                config.provider == provider && config.selected(provider) == id.as_deref();
            let name = id.clone().unwrap_or_else(|| provider.name().to_owned());
            let stable = SharedString::from(format!("services-choose-{}-{name}", provider.id()));
            let mut row = h_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(div().min_w_0().flex_1().truncate().child(name.clone()));
            if let Some(reason) = issue {
                row = row.child(note(reason, cx));
            }
            if selected {
                row = row.child(Icon::new(IconName::Check).small());
            }
            page = page.child(
                Button::new(stable.clone())
                    .accessibility_id(stable)
                    .tooltip(name.clone())
                    .accessibility_label(name)
                    .toggled(selected)
                    .ghost()
                    .w_full()
                    .h_10()
                    .disabled(self.pending.is_some() || issue.is_some())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if selected {
                            this.navigate(Page::Overview, window, cx);
                        } else {
                            this.save(Change::Select(provider, id.clone()), window, cx);
                        }
                    }))
                    .child(row),
            );
        }
        if candidates.is_empty() {
            page = page.child(note(text(cx, Label::EmptySearch), cx).py_4());
        } else if candidates.len() == 1 && candidates[0].0 == Provider::DeepL && query.is_empty() {
            page = page.child(note(text(cx, Label::EmptySelection), cx).py_4());
        }
        page.child(self.pagination(candidates.len(), cx))
            .into_any_element()
    }

    fn model_row(&self, config: &Config, item: &CatalogModel, cx: &mut Context<Self>) -> Div {
        let busy = self.pending.is_some();
        let p = item.provider;
        let id = &item.model.id;
        let prefix = format!("service-model-{}-{id}", p.id());
        let unavailable = availability(config, item, cx);
        let mut identity = v_flex()
            .min_w_0()
            .flex_1()
            .gap_1()
            .child(div().text_sm().min_w_0().truncate().child(id.clone()));
        if let Some(reason) = unavailable {
            identity = identity.child(note(reason, cx));
        } else if config.provider == p && config.selected(p) == Some(id) {
            identity = identity.child(note(text(cx, Label::Current), cx));
        }
        if let Some(status) = self.catalog.test_status(id, cx) {
            let key = SharedString::from(format!("{prefix}-status"));
            let mut label = note(status.clone(), cx)
                .id(key.clone())
                .test_support()
                .role(Role::Status)
                .accessibility_id(key)
                .aria_label(status);
            if matches!(
                self.catalog.results.get(id),
                Some(TestState::Done(Err(_), _))
            ) {
                label = label.text_color(cx.theme().danger);
            }
            identity = identity.child(label);
        }
        let model = item.model.clone();
        let target = id.clone();
        let toggle = id.clone();
        let enabled = item.enabled;
        let action = if enabled {
            Label::RemoveModel
        } else {
            Label::AddModel
        };
        h_flex()
            .w_full()
            .min_w_0()
            .py_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(identity)
            .child(
                icon_button(
                    format!("{prefix}-test"),
                    IconName::RefreshCw,
                    text(cx, Label::Test),
                )
                .accessibility_label(format!("{} {id}", text(cx, Label::Test)))
                .disabled(busy || unavailable.is_some())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.probe(Probe::Single(model.clone()), window, cx)
                })),
            )
            .child(
                icon_button(
                    format!("{prefix}-options"),
                    IconName::SlidersHorizontal,
                    text(cx, Label::Options),
                )
                .accessibility_label(format!("{} {id}", text(cx, Label::Options)))
                .disabled(busy || !enabled || unavailable.is_some())
                .on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.edit_options(p, &target, window, cx)
                    }),
                ),
            )
            .child(
                icon_button(
                    format!("{prefix}-enable"),
                    if enabled { IconName::X } else { IconName::Plus },
                    text(cx, action),
                )
                .accessibility_label(format!("{} {id}", text(cx, action)))
                .toggled(enabled)
                .disabled(busy || (!enabled && unavailable.is_some()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.save(
                        Change::ModelEnabled(p, toggle.clone(), !enabled),
                        window,
                        cx,
                    );
                })),
            )
    }

    pub(super) fn models_page(&self, config: &Config, cx: &mut Context<Self>) -> AnyElement {
        let p = self.provider;
        let query = self.catalog.query.value(cx).trim().to_lowercase();
        let rows = config
            .models(p)
            .filter(|item| matches(item, &query) && self.catalog.filter.matches(item))
            .collect::<Vec<_>>();
        let enabled = config.models(p).filter(|item| item.enabled).count();
        let dirty = self
            .connection
            .as_ref()
            .is_some_and(|form| form.changed(cx));
        let disabled = self.pending.is_some() || !config.enabled(p);
        let mut toolbar = h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                button("service-model-sync", text(cx, Label::Sync))
                    .icon(IconName::RefreshCw)
                    .disabled(disabled || dirty)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.probe(Probe::Sync, window, cx)),
                    ),
            )
            .child(
                button("service-model-batch", text(cx, Label::Batch))
                    .disabled(disabled || enabled == 0)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.confirm_batch(enabled, window, cx)
                    })),
            );
        if self.catalog.running.is_some()
            && self.pending.as_ref().is_some_and(|j| j.kind == Kind::Batch)
        {
            toolbar = toolbar.child(
                button("service-model-skip", text(cx, Label::Skip))
                    .ghost()
                    .disabled(self.catalog.skipping)
                    .on_click(cx.listener(|this, _, _, cx| this.skip_test(cx))),
            );
        }
        let mut page = v_flex().w_full().gap_3().min_w_0().child(toolbar);
        if dirty {
            page = page.child(note(text(cx, Label::ConnectionChanged), cx));
        }
        page = page.child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_3()
                .child(div().flex_1().min_w_0().child(self.query(cx)))
                .child(div().w_40().child(self.catalog.filter_picker.render(
                    "service-model-filter",
                    Label::ModelFilter,
                    self.pending.is_some(),
                    cx,
                ))),
        );
        if rows.is_empty() {
            let message = if config.models(p).next().is_none() {
                Label::EmptyCatalog
            } else {
                Label::EmptySearch
            };
            page = page.child(note(text(cx, message), cx).py_4());
        }
        let offset = self
            .catalog
            .page
            .min(rows.len().saturating_sub(1) / PAGE_SIZE)
            * PAGE_SIZE;
        for model in rows.iter().skip(offset).take(PAGE_SIZE) {
            page = page.child(self.model_row(config, model, cx));
        }
        page.child(self.pagination(rows.len(), cx))
            .into_any_element()
    }
}

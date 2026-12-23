//! A window-scoped editor for translation settings and model capabilities.
mod labels;

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        scroll::ScrollableElement,
        select::{Select, SelectEvent, SelectItem, SelectState},
        spinner::Spinner,
        switch::Switch,
        v_flex,
    },
    *,
};
use labels::Label;
use lexift_translation::{
    Authentication, Cancel, CatalogModel, Change, Client, Config, ConnectionDraft,
    DEFAULT_TRANSLATION_PROMPT, Error, HeaderDraft, Model, ModelIssue, Parameters, Protocol,
    Provider, Result, Secret, ServiceBinding, SourceLanguage, Store, TargetLanguage,
    validate_prompt,
};
use lexift_ui::{Appearance, Language, ReadingPosition};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

/// The host installs one store shared by translation windows and settings.
/// Isolated profiles use an in-memory copy destination, never the system clipboard.
#[derive(Clone)]
pub struct TranslationServices {
    store: Store,
    committed: Option<ServiceBinding>,
    isolated_copy: Arc<Mutex<Option<Secret>>>,
    #[cfg(feature = "native-tests")]
    before_save: Option<Arc<dyn Fn() -> Result<()> + Send + Sync>>,
}

impl Global for TranslationServices {}

impl TranslationServices {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            committed: None,
            isolated_copy: Default::default(),
            #[cfg(feature = "native-tests")]
            before_save: None,
        }
    }

    #[cfg(feature = "native-tests")]
    pub fn with_isolated_save_gate(
        mut self,
        gate: impl Fn() -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        assert!(self.store.is_isolated());
        self.before_save = Some(Arc::new(gate));
        self
    }

    fn persist(&self, config: &Config, change: &Change) -> Result<Config> {
        #[cfg(feature = "native-tests")]
        if let Some(gate) = &self.before_save {
            gate()?;
        }
        self.store.save(config, change)
    }

    /// Only a completed load or a successful durable save may move this
    /// pointer. Individual settings drafts and probes stay window-local.
    fn publish(config: &Config, cx: &mut App) {
        let value = Some(config.binding());
        if cx.global::<Self>().committed != value {
            cx.global_mut::<Self>().committed = value;
        }
    }

    pub fn committed(&self) -> Option<ServiceBinding> {
        self.committed
    }

    pub fn store(&self) -> &Store {
        &self.store
    }
}

pub enum ServiceEvent {
    Saved(Arc<Config>),
}

/// A save receipt belongs to this editor. It carries neither the edits nor
/// the stored data. A new save supersedes an older receipt, even on failure.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SaveState {
    #[default]
    Idle,
    Writing(u64),
    Committed(u64),
    Failed(u64, Error),
}

fn language(cx: &App) -> Language {
    cx.global::<Appearance>().language()
}

fn text(cx: &App, label: Label) -> &'static str {
    label.text(language(cx))
}

fn problem(cx: &App, error: Error) -> &'static str {
    language(cx).text(error.zh(), error.en())
}

mod connection;
mod controls;
mod credentials;
mod models;
mod operations;
mod options;
mod overview;
mod prompt;
#[cfg(test)]
mod tests;

use connection::Connection;
use controls::{Entry, Field, Pick, Picker};
use credentials::KeyView;
use models::{Catalog, Filter, Probe};
use operations::{Job, Kind, Notice};
use options::Options;
use prompt::Prompt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Overview,
    Connection,
    Models,
    Choose,
    Options,
    Prompt,
}

/// The host constructs this view only on entering Translation. Each editor,
/// in-flight task and grant of credential access belongs to this one view.
pub struct ServiceSettings {
    services: Option<TranslationServices>,
    saved: Option<Arc<Config>>,
    page: Page,
    provider: Provider,
    scroll: ReadingPosition,
    focus: FocusHandle,
    language: Language,
    source: Option<Picker>,
    target: Option<Picker>,
    connection: Option<Connection>,
    credential: KeyView,
    key_focus: FocusHandle,
    catalog: Catalog,
    options: Option<Options>,
    drafts: BTreeMap<(Provider, String), options::Draft>,
    prompt: Option<Prompt>,
    save_state: SaveState,
    exit_locked: bool,
    pending: Option<Job>,
    notice: Option<Notice>,
    epoch: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ServiceEvent> for ServiceSettings {}
impl EventEmitter<SaveState> for ServiceSettings {}

impl ServiceSettings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.hide_key(cx);
            }
        });
        let locale = cx.observe_global_in::<Appearance>(window, |this, window, cx| {
            if this.language != language(cx) {
                this.language = language(cx);
                this.sync_pickers(window, cx);
            }
            cx.notify();
        });
        let key_focus = cx.focus_handle();
        let blur = cx.on_focus_out(&key_focus, window, |this, _, _, cx| this.hide_key(cx));
        let mut this = Self {
            services: cx.try_global::<TranslationServices>().cloned(),
            saved: None,
            page: Page::Overview,
            provider: Provider::DeepL,
            scroll: ReadingPosition::default(),
            focus: cx.focus_handle(),
            language: language(cx),
            source: None,
            target: None,
            connection: None,
            credential: KeyView::Hidden,
            key_focus,
            catalog: Catalog::new(window, cx),
            options: None,
            drafts: BTreeMap::new(),
            prompt: None,
            save_state: SaveState::Idle,
            exit_locked: false,
            pending: None,
            notice: None,
            epoch: 0,
            _subscriptions: vec![activation, locale, blur],
        };
        this.load(window, cx);
        this
    }

    /// Includes edits in collapsed details and inactive models.
    pub fn has_draft(&self, cx: &App) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|form| form.changed(cx))
            || self.prompt.as_ref().is_some_and(|form| form.changed(cx))
            || self.options.as_ref().is_some_and(|form| form.changed(cx))
            || !self.drafts.is_empty()
            || self.credential.changed(cx)
    }

    pub fn is_saving(&self) -> bool {
        matches!(self.save_state, SaveState::Writing(_))
    }

    pub fn save_state(&self) -> SaveState {
        self.save_state
    }

    /// Once the host has decided to close, a late catalog probe must not
    /// begin a write during the asynchronous history and file drain.
    pub fn lock_exit(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.exit_locked = locked;
        if locked {
            self.stop_probes(cx);
        }
    }

    /// End transient access. Edits to non-sensitive preferences survive a
    /// navigation change until the user explicitly saves or discards them.
    pub fn left_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_key(cx);
        self.stop_probes(cx);
        self.catalog.reset(window, cx);
        self.scroll.reset();
        cx.notify();
    }

    pub fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() {
            return;
        }
        self.save_state = SaveState::Idle;
        self.left_page(window, cx);
        self.connection = None;
        self.options = None;
        self.drafts.clear();
        self.prompt = None;
        self.notice = None;
        self.page = Page::Overview;
        self.sync_pickers(window, cx);
        cx.notify();
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_key(cx);
        self.stop_probes(cx);
        if self.page == Page::Options {
            self.retain_options(cx);
        }
        if !matches!(page, Page::Models | Page::Options) || self.page != Page::Options {
            self.catalog.reset(window, cx);
        }
        self.page = page;
        self.notice = None;
        self.scroll.reset();
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            self.stop_probes(cx);
            return;
        }
        if self.credential.visible() {
            self.hide_key(cx);
            return;
        }
        match self.page {
            Page::Overview => {}
            Page::Connection | Page::Models => {
                if self
                    .connection
                    .as_ref()
                    .is_some_and(|form| form.changed(cx))
                {
                    self.confirm_discard(false, window, cx);
                } else {
                    self.connection = None;
                    self.navigate(Page::Overview, window, cx);
                }
            }
            Page::Prompt => {
                self.prompt = None;
                self.navigate(Page::Overview, window, cx);
            }
            Page::Choose => self.navigate(Page::Overview, window, cx),
            Page::Options => self.navigate(Page::Models, window, cx),
        }
    }
}

impl Render for ServiceSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut column = v_flex()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .pl_1()
            .pr_3()
            .py_1()
            .gap_4();
        if let Some(config) = &self.saved {
            if self.page != Page::Overview {
                column = column.child(self.heading(config, cx));
            }
            if self.notice.is_some() || self.pending.is_some() {
                column = column.child(self.status(cx));
            }
            let region = match self.page {
                Page::Overview => self.overview(config, cx),
                Page::Connection => self.connection_page(config, cx),
                Page::Models => self.models_page(config, cx),
                Page::Choose => self.choose_page(config, cx),
                Page::Options => self.options_page(cx),
                Page::Prompt => self.prompt_page(cx),
            };
            column = column.child(region);
        } else {
            column = column.child(self.status(cx));
        }
        let scroll = self.scroll.before_layout(window);
        v_flex()
            .id("translation-services")
            .role(Role::Group)
            .accessibility_id("services-viewport")
            .aria_label(text(cx, Label::Providers))
            .track_focus(&self.focus)
            .size_full()
            .min_w_0()
            .min_h_0()
            .track_scroll(scroll)
            .overflow_y_scroll()
            .vertical_scrollbar(scroll)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                    && !window.has_active_dialog(cx)
                    && (this.page != Page::Overview || this.pending.is_some())
                {
                    if this.page == Page::Options && this.pending.is_none() {
                        this.options = None;
                        this.navigate(Page::Models, window, cx);
                    } else {
                        this.back(window, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .child(column)
    }
}

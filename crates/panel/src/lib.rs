//! Keyboard-first search over the application's available commands.

mod context;
mod presentation;
mod results;
use context::ContextState;
pub use context::{ACQUIRE, PREVIEW, PanelRequest, Preview, SourceInfo, register};
#[cfg(test)]
mod tests;
pub mod tray;
mod view;

use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    ScrollHandle, SharedString, Subscription, Window,
    component::{
        ActiveTheme as _,
        input::{InputEvent, InputState},
    },
};
use lexift_commands::{Catalog, CommandId, Source, Target, TargetList};
use lexift_ui::Msg;
use lexift_ui::{Appearance, Language};

use std::sync::Arc;

const MAX_HEIGHT: f32 = 800.;

/// The application owns dispatch, focus restoration and the native window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelEvent {
    Run(CommandId),
    Context(PanelRequest),
    Dismiss,
}

/// One short-lived search session. Text, undo history and IME state live in
/// the input entity and retire with the panel.
pub struct Panel {
    catalog: Arc<Catalog>,
    input: Entity<InputState>,
    results: TargetList,
    context: ContextState,
    scroll: ScrollHandle,
    notification: Option<AnyView>,
    max_height: f32,
    recents: Vec<CommandId>,
    applied_query: SharedString,
    enter_held: bool,
    escape_held: bool,
    language: Language,
    rem: f32,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<PanelEvent> for Panel {}

impl Focusable for Panel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Panel {
    /// Open on the catalog's first available command, ready to type.
    pub fn new(catalog: Arc<Catalog>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = cx.global::<Appearance>().language();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder(language))
                .validate(|query, _| query.len() <= 2048 && query.chars().count() <= 512)
        });
        input.update(cx, |field, cx| field.focus(window, cx));
        let changes = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => this.sync_query(cx),
            InputEvent::Blur => {
                this.enter_held = false;
                this.escape_held = false;
                this.context.tab_held = false;
                this.context.acquire_on_release = None;
            }
            _ => {}
        });
        let appearance = cx.observe_global_in::<Appearance>(window, |this, window, cx| {
            let language = cx.global::<Appearance>().language();
            if this.language != language {
                this.language = language;
                this.input.update(cx, |field, cx| {
                    field.set_placeholder(placeholder(language), window, cx)
                });
            }
            this.rem = cx.theme().font_size.as_f32();
            cx.notify();
        });
        let release = cx.on_release(|this, cx| this.context.retire_preview(cx));
        let owner = cx.weak_entity();
        let handle = window.window_handle();
        let focus = input.focus_handle(cx);
        let tab = cx.intercept_keystrokes(move |event, window, cx| {
            let key = &event.keystroke;
            if window.window_handle() != handle
                || !focus.is_focused(window)
                || key.key != "tab"
                || key.modifiers != Default::default()
            {
                return;
            }
            let _ = owner.update(cx, |this, cx| {
                if this.input.read(cx).is_composing() {
                    return;
                }
                cx.stop_propagation();
                if !this.context.tab_held {
                    this.context.tab_held = true;
                    this.toggle_preview(cx);
                }
            });
        });
        Self {
            results: results::initial(&catalog, ""),
            context: ContextState::default(),
            scroll: ScrollHandle::new(),
            notification: None,
            max_height: MAX_HEIGHT,
            recents: Vec::new(),
            catalog,
            input,
            applied_query: SharedString::default(),
            enter_held: false,
            escape_held: false,
            language,
            rem: cx.theme().font_size.as_f32(),
            _subscriptions: [changes, appearance, tab, release],
        }
    }

    /// Client height in DIPs before opening the native window. Recent activity
    /// annotates existing rows, so the host never has to wait for storage.
    pub fn initial_height(catalog: &Catalog, cx: &App) -> f32 {
        Self::initial_height_in(catalog, MAX_HEIGHT, cx)
    }

    /// Fit complete rows before creating the HWND, even when no later
    /// source, theme or recent activity update will trigger an observer.
    pub fn initial_height_in(catalog: &Catalog, available: f32, cx: &App) -> f32 {
        let count = catalog
            .entries()
            .iter()
            .filter(|command| command.is_available(Source::App))
            .count();
        Self::fit_rows(
            count,
            cx.theme().font_size.as_f32(),
            available.clamp(1., MAX_HEIGHT),
            0.,
            |_| false,
        )
    }

    /// Replace the host's preference-limited snapshot. An empty list clears
    /// every marker. A late reply never rebuilds results or touches focus.
    pub fn set_recents(&mut self, ids: Vec<CommandId>, cx: &mut Context<Self>) {
        let mut recents = Vec::new();
        for id in ids {
            if !recents.contains(&id) && self.catalog.get(id).is_some() {
                recents.push(id);
            }
        }
        if self.recents != recents {
            self.recents = recents;
            cx.notify();
        }
    }

    /// Desired client height in DIPs. Anchoring the top edge keeps the search
    /// field and IME candidate position steady while the result count changes.
    pub fn preferred_height(&self) -> f32 {
        self.content_height().min(self.max_height)
    }

    pub fn set_max_height(&mut self, limit: f32) {
        self.max_height = limit.clamp(1., MAX_HEIGHT);
    }

    /// Room for a localized two-line notice below the results, in rems.
    pub const NOTIFICATION_HEIGHT: f32 = 3.;

    /// Keep window-level feedback separate from source and preview status.
    /// The host owns its lifetime and only supplies a view while visible.
    pub fn set_notification(&mut self, view: Option<AnyView>, cx: &mut Context<Self>) {
        self.notification = view;
        self.reveal_selection();
        cx.notify();
    }

    fn rebuild(&mut self, preserve: bool) {
        let preferred = self.results.selected().map(|t| t.source);
        let sources: Vec<_> = self
            .context
            .sources
            .iter()
            .map(|s| s.source())
            .chain([Source::App])
            .collect();
        let items =
            self.catalog
                .search_targets(&self.applied_query, &sources, preferred, &self.recents);
        self.results.replace(items, &self.applied_query, preserve);
        self.reveal_selection();
    }

    // Input change notifications can be deferred beyond the next key or click.
    // Reconcile first, and don't reset a user's selection on delayed delivery.
    fn sync_query(&mut self, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        if input.is_composing() {
            return;
        }
        let query = input.value();
        if self.applied_query != query {
            self.context.interact();
            self.context.feedback = None;
            self.context.retire_preview(cx);
            self.applied_query = query;
            self.rebuild(false);
            cx.notify();
        }
    }

    fn run(&mut self, clicked: Option<Target>, cx: &mut Context<Self>) {
        if self.context.busy() || self.input.read(cx).is_composing() {
            return;
        }
        self.sync_query(cx);
        if let Some(target) = clicked.or_else(|| self.results.selected())
            && self.results.select(target)
        {
            self.context.interact();
            self.context.feedback = None;
            if target.source == Source::App {
                self.context.retire_preview(cx);
                cx.notify();
                cx.emit(PanelEvent::Run(target.id));
            } else {
                self.start_context(target, cx);
            }
        }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.context.expanded.is_some() {
            self.context.retire_preview(cx);
            cx.notify();
        } else if self.input.read(cx).value().is_empty() {
            cx.emit(PanelEvent::Dismiss);
        } else {
            self.input.update(cx, |field, cx| field.clean(window, cx));
        }
    }
}

fn placeholder(language: Language) -> &'static str {
    language.label(Msg::PanelSearchPlaceholder)
}

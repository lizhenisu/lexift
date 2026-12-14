//! Keyboard-first search over the application's available commands.

mod results;
#[cfg(test)]
mod tests;
mod view;

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString,
    Subscription, Window,
    component::{
        ActiveTheme as _,
        input::{InputEvent, InputState},
    },
};
use lexift_commands::{Catalog, CommandId, Source};
use lexift_ui::Msg;
use lexift_ui::{Appearance, Language};
use results::Results;
use std::sync::Arc;

/// The application owns dispatch, focus restoration and the native window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelEvent {
    Run(CommandId),
    Dismiss,
}

/// One short-lived search session. Text, undo history and IME state live in
/// the input entity and retire with the panel.
pub struct Panel {
    catalog: Arc<Catalog>,
    input: Entity<InputState>,
    results: Results,
    recents: Vec<CommandId>,
    applied_query: SharedString,
    enter_held: bool,
    escape_held: bool,
    language: Language,
    rem: f32,
    _subscriptions: [Subscription; 2],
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
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder(language)));
        input.update(cx, |field, cx| field.focus(window, cx));
        let changes = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => this.sync_query(cx),
            InputEvent::Blur => {
                this.enter_held = false;
                this.escape_held = false;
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
        Self {
            results: Results::search(&catalog, ""),
            recents: Vec::new(),
            catalog,
            input,
            applied_query: SharedString::default(),
            enter_held: false,
            escape_held: false,
            language,
            rem: cx.theme().font_size.as_f32(),
            _subscriptions: [changes, appearance],
        }
    }

    /// Client height in DIPs before opening the native window. Recent activity
    /// annotates existing rows, so the host never has to wait for storage.
    pub fn initial_height(catalog: &Catalog, cx: &App) -> f32 {
        let count = catalog
            .entries()
            .iter()
            .filter(|command| command.is_available(Source::App))
            .count();
        cx.theme().font_size.as_f32() * view::height_in_rems(count)
    }

    /// Replace the host's preference-limited snapshot. An empty list clears
    /// every marker. A late reply never rebuilds results or touches focus.
    pub fn set_recents(&mut self, ids: Vec<CommandId>, cx: &mut Context<Self>) {
        let mut recents = Vec::new();
        for id in ids {
            if !recents.contains(&id)
                && self
                    .catalog
                    .get(id)
                    .is_some_and(|command| command.is_available(Source::App))
            {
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
        self.rem * view::height_in_rems(self.results.ids().len())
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
            self.results = Results::search(&self.catalog, &query);
            self.applied_query = query;
            cx.notify();
        }
    }

    fn run(&mut self, clicked: Option<CommandId>, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            return;
        }
        self.sync_query(cx);
        if let Some(id) = clicked.or_else(|| self.results.selected())
            && self.results.select(id)
        {
            cx.notify();
            cx.emit(PanelEvent::Run(id));
        }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).value().is_empty() {
            cx.emit(PanelEvent::Dismiss);
        } else {
            self.input.update(cx, |field, cx| field.clean(window, cx));
        }
    }
}

fn placeholder(language: Language) -> &'static str {
    language.label(Msg::PanelSearchPlaceholder)
}

//! Display preferences for the command panel. Recording and retention are
//! separate concerns and are never changed by either control here.

#[cfg(test)]
mod tests;

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, FontWeight, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, WindowExt as _,
        button::Button,
        h_flex,
        input::{Enter, Escape, Input, InputEvent, InputState},
        switch::Switch,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    rems,
};
use lexift_ui::{Appearance, Language, Msg};

const MIN: u8 = 1;
const MAX: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelEvent {
    ShowRecent(bool),
    RecentLimit(u8),
}

/// Confirmed values plus the individual request being processed or rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelStatus {
    show: bool,
    limit: u8,
    busy: Option<PanelEvent>,
    error: Option<PanelEvent>,
}

impl Global for PanelStatus {}

impl Default for PanelStatus {
    fn default() -> Self {
        Self::new(true, 5)
    }
}

impl PanelStatus {
    pub fn new(show: bool, limit: u8) -> Self {
        Self {
            show,
            limit: limit.clamp(MIN, MAX),
            busy: None,
            error: None,
        }
    }

    pub fn with_busy(mut self, request: Option<PanelEvent>) -> Self {
        self.busy = request;
        self
    }

    pub fn with_error(mut self, request: Option<PanelEvent>) -> Self {
        self.error = request;
        self
    }

    pub fn show_recent(self) -> bool {
        self.show
    }

    pub fn recent_limit(self) -> u8 {
        self.limit
    }

    pub fn busy(self) -> Option<PanelEvent> {
        self.busy
    }

    pub fn error(self) -> Option<PanelEvent> {
        self.error
    }

    fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LimitError {
    Invalid,
    Save,
}

/// Parse only on completion. Full-width digits are common with Chinese IMEs.
fn parse_limit(text: &str) -> Option<u8> {
    let value = text.trim().chars().try_fold(0_u8, |total, c| {
        let digit = match c {
            '0'..='9' => c as u8 - b'0',
            '０'..='９' => (c as u32 - '０' as u32) as u8,
            _ => return None,
        };
        total.checked_mul(10)?.checked_add(digit)
    })?;
    (MIN..=MAX).contains(&value).then_some(value)
}

pub struct PanelPreferences {
    field: Entity<InputState>,
    show_retry: FocusHandle,
    confirmed: u8,
    draft: Option<SharedString>,
    pending_limit: Option<u8>,
    pending_show: Option<bool>,
    limit_error: Option<LimitError>,
    show_error: Option<bool>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<PanelEvent> for PanelPreferences {}

impl PanelPreferences {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = PanelStatus::current(cx);
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(status.limit.to_string())
                .validate(|text, _| text.len() <= 64)
        });
        let input = cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.sync_draft(cx);
                cx.notify();
            }
            // Moving focus into a close/reset confirmation must not commit
            // the very draft the user is being asked whether to discard.
            InputEvent::Blur if this.limit_error.is_none() && !window.has_active_dialog(cx) => {
                this.submit(window, cx)
            }
            _ => {}
        });
        let state = cx.observe_global_in::<PanelStatus>(window, |this, window, cx| {
            this.reconcile(PanelStatus::current(cx), window, cx);
            cx.notify();
        });
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        Self {
            field,
            show_retry: cx.focus_handle().tab_stop(true),
            confirmed: status.limit,
            draft: None,
            pending_limit: None,
            pending_show: None,
            limit_error: None,
            show_error: None,
            _subscriptions: [input, state, appearance],
        }
    }

    pub fn has_draft(&self) -> bool {
        self.draft.is_some() && self.pending_limit.is_none()
    }

    pub fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_error = None;
        self.pending_limit = None;
        self.pending_show = None;
        self.restore(PanelStatus::current(cx).limit, window, cx);
    }

    fn restore(&mut self, limit: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| {
            field.set_value(limit.to_string(), window, cx);
        });
        self.confirmed = limit;
        self.draft = None;
        self.limit_error = None;
        cx.notify();
    }

    // Enter and a subsequent click can precede the field's queued Change.
    // Re-reading an identical draft must not clear its validation error.
    fn sync_draft(&mut self, cx: &App) {
        let text = self.field.read(cx).value();
        let draft = (text.as_ref() != self.confirmed.to_string()).then_some(text);
        if draft != self.draft {
            self.draft = draft;
            self.limit_error = None;
        }
    }

    fn reconcile(&mut self, status: PanelStatus, window: &mut Window, cx: &mut Context<Self>) {
        // A change to a different field must not acknowledge an outstanding
        // request, reset the caret or destroy the exact text of a failed draft.
        if let Some(show) = self.pending_show
            && !matches!(status.busy, Some(PanelEvent::ShowRecent(_)))
        {
            if status.error == Some(PanelEvent::ShowRecent(show)) {
                self.pending_show = None;
                self.show_error = Some(show);
            } else if status.show == show {
                self.pending_show = None;
            }
        }
        if self.show_error == Some(status.show) {
            self.show_error = None;
        }
        if matches!(status.busy, Some(PanelEvent::RecentLimit(_))) {
            return;
        }
        if let Some(limit) = self.pending_limit {
            if status.error == Some(PanelEvent::RecentLimit(limit)) {
                self.pending_limit = None;
                self.limit_error = Some(LimitError::Save);
            } else if status.limit == limit {
                self.pending_limit = None;
                self.restore(limit, window, cx);
            }
        } else if self.confirmed != status.limit {
            self.confirmed = status.limit;
            if self.draft.is_none()
                || parse_limit(&self.field.read(cx).value()) == Some(status.limit)
            {
                self.restore(status.limit, window, cx);
            }
        }
    }

    fn saving_limit(&self, cx: &App) -> bool {
        self.pending_limit.is_some()
            || matches!(
                PanelStatus::current(cx).busy,
                Some(PanelEvent::RecentLimit(_))
            )
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving_limit(cx) || self.field.read(cx).is_composing() {
            return;
        }
        self.sync_draft(cx);
        let Some(text) = &self.draft else {
            return;
        };
        match parse_limit(text) {
            None => self.limit_error = Some(LimitError::Invalid),
            Some(value) if value == self.confirmed => self.restore(value, window, cx),
            Some(value) => {
                self.pending_limit = Some(value);
                self.limit_error = None;
                cx.emit(PanelEvent::RecentLimit(value));
            }
        }
        cx.notify();
    }

    fn toggle(&mut self, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        let status = PanelStatus::current(cx);
        if self.pending_show.is_some()
            || matches!(status.busy, Some(PanelEvent::ShowRecent(_)))
            || status.show == show
        {
            return;
        }
        if !show && self.limit_error.is_none() {
            self.submit(window, cx);
        }
        self.pending_show = Some(show);
        self.show_error = None;
        cx.emit(PanelEvent::ShowRecent(show));
        cx.notify();
    }

    fn number(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let label = language.label(Msg::RecentLimit);
        h_flex()
            .w_full()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_5()
            .gap_4()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(language.label(Msg::RecentLimitHint)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .w(rems(5.))
                    .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                        if !this.field.read(cx).is_composing() {
                            cx.stop_propagation();
                            if !this.saving_limit(cx) {
                                this.restore(this.confirmed, window, cx);
                            }
                        }
                    }))
                    .capture_action(cx.listener(|this, action: &Enter, window, cx| {
                        if !action.secondary && !action.shift && !this.field.read(cx).is_composing()
                        {
                            cx.stop_propagation();
                            this.submit(window, cx);
                        }
                    }))
                    .child(
                        Input::new(&self.field)
                            .id("panel-recent-limit")
                            .accessibility_id("panel-recent-limit")
                            .aria_label(label)
                            .readonly(self.saving_limit(cx))
                            .text_align(gpui_kit::TextAlign::Center),
                    ),
            )
    }
}

impl Render for PanelPreferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = cx.global::<Appearance>().language();
        let label = language.label(Msg::ShowRecent);
        let status = PanelStatus::current(cx);
        let show = self.pending_show.unwrap_or(status.show);
        let saving =
            self.pending_show.is_some() || matches!(status.busy, Some(PanelEvent::ShowRecent(_)));
        let retry = language.label(Msg::Retry);
        v_flex()
            .w_full()
            .gap_5()
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_5()
                    .child(
                        v_flex()
                            .id("panel-show-label")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .when(!saving, |row| {
                                row.cursor_pointer().on_click(cx.listener(
                                    move |this, _, window, cx| this.toggle(!show, window, cx),
                                ))
                            })
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                            .child(
                                div()
                                    .text_sm()
                                    .whitespace_normal()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(language.label(Msg::ShowRecentHint)),
                            ),
                    )
                    .child(
                        Switch::new("panel-show-recent")
                            .mt_1()
                            .accessibility_label(label)
                            .checked(show)
                            .disabled(saving)
                            .on_change(
                                cx.listener(|this, show, window, cx| {
                                    this.toggle(*show, window, cx)
                                }),
                            ),
                    ),
            )
            .when_some(self.show_error, |page, target| {
                page.child(
                    h_flex()
                        .gap_3()
                        .child(error(
                            "panel-show-error",
                            language.label(Msg::ShowRecentSaveFailed),
                            cx,
                        ))
                        .child(
                            Button::new("panel-retry")
                                .accessibility_id("panel-retry")
                                .track_focus(&self.show_retry)
                                .label(retry)
                                .outline()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    // Retry disappears on activation. Its preceding
                                    // tab stop is the switch that owns this error.
                                    if this.show_retry.is_focused(window) {
                                        window.focus_prev(cx);
                                    }
                                    this.toggle(target, window, cx)
                                })),
                        ),
                )
            })
            .when(show, |page| page.child(self.number(language, cx)))
            .when_some(self.limit_error, |page, issue| {
                let message = match (show, issue) {
                    (false, _) => language.label(Msg::RecentLimitHidden),
                    (true, LimitError::Invalid) => language.label(Msg::RecentLimitInvalid),
                    (true, LimitError::Save) => language.label(Msg::RecentLimitSaveFailed),
                };
                page.child(
                    h_flex()
                        .gap_3()
                        .child(error("panel-limit-error", message, cx))
                        .when(show && issue == LimitError::Save, |row| {
                            let id = if self.show_error.is_some() {
                                "panel-limit-retry"
                            } else {
                                "panel-retry"
                            };
                            row.child(
                                Button::new(id)
                                    .accessibility_id(id)
                                    .label(retry)
                                    .outline()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.field.update(cx, |field, cx| field.focus(window, cx));
                                        this.submit(window, cx);
                                    })),
                            )
                        }),
                )
            })
    }
}

fn error(id: &'static str, text: &'static str, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .accessibility_id(id)
        .role(Role::Status)
        .aria_label(text)
        .flex_1()
        .min_w_0()
        .text_sm()
        .whitespace_normal()
        .text_color(cx.theme().danger)
        .child(text)
}

//! Edit a global shortcut without replacing the effective key until the host
//! confirms both registration and storage. The same page handles entry recovery.

use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Global, InteractiveElement as _, IntoElement,
    KeyDownEvent, KeyUpEvent, Keystroke, ParentElement as _, Render, Role,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Selectable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        kbd::Kbd,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};
use lexift_commands::{Feature, Hotkey, HotkeyError};
use lexift_ui::{Appearance, Language, Msg};

use super::icon;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShortcutEvent {
    Apply(Hotkey),
    Retry,
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShortcutError {
    Conflict,
    Registration,
    Tray,
    Storage,
    Unavailable,
}

/// Host-owned, confirmed state. The configured key can be unavailable at
/// startup; an unsuccessful edit can leave a different key fully functional.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShortcutStatus {
    configured: Hotkey,
    active: Option<Hotkey>,
    hotkey_error: Option<ShortcutError>,
    tray_error: Option<ShortcutError>,
    busy: bool,
}

impl Global for ShortcutStatus {}

impl ShortcutStatus {
    pub fn new(
        configured: Hotkey,
        active: Option<Hotkey>,
        hotkey_error: Option<ShortcutError>,
        tray_error: Option<ShortcutError>,
    ) -> Self {
        Self {
            configured,
            active,
            hotkey_error,
            tray_error,
            busy: false,
        }
    }

    pub fn with_busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn active(self) -> Option<Hotkey> {
        self.active
    }
    pub fn configured(self) -> Hotkey {
        self.configured
    }
    pub fn hotkey_error(self) -> Option<ShortcutError> {
        self.hotkey_error
    }
    pub fn tray_error(self) -> Option<ShortcutError> {
        self.tray_error
    }
    pub fn is_busy(self) -> bool {
        self.busy
    }
    pub fn needs_recovery(self) -> bool {
        self.active.is_none() && self.tray_error.is_some()
    }

    fn can_retry(self) -> bool {
        self.active.is_none() || self.tray_error.is_some()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeatureStatus {
    shortcuts: [ShortcutStatus; Feature::ALL.len()],
    pub toolbar: bool,
    pub failed: bool,
    pub pending: Option<bool>,
}
impl Global for FeatureStatus {}
impl Default for FeatureStatus {
    fn default() -> Self {
        Self {
            shortcuts: Feature::ALL.map(|feature| {
                let key = feature.hotkey();
                ShortcutStatus::new(key, Some(key), None, None)
            }),
            toolbar: false,
            failed: false,
            pending: None,
        }
    }
}

impl FeatureStatus {
    pub fn get(&self, feature: Feature) -> ShortcutStatus {
        self.shortcuts[feature as usize]
    }
    pub fn set(&mut self, feature: Feature, status: ShortcutStatus) {
        self.shortcuts[feature as usize] = status;
    }
}

#[derive(Clone, Copy)]
enum Binding {
    Panel,
    Action(Feature),
}

macro_rules! scoped {
    ($editor:expr, $id:literal) => {
        match $editor.binding {
            Binding::Panel => $id,
            Binding::Action(Feature::Translation) => concat!("translate-", $id),
            Binding::Action(Feature::Ocr) => concat!("ocr-", $id),
            Binding::Action(Feature::Annotate) => concat!("annotate-", $id),
            Binding::Action(Feature::Capture) => concat!("capture-", $id),
            Binding::Action(Feature::CustomCapture) => concat!("custom-", $id),
            Binding::Action(Feature::RecordPause) => concat!("pause-", $id),
            Binding::Action(Feature::RecordStop) => concat!("stop-", $id),
        }
    };
}

struct Recording {
    // All three subscriptions retire on success, cancellation or window close.
    _subscriptions: [Subscription; 3],
    validation: Option<HotkeyError>,
    held: Option<Hotkey>,
}

#[derive(Clone, Copy)]
struct Candidate {
    key: Hotkey,
    failure: Option<ShortcutError>,
}

/// One settings window owns this editor. The recording and draft never enter
/// the host's saved state except through an explicit Apply request.
pub struct Shortcuts {
    binding: Binding,
    record: FocusHandle,
    apply: FocusHandle,
    recording: Option<Recording>,
    candidate: Option<Candidate>,
    pending: Option<ShortcutEvent>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<ShortcutEvent> for Shortcuts {}

impl Shortcuts {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::for_binding(Binding::Panel, cx)
    }

    pub(super) fn feature(feature: Feature, cx: &mut Context<Self>) -> Self {
        Self::for_binding(Binding::Action(feature), cx)
    }

    fn status(&self, cx: &App) -> ShortcutStatus {
        match self.binding {
            Binding::Panel => *cx.global::<ShortcutStatus>(),
            Binding::Action(feature) => cx.global::<FeatureStatus>().get(feature),
        }
    }

    /// An unavailable binding always uses the registration error. When the
    /// old key works, its failed edit belongs to this window's review and
    /// survives relabeling only until the user discards or replaces it.
    pub(super) fn guide_status(&self, cx: &App) -> ShortcutStatus {
        let mut status = self.status(cx);
        if let Some(active) = status.active {
            status.hotkey_error = self
                .candidate
                .filter(|draft| draft.key != active)
                .and_then(|draft| draft.failure);
        }
        status
    }

    fn for_binding(binding: Binding, cx: &mut Context<Self>) -> Self {
        let changed = |this: &mut Self, cx: &mut Context<Self>| {
            this.reconcile(this.status(cx));
            cx.notify();
        };
        let status = match binding {
            Binding::Panel => cx.observe_global::<ShortcutStatus>(changed),
            Binding::Action(_) => cx.observe_global::<FeatureStatus>(changed),
        };
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        Self {
            binding,
            record: cx.focus_handle().tab_stop(true),
            apply: cx.focus_handle().tab_stop(true),
            recording: None,
            candidate: None,
            pending: None,
            _subscriptions: [status, appearance],
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Stop listening on navigation, without discarding an unsubmitted review.
    pub fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn has_draft(&self) -> bool {
        self.candidate.is_some() && !matches!(self.pending, Some(ShortcutEvent::Apply(_)))
    }

    pub(super) fn reset_editor(&mut self, cx: &mut Context<Self>) {
        self.recording = None;
        self.candidate = None;
        self.pending = None;
        cx.notify();
    }

    fn reconcile(&mut self, status: ShortcutStatus) {
        if status.busy {
            return;
        }
        match self.pending {
            Some(ShortcutEvent::Apply(key)) => {
                if (status.active == Some(key) || self.standby(status))
                    && status.configured == key
                    && status.hotkey_error.is_none()
                {
                    self.candidate = None;
                } else if let Some(error) = status.hotkey_error {
                    self.candidate = Some(Candidate {
                        key,
                        failure: Some(error),
                    });
                } else {
                    // An unrelated tray update is not acknowledgement of this edit.
                    return;
                }
            }
            Some(ShortcutEvent::Retry) | Some(ShortcutEvent::Quit) | None => {}
        }
        self.pending = None;
    }

    fn busy(&self, cx: &App) -> bool {
        self.pending.is_some() || self.status(cx).busy
    }

    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        self.record.focus(window, cx);
        if self.is_recording() {
            self.cancel_recording(cx);
            return;
        }
        self.candidate = None;
        let owner = cx.weak_entity();
        let surface = window.window_handle();
        let focus = self.record.clone();
        // Capture before the settings window's shortcuts (notably Ctrl+K).
        // Restrict this temporary application listener to its exact focus owner.
        let capture = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != surface || !focus.is_focused(window) {
                return;
            }
            let stroke = &event.keystroke;
            if stroke.key == "tab"
                && !stroke.modifiers.control
                && !stroke.modifiers.alt
                && !stroke.modifiers.platform
            {
                return;
            }
            cx.stop_propagation();
            if !stroke.is_modifier_key()
                && !matches!(stroke.key.as_str(), "ctrl" | "cmd" | "win" | "fn")
            {
                let _ = owner.update(cx, |this, cx| this.record_key(stroke, cx));
            }
        });
        let focus = cx.on_blur(&self.record, window, |this, _, cx| {
            this.cancel_recording(cx)
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_recording(cx);
            }
        });
        self.recording = Some(Recording {
            _subscriptions: [capture, focus, activation],
            validation: None,
            held: None,
        });
        cx.notify();
    }

    fn record_key(&mut self, stroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.as_mut() else {
            return;
        };
        if stroke.key == "escape" {
            self.cancel_recording(cx);
            return;
        }
        if recording.held.is_some() {
            return;
        }
        let m = stroke.modifiers;
        match Hotkey::from_key(&stroke.key, m.control, m.alt, m.shift, m.platform) {
            Err(error) => recording.validation = Some(error),
            Ok(key) => {
                recording.validation = None;
                recording.held = Some(key);
            }
        }
        cx.notify();
    }

    // Keep intercepting through the matching release. Otherwise an auto-repeat
    // of Ctrl+K can re-enter the parent action as soon as the draft appears.
    fn on_release(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.recording.as_ref().and_then(|r| r.held) else {
            return;
        };
        let released = Hotkey::from_key(
            &event.keystroke.key,
            key.ctrl(),
            key.alt(),
            key.shift(),
            key.win(),
        );
        if released != Ok(key) {
            return;
        }
        cx.stop_propagation();
        self.recording = None;
        let status = self.status(cx);
        if Some(key) != status.active && !(self.standby(status) && key == status.configured) {
            self.candidate = Some(Candidate { key, failure: None });
            self.apply.focus(window, cx);
        }
        cx.notify();
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        self.candidate = None;
        self.record.focus(window, cx);
        cx.notify();
    }

    fn request(&mut self, event: ShortcutEvent, cx: &mut Context<Self>) {
        if self.busy(cx) {
            return;
        }
        self.cancel_recording(cx);
        if event != ShortcutEvent::Quit {
            self.pending = Some(event);
        }
        cx.notify();
        cx.emit(event);
    }

    fn current(
        &self,
        status: ShortcutStatus,
        language: Language,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let action = if self.is_recording() {
            language.label(Msg::ShortcutCancelRecording)
        } else if self.candidate.is_some() {
            language.label(Msg::ShortcutRecordAgain)
        } else {
            language.label(Msg::ShortcutRecord)
        };
        let caption = if compact && self.candidate.is_none() && !self.is_recording() {
            language.text("更改", "Change")
        } else {
            action
        };
        let key = status.active.unwrap_or(status.configured);
        let (symbol, name) = match self.binding {
            Binding::Panel => (IconName::Keyboard, Msg::CommandPanel),
            Binding::Action(Feature::Translation) => (IconName::Languages, Msg::TranslateSelection),
            Binding::Action(Feature::Ocr) => (IconName::ScanText, Msg::TranslateRegion),
            Binding::Action(Feature::Annotate) => (IconName::Pencil, Msg::AnnotateScreen),
            Binding::Action(Feature::Capture) => (IconName::SquareDashed, Msg::CaptureScreen),
            Binding::Action(Feature::CustomCapture) => (IconName::Timer, Msg::CustomCapture),
            Binding::Action(Feature::RecordPause) => (IconName::Pause, Msg::PauseRecording),
            Binding::Action(Feature::RecordStop) => (IconName::Square, Msg::StopRecording),
        };
        let fixed = matches!(self.binding,Binding::Action(f) if f.fixed());
        let inactive = status.active.is_none() && !self.standby(status);
        let state = if self.standby(status) {
            language.text("仅在录制时启用", "During recording")
        } else if inactive {
            language.label(Msg::ShortcutInactive)
        } else {
            language.label(Msg::ShortcutCurrent)
        };
        let id = scoped!(self, "shortcut-current");
        let value = key.to_string();
        let stacked = value.len() > 14;
        let heading = h_flex()
            .min_w_0()
            .flex_1()
            .gap_3()
            .child(
                icon(symbol)
                    .size_5()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .child(language.label(name)),
                    )
                    .when(status.active.is_none(), |v| {
                        v.child(
                            div()
                                .text_xs()
                                .text_color(if inactive {
                                    cx.theme().danger
                                } else {
                                    cx.theme().muted_foreground
                                })
                                .child(state),
                        )
                    }),
            );
        // Keep full localized action text and the complete key sequence.
        // A long chord takes its own row with the action aligned to the edge.
        let controls = h_flex()
            .gap_3()
            .min_h_9()
            .when(stacked, |row| row.w_full().justify_between())
            .child(
                h_flex()
                    .id(id)
                    .test_support()
                    .role(Role::Status)
                    .accessibility_id(id)
                    .aria_label(state)
                    .aria_value(value.clone())
                    .child(
                        Kbd::label(value)
                            .text_sm()
                            .py_1()
                            .px_2()
                            .text_color(cx.theme().foreground),
                    ),
            )
            .when(fixed, |row| {
                row.child(
                    h_flex()
                        .gap_1()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(icon(IconName::Lock).size_3())
                        .child(language.text("固定", "Fixed")),
                )
            })
            .when(!fixed, |row| {
                row.child(
                    Button::new(scoped!(self, "shortcut-record"))
                        .accessibility_id(scoped!(self, "shortcut-record"))
                        .track_focus(&self.record)
                        .outline()
                        .selected(self.is_recording())
                        .disabled(self.busy(cx))
                        .label(caption)
                        .accessibility_label(action)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.toggle_recording(window, cx)),
                        ),
                )
            });
        if stacked {
            v_flex().w_full().gap_2().child(heading).child(controls)
        } else {
            h_flex()
                .w_full()
                .min_h_9()
                .gap_3()
                .child(heading)
                .child(controls)
        }
    }

    fn review(
        &self,
        draft: Candidate,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = self.busy(cx);
        let key = draft.key;
        h_flex()
            .w_full()
            .gap_2()
            .child(div().flex_1().min_w_0().child(key_label(
                scoped!(self, "shortcut-candidate"),
                language.label(Msg::ShortcutCandidate),
                key,
                cx,
            )))
            .child(
                Button::new(scoped!(self, "shortcut-cancel"))
                    .accessibility_id(scoped!(self, "shortcut-cancel"))
                    .ghost()
                    .disabled(busy)
                    .label(language.label(Msg::Cancel))
                    .on_click(cx.listener(|this, _, window, cx| this.discard(window, cx))),
            )
            .child(
                Button::new(scoped!(self, "shortcut-apply"))
                    .accessibility_id(scoped!(self, "shortcut-apply"))
                    .track_focus(&self.apply)
                    .primary()
                    .disabled(busy)
                    .loading(self.pending == Some(ShortcutEvent::Apply(key)))
                    .label(language.label(Msg::Apply))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.candidate.is_some_and(|draft| draft.key == key) {
                            this.record.focus(window, cx);
                            this.request(ShortcutEvent::Apply(key), cx);
                        }
                    })),
            )
    }

    fn standby(&self, status: ShortcutStatus) -> bool {
        matches!(self.binding,Binding::Action(f) if f.temporary())
            && status.active.is_none()
            && status.hotkey_error.is_none()
    }
    fn recovery(
        &self,
        status: ShortcutStatus,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = self.busy(cx);
        h_flex()
            .gap_3()
            .child(
                Button::new(scoped!(self, "shortcut-retry"))
                    .accessibility_id(scoped!(self, "shortcut-retry"))
                    .outline()
                    .icon(icon(IconName::RefreshCw))
                    .loading(self.pending == Some(ShortcutEvent::Retry))
                    .disabled(busy)
                    .label(language.label(Msg::Retry))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.status(cx).can_retry() {
                            this.record.focus(window, cx);
                            this.request(ShortcutEvent::Retry, cx);
                        }
                    })),
            )
            .when(status.needs_recovery(), |actions| {
                actions.child(
                    Button::new(scoped!(self, "shortcut-quit"))
                        .accessibility_id(scoped!(self, "shortcut-quit"))
                        .ghost()
                        .disabled(busy)
                        .label(language.label(Msg::QuitApp))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.status(cx).needs_recovery() {
                                this.request(ShortcutEvent::Quit, cx);
                            }
                        })),
                )
            })
    }
}

impl Render for Shortcuts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = cx.global::<Appearance>().language();
        let status = self.status(cx);
        let failure = self.candidate.and_then(|draft| draft.failure).or_else(|| {
            (status.active.is_none() && !self.standby(status))
                .then_some(status.hotkey_error.unwrap_or(ShortcutError::Registration))
        });
        v_flex()
            .w_full()
            .gap_4()
            .capture_key_up(cx.listener(Self::on_release))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.candidate.is_some() {
                    cx.stop_propagation();
                    this.discard(window, cx);
                }
            }))
            .when(status.needs_recovery(), |page| {
                let message = language.label(Msg::ShortcutRecovery);
                page.child(
                    h_flex()
                        .gap_2()
                        .child(
                            icon(IconName::TriangleAlert)
                                .size_4()
                                .text_color(cx.theme().warning),
                        )
                        .child(div().flex_1().min_w_0().child(note(
                            scoped!(self, "shortcut-recovery"),
                            message,
                            false,
                            cx,
                        ))),
                )
            })
            .child(self.current(
                status,
                language,
                super::PageLayout::measure(window).compact,
                cx,
            ))
            .when_some(self.recording.as_ref(), |page, recording| {
                let message = recording
                    .validation
                    .map(|reason| invalid(reason, language))
                    .unwrap_or_else(|| language.label(Msg::ShortcutListening));
                page.child(note(
                    scoped!(self, "shortcut-listening"),
                    message,
                    recording.validation.is_some(),
                    cx,
                ))
            })
            .when_some(self.candidate, |page, draft| {
                page.child(self.review(draft, language, cx))
            })
            .when_some(failure, |page, error| {
                page.child(note(
                    scoped!(self, "shortcut-error"),
                    error.message(language),
                    true,
                    cx,
                ))
            })
            .when_some(status.tray_error, |page, error| {
                page.child(
                    v_flex()
                        .gap_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_4()
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(language.label(Msg::SystemTray)),
                        )
                        .child(note("tray-error", error.message(language), true, cx)),
                )
            })
            .when(status.can_retry() && !self.standby(status), |page| {
                page.child(self.recovery(status, language, cx))
            })
    }
}

fn key_label(id: &'static str, title: &'static str, key: Hotkey, cx: &App) -> impl IntoElement {
    let text = key.to_string();
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Status)
        .accessibility_id(id)
        .aria_label(title)
        .aria_value(text.clone())
        .min_w_0()
        .flex_wrap()
        .gap_2()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(title)
        .child(
            Kbd::label(text)
                .text_sm()
                .py_1()
                .px_2()
                .text_color(cx.theme().foreground),
        )
}

fn note(id: &'static str, message: &'static str, error: bool, cx: &App) -> impl IntoElement {
    let color = if error {
        cx.theme().danger
    } else {
        cx.theme().muted_foreground
    };
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .accessibility_id(id)
        .aria_label(message)
        .min_w_0()
        .whitespace_normal()
        .text_sm()
        .text_color(color)
        .child(message)
}

impl ShortcutError {
    fn message(self, language: Language) -> &'static str {
        match self {
            Self::Conflict => language.label(Msg::ShortcutConflict),
            Self::Registration => language.label(Msg::ShortcutRegistrationFailed),
            Self::Tray => language.label(Msg::TrayRegistrationFailed),
            Self::Storage => language.label(Msg::ShortcutSaveFailed),
            Self::Unavailable => language.label(Msg::ShortcutUnavailable),
        }
    }
}

fn invalid(error: HotkeyError, language: Language) -> &'static str {
    match error {
        HotkeyError::Reserved => language.label(Msg::ShortcutReserved),
        HotkeyError::MissingModifier => language.label(Msg::ShortcutMissingModifier),
        _ => language.label(Msg::ShortcutUnsupported),
    }
}

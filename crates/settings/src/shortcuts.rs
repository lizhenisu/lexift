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
use lexift_commands::{Hotkey, HotkeyError};
use lexift_ui::{Appearance, Language};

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
        let status = cx.observe_global::<ShortcutStatus>(|this, cx| {
            this.reconcile(*cx.global::<ShortcutStatus>());
            cx.notify();
        });
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        Self {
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

    fn reconcile(&mut self, status: ShortcutStatus) {
        if status.busy {
            return;
        }
        match self.pending {
            Some(ShortcutEvent::Apply(key)) => {
                if status.active == Some(key)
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
        self.pending.is_some() || cx.global::<ShortcutStatus>().busy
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
        if Some(key) != cx.global::<ShortcutStatus>().active {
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
        self.pending = Some(event);
        cx.notify();
        cx.emit(event);
    }

    fn current(
        &self,
        status: ShortcutStatus,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let action = if self.is_recording() {
            language.text("取消录制", "Cancel recording")
        } else if self.candidate.is_some() {
            language.text("重新录制", "Record again")
        } else {
            language.text("录制快捷键", "Record shortcut")
        };
        let key = status.active.unwrap_or(status.configured);
        let state = if status.active.is_some() {
            language.text("当前快捷键", "Current shortcut")
        } else {
            language.text("未启用", "Inactive")
        };
        h_flex()
            .gap_4()
            .w_full()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                icon(IconName::Keyboard)
                                    .size_5()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(language.text("快捷面板", "Command panel")),
                            ),
                    )
                    .child(key_label("shortcut-current", state, key, cx)),
            )
            .child(
                Button::new("shortcut-record")
                    .accessibility_id("shortcut-record")
                    .track_focus(&self.record)
                    .outline()
                    .selected(self.is_recording())
                    .disabled(self.busy(cx))
                    .label(action)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_recording(window, cx))),
            )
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
                "shortcut-candidate",
                language.text("新快捷键", "New shortcut"),
                key,
                cx,
            )))
            .child(
                Button::new("shortcut-cancel")
                    .accessibility_id("shortcut-cancel")
                    .ghost()
                    .disabled(busy)
                    .label(language.text("取消", "Cancel"))
                    .on_click(cx.listener(|this, _, window, cx| this.discard(window, cx))),
            )
            .child(
                Button::new("shortcut-apply")
                    .accessibility_id("shortcut-apply")
                    .track_focus(&self.apply)
                    .primary()
                    .disabled(busy)
                    .loading(self.pending == Some(ShortcutEvent::Apply(key)))
                    .label(language.text("应用", "Apply"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.candidate.is_some_and(|draft| draft.key == key) {
                            this.record.focus(window, cx);
                            this.request(ShortcutEvent::Apply(key), cx);
                        }
                    })),
            )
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
                Button::new("shortcut-retry")
                    .accessibility_id("shortcut-retry")
                    .outline()
                    .icon(icon(IconName::RefreshCw))
                    .loading(self.pending == Some(ShortcutEvent::Retry))
                    .disabled(busy)
                    .label(language.text("重试", "Retry"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if cx.global::<ShortcutStatus>().can_retry() {
                            this.record.focus(window, cx);
                            this.request(ShortcutEvent::Retry, cx);
                        }
                    })),
            )
            .when(status.needs_recovery(), |actions| {
                actions.child(
                    Button::new("shortcut-quit")
                        .accessibility_id("shortcut-quit")
                        .ghost()
                        .disabled(busy)
                        .label(language.text("退出 Lexift Next", "Quit Lexift Next"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if cx.global::<ShortcutStatus>().needs_recovery() {
                                this.request(ShortcutEvent::Quit, cx);
                            }
                        })),
                )
            })
    }
}

impl Render for Shortcuts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = cx.global::<Appearance>().language();
        let status = *cx.global::<ShortcutStatus>();
        let failure = self.candidate.and_then(|draft| draft.failure).or_else(|| {
            status
                .active
                .is_none()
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
                let message = language.text(
                    "请恢复至少一个入口，再关闭设置。",
                    "Restore a shortcut or the tray icon before closing settings.",
                );
                page.child(
                    h_flex()
                        .gap_2()
                        .child(
                            icon(IconName::TriangleAlert)
                                .size_4()
                                .text_color(cx.theme().warning),
                        )
                        .child(div().flex_1().min_w_0().child(note(
                            "shortcut-recovery",
                            message,
                            false,
                            cx,
                        ))),
                )
            })
            .child(self.current(status, language, cx))
            .when_some(self.recording.as_ref(), |page, recording| {
                let message = recording
                    .validation
                    .map(|reason| invalid(reason, language))
                    .unwrap_or_else(|| {
                        language.text(
                            "按下新的组合键，按 Esc 取消。",
                            "Press a new shortcut, or Esc to cancel.",
                        )
                    });
                page.child(note(
                    "shortcut-listening",
                    message,
                    recording.validation.is_some(),
                    cx,
                ))
            })
            .when_some(self.candidate, |page, draft| {
                page.child(self.review(draft, language, cx))
            })
            .when_some(failure, |page, error| {
                page.child(note("shortcut-error", error.message(language), true, cx))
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
                                .child(language.text("系统托盘", "System tray")),
                        )
                        .child(note("tray-error", error.message(language), true, cx)),
                )
            })
            .when(status.can_retry(), |page| {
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
            Self::Conflict => language.text(
                "快捷键已被占用。请录制其他组合，或释放后重试。",
                "Shortcut in use. Record another one or free it and try again.",
            ),
            Self::Registration => language.text(
                "无法注册快捷键。请重试或录制其他组合。",
                "Couldn’t register the shortcut. Try again or record another one.",
            ),
            Self::Tray => language.text(
                "无法添加托盘图标。请重试。",
                "Couldn’t add the tray icon. Try again.",
            ),
            Self::Storage => language.text(
                "无法保存快捷键。请检查设置文件的写入权限后重试。",
                "Couldn’t save the shortcut. Check write permissions and try again.",
            ),
            Self::Unavailable => language.text(
                "此入口暂时不可用，请稍后重试。",
                "This option is unavailable. Try again later.",
            ),
        }
    }
}

fn invalid(error: HotkeyError, language: Language) -> &'static str {
    match error {
        HotkeyError::Reserved => language.text(
            "此组合已被系统保留，请换一个。",
            "This shortcut is reserved. Try another one.",
        ),
        HotkeyError::MissingModifier => language.text(
            "请同时按住 Ctrl 或 Alt。",
            "Include Ctrl or Alt in the shortcut.",
        ),
        _ => language.text(
            "请使用字母、数字、空格、方向键或功能键。",
            "Use a letter, number, Space, arrow or function key.",
        ),
    }
}

use super::*;
use controls::{alert, button, caption, prompt};
use gpui_kit::component::{
    input::{Enter, Escape, Input, InputEvent, InputState},
    switch::Switch,
};

/// The passive history window cannot own keyboard-focused confirmations.
/// The host opens this dialog on the active settings window.
pub fn confirm_history_exit(
    window: &mut Window,
    cx: &mut App,
    accepted: impl Fn(&mut Window, &mut App) + 'static,
) {
    Confirmation::open(window, cx, exit_labels, accepted);
}

fn exit_labels(cx: &App) -> Confirmation {
    let lang = cx.global::<Appearance>().language();
    let detail = lang.text(
        "返回设置后可以重试。仍然退出将丢失尚未保存的更改。",
        "You can retry in Settings. Quitting now will discard unsaved changes.",
    );
    Confirmation {
        title: lang
            .text("剪贴板历史未保存", "Clipboard history wasn’t saved")
            .into(),
        description: Some(detail.into()),
        cancel: lang.text("返回设置", "Back to settings").into(),
        accept: lang.text("仍然退出", "Quit anyway").into(),
        cancel_id: "history-exit-cancel",
        accept_id: "history-exit-confirm",
        destructive: true,
    }
}

fn parse(raw: &str) -> Option<u16> {
    let n = raw.trim().chars().try_fold(0_u16, |n, ch| {
        let digit = match ch {
            '0'..='9' => u16::from(ch as u8 - b'0'),
            '０'..='９' => (ch as u32 - '０' as u32) as u16,
            _ => return None,
        };
        n.checked_mul(10)?.checked_add(digit)
    })?;
    (clipboard::MIN_LIMIT..=clipboard::MAX_LIMIT)
        .contains(&n)
        .then_some(n)
}

pub struct HistoryPreferences {
    field: Entity<InputState>,
    limit: u16,
    page: u64,
    pressed_retry: Option<Failure>,
    _subscriptions: [Subscription; 3],
}
impl EventEmitter<PreferenceEvent> for HistoryPreferences {}
impl HistoryPreferences {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let limit = cx
            .try_global::<ClipboardStatus>()
            .map(|s| s.preferences.limit)
            .unwrap_or_default();
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(limit.to_string())
                .validate(|v, _| v.len() <= 64)
        });
        let changes = cx.subscribe(&field, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify()
            }
        });
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        let status = cx.observe_global_in::<ClipboardStatus>(window, |this, window, cx| {
            if let Some(next) = cx
                .try_global::<ClipboardStatus>()
                .map(|s| s.preferences.limit)
                && next != this.limit
            {
                let replace =
                    !this.has_draft(cx) || parse(&this.field.read(cx).value()) == Some(next);
                this.limit = next;
                if replace {
                    this.discard(window, cx)
                }
            }
            cx.notify();
        });
        Self {
            field,
            limit,
            page: 0,
            pressed_retry: None,
            _subscriptions: [changes, appearance, status],
        }
    }

    pub fn has_draft(&self, cx: &App) -> bool {
        self.field.read(cx).value().as_ref() != self.limit.to_string()
    }
    pub fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(status) = cx.try_global::<ClipboardStatus>() {
            self.limit = status.preferences.limit;
        }
        self.field.update(cx, |field, cx| {
            field.set_value(self.limit.to_string(), window, cx)
        });
        cx.notify();
    }
    pub fn left_page(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.page = self.page.wrapping_add(1);
        self.pressed_retry = None;
        cx.notify();
    }

    /// A queued confirmation must not survive leaving and reentering this page.
    pub fn owns_confirmation(&self, page: u64) -> bool {
        page != 0 && self.page == page
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(status) = cx.try_global::<ClipboardStatus>()
            && !status.busy
            && !self.field.read(cx).is_composing()
            && let Some(limit) = parse(&self.field.read(cx).value())
        {
            let mut prefs = status.preferences;
            if prefs.limit == limit {
                self.discard(window, cx);
            } else {
                prefs.limit = limit;
                cx.emit(PreferenceEvent::Save(prefs));
            }
        }
    }

    fn request_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = cx.try_global::<ClipboardStatus>() else {
            return;
        };
        if status.busy || !can_clear(status) {
            return;
        }
        let epoch = self.page;
        let revision = status.snapshot.revision();
        let error = status.error;
        let owner = cx.weak_entity();
        Confirmation::open(
            window,
            cx,
            |cx| prompt(true, cx),
            move |_, cx| {
                let _ = owner.update(cx, |this, cx| {
                    if epoch == this.page
                        && let Some(status) = cx.try_global::<ClipboardStatus>()
                        && !status.busy
                        && can_clear(status)
                        && status.snapshot.revision() == revision
                        && status.error == error
                    {
                        this.page = this.page.wrapping_add(1);
                        let review = status.snapshot.confirm_clear();
                        cx.emit(PreferenceEvent::Clear {
                            page: this.page,
                            review,
                        });
                    }
                });
            },
        );
    }
}

fn can_clear(status: &ClipboardStatus) -> bool {
    !status.snapshot.entries().is_empty()
        || matches!(status.error, Some(Failure::Corrupt | Failure::ClearFailed))
}

impl Render for HistoryPreferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = v_flex().w_full().min_w_0().gap_5();
        let Some(status) = cx.try_global::<ClipboardStatus>().cloned() else {
            return page.child(h_flex().w_full().child(alert(
                "history-preferences-error",
                Label::Unavailable,
                cx,
            )));
        };
        let prefs = status.preferences;
        let label = Label::Record.get(cx);
        let switch = Switch::new("history-record")
            .accessibility_label(label)
            .checked(prefs.enabled)
            .disabled(status.busy)
            .on_change(cx.listener(|_, checked, _, cx| {
                if let Some(state) = cx.try_global::<ClipboardStatus>()
                    && !state.busy
                    && state.preferences.enabled != *checked
                {
                    cx.emit(PreferenceEvent::Save(Preferences {
                        enabled: *checked,
                        ..state.preferences
                    }));
                }
            }));
        let hint = if prefs.enabled {
            Label::PauseNote
        } else {
            Label::Consent
        };
        page = page.child(
            v_flex()
                .gap_1()
                .w_full()
                .min_w_0()
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label),
                        )
                        .child(switch),
                )
                .child(controls::description(hint, false, cx)),
        );
        let label = Label::Limit.get(cx);
        let composing = self.field.read(cx).is_composing();
        let invalid = parse(&self.field.read(cx).value()).is_none();
        let mut limit = v_flex().gap_2().w_full().min_w_0().child(
            h_flex()
                .w_full()
                .gap_2()
                .child(div().flex_1().min_w_0().text_sm().child(label))
                .child(
                    div()
                        .w_20()
                        .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                            if !this.field.read(cx).is_composing() && this.has_draft(cx) {
                                cx.stop_propagation();
                                this.discard(window, cx)
                            }
                        }))
                        .capture_action(cx.listener(|this, action: &Enter, window, cx| {
                            if !action.shift
                                && !action.secondary
                                && !this.field.read(cx).is_composing()
                            {
                                cx.stop_propagation();
                                this.commit(window, cx);
                            }
                        }))
                        .child(
                            Input::new(&self.field)
                                .id("history-limit")
                                .accessibility_id("history-limit")
                                .aria_label(label)
                                .readonly(status.busy)
                                .text_align(TextAlign::Center),
                        ),
                )
                .child(
                    button("history-apply", Label::Apply, cx)
                        .disabled(composing || invalid || !self.has_draft(cx) || status.busy)
                        .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx))),
                ),
        );
        if invalid && !composing {
            limit = limit.child(h_flex().w_full().child(alert(
                "history-limit-error",
                Label::Range,
                cx,
            )));
        }
        page = page.child(limit);
        if let Some(error) = status.error {
            let mut row = h_flex().w_full().min_w_0().gap_3().child(alert(
                "history-preferences-error",
                error.label(),
                cx,
            ));
            // A failed TOML commit leaves the switch or Apply available.
            // Retrying the archive writer cannot save those settings.
            if matches!(
                error,
                Failure::Monitoring | Failure::Storage | Failure::ReadFailed(_)
            ) {
                row = row
                    .capture_any_mouse_down(cx.listener(move |this, _, _, _| {
                        this.pressed_retry = Some(error);
                    }))
                    .child(
                        button("history-retry", Label::Retry, cx)
                            .disabled(status.busy)
                            .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                                if matches!(click, ClickEvent::Mouse(_))
                                    && this.pressed_retry.take() != Some(error)
                                {
                                    return;
                                }
                                if cx
                                    .try_global::<ClipboardStatus>()
                                    .is_some_and(|s| !s.busy && s.error == Some(error))
                                {
                                    cx.emit(match error {
                                        Failure::ReadFailed(id) => PreferenceEvent::RetryRead(id),
                                        _ => PreferenceEvent::Retry,
                                    })
                                }
                            })),
                    );
            }
            page = page.child(row);
        }
        let count = status.snapshot.entries().len().to_string();
        page.child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_3()
                .pt_5()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Label::Clipboard.get(cx)),
                )
                .child(caption(count, cx).flex_1())
                .child(
                    button("history-clear", Label::ClearText, cx)
                        .outline()
                        .disabled(status.busy || !can_clear(&status))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.request_clear(window, cx)),
                        ),
                ),
        )
    }
}

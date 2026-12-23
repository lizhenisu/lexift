use super::*;
use controls::{button, icon_button, note};
use lexift_platform::{Foreground, NativeWindow, clipboard};

pub(super) enum KeyView {
    Hidden,
    Revealed(Secret),
    Editing(Field),
}

impl KeyView {
    pub(super) fn visible(&self) -> bool {
        !matches!(self, Self::Hidden)
    }
    pub(super) fn editing(&self, field: &Entity<InputState>) -> bool {
        matches!(self,Self::Editing(input) if &input.state==field)
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        matches!(self,Self::Editing(input) if !input.value(cx).is_empty())
    }
}

enum KeyResponse {
    Show(Secret),
    Copied,
    Unavailable,
}

impl ServiceSettings {
    pub(super) fn hide_key(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.pending
            && job.kind == Kind::Key
        {
            job.cancel.cancel();
        }
        if self.credential.visible() {
            // Drop the entire masked entity and its undo stack, not just its text.
            self.credential = KeyView::Hidden;
            cx.notify();
        }
    }

    fn read_key(&mut self, copy: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(snapshot), Some(services)) = (self.saved.clone(), self.services.clone()) else {
            return;
        };
        let p = self.provider;
        if !snapshot.has_key(p) || self.pending.is_some() {
            return;
        }
        self.key_focus.focus(window, cx);
        let isolated = services.store.is_isolated();
        let destination = if copy && !isolated {
            let destination = NativeWindow::from_window(window)
                .ok()
                .and_then(|native| Foreground::of_window(&native))
                .filter(|owner| window.is_window_active() && Foreground::capture() == Some(*owner))
                .zip(clipboard::version());
            if destination.is_none() {
                self.notice = Some(Notice::CopyFailed);
                cx.notify();
                return;
            }
            destination
        } else {
            None
        };
        self.run(
            Kind::Key,
            window,
            cx,
            move |cancel| {
                let key = services
                    .store
                    .secret(&snapshot, p)?
                    .ok_or(Error::MissingKey)?;
                if cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                if !copy {
                    return Ok(KeyResponse::Show(key));
                }
                let done = if isolated {
                    let mut slot = services
                        .isolated_copy
                        .lock()
                        .map_err(|_| Error::Credentials)?;
                    if cancel.is_cancelled() {
                        return Err(Error::Cancelled);
                    }
                    *slot = Some(key);
                    true
                } else if let Some((owner, version)) = destination {
                    let value =
                        std::str::from_utf8(key.expose()).map_err(|_| Error::InvalidSecret)?;
                    clipboard::write_secret_if_checked(version, value, owner, || {
                        !cancel.is_cancelled()
                    })
                    .is_ok()
                } else {
                    false
                };
                Ok(if done {
                    KeyResponse::Copied
                } else {
                    KeyResponse::Unavailable
                })
            },
            move |this, response, window, cx| {
                if this.provider != p || this.page != Page::Connection || !window.is_window_active()
                {
                    return;
                }
                match response {
                    Ok(KeyResponse::Show(secret)) => this.credential = KeyView::Revealed(secret),
                    Ok(KeyResponse::Copied) => this.notice = Some(Notice::Info(Label::Copied)),
                    Ok(KeyResponse::Unavailable) => this.notice = Some(Notice::CopyFailed),
                    Err(error) => this.fail(error, cx),
                }
            },
        );
    }

    pub(super) fn save_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let KeyView::Editing(field) = &self.credential else {
            return;
        };
        let key = field.value(cx);
        if key.chars().any(char::is_whitespace) {
            self.fail(Error::InvalidSecret, cx);
            return;
        }
        match Secret::new(key.as_bytes().to_vec()) {
            Ok(secret) => self.save(Change::SetKey(self.provider, Arc::new(secret)), window, cx),
            Err(_) => self.fail(Error::InvalidSecret, cx),
        }
    }

    fn delete_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.provider;
        let name = p.name();
        let title = match language(cx) {
            Language::English => format!("Delete the {name} API key?"),
            Language::SimplifiedChinese => format!("删除 {name} 的 API 密钥？"),
        };
        self.confirm(
            title,
            None,
            Label::Delete,
            window,
            cx,
            move |this, window, cx| {
                if this.saved.as_ref().is_some_and(|s| s.has_key(p)) {
                    this.save(Change::DeleteKey(p), window, cx);
                }
            },
        );
    }

    pub(super) fn key_area(&self, config: &Config, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.pending.is_some();
        let provider = self.provider;
        let has = config.has_key(provider);
        let mut fields = v_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .id("service-key-group")
            .track_focus(&self.key_focus)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_sm()
                    .child(text(cx, Label::Key)),
            );
        match &self.credential {
            KeyView::Editing(input) => {
                fields =
                    fields
                        .child(input.input("service-key-input", Label::Key, busy, cx))
                        .child(
                            h_flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    button("service-key-cancel", text(cx, Label::Cancel))
                                        .ghost()
                                        .disabled(busy)
                                        .on_click(cx.listener(|this, _, _, cx| this.hide_key(cx))),
                                )
                                .child(
                                    button("service-key-save", text(cx, Label::Save))
                                        .primary()
                                        .disabled(busy || input.value(cx).is_empty())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.save_key(window, cx)
                                        })),
                                ),
                        );
            }
            KeyView::Hidden | KeyView::Revealed(_) => {
                let showing = matches!(self.credential, KeyView::Revealed(_));
                let status = if has {
                    Label::Stored
                } else if matches!(provider, Provider::Ollama | Provider::LmStudio) {
                    Label::Optional
                } else {
                    Label::Missing
                };
                let mut row = h_flex()
                    .gap_1()
                    .w_full()
                    .min_w_0()
                    .flex_wrap()
                    .child(note(text(cx, status), cx).flex_1());
                if has {
                    let (icon, label) = if showing {
                        (IconName::EyeOff, Label::Hide)
                    } else {
                        (IconName::Eye, Label::Show)
                    };
                    row = row
                        .child(
                            icon_button("service-key-reveal", icon, text(cx, label))
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if showing {
                                        this.hide_key(cx)
                                    } else {
                                        this.read_key(false, window, cx)
                                    }
                                })),
                        )
                        .child(
                            icon_button("service-key-copy", IconName::Copy, text(cx, Label::Copy))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.read_key(true, window, cx)
                                })),
                        )
                        .child(
                            icon_button(
                                "service-key-delete",
                                IconName::Trash,
                                text(cx, Label::DeleteKey),
                            )
                            .disabled(busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.delete_key(window, cx)),
                            ),
                        );
                }
                row = row.child(
                    button(
                        "service-key-edit",
                        text(cx, if has { Label::ChangeKey } else { Label::SetKey }),
                    )
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let input = Field::new("", true, "", window, cx);
                        input.state.update(cx, |field, cx| field.focus(window, cx));
                        this.credential = KeyView::Editing(input);
                        cx.notify();
                    })),
                );
                fields = fields.child(row);
                if let KeyView::Revealed(secret) = &self.credential
                    && let Ok(value) = std::str::from_utf8(secret.expose())
                {
                    fields = fields.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .p_2()
                            .rounded(cx.theme().radius)
                            .text_sm()
                            .bg(cx.theme().muted)
                            .id("service-key-visible")
                            .role(Role::Group)
                            .accessibility_id("service-key-visible")
                            .aria_label(text(cx, Label::Key))
                            .child(value.to_owned()),
                    );
                }
            }
        }
        if provider == Provider::DeepSeek {
            let hint = text(cx, Label::EnvironmentHint)
                .replace("{variable}", lexift_translation::DEEPSEEK_KEY_ENV);
            fields = fields
                .child(
                    Switch::new("service-environment")
                        .label(text(cx, Label::Environment))
                        .accessibility_label(text(cx, Label::Environment))
                        .checked(config.use_deepseek_environment)
                        .disabled(busy)
                        .on_change(cx.listener(|this, yes, window, cx| {
                            this.save(Change::Environment(*yes), window, cx)
                        })),
                )
                .child(
                    note(hint.clone(), cx)
                        .id("service-environment-hint")
                        .test_support()
                        .role(Role::Group)
                        .accessibility_id("service-environment-hint")
                        .aria_label(hint),
                );
        }
        fields.into_any_element()
    }
}

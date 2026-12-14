//! Window-owned confirmations and operations exposed to the host.
use super::{Settings, SettingsEvent};
use gpui_kit::{
    component::{WindowExt, button::ButtonVariant},
    *,
};
use lexift_ui::{Appearance, Language, Msg};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    Project,
    Feedback,
    License,
}

impl Resource {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Project => lang.label(Msg::ProjectWebsite),
            Self::Feedback => lang.label(Msg::ReportIssue),
            Self::License => lang.label(Msg::License),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    RefreshStartup,
    Startup(bool),
    ClearRecent,
    Reset,
    Open(Resource),
    QuitConfirmed,
}

/// Confirmed host data. None represents an unavailable native service or DB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemState {
    pub startup: Option<bool>,
    pub history_count: Option<usize>,
    pub pending: Option<Operation>,
}

impl Global for SystemState {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Confirmation {
    ClearRecent,
    Reset,
    Close,
    Quit,
}

impl Confirmation {
    fn copy(self, lang: Language) -> (&'static str, &'static str, &'static str, &'static str) {
        let cancel = lang.label(Msg::Cancel);
        let keep = lang.label(Msg::KeepEditing);
        match self {
            Self::ClearRecent => (
                lang.label(Msg::ConfirmClearHistoryTitle),
                lang.label(Msg::ConfirmClearHistoryMessage),
                cancel,
                lang.label(Msg::ConfirmClearHistory),
            ),
            Self::Reset => (
                lang.label(Msg::ConfirmResetTitle),
                lang.label(Msg::ConfirmResetMessage),
                cancel,
                lang.label(Msg::ConfirmReset),
            ),
            Self::Close => (
                lang.label(Msg::ConfirmCloseTitle),
                lang.label(Msg::ConfirmCloseMessage),
                keep,
                lang.label(Msg::ConfirmClose),
            ),
            Self::Quit => (
                lang.label(Msg::ConfirmQuitTitle),
                lang.label(Msg::ConfirmQuitMessage),
                keep,
                lang.label(Msg::ConfirmQuit),
            ),
        }
    }
}

impl Settings {
    pub fn resetting(&self) -> bool {
        self.resetting
    }

    pub fn set_resetting(&mut self, pending: bool, cx: &mut Context<Self>) {
        self.resetting = pending;
        cx.notify();
    }

    pub fn has_draft(&self, cx: &App) -> bool {
        self.shortcuts.read(cx).has_draft() || self.panel.read(cx).has_draft()
    }

    pub fn reset_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcuts.update(cx, |edit, cx| edit.reset_editor(cx));
        self.panel.update(cx, |edit, cx| edit.discard(window, cx));
        cx.notify();
    }

    pub fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(Confirmation::Quit, window, cx);
    }

    pub(super) fn allow_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.resetting {
            return false;
        }
        if window.has_active_dialog(cx) {
            window.close_dialog(cx);
            return false;
        }
        if self.has_draft(cx) {
            self.confirm(Confirmation::Close, window, cx);
            return false;
        }
        true
    }

    pub(super) fn confirm(
        &mut self,
        action: Confirmation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let owner = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let lang = cx.global::<Appearance>().language();
            let (title, copy, cancel, approve) = action.copy(lang);
            let target = owner.clone();
            dialog
                .confirm()
                .title(title)
                .description(copy)
                .width(px(422.))
                .cancel_text(cancel)
                .ok_text(approve)
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    let _ = target.update(cx, |_, cx| {
                        let operation = match action {
                            Confirmation::ClearRecent => Operation::ClearRecent,
                            Confirmation::Reset => Operation::Reset,
                            Confirmation::Quit => Operation::QuitConfirmed,
                            Confirmation::Close => {
                                window.remove_window();
                                return;
                            }
                        };
                        cx.emit(SettingsEvent::Operation(operation));
                    });
                    true
                })
        });
    }
}

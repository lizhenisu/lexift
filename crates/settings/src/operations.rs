//! Window-owned confirmations and operations exposed to the host.
use super::{Settings, SettingsEvent};
use gpui_kit::{component::WindowExt, *};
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
        self.shortcuts.read(cx).has_draft()
            || self
                .capture
                .as_ref()
                .is_some_and(|page| page.read(cx).has_draft(cx))
            || self
                .history
                .as_ref()
                .is_some_and(|page| page.read(cx).has_draft(cx))
            || self.panel.read(cx).has_draft()
            || self
                .feature_shortcuts
                .iter()
                .any(|e| e.read(cx).has_draft())
            || self
                .services
                .as_ref()
                .is_some_and(|editor| editor.read(cx).has_draft(cx))
    }

    pub fn reset_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcuts.update(cx, |edit, cx| edit.reset_editor(cx));
        for editor in &self.feature_shortcuts {
            editor.update(cx, |edit, cx| edit.reset_editor(cx));
        }
        if let Some(services) = &self.services {
            services.update(cx, |edit, cx| edit.discard(window, cx));
        }
        if let Some(page) = &self.history {
            page.update(cx, |edit, cx| edit.discard(window, cx));
        }
        if let Some(page) = &self.capture {
            page.update(cx, |edit, cx| edit.discard(window, cx));
        }
        self.panel.update(cx, |edit, cx| edit.discard(window, cx));
        cx.notify();
    }

    pub fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(Confirmation::Quit, window, cx);
    }

    pub(super) fn allow_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.resetting
            || self
                .services
                .as_ref()
                .is_some_and(|editor| editor.read(cx).is_saving())
        {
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
        lexift_ui::Confirmation::open(
            window,
            cx,
            move |cx| {
                let lang = cx.global::<Appearance>().language();
                let (title, description, cancel, approve) = action.copy(lang);
                lexift_ui::Confirmation {
                    title: title.into(),
                    description: Some(description.into()),
                    cancel: cancel.into(),
                    accept: approve.into(),
                    cancel_id: "dialog-cancel",
                    accept_id: "dialog-ok",
                    destructive: true,
                }
            },
            move |window, cx| {
                let _ = owner.update(cx, |_, cx| {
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
            },
        );
    }
}

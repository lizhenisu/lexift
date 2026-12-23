//! One bounded dispatcher serializes desktop commands and preference commits.
//! Disk work is delegated to the background executor. Native entry points are
//! owned independently, so a missing hotkey cannot strand a usable tray.
pub(super) mod actions;
mod annotate;
mod capture_settings;
mod context;
mod dispatch;
mod features;
#[cfg(test)]
mod feedback_tests;
mod history;
mod idle;
mod ocr;
mod pictures;
mod preferences;
mod publication;
mod recording;
mod scrolling;
mod studio;
mod translate;
mod tray;
mod windows;
use crate::{
    entry::{self, Target},
    profile::{self, Profile},
    surface,
};
use gpui_kit::{
    base::Root,
    component::{
        ActiveTheme, WindowExt,
        notification::{Notification, NotificationType},
    },
    *,
};
use lexift_commands::{
    Catalog, CommandId, Feature, Hotkey, InFlight, OPEN_GUIDE, OPEN_SETTINGS, QUIT, Source,
    TOGGLE_THEME,
};
use lexift_platform::{
    FeatureHotkeyEvent, FeatureKey, Foreground, Invocation, NativeShell, ShellEvent,
};
use lexift_settings::{
    Operation, Page, SystemState,
    panel_preferences::{PanelEvent as PreferenceEvent, PanelStatus},
    shortcuts::{ShortcutError, ShortcutEvent, ShortcutStatus},
};
use lexift_storage::Change;
use lexift_ui::{Appearance, Mode, Msg};
use std::{sync::Arc, time::Duration};

#[derive(Clone, Copy)]
enum ActionRequest {
    Native(ShellEvent),
    Tray(tray::Input),
    Disconnected,
    Panel(Invocation),
    Command(Option<AnyWindowHandle>, CommandId),
    Completed(AnyWindowHandle, CommandId),
    Edit(profile::Edit),
    Manage(AnyWindowHandle, Operation),
    CheckSettingsExit,
    Preference(PreferenceEvent),
    Shortcut(ShortcutEvent),
    Translation(translate::Input),
    FeatureKey(FeatureHotkeyEvent),
    KeysLost(u64),
    FeatureShortcut(Feature, ShortcutEvent),
    Ocr(ocr::Input),
    CaptureSettings(AnyWindowHandle),
    Studio(studio::Input),
    Annotation(annotate::Input),
    Scroll(scrolling::Input),
    CaptureDirectory(u64),
    History(history::Input),
    Pictures(pictures::Input),
    Recording(recording::Input),
    PinText(AnyWindowHandle, lexift_panel::PanelRequest),
    HistoryPreference(AnyWindowHandle, lexift_history_ui::PreferenceEvent),
    AutoSaveNotice,
    Closed,
    Suspend,
    ReleasePages,
}
use dispatch::{Dispatch, Transition};

struct Desktop {
    settings: Option<WindowHandle<Root>>,
    settings_exit: preferences::ExitState,
    tray: Option<tray::Active>,
    panel: Option<WindowHandle<Root>>,
    tip: Option<(WindowHandle<Root>, Task<()>)>,
    previous: Option<Foreground>,
    catalog: Arc<Catalog>,
    dispatch: Dispatch,
    active: InFlight,
    shell: Option<Connection>,
    translation: translate::Hub,
    features: features::Host,
    ocr: ocr::Hub,
    folders: capture_settings::Dialogs,
    studio: studio::Hub,
    annotation: annotate::Hub,
    scrolling: scrolling::Hub,
    pictures: pictures::Hub,
    recording: recording::Hub,
    history: history::Hub,
    automatic: publication::Automatic,
    standalone: bool,
    profile: Profile,
    idle: idle::Idle,
    #[cfg(windows)]
    _providers: Option<Task<()>>,
}

struct Connection {
    native: NativeShell,
    _listener: Task<()>,
    _shutdown: Subscription,
}

impl Connection {
    fn attach(native: NativeShell, send: Dispatch, cx: &App) -> Self {
        let events = native.events();
        let stop = native.clone();
        let shutdown = cx.on_app_quit(move |_| {
            stop.shutdown();
            std::future::ready(())
        });
        let listener = cx.spawn(async move |_| {
            while let Ok(event) = events.recv().await {
                if send.send(ActionRequest::Native(event)).await.is_err() {
                    return;
                }
            }
            let _ = send.send(ActionRequest::Disconnected).await;
        });
        Self {
            native,
            _listener: listener,
            _shutdown: shutdown,
        }
    }
}

pub(super) fn run(
    target: Target,
    profile: Profile,
    shell: Option<NativeShell>,
    standalone: bool,
    cx: &mut App,
) {
    cx.set_global(profile::Pending::default());
    let translations =
        lexift_service_settings::TranslationServices::new(profile.translations.clone());
    #[cfg(feature = "native-tests")]
    let translations = preferences::install_save_gate(translations, &profile);
    cx.set_global(translations);
    cx.set_global(SystemState {
        startup: profile.startup_enabled,
        history_count: profile.recent.as_ref().map(Vec::len),
        pending: None,
    });
    cx.set_global(PanelStatus::new(
        profile.saved.show_recent(),
        profile.saved.recent_limit(),
    ));
    let (dispatch, receive) = Dispatch::channel();
    let closed = dispatch.clone();
    cx.on_window_closed(move |_, _| {
        closed.post(Transition::Closed, ActionRequest::Closed);
    })
    .detach();
    let shell = shell.map(|native| Connection::attach(native, dispatch.clone(), cx));
    let mut desktop = Desktop {
        settings: None,
        settings_exit: Default::default(),
        tray: None,
        panel: None,
        tip: None,
        previous: None,
        catalog: Arc::new(entry::catalog()),
        history: history::Hub::new(&profile, dispatch.clone(), cx),
        recording: recording::Hub::new(&profile, dispatch.clone(), cx),
        automatic: publication::Automatic::new(dispatch.clone(), cx),
        dispatch,
        active: InFlight::default(),
        shell,
        translation: translate::Hub::new(cx),
        features: features::Host::new(&profile),
        ocr: ocr::Hub::new(&profile, cx),
        folders: capture_settings::Dialogs::new(&profile, cx),
        studio: studio::Hub::default(),
        annotation: annotate::Hub::default(),
        scrolling: scrolling::Hub::default(),
        pictures: pictures::Hub::default(),
        standalone,
        profile,
        idle: idle::Idle::default(),
        #[cfg(windows)]
        _providers: lexift_platform::provider_retirements().map(|providers| {
            cx.spawn(async move |cx| {
                while let Ok(mut batch) = providers.recv().await {
                    // Never release a COM object from AccessKit's callback or
                    // while holding any GPUI entity, window or App borrow.
                    while let Err(retry) = batch.disconnect() {
                        cx.background_executor()
                            .timer(Duration::from_millis(12))
                            .await;
                        batch = retry;
                    }
                }
            })
        }),
    };
    cx.spawn(async move |cx| {
        if desktop.start(target, cx).await.is_err() {
            crate::diagnostics::fault(crate::diagnostics::Event::Startup);
            desktop.report_failure(cx);
        }
        #[cfg(feature = "native-tests")]
        if desktop.shell.as_ref().is_some_and(|s| {
            s.native.status().hotkey_error().is_none() && s.native.status().tray_error().is_none()
        }) {
            desktop.profile.mark("ready", cx).await;
        }
        desktop.track_idle(cx);
        #[cfg(feature = "heap-stats")]
        let mut closed = 0;
        while let Ok(first) = receive.recv().await {
            for action in desktop.dispatch.on_wake(first) {
                #[cfg(feature = "heap-stats")]
                if matches!(action, ActionRequest::Closed) {
                    closed += 1;
                    crate::memory::sample(&desktop.profile, closed, cx).await;
                }
                let before = desktop.available_windows();
                if desktop.perform(action, cx).await.is_err() {
                    crate::diagnostics::fault(crate::diagnostics::Event::Dispatch);
                    desktop.report_failure(cx);
                } else {
                    crate::diagnostics::handled();
                }
                desktop.resume_annotation(cx);
                desktop.sync_image_history_availability(cx);
                if !desktop.studio.active()
                    && !desktop.scrolling.active()
                    && let Some(message) = desktop.automatic.take_notice()
                {
                    let _ = desktop.receipt(message, cx).await;
                }
                if desktop.available_windows() != before {
                    desktop.refresh_menu(cx).await;
                }
                desktop.track_idle(cx);
            }
        }
    })
    .detach();
}

impl Desktop {
    async fn start(&mut self, target: Target, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.initialize_ocr(cx).await;
        self.initialize_capture_presets(cx).await;
        self.start_features(cx).await;
        self.start_translations(cx).await;
        self.history_start(cx).await;
        let status = self.publish(None, cx).await;
        if status.needs_recovery() {
            if self.shell.is_some() {
                crate::diagnostics::fault(crate::diagnostics::Event::Shell);
            }
            return self.open_settings(Some(Page::Shortcuts), cx).await;
        }
        match target {
            Target::Settings => self.open_settings(None, cx).await,
            #[cfg(feature = "native-tests")]
            Target::TestResult(sample) => self.test_ocr_result(sample, cx).await,
            Target::OcrSettings => self.open_settings(Some(Page::Ocr), cx).await,
            Target::CaptureSettings => self.open_settings(Some(Page::Capture), cx).await,
            Target::HistorySettings => self.open_settings(Some(Page::History), cx).await,
            Target::ImageHistory => match self.open_image_history(cx).await {
                Err(error) => self.receipt(pictures::import_failure(&error), cx).await,
                Ok(()) => Ok(()),
            },
            Target::ClipboardHistory => self.open_text_history(cx).await,
            Target::OpenImage => self.launch_picture(false, cx).await,
            Target::PinImage => self.launch_picture(true, cx).await,
            Target::PinText => self.pin_clipboard_text(cx).await,
            Target::Annotate => self.toggle_annotation(cx).await,
            Target::Capture => self.capture_screen(Invocation::capture(), cx).await,
            Target::CustomCapture => self.custom_capture(cx).await,
            Target::Ocr => self.toggle_ocr(Invocation::capture(), cx).await,
            Target::TranslationSettings => self.open_settings(Some(Page::Translation), cx).await,
            Target::Translation => self.command(None, lexift_translate_ui::MANUAL, cx).await,
            Target::Panel => self.open_panel(Invocation::capture(), cx).await,
            Target::Background if !self.profile.saved.first_tip_shown() => {
                self.tip(status, cx).await
            }
            Target::Background => Ok(()),
        }
    }

    fn track_idle(&mut self, cx: &mut AsyncApp) {
        let idle = cx.update(|cx| cx.windows().is_empty() && cx.graphical_environment().is_some());
        self.idle.observe(idle, &self.dispatch, cx);
    }

    fn report_failure(&self, cx: &mut AsyncApp) {
        notify(cx, Msg::ActionFailed);
        cx.update(|cx| {
            if cx.windows().is_empty()
                && (self.shell.is_none() || cx.global::<ShortcutStatus>().needs_recovery())
            {
                cx.quit();
            }
        });
    }

    async fn perform(&mut self, action: ActionRequest, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if !matches!(
            action,
            ActionRequest::Closed
                | ActionRequest::AutoSaveNotice
                | ActionRequest::Suspend
                | ActionRequest::ReleasePages
                | ActionRequest::Native(ShellEvent::StatusChanged(_))
        ) && !matches!(action, ActionRequest::Pictures(input) if input.preserves_tip())
        {
            self.hide_tip(cx);
        }
        match action {
            ActionRequest::FeatureKey(event) => {
                if !self.is_recording(cx) {
                    match event.key {
                        FeatureKey::Translate => self.read_selection(event.invocation, cx),
                        FeatureKey::Ocr => self.toggle_ocr(event.invocation, cx).await?,
                        FeatureKey::Annotate => self.toggle_annotation(cx).await?,
                        FeatureKey::Capture => self.capture_screen(event.invocation, cx).await?,
                        FeatureKey::CustomCapture => self.custom_capture(cx).await?,
                        _ => {}
                    }
                }
            }
            ActionRequest::KeysLost(id) => self.feature_outage(id, cx),
            ActionRequest::FeatureShortcut(feature, event) => {
                self.feature_shortcut(feature, event, cx).await
            }
            ActionRequest::Ocr(input) => self.ocr_input(input, cx).await?,
            ActionRequest::Annotation(input) => self.annotation_event(input, cx).await?,
            ActionRequest::Studio(input) => self.studio_event(input, cx).await?,
            ActionRequest::Scroll(input) => self.scroll_input(input, cx).await?,
            ActionRequest::Pictures(input) => self.pictures_input(input, cx).await?,
            ActionRequest::Recording(input) => self.recording_input(input, cx).await?,
            ActionRequest::PinText(owner, request) => {
                self.pin_panel_text(owner, request, cx).await?
            }
            ActionRequest::History(input) => self.history_input(input, cx).await?,
            ActionRequest::HistoryPreference(owner, event) => {
                self.save_history_preference(owner, event, cx).await
            }
            ActionRequest::CaptureSettings(owner) => self.capture_setting(owner, cx).await,
            ActionRequest::CaptureDirectory(id) => self.capture_directory(id, cx).await,
            ActionRequest::Translation(input) => self.translation_input(input, cx).await?,
            ActionRequest::Tray(event) => self.tray_action(event, cx).await?,
            ActionRequest::Disconnected => {
                self.dismiss_tray(cx);
                self.shell = None;
                self.publish(None, cx).await;
                self.open_settings(Some(Page::Shortcuts), cx).await?;
            }
            ActionRequest::Native(event) => match event {
                ShellEvent::TrayMenu(request) => self.tray_open(request, cx).await?,
                ShellEvent::TogglePanel(invocation) => {
                    if !self.is_recording(cx) && !self.dismiss_panel(cx) {
                        self.open_panel(invocation, cx).await?;
                    }
                }
                ShellEvent::OpenPanel(invocation) => self.open_panel(invocation, cx).await?,
                ShellEvent::OpenSettings => self.command(None, OPEN_SETTINGS, cx).await?,
                ShellEvent::Command(key) => {
                    if let Some(id) = self.catalog.resolve(key)
                        && self.menu_eligible(id)
                    {
                        self.command(None, id, cx).await?;
                    }
                }
                ShellEvent::OpenGuide => self.command(None, OPEN_GUIDE, cx).await?,
                ShellEvent::Quit => self.command(None, QUIT, cx).await?,
                ShellEvent::StatusChanged(_) => {
                    self.dismiss_tray(cx);
                    // Sample the current state. A late Explorer notification must
                    // not overwrite a newer successful binding.
                    if self.publish(None, cx).await.needs_recovery() {
                        self.hide_tip(cx);
                        self.open_settings(Some(Page::Shortcuts), cx).await?;
                    }
                }
            },
            ActionRequest::Panel(invocation) => self.open_panel(invocation, cx).await?,
            ActionRequest::Command(owner, id) => self.command(owner, id, cx).await?,
            ActionRequest::Completed(owner, id) => {
                let close = self
                    .catalog
                    .get(id)
                    .is_some_and(|cmd| cmd.intent() == lexift_commands::Intent::CloseOnSuccess)
                    && self.panel.map(Into::into) == Some(owner)
                    && self.dismiss_panel(cx);
                let result = self.profile.record(id, cx).await;
                self.sync_system(None, cx);
                if close {
                    let message = if result.is_err() {
                        Msg::HistorySaveFailed
                    } else {
                        match id {
                            lexift_tools::TRIM => Msg::TrimSucceeded,
                            lexift_tools::SAVE_PNG => Msg::SaveSucceeded,
                            _ => Msg::CopySucceeded,
                        }
                    };
                    self.receipt(message, cx).await?;
                } else if self.panel.map(Into::into) == Some(owner) {
                    if result.is_err() {
                        let _ = owner.update(cx, |_, window, cx| {
                            window.push_notification(
                                feedback(NotificationType::Error, Msg::HistorySaveFailed),
                                cx,
                            );
                        });
                    } else {
                        self.update_recents(cx);
                    }
                }
            }
            ActionRequest::Shortcut(event) => self.shortcut(event, cx).await?,
            ActionRequest::Manage(owner, op) => self.manage(owner, op, cx).await?,
            ActionRequest::CheckSettingsExit => self.resume_settings_exit(cx).await?,
            ActionRequest::Preference(event) => self.panel_preference(event, cx).await,
            ActionRequest::Edit(change) => {
                self.save(change, cx).await;
            }
            ActionRequest::AutoSaveNotice => {}
            ActionRequest::Closed => {
                self.prune_tray(cx);
                self.ocr_closed(cx);
                self.scroll_closed(cx);
                self.studio_closed(cx);
                self.annotation_closed(cx);
                self.pictures_closed(cx);
                self.recording_closed(cx);
                self.history_closed(cx);
                cx.update(|cx| {
                    self.translation.prune(cx);
                    if self.settings.is_some_and(|w| w.read(cx).is_err()) {
                        self.settings = None;
                        self.settings_exit = Default::default();
                        self.ocr.resources_busy = false;
                        self.folders.closed(cx);
                    }
                    if self.panel.is_some_and(|w| w.read(cx).is_err()) {
                        self.panel = None;
                        self.previous = None;
                    }
                    if self.tip.as_ref().is_some_and(|(w, _)| w.read(cx).is_err()) {
                        self.tip = None;
                    }
                    if cx.windows().is_empty() && cx.global::<ShortcutStatus>().needs_recovery() {
                        // Never leave an invisible process with no way back in.
                        cx.quit();
                    }
                });
            }
            ActionRequest::Suspend => {
                if self.idle.fired() && cx.update(|cx| cx.windows().is_empty()) {
                    surface::set_rendering(cx, false).await?;
                    #[cfg(feature = "native-tests")]
                    self.profile.mark("headless", cx).await;
                    self.idle.suspended(&self.dispatch, cx);
                }
            }
            ActionRequest::ReleasePages => {
                if cx.update(|cx| cx.windows().is_empty() && cx.graphical_environment().is_none()) {
                    let _result = cx
                        .background_spawn(async { lexift_platform::release_idle_pages() })
                        .await;
                    #[cfg(feature = "native-tests")]
                    if _result.is_ok() {
                        self.profile.mark("pages", cx).await;
                    }
                }
            }
        }
        Ok(())
    }

    async fn command(
        &mut self,
        owner: Option<AnyWindowHandle>,
        id: CommandId,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.dispatch_command(owner, id, false, cx).await
    }

    async fn dispatch_command(
        &mut self,
        owner: Option<AnyWindowHandle>,
        id: CommandId,
        approved: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if let Some(window) = owner
            && (self.panel.map(Into::into) != Some(window)
                || !cx.update(|cx| cx.windows().contains(&window)))
        {
            return Ok(());
        }
        if actions::is_window_command(id) {
            return self.window_command(owner, id, cx).await;
        }
        if id == lexift_studio_ui::ANNOTATE {
            return self.toggle_annotation(cx).await;
        }
        if id == lexift_studio_ui::MULTIPLE {
            return self.capture_multiple(cx).await;
        }
        if id == lexift_studio_ui::REGIONS {
            return self.region_library(false, cx).await;
        }
        if id == lexift_studio_ui::CUSTOM {
            return self.custom_capture(cx).await;
        }
        if id == lexift_studio_ui::SCREENSHOT {
            return self.capture_screen(Invocation::capture(), cx).await;
        }
        if id == lexift_screen_ui::OCR_TRANSLATE {
            if owner.is_some() {
                self.dismiss_panel(cx);
            }
            return self.toggle_ocr(Invocation::capture(), cx).await;
        }
        if id == QUIT && self.recording_busy() {
            if approved {
                self.unlock_settings_exit(cx);
            }
            return self.receipt(Msg::FinishRecordingFirst, cx).await;
        }
        if id == QUIT && self.confirm_quit(approved, cx).await? {
            return Ok(());
        }
        let source = Source::App;
        if !self
            .catalog
            .get(id)
            .is_some_and(|entry| entry.is_available(source))
        {
            if id == QUIT {
                self.unlock_settings_exit(cx);
            }
            return Ok(());
        }
        let Some(request) = self.active.begin(id, source) else {
            if id == QUIT {
                self.unlock_settings_exit(cx);
            }
            return Ok(());
        };
        let result = match id {
            lexift_translate_ui::MANUAL => self.manual_translation(cx).await,
            OPEN_GUIDE => self.open_settings(Some(Page::Guide), cx).await,
            OPEN_SETTINGS => {
                let page = cx.update(|cx| {
                    let status = cx.global::<ShortcutStatus>();
                    (status.active().is_none() || status.tray_error().is_some())
                        .then_some(Page::Shortcuts)
                });
                self.open_settings(page, cx).await
            }
            TOGGLE_THEME => {
                let edit = cx.update(|cx| {
                    let next = if cx.theme().is_dark() {
                        Mode::Light
                    } else {
                        Mode::Dark
                    };
                    cx.global::<Appearance>().with_mode(next).install(cx);
                    let pending = cx.global_mut::<profile::Pending>();
                    let edit = pending.prepare(Change::Theme(profile::store_theme(next)));
                    pending.accept(edit);
                    edit
                });
                if !self.save(edit, cx).await {
                    self.active.finish(request);
                    return Ok(());
                }
                Ok(())
            }
            QUIT => {
                let ready = self.finish_history(cx).await;
                if !matches!(&ready, Ok(true)) {
                    self.unlock_settings_exit(cx);
                    self.active.finish(request);
                    return ready.map(|_| ());
                }
                self.end_scrolling(cx);
                self.close_annotation(cx);
                self.end_studio(cx);
                Ok(())
            }
            _ => Err(anyhow::anyhow!("command unavailable")),
        };
        if self.active.finish(request) && result.is_ok() {
            if matches!(id, OPEN_SETTINGS | OPEN_GUIDE | lexift_translate_ui::MANUAL)
                && let Some(owner) = owner
            {
                let _ = owner.update(cx, |_, window, _| window.remove_window());
            }
            if self.profile.record(id, cx).await.is_err() {
                notify(cx, Msg::HistorySaveFailed);
            } else if id == TOGGLE_THEME {
                self.update_recents(cx);
            }
            self.sync_system(None, cx);
            if id == QUIT {
                if let Some(message) = self.automatic.finish(cx).await
                    && self.receipt(message, cx).await.is_ok()
                {
                    cx.background_executor()
                        .timer(Duration::from_millis(1800))
                        .await;
                }
                cx.update(|cx| cx.quit());
            }
        }
        result
    }

    async fn save(&mut self, edit: profile::Edit, cx: &mut AsyncApp) -> bool {
        let change = edit.change;
        if let Err(reason) = self.profile.apply(change, cx).await {
            crate::diagnostics::fault(crate::diagnostics::Event::Preferences);
            if !cx.update(|cx| cx.global::<profile::Pending>().current(edit)) {
                return false;
            }
            cx.update(|cx| {
                let current = *cx.global::<Appearance>();
                profile::rollback(current, self.profile.saved, change).install(cx);
            });
            match reason {
                lexift_storage::Error::UnsupportedVersion => notify(cx, Msg::SettingsNewer),
                lexift_storage::Error::InvalidConfig => notify(cx, Msg::SettingsInvalid),
                lexift_storage::Error::ConfigChanged => notify(cx, Msg::SettingsChanged),
                _ => notify(cx, Msg::SettingsSaveFailed),
            }
            return false;
        }
        if matches!(change, Change::Language(_)) {
            self.publish(None, cx).await;
        }
        true
    }

    async fn publish(&self, failure: Option<ShortcutError>, cx: &mut AsyncApp) -> ShortcutStatus {
        let current = || {
            if self.shell.is_none() && !self.standalone {
                return ShortcutStatus::new(
                    self.profile.saved.hotkey(),
                    None,
                    Some(ShortcutError::Unavailable),
                    Some(ShortcutError::Tray),
                );
            }
            entry::status(
                self.profile.saved.hotkey(),
                self.shell.as_ref().map(|shell| shell.native.status()),
                failure,
            )
        };
        if let Some(shell) = &self.shell {
            let lang = profile::appearance(self.profile.saved).language();
            let _ = shell
                .native
                .set_labels(self.menu_labels(lang, current().active()))
                .await;
        }
        let status = current();
        cx.update(|cx| cx.set_global(status));
        status
    }

    async fn shortcut(&mut self, event: ShortcutEvent, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if event == ShortcutEvent::Quit {
            return self.command(None, QUIT, cx).await;
        }
        cx.update(|cx| cx.set_global(cx.global::<ShortcutStatus>().with_busy(true)));
        if self.shell.is_none() && !self.standalone {
            let saved = self.profile.saved;
            let native = cx
                .background_spawn(async move { entry::reconnect(saved) })
                .await;
            if let Ok(native) = native {
                self.shell =
                    Some(cx.update(|cx| Connection::attach(native, self.dispatch.clone(), cx)));
            }
        }
        let failure = match event {
            ShortcutEvent::Apply(key) => self.rebind(key, cx).await.err(),
            ShortcutEvent::Retry => match &self.shell {
                Some(shell) if shell.native.retry().await.is_ok() => None,
                _ => Some(ShortcutError::Unavailable),
            },
            ShortcutEvent::Quit => unreachable!(),
        };
        let status = self.publish(failure, cx).await;
        if status.needs_recovery() {
            self.open_settings(Some(Page::Shortcuts), cx).await?;
        }
        Ok(())
    }

    async fn rebind(&mut self, key: Hotkey, cx: &mut AsyncApp) -> Result<(), ShortcutError> {
        if Feature::ALL
            .into_iter()
            .any(|feature| self.profile.saved.feature_hotkey(feature) == key)
        {
            return Err(ShortcutError::Conflict);
        }
        let Some(shell) = &self.shell else {
            if !self.standalone {
                return Err(ShortcutError::Unavailable);
            }
            return self
                .profile
                .apply(Change::Hotkey(key), cx)
                .await
                .map_err(|_| ShortcutError::Storage);
        };
        let shortcut = entry::shortcut(key).map_err(|_| ShortcutError::Registration)?;
        let transaction = shell.native.begin_rebind(shortcut).await.map_err(|err| {
            if err.raw_os_error() == Some(1409) {
                ShortcutError::Conflict
            } else {
                ShortcutError::Registration
            }
        })?;
        let prior = self.profile.saved.hotkey();
        if self.profile.apply(Change::Hotkey(key), cx).await.is_err() {
            let _ = transaction.rollback().await;
            return Err(ShortcutError::Storage);
        }
        if transaction.commit().await.is_err() {
            let _ = self.profile.apply(Change::Hotkey(prior), cx).await;
            return Err(ShortcutError::Unavailable);
        }
        Ok(())
    }
}

struct DesktopError;

/// The default toast text is paint-only on Windows. Give every message a
/// semantic role and a name without rendering the same content twice.
fn feedback(kind: NotificationType, message: Msg) -> Notification {
    let role = if matches!(kind, NotificationType::Error) {
        Role::Alert
    } else {
        Role::Status
    };
    Notification::new()
        .id::<DesktopError>()
        .with_type(kind)
        .content(move |_, _, cx| {
            // Update the visible text and accessible name together without
            // replacing the notification or restarting its timeout.
            let copy = cx.global::<Appearance>().language().label(message);
            div()
                .id("app-feedback")
                .test_support()
                .accessibility_id("app-feedback")
                .role(role)
                .aria_label(copy)
                .text_sm()
                .child(copy)
                .into_any_element()
        })
}

fn notify(cx: &mut AsyncApp, message: Msg) {
    cx.update(|cx| {
        if let Some(handle) = cx.active_window() {
            let _ = handle.update(cx, |_, window, cx| {
                window.push_notification(feedback(NotificationType::Error, message), cx);
            });
        }
    });
}

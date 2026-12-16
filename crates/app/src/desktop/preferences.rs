//! Persist one intent at a time. Preference writes outlive their source
//! view, while feedback and confirmations belong to that window instance.
use super::*;
use lexift_platform::ProjectLink;
use lexift_settings::{Resource, Settings};
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Startup,
    ReadStartup,
    Occupied,
    Registration,
    HostLost,
    Storage,
    History,
    Browser,
    Rollback,
}

impl Failure {
    fn message(self) -> Msg {
        match self {
            Self::ReadStartup => Msg::StartupReadFailed,
            Self::HostLost => Msg::ResetHostLost,
            Self::Startup => Msg::StartupChangeFailed,
            Self::Occupied => Msg::ResetShortcutOccupied,
            Self::Registration => Msg::ResetShortcutUnavailable,
            Self::Storage => Msg::ResetWriteFailed,
            Self::History => Msg::HistoryClearFailed,
            Self::Browser => Msg::OpenLinkFailed,
            Self::Rollback => Msg::StartupRollbackFailed,
        }
    }
}

impl Desktop {
    pub(super) fn sync_system(&self, pending: Option<Operation>, cx: &mut AsyncApp) {
        let status = SystemState {
            startup: self.profile.startup_enabled,
            history_count: self.profile.recent.as_ref().map(Vec::len),
            pending,
        };
        cx.update(|cx| {
            if *cx.global::<SystemState>() != status {
                cx.set_global(status);
            }
        });
    }

    fn panel_status(&self) -> PanelStatus {
        PanelStatus::new(
            self.profile.saved.show_recent(),
            self.profile.saved.recent_limit(),
        )
    }

    pub(super) async fn panel_preference(&mut self, request: PreferenceEvent, cx: &mut AsyncApp) {
        let change = match request {
            PreferenceEvent::ShowRecent(b) => Change::ShowRecent(b),
            PreferenceEvent::RecentLimit(n) => Change::RecentLimit(n),
        };
        cx.update(|cx| cx.set_global(self.panel_status().with_busy(Some(request))));
        let error = self.profile.apply(change, cx).await.err().map(|_| request);
        cx.update(|cx| cx.set_global(self.panel_status().with_error(error)));
    }

    fn editor(&self, cx: &mut AsyncApp) -> Option<Entity<Settings>> {
        cx.update(|cx| {
            self.settings?
                .read(cx)
                .ok()?
                .view()
                .clone()
                .downcast::<Settings>()
                .ok()
        })
    }

    pub(super) async fn confirm_quit(&mut self, cx: &mut AsyncApp) -> anyhow::Result<bool> {
        let Some(editor) = self.editor(cx) else {
            return Ok(false);
        };
        if !cx.update(|cx| editor.read(cx).has_draft(cx)) {
            return Ok(false);
        }
        self.open_settings(None, cx).await?;
        if let Some(handle) = self.settings {
            // An alert updates Kit's Root itself. Do not hold the typed
            // handle's mutable Root lease while opening the confirmation.
            AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
                editor.update(cx, |view, cx| view.request_quit(window, cx))
            })?;
        }
        Ok(true)
    }

    fn reset_editors(&self, cx: &mut AsyncApp) {
        if let Some(view) = self.editor(cx)
            && let Some(handle) = self.settings
        {
            let _ = AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
                view.update(cx, |view, cx| view.reset_editors(window, cx))
            });
        }
    }

    pub(super) async fn manage(
        &mut self,
        owner: AnyWindowHandle,
        op: Operation,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.settings.map(Into::into) != Some(owner)
            || !cx.update(|cx| cx.windows().contains(&owner))
        {
            return Ok(());
        }
        if op == Operation::QuitConfirmed {
            self.reset_editors(cx);
            return self.command(None, QUIT, cx).await;
        }
        let _ = owner.update(cx, |_, window, cx| {
            window.remove_notification::<DesktopError>(cx);
        });
        self.sync_system(Some(op), cx);
        let reply = match op {
            Operation::RefreshStartup => self.read_startup(cx).await.map(|_| ()),
            Operation::Startup(enabled) => self.set_startup(enabled, cx).await,
            Operation::ClearRecent => self
                .profile
                .clear_recent(cx)
                .await
                .map_err(|_| Failure::History),
            Operation::Reset => self.reset(cx).await,
            Operation::Open(link) => self.open_link(link, cx).await,
            Operation::QuitConfirmed => unreachable!(),
        };
        if op == Operation::Reset
            && let Some(view) = self.editor(cx)
        {
            cx.update(|cx| view.update(cx, |editor, cx| editor.set_resetting(false, cx)));
        }
        self.sync_system(None, cx);
        let _ = owner.update(cx, |_, window, cx| {
            let lang = cx.global::<Appearance>().language();
            if let Err(error) = reply {
                window.push_notification(
                    feedback(NotificationType::Error, lang.label(error.message())),
                    cx,
                );
            } else if let Some(copy) = match op {
                Operation::ClearRecent => Some(lang.label(Msg::HistoryCleared)),
                Operation::Reset => Some(lang.label(Msg::DefaultsRestored)),
                _ => None,
            } {
                window.push_notification(feedback(NotificationType::Success, copy), cx);
            }
        });
        Ok(())
    }

    async fn read_startup(&mut self, cx: &mut AsyncApp) -> Result<bool, Failure> {
        let service = self.profile.startup.clone().ok_or(Failure::ReadStartup)?;
        let current = cx
            .background_spawn(async move { service.enabled() })
            .await
            .ok();
        self.profile.startup_enabled = current;
        current.ok_or(Failure::ReadStartup)
    }

    async fn set_startup(&mut self, enabled: bool, cx: &mut AsyncApp) -> Result<(), Failure> {
        let Some(service) = self.profile.startup.clone() else {
            return Err(Failure::Startup);
        };
        let (changed, actual) = cx
            .background_spawn(async move {
                let change = service.set_enabled(enabled);
                (change, service.enabled().ok())
            })
            .await;
        self.profile.startup_enabled = actual;
        if changed.is_err() || actual != Some(enabled) {
            return Err(Failure::Startup);
        }
        Ok(())
    }

    async fn reset(&mut self, cx: &mut AsyncApp) -> Result<(), Failure> {
        #[cfg(feature = "native-tests")]
        if let Some(directory) = self.profile.evidence.clone() {
            cx.background_spawn(async move {
                if directory.join("delay-reset").is_file() {
                    std::thread::sleep(Duration::from_millis(950));
                }
            })
            .await;
        }
        if self.folders.busy(cx) {
            return Err(Failure::Storage);
        }
        let reservation = match &self.shell {
            Some(shell) => {
                let key = entry::shortcut(Hotkey::default()).map_err(|_| Failure::Registration)?;
                Some(shell.native.begin_rebind(key).await.map_err(|error| {
                    if error.raw_os_error() == Some(1409) {
                        Failure::Occupied
                    } else {
                        Failure::Registration
                    }
                })?)
            }
            None if self.standalone => None,
            None => return Err(Failure::Registration),
        };
        let mut features = Vec::with_capacity(Feature::ALL.len());
        for feature in Feature::ALL {
            if feature.fixed() {
                continue;
            }
            if let Some(reservation) = self
                .reserve_feature(feature, feature.hotkey(), cx)
                .await
                .map_err(|e| {
                    if e == ShortcutError::Conflict {
                        Failure::Occupied
                    } else {
                        Failure::Registration
                    }
                })?
            {
                features.push(reservation);
            }
        }
        // Startup is authoritative in the native service. On a rejected
        // preferences replacement, restore the confirmed startup value.
        let undo_startup = if self.profile.startup.is_some() {
            let previous = self.read_startup(cx).await?;
            if previous && let Err(reason) = self.set_startup(false, cx).await {
                if self.profile.startup_enabled != Some(true)
                    && self.set_startup(true, cx).await.is_err()
                {
                    return Err(Failure::Rollback);
                }
                return Err(reason);
            }
            previous
        } else if self.standalone {
            false
        } else {
            return Err(Failure::Startup);
        };
        let previous = self.profile.capture.clone();
        let capture_reset = self
            .profile
            .save_capture(Default::default(), cx)
            .await
            .is_ok();
        let clipboard = self.profile.clipboard;
        let paused = lexift_history::clipboard::Preferences {
            enabled: false,
            ..clipboard
        };
        let privacy_reset = capture_reset && self.profile.save_clipboard(paused, cx).await.is_ok();
        if !privacy_reset || self.profile.apply(Change::Reset, cx).await.is_err() {
            if let Some(reservation) = reservation {
                let _ = reservation.rollback().await;
            }
            let capture_ok =
                !capture_reset || self.profile.save_capture(previous, cx).await.is_ok();
            let privacy_ok =
                !privacy_reset || self.profile.save_clipboard(clipboard, cx).await.is_ok();
            let startup_ok = !undo_startup || self.set_startup(true, cx).await.is_ok();
            self.capture_saved(None, cx);
            if !capture_ok || !startup_ok || !privacy_ok {
                return Err(Failure::Rollback);
            }
            return Err(Failure::Storage);
        }
        // The durable reset has committed. A native host losing its event
        // loop is treated as an outage and routed to the recovery page.
        let host_failed = if let Some(reservation) = reservation {
            reservation.commit().await.is_err()
        } else {
            false
        };
        let mut feature_failed = false;
        for reservation in features {
            feature_failed |= reservation.commit().await.is_err();
        }
        let paused = self.pause_history_after_reset(cx).await;
        self.stop_selection_monitor(cx);
        self.publish_toolbar(cx);
        for feature in Feature::ALL {
            self.publish_feature(
                feature,
                feature_failed.then_some(ShortcutError::Unavailable),
                cx,
            );
        }
        self.publish_ocr(None, None, cx);
        self.capture_saved(None, cx);
        if host_failed {
            self.shell = None;
        }
        cx.update(|cx| {
            profile::appearance(self.profile.saved).install(cx);
            cx.set_global(self.panel_status());
        });
        self.reset_editors(cx);
        self.publish(None, cx).await;
        if !paused {
            return Err(Failure::Storage);
        }
        if host_failed || feature_failed {
            let _ = self.open_settings(Some(Page::Shortcuts), cx).await;
            return Err(Failure::HostLost);
        }
        Ok(())
    }

    async fn open_link(&self, resource: Resource, cx: &mut AsyncApp) -> Result<(), Failure> {
        let link = match resource {
            Resource::Project => ProjectLink::Project,
            Resource::Feedback => ProjectLink::Feedback,
            Resource::License => ProjectLink::License,
        };
        #[cfg(feature = "native-tests")]
        let fixture = self.profile.evidence.clone();
        #[cfg(feature = "native-tests")]
        let fail = self.profile.fail_link;
        let standalone = self.standalone;
        cx.background_spawn(async move {
            #[cfg(feature = "native-tests")]
            if let Some(directory) = fixture {
                return link.open_for_test(move |url| {
                    let name = match link {
                        ProjectLink::Project => "link-project",
                        ProjectLink::Feedback => "link-feedback",
                        ProjectLink::License => "link-license",
                    };
                    std::fs::create_dir_all(&directory)?;
                    let result = if fail { "failed" } else { "ok" };
                    std::fs::write(directory.join(name), format!("{result} {url}"))?;
                    if fail {
                        Err(io::ErrorKind::PermissionDenied.into())
                    } else {
                        Ok(())
                    }
                });
            }
            if standalone {
                return Err(io::ErrorKind::Unsupported.into());
            }
            link.open()
        })
        .await
        .map_err(|_| Failure::Browser)
    }
}

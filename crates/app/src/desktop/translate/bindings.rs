use super::*;
use lexift_platform::PendingFeatureHotkey;

fn registration(failure: io::Error) -> ShortcutError {
    if failure.raw_os_error() == Some(1409) {
        ShortcutError::Conflict
    } else {
        ShortcutError::Registration
    }
}

impl Desktop {
    pub(in crate::desktop) async fn start_translations(&mut self, cx: &mut AsyncApp) {
        let key = self.profile.saved.translation_hotkey();
        let failure = self.bind_translation(key, false, cx).await.err();
        if self.profile.saved.selection_toolbar() {
            let _ = self.install_selection_monitor(cx).await;
        }
        self.publish_translation(failure, cx);
    }

    async fn start_keys(&mut self, cx: &mut AsyncApp) -> Result<(), ShortcutError> {
        if self.translation.keys.is_some() || !self.translation.physical {
            return Ok(());
        }
        let native = cx
            .background_spawn(async { FeatureHotkeys::start() })
            .await
            .map_err(|_| ShortcutError::Unavailable)?;
        let receiver = native.events();
        let control = native.clone();
        let id = self.translation.next();
        self.translation.keys_id = id;
        let send = self.dispatch.clone();
        let events = cx.spawn(async move |_| {
            while let Ok(event) = receiver.recv().await {
                if send
                    .send(ActionRequest::Translation(Input::Key(event)))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            let _ = send
                .send(ActionRequest::Translation(Input::KeysLost(id)))
                .await;
        });
        let shutdown = cx.update(|cx| {
            cx.on_app_quit(move |_| {
                control.shutdown();
                std::future::ready(())
            })
        });
        self.translation.keys = Some(External {
            native,
            _events: events,
            _shutdown: shutdown,
        });
        Ok(())
    }

    pub(in crate::desktop) fn publish_translation(
        &self,
        failure: Option<ShortcutError>,
        cx: &mut AsyncApp,
    ) {
        let configured = self.profile.saved.translation_hotkey();
        let active = if self.translation.physical {
            self.translation
                .keys
                .as_ref()
                .and_then(|k| k.native.active(FeatureKey::Translate))
                .filter(|active| Some(*active) == entry::shortcut(configured).ok())
                .map(|_| configured)
        } else {
            Some(configured)
        };
        let enabled = self.profile.saved.selection_toolbar();
        cx.update(|cx| {
            cx.set_global(TranslationStatus {
                shortcut: ShortcutStatus::new(configured, active, failure, None),
                toolbar: enabled,
                failed: enabled && self.translation.feed.is_none(),
                pending: None,
            })
        });
    }

    pub(super) async fn translation_shortcut(&mut self, event: ShortcutEvent, cx: &mut AsyncApp) {
        cx.update(|cx| {
            let status = cx.global_mut::<TranslationStatus>();
            status.shortcut = status.shortcut.with_busy(true);
        });
        let result = match event {
            ShortcutEvent::Apply(key) => self.bind_translation(key, true, cx).await,
            ShortcutEvent::Retry => {
                self.bind_translation(self.profile.saved.translation_hotkey(), false, cx)
                    .await
            }
            ShortcutEvent::Quit => Ok(()),
        };
        self.publish_translation(result.err(), cx);
    }

    pub(in crate::desktop) async fn reserve_translation(
        &mut self,
        key: Hotkey,
        cx: &mut AsyncApp,
    ) -> Result<Option<PendingFeatureHotkey>, ShortcutError> {
        self.start_keys(cx).await?;
        let Some(keys) = &self.translation.keys else {
            return Ok(None);
        };
        let key = entry::shortcut(key).map_err(registration)?;
        keys.native
            .begin_rebind(FeatureKey::Translate, Some(key))
            .await
            .map(Some)
            .map_err(registration)
    }

    async fn bind_translation(
        &mut self,
        key: Hotkey,
        persist: bool,
        cx: &mut AsyncApp,
    ) -> Result<(), ShortcutError> {
        if key == self.profile.saved.hotkey() {
            return Err(ShortcutError::Conflict);
        }
        let pending = self.reserve_translation(key, cx).await?;
        let previous = self.profile.saved.translation_hotkey();
        if persist
            && self
                .profile
                .apply(Change::TranslationHotkey(key), cx)
                .await
                .is_err()
        {
            if let Some(pending) = pending {
                let _ = pending.rollback().await;
            }
            return Err(ShortcutError::Storage);
        }
        if let Some(pending) = pending
            && pending.commit().await.is_err()
        {
            if persist {
                let _ = self
                    .profile
                    .apply(Change::TranslationHotkey(previous), cx)
                    .await;
            }
            return Err(ShortcutError::Unavailable);
        }
        Ok(())
    }

    async fn install_selection_monitor(&mut self, cx: &mut AsyncApp) -> io::Result<()> {
        if self.translation.feed.is_some() {
            return Ok(());
        }
        if !self.translation.physical {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let monitor = cx
            .background_spawn(async { SelectionMonitor::start() })
            .await?;
        let events = monitor.events();
        let id = self.translation.next();
        self.translation.feed_id = id;
        let send = self.dispatch.clone();
        self.translation.feed = Some(MonitorFeed {
            _monitor: monitor,
            _events: cx.spawn(async move |_| {
                while let Ok(event) = events.recv().await {
                    if send
                        .send(ActionRequest::Translation(Input::Selection(id, event)))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }),
        });
        Ok(())
    }

    pub(in crate::desktop) fn stop_selection_monitor(&mut self, cx: &mut AsyncApp) {
        self.translation.feed = None;
        self.translation.pending = None;
        self.close_bar(cx);
    }

    pub(super) async fn toggle_toolbar(&mut self, enabled: bool, cx: &mut AsyncApp) {
        let previous = self.profile.saved.selection_toolbar();
        let result = cx.update(|cx| {
            let status = cx.global_mut::<TranslationStatus>();
            status.pending = Some(enabled);
            status.shortcut.hotkey_error()
        });
        let unavailable = enabled && self.install_selection_monitor(cx).await.is_err();
        if unavailable
            || self
                .profile
                .apply(Change::SelectionToolbar(enabled), cx)
                .await
                .is_err()
        {
            if !previous {
                self.stop_selection_monitor(cx);
            }
            notify(cx, Msg::SelectionToolbarSaveFailed);
        } else if !enabled {
            self.stop_selection_monitor(cx);
        }
        self.publish_translation(result, cx);
    }
}

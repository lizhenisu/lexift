use super::*;

fn publish(update: native::Update, cx: &mut App) {
    let current = cx.global::<ClipboardStatus>();
    cx.set_global(ClipboardStatus {
        snapshot: update.snapshot,
        preferences: update.preferences,
        recording: update.recording,
        busy: current.busy,
        error: update.error.map(failure),
    });
}

fn busy(enabled: bool, error: Option<Failure>, cx: &mut AsyncApp) {
    cx.update(|cx| {
        let status = cx.global_mut::<ClipboardStatus>();
        status.busy = enabled;
        if enabled || error.is_some() {
            status.error = error;
        }
    });
}

impl Desktop {
    pub(in crate::desktop) async fn finish_history(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<bool> {
        let Some(service) = self.history.service.clone() else {
            return Ok(true);
        };
        let approved = self.history.discard_at_exit.take();
        let result = cx
            .background_spawn(async move { service.prepare_shutdown(approved) })
            .await;
        let Err(error) = result else { return Ok(true) };
        self.unlock_settings_exit(cx);
        busy(false, Some(failure(error)), cx);
        self.open_settings(Some(Page::History), cx).await?;
        if let Some(handle) = self.settings
            && matches!(error, native::Error::Storage | native::Error::Changed)
        {
            let dispatch = self.dispatch.clone();
            let owner = AnyWindowHandle::from(handle);
            owner.update(cx, move |_, window, cx| {
                let revision = cx.global::<ClipboardStatus>().snapshot.revision();
                ui::confirm_history_exit(window, cx, move |window, cx| {
                    queue(&dispatch, Input::DiscardAtExit(owner, revision), window, cx)
                });
            })?;
        }
        Ok(false)
    }

    pub(in crate::desktop) async fn history_start(&mut self, cx: &mut AsyncApp) {
        #[cfg(feature = "native-tests")]
        if self.profile.evidence.is_none() || self.profile.live_clipboard {
            return;
        }
        let root = self.profile.history_root.clone();
        if root.as_os_str().is_empty() {
            return;
        }
        // A fresh, opted-out profile needs no resident writer or clipboard API.
        let required = self.profile.clipboard.enabled
            || cx
                .background_spawn(async move {
                    root.join(native::archive_layout().0)
                        .try_exists()
                        .unwrap_or(true)
                })
                .await;
        if required && let Err(error) = self.ensure_history(cx).await {
            busy(false, Some(error), cx);
        }
    }

    pub(super) async fn ensure_history(
        &mut self,
        cx: &mut AsyncApp,
    ) -> Result<Arc<Service>, Failure> {
        if let Some(service) = &self.history.service {
            return Ok(service.clone());
        }
        let root = self.profile.history_root.clone();
        let prefs = self.profile.clipboard;
        if !root.is_absolute() || !prefs.valid() {
            return Err(Failure::Unavailable);
        }
        #[cfg(feature = "native-tests")]
        if self.profile.evidence.is_none() || self.profile.live_clipboard {
            return Err(Failure::Unavailable);
        }
        let service = cx
            .background_spawn(async move {
                #[cfg(feature = "native-tests")]
                let opened = Service::isolated(root, prefs);
                #[cfg(not(feature = "native-tests"))]
                let opened = Service::open(root, prefs);
                opened.map(Arc::new)
            })
            .await
            .map_err(failure)?;
        let updates = service.updates();
        let first = updates.try_recv().map_err(|_| Failure::Unavailable)?;
        cx.update(|cx| {
            cx.set_global(HistoryService(Arc::downgrade(&service)));
            publish(first, cx);
        });
        let stop = service.clone();
        self.history.shutdown = Some(cx.update(|cx| {
            cx.on_app_quit(move |cx| {
                let service = stop.clone();
                service.stop_accepting();
                cx.background_spawn(async move {
                    let _ = service.shutdown();
                })
            })
        }));
        self.history.listener = Some(cx.spawn(async move |cx| {
            while let Ok(update) = updates.recv().await {
                cx.update(|cx| publish(update, cx));
            }
        }));
        self.history.service = Some(service.clone());
        Ok(service)
    }

    /// Reset removes the recording consent without trimming encrypted data.
    /// Leave the user's retention limit intact until they explicitly change it.
    pub(in crate::desktop) async fn pause_history_after_reset(
        &mut self,
        cx: &mut AsyncApp,
    ) -> bool {
        let prefs = self.profile.clipboard;
        debug_assert!(!prefs.enabled);
        cx.update(|cx| cx.global_mut::<ClipboardStatus>().preferences = prefs);
        let Some(service) = self.history.service.clone() else {
            return true;
        };
        let result = cx
            .background_spawn(async move { service.configure(prefs) })
            .await;
        if let Err(e) = result {
            busy(false, Some(failure(e)), cx);
            return false;
        }
        true
    }

    pub(in crate::desktop) async fn save_history_preference(
        &mut self,
        owner: AnyWindowHandle,
        event: HistoryPreference,
        cx: &mut AsyncApp,
    ) {
        if !owns(self.settings, owner, cx) {
            return;
        }
        #[cfg(feature = "native-tests")]
        let suspended = if matches!(event, HistoryPreference::Clear { .. })
            && !self.profile.live_clipboard
            && let Some(root) = self.profile.evidence.clone()
        {
            let test_root = root.clone();
            let service = self.history.service.clone();
            match cx
                .background_spawn(
                    async move { fixture::hold_clear(&test_root, service.as_deref()) },
                )
                .await
            {
                Ok(active) => active.then_some(root),
                Err(error) => {
                    busy(false, Some(error), cx);
                    return;
                }
            }
        } else {
            None
        };
        let current = match event {
            HistoryPreference::Clear { page, .. } => {
                owns(self.settings, owner, cx)
                    && cx.update(|cx| {
                        self.settings
                            .and_then(|handle| handle.read(cx).ok())
                            .and_then(|root| {
                                root.view()
                                    .clone()
                                    .downcast::<lexift_settings::Settings>()
                                    .ok()
                            })
                            .is_some_and(|view| view.read(cx).owns_history_confirmation(page, cx))
                    })
            }
            HistoryPreference::RetryRead(id) => cx.update(|cx| {
                let state = cx.global::<ClipboardStatus>();
                state.recording && state.error == Some(Failure::ReadFailed(id))
            }),
            _ => true,
        };
        if current {
            self.update_clipboard(event, cx).await;
        }
        #[cfg(feature = "native-tests")]
        if let Some(root) = suspended
            && let Err(error) = cx
                .background_spawn(async move { fixture::clear_finished(&root, current) })
                .await
        {
            busy(false, Some(error), cx);
        }
    }

    pub(super) async fn update_clipboard(&mut self, event: HistoryPreference, cx: &mut AsyncApp) {
        busy(true, None, cx);
        let result = self.apply_clipboard(event, cx).await;
        busy(false, result.err(), cx);
    }
    async fn apply_clipboard(
        &mut self,
        event: HistoryPreference,
        cx: &mut AsyncApp,
    ) -> Result<(), Failure> {
        match event {
            HistoryPreference::Save(prefs) => {
                if !prefs.valid() {
                    return Err(Failure::RetentionLimit);
                }
                // Commit before granting permission. Changing only the row
                // limit must never turn passive recording on.
                let previous = self.profile.clipboard;
                self.profile.save_clipboard(prefs, cx).await.map_err(|_| {
                    match (previous.enabled, prefs.enabled) {
                        (false, true) => Failure::EnableRecording,
                        (true, false) => Failure::PauseRecording,
                        _ => Failure::RetentionLimit,
                    }
                })?;
                cx.update(|cx| cx.global_mut::<ClipboardStatus>().preferences = prefs);
                let service = self.ensure_history(cx).await?;
                #[cfg(feature = "native-tests")]
                let root = self.profile.evidence.clone();
                cx.background_spawn(async move {
                    service.configure(prefs).map_err(failure)?;
                    #[cfg(feature = "native-tests")]
                    if prefs.enabled
                        && let Some(root) = root
                    {
                        fixture::seed(&service, &root)?;
                    }
                    Ok(())
                })
                .await
            }
            HistoryPreference::RetryRead(id) => {
                let Some(service) = self.history.service.clone() else {
                    return Ok(());
                };
                match cx
                    .background_spawn(async move { service.retry_read(id) })
                    .await
                {
                    Err(native::Error::Cancelled) => Ok(()),
                    result => result.map_err(failure),
                }
            }
            HistoryPreference::Clear { .. } | HistoryPreference::Retry => {
                let service = self.ensure_history(cx).await?;
                cx.background_spawn(async move {
                    if let HistoryPreference::Clear { review, .. } = event {
                        service.clear(review)
                    } else {
                        service.retry()
                    }
                })
                .await
                .map_err(failure)
            }
        }
    }
    pub(super) async fn history_delete(
        &mut self,
        id: EntryId,
        confirmed: EventOrder,
        cx: &mut AsyncApp,
    ) {
        if !cx.update(|cx| cx.global::<ClipboardStatus>().snapshot.get(id).is_some()) {
            return;
        }
        let Some(service) = self.history.service.clone() else {
            return;
        };
        busy(true, None, cx);
        let result = cx
            .background_spawn(async move { service.delete(id, confirmed) })
            .await;
        busy(false, result.err().map(failure), cx);
    }
}

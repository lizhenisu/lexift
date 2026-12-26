//! The capture service tags messages with the last admitted command, whereas
//! the pure session advances after every acknowledgement. Keep both identities
//! so a late callback cannot act on a replacement or a new countdown.
use super::*;
use lexift_recorder::Interruption;
use lexift_ui::Language;

impl Session {
    fn report_audio_failure(&self, failure: lexift_media::AudioFailure, cx: &mut AsyncApp) {
        self.report(
            video::audio_failure(failure, Language::SimplifiedChinese),
            video::audio_failure(failure, Language::English),
            cx,
        );
    }

    pub(super) fn hotkey(&self, finish: bool, host: &Desktop, cx: &mut AsyncApp) -> Option<Event> {
        if !self.keys_armed
            || (finish && self.shortcuts.1.is_none())
            || (!finish && self.shortcuts.0.is_none())
            || !matches!(self.state.phase, Phase::Recording | Phase::Paused)
            || host.is_recording(cx)
            || self.choosing(cx)
            || self.overlay.as_ref().is_none_or(|o| o.busy(cx))
            || cx.update(|cx| {
                cx.windows().iter().any(|w| {
                    w.update(cx, |_, w, cx| w.has_active_dialog(cx))
                        .unwrap_or(false)
                })
            })
        {
            return None;
        }
        if finish {
            return Some(Event::Finish);
        }
        if self.overlay.as_ref().is_some_and(|o| o.typing(cx)) {
            return None;
        }
        Some(if self.state.phase == Phase::Recording {
            Event::Pause
        } else {
            Event::Resume
        })
    }
    pub(super) async fn fallback(&mut self, cx: &mut AsyncApp) {
        self.shown = false;
        self.preview_failed = true;
        self.timer = None;
        self.preview_wait = None;
        remove(self.view.take(), cx);
        if let Some(overlay) = self.overlay.take() {
            overlay.close(cx)
        }
        if self
            .toolbar
            .is_some_and(|h| cx.update(|cx| h.read(cx).is_err()))
        {
            self.toolbar = None;
        }
        if self.toolbar.is_none() {
            let _ = self.mount_toolbar(cx).await;
        }
        self.sync_bar(cx);
    }
    async fn native(
        &mut self,
        n: Notice,
        host: &mut Desktop,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let id = match &n {
            Notice::Progress(progress) => {
                if progress.session == self.id()
                    && progress.operation == self.state.identity.operation
                    && matches!(
                        self.state.phase,
                        Phase::Recording | Phase::Pausing | Phase::Finishing
                    )
                {
                    self.active = self.active.max(progress.active_time);
                }
                return Ok(());
            }
            Notice::Prepared(id)
            | Notice::Started(id)
            | Notice::Paused(id)
            | Notice::Resumed(id)
            | Notice::Retired(id)
            | Notice::VideoConfigured { identity: id, .. }
            | Notice::AudioConfigured { identity: id, .. }
            | Notice::StartRejected { identity: id, .. }
            | Notice::Interrupted { identity: id, .. }
            | Notice::Finished { identity: id, .. }
            | Notice::Failed { identity: id, .. } => *id,
        };
        if Some(id) != self.latest {
            return Ok(());
        }
        let event = match n {
            Notice::Prepared(_) => Event::BackendReady,
            Notice::VideoConfigured { result, .. } => match result {
                Ok(video) if Some(video) == self.state.pending_video => Event::VideoConfigured,
                _ => {
                    self.report(
                        "所选画质不可用，已保留原设置",
                        "Video setting unavailable. Kept the previous setting.",
                        cx,
                    );
                    Event::VideoConfigurationFailed
                }
            },
            Notice::AudioConfigured {
                devices, result, ..
            } => {
                self.state.audio_devices = devices;
                match result {
                    Ok(mode) if Some(mode) == self.state.pending_audio => Event::AudioConfigured,
                    Err(Error::AudioCapture(failure)) => {
                        #[cfg(all(windows, feature = "recording-images"))]
                        {
                            self.proof.startup_alert = Some("audio-denied");
                        }
                        self.report_audio_failure(failure, cx);
                        Event::AudioConfigurationFailed
                    }
                    _ => {
                        self.report(
                            "音源不可用，请检查权限或选择其他音源",
                            "Audio unavailable. Check access or select another source.",
                            cx,
                        );
                        Event::AudioConfigurationFailed
                    }
                }
            }
            Notice::Started(_) => {
                if self.restore_drawing(cx).await.is_err() {
                    return self
                        .advance(
                            Event::Interrupted(Interruption::CaptureUnavailable),
                            host,
                            cx,
                        )
                        .await;
                }
                match (self.shortcuts.0.is_some(), self.shortcuts.1.is_some()) {
                    (false, true) => {
                        self.report("暂停快捷键不可用", "Pause shortcut unavailable", cx)
                    }
                    (true, false) => {
                        self.report("完成快捷键不可用", "Finish shortcut unavailable", cx)
                    }
                    (false, false) => {
                        self.report("两个录制快捷键均不可用", "Both shortcuts unavailable", cx)
                    }
                    (true, true) => {}
                }
                Event::Started
            }
            Notice::StartRejected { error, .. } => {
                self.disarm(host, cx).await;
                self.restore_drawing(cx).await?;
                if let Error::AudioCapture(failure) = error {
                    #[cfg(all(windows, feature = "recording-images"))]
                    {
                        self.proof.startup_alert = Some("audio-timeout");
                    }
                    self.report_audio_failure(failure, cx);
                    Event::AudioStartRejected
                } else {
                    if error == Error::SourceLost {
                        #[cfg(all(windows, feature = "recording-images"))]
                        {
                            self.proof.startup_alert = Some("device-timeout");
                        }
                        self.report(
                            "屏幕采集失败，请重试",
                            "Screen capture failed. Try again.",
                            cx,
                        );
                    } else {
                        self.report(
                            "录制未能开始，请检查音源和存储空间",
                            "Couldn’t start. Check audio and available space.",
                            cx,
                        );
                    }
                    Event::StartRejected
                }
            }
            Notice::Paused(_) => Event::Paused,
            Notice::Resumed(_) => {
                if self.restore_drawing(cx).await.is_err() {
                    return self
                        .advance(
                            Event::Interrupted(Interruption::CaptureUnavailable),
                            host,
                            cx,
                        )
                        .await;
                }
                Event::Resumed
            }
            Notice::Interrupted { reason, .. } => Event::Interrupted(reason),
            Notice::Finished { artifact, .. } => {
                if self.state.phase != Phase::Finishing {
                    return Ok(());
                }
                let id = artifact.info().id;
                self.artifact = Some(artifact);
                self.advance(Event::Finalized(id), host, cx).await?;
                if self.open_preview(cx).await.is_err() {
                    self.fallback(cx).await;
                }
                return Ok(());
            }
            Notice::Failed {
                error: Error::MediaUnavailable,
                ..
            } => {
                self.missing_media = true;
                return self.advance(Event::Fatal, host, cx).await;
            }
            Notice::Failed { .. } => {
                self.advance(Event::Fatal, host, cx).await?;
                return Err(Error::Unavailable.into());
            }
            Notice::Retired(_) => {
                self.owns_backend = false;
                self.latest = None;
                Event::Retired
            }
            Notice::Progress(_) => return Ok(()),
        };
        self.advance(event, host, cx).await
    }
    pub(super) async fn process(
        &mut self,
        message: Message,
        host: &mut Desktop,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let current = self.state.identity;
        let phase = self.state.phase;
        if phase == Phase::Retiring && !matches!(message, Message::Native(Notice::Retired(_))) {
            return Ok(());
        }
        let event = match message {
            Message::Native(notice) => return self.native(notice, host, cx).await,
            Message::PlaneActivated if self.state.can_annotate() => {
                if let (Some(group), Some(toolbar)) = (&self.overlay, self.toolbar) {
                    group.keep_tools_reachable(toolbar, cx)?;
                }
                return Ok(());
            }
            Message::Toolbar(bar::ToolbarEvent::Drawing(value)) if self.state.can_annotate() => {
                if let Some(group) = &mut self.overlay
                    && (!group.drawing || group.commit(cx))
                {
                    if group
                        .set_drawing(value, &self.recorder, self.latest, cx)
                        .await
                        .is_err()
                    {
                        return self
                            .advance(
                                Event::Interrupted(Interruption::CaptureUnavailable),
                                host,
                                cx,
                            )
                            .await;
                    }
                    if let Some(bar) = self.toolbar {
                        bar.update(cx, |_, w, _| {
                            NativeWindow::from_window(w)?.set_topmost(true)
                        })??;
                    }
                }
                return Ok(());
            }
            Message::Toolbar(bar::ToolbarEvent::RetryPreview)
                if self.preview_failed && phase == Phase::PendingSave =>
            {
                self.preview_failed = false;
                if self.open_preview(cx).await.is_err() {
                    self.fallback(cx).await;
                }
                return Ok(());
            }
            Message::Toolbar(bar::ToolbarEvent::SaveOriginal)
                if self.preview_failed && phase == Phase::PendingSave =>
            {
                self.edit_to_save = self.artifact.as_ref().map(Artifact::edit);
                Event::Save
            }
            Message::Toolbar(bar::ToolbarEvent::DiscardOriginal)
                if self.preview_failed && phase == Phase::PendingSave =>
            {
                Event::DiscardCompleted
            }
            Message::Toolbar(bar::ToolbarEvent::CancelSave)
                if self.preview_failed && phase == Phase::Saving =>
            {
                self.cancel_save();
                return Ok(());
            }
            Message::Toolbar(bar::ToolbarEvent::Request(e))
                if !matches!(phase, Phase::PendingSave | Phase::Saving) =>
            {
                if matches!(
                    e,
                    Event::Finish | Event::Resume | Event::Start | Event::StartAfter(_)
                ) && self.overlay.as_ref().is_none_or(|o| !o.commit(cx))
                {
                    return Ok(());
                }
                #[cfg(all(windows, feature = "recording-images"))]
                if phase == Phase::Paused && matches!(e, Event::Finish) {
                    self.arm_ink_rejection(&host.profile, cx);
                }
                e
            }
            Message::Tick(id) if id == current && phase == Phase::CountingDown => {
                let deadline = self.state.countdown_deadline.ok_or(Error::Stale)?;
                let now = Instant::now();
                if now < deadline {
                    self.update_delay(deadline, cx)?;
                    return Ok(());
                }
                Event::CountdownElapsed(now)
            }
            Message::CancelDelay(request)
                if current.request.checked_sub(request).is_some_and(|n| n <= 2) =>
            {
                Event::CountdownCancelled
            }
            Message::DelayRetired(id) if id == current => Event::CountdownRetired,
            Message::FenceTimeout(id) if id == current && self.fence.is_some() => {
                self.fence = None;
                Event::Interrupted(Interruption::CaptureUnavailable)
            }
            Message::Content(revision, ready) => {
                let Some(group) = &self.overlay else {
                    return Ok(());
                };
                if group.revision(cx) != revision {
                    return Ok(());
                }
                if !ready {
                    if self.fence.is_some() {
                        self.fence = None;
                        Event::Interrupted(Interruption::CaptureUnavailable)
                    } else {
                        self.report(
                            "标注预览失败，请撤销后重试",
                            "Annotation preview failed. Undo and retry.",
                            cx,
                        );
                        return Ok(());
                    }
                } else {
                    let Some((id, action)) = self.fence.take() else {
                        return Ok(());
                    };
                    if id != current {
                        return Ok(());
                    }
                    return self
                        .run(
                            Some(lexift_recorder::Command {
                                identity: id,
                                action,
                            }),
                            host,
                            cx,
                        )
                        .await;
                }
            }
            Message::Saved(id, result) if id == current && phase == Phase::Saving => {
                self.saved(result, cx)
            }
            Message::Preview(video::Event::Primed) if self.view.is_some() => {
                self.show_preview(cx)?;
                return Ok(());
            }
            Message::Preview(video::Event::Ready | video::Event::PreviewFailed)
                if self.view.is_some() =>
            {
                self.show_preview(cx)?;
                let handle = self.view.ok_or(Error::Stale)?;
                // Primed only starts painting. Ready follows the matching
                // presentation acknowledgement. A decode failure has its
                // own recovery UI. Neither should leave the wait alert up.
                if let Some(id) = self.preview_wait.take() {
                    let _ = AnyWindowHandle::from(handle)
                        .update(cx, |_, w, cx| feedback::dismiss_preview(id, w, cx));
                }
                controls::present(handle, cx).await?;
                self.retire_tools(cx);
                return Ok(());
            }
            Message::PreviewTimeout(handle)
                if self.view == Some(handle) && self.timer.is_some() =>
            {
                self.show_preview(cx)?;
                let warning = bar::Feedback::new(
                    "预览尚未就绪，可以直接保存",
                    "Preview isn’t ready. You can still save.",
                );
                self.preview_wait = AnyWindowHandle::from(handle)
                    .update(cx, |_, w, cx| feedback::preview(warning, w, cx))
                    .ok();
                return Ok(());
            }
            Message::Preview(video::Event::Save(edit)) if phase == Phase::PendingSave => {
                self.edit_to_save = Some(edit);
                Event::Save
            }
            Message::Preview(video::Event::Discard) if phase == Phase::PendingSave => {
                Event::DiscardCompleted
            }
            Message::Preview(video::Event::CancelExport) => {
                self.cancel_save();
                return Ok(());
            }
            Message::Abort if !matches!(phase, Phase::PendingSave | Phase::Saving) => Event::Cancel,
            Message::Abort if self.preview_failed => {
                if phase == Phase::Saving {
                    self.cancel_save();
                } else if let Some(h) = self.toolbar
                    && let Ok(bar) = controls::child::<bar::Toolbar>(h, cx)
                {
                    bar.update(cx, |bar, cx| bar.ask_discard(cx));
                }
                return Ok(());
            }
            Message::Lost => match phase {
                Phase::PendingSave => {
                    self.fallback(cx).await;
                    return Ok(());
                }
                Phase::Saving => {
                    self.cancel_save();
                    return Ok(());
                }
                _ => Event::Interrupted(Interruption::LayoutChanged),
            },
            _ => return Ok(()),
        };
        self.advance(event, host, cx).await
    }
}

//! State transitions are serialized by Desktop. Commands are issued only
//! against their acknowledged identity. Releasing a stale session cannot
//! affect whatever replaced it.
use super::*;
use lexift_recorder::{FinishReason, Interruption};

impl Desktop {
    pub(in crate::desktop) fn recording_busy(&self) -> bool {
        self.recording.current.is_some()
    }
    /// Pausing keeps the source available for the final sample. Once
    /// sealed, preview and export no longer read the screen.
    pub(in crate::desktop) fn recording_screen(&self) -> bool {
        self.recording
            .current
            .as_ref()
            .is_some_and(|s| s.artifact.is_none())
    }
    pub(in crate::desktop) async fn begin_recording(
        &mut self,
        bounds: Region,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.recording_busy() {
            return Ok(());
        }
        let monitor = Monitor::all()?
            .into_iter()
            .find(|m| placement::region(m.bounds()).contains_rect(bounds))
            .ok_or(Error::SourceLost)?;
        let frozen = self
            .studio_annotation_source(cx)
            .filter(ocr::overlay::current)
            .ok_or(Error::SourceLost)?;
        let marks = self.studio_recording_marks(cx).ok_or(Error::Stale)?;
        let id = self.recording.serial.checked_add(1).ok_or(Error::Stale)?;
        self.recording.serial = id;
        let mut session = Session::new(
            self.recording.scratch.clone(),
            id,
            bounds,
            monitor,
            self.dispatch.clone(),
            cx,
        )?;
        anyhow::ensure!(self.hide_studio_for_recording(cx), "screenshot lost");
        // Remove transient surfaces created before this session. Later
        // requests will create protected ones before their first reveal.
        self.hide_tip(cx);
        self.close_bar(cx);
        self.dismiss_tray(cx);
        let started = async {
            // A panel may still be finishing a save. Preserve the task and
            // refuse to begin capture unless its live HWND is protected.
            if let Some(panel) = self.panel {
                panel.update(cx, |_, window, _| {
                    crate::surface::protect(&lexift_platform::NativeWindow::from_window(window)?)
                })??;
            }
            session.mount_overlay(frozen, marks, cx).await?;
            session.mount_toolbar(cx).await?;
            session.advance(Event::ViewReady, self, cx).await
        }
        .await;
        if let Err(error) = started {
            session.close(cx);
            self.restore_studio_after_recording(cx);
            return Err(error);
        }
        self.recording.current = Some(session);
        Ok(())
    }
    pub(in crate::desktop) fn recording_closed(&mut self, cx: &mut AsyncApp) {
        if let Some(s) = &self.recording.current {
            let missing = cx.update(|cx| {
                [s.toolbar, s.countdown, s.view]
                    .into_iter()
                    .flatten()
                    .any(|h| h.read(cx).is_err())
            }) || s.overlay.as_ref().is_some_and(|o| o.lost(cx));
            if missing {
                let _ = self
                    .dispatch
                    .try_send(ActionRequest::Recording(Input::Lost(s.id())));
            }
        }
    }
    pub(in crate::desktop) async fn recording_input(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let session = match input {
            Input::Hotkey { session, .. } => session,
            Input::Next(id) | Input::Lost(id) => id,
        };
        if self
            .recording
            .current
            .as_ref()
            .is_none_or(|s| s.id() != session)
        {
            return Ok(());
        }
        let mut s = self.recording.current.take().ok_or(Error::Stale)?;
        let event = match input {
            Input::Next(_) => s.receive.try_recv().ok(),
            Input::Lost(_) => Some(Message::Lost),
            Input::Hotkey { finish, .. } => s
                .hotkey(finish, self, cx)
                .map(|e| Message::Toolbar(bar::ToolbarEvent::Request(e))),
        };
        let result = if let Some(event) = event {
            s.process(event, self, cx).await
        } else {
            Ok(())
        };
        if result.is_err() {
            if s.artifact.is_some() && s.state.phase == Phase::PendingSave {
                s.fallback(cx).await;
            } else if s.state.active() && s.state.phase != Phase::Retiring {
                let _ = s.advance(Event::Fatal, self, cx).await;
            }
        }
        if s.state.active() {
            s.sync_bar(cx);
            #[cfg(all(windows, feature = "recording-images"))]
            s.capture_controls(&self.profile, cx);
            self.recording.current = Some(s);
        }
        result
    }
}

impl Session {
    pub(super) fn apply(&mut self, event: Event) -> Option<lexift_recorder::Command> {
        self.state.apply(self.state.identity, event)
    }
    pub(super) async fn disarm(&mut self, host: &mut Desktop, cx: &mut AsyncApp) {
        if self.keys_armed {
            self.keys_armed = false;
            self.shortcuts = (None, None);
            host.disarm_recording_keys(cx).await;
        }
    }
    fn prepare(&mut self, id: Identity, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let overlay = self.overlay.as_ref().ok_or(Error::Stale)?;
        let mut excluded = overlay.excluded(cx)?;
        excluded.push(controls::token(self.toolbar.ok_or(Error::Stale)?, cx)?);
        let tx = self.send.clone();
        let listener = Arc::new(move |notice: Notice| {
            if matches!(notice, Notice::Progress(_)) {
                if tx.len() < 2 {
                    let _ = tx.try_send(Message::Native(notice));
                }
            } else {
                // Private recorder thread only. Closing the UI receiver
                // unblocks this sender on application teardown.
                let _ = tx.send_blocking(Message::Native(notice));
            }
        });
        self.recorder.prepare(
            Prepare {
                identity: id,
                bounds: self.state.source,
                monitor_bounds: placement::region(self.monitor.bounds()),
                video: self.state.video,
                excluded_windows: excluded,
            },
            listener,
        )?;
        self.owns_backend = true;
        self.latest = Some(id);
        Ok(())
    }
    fn control(&mut self, id: Identity, command: Control) -> anyhow::Result<()> {
        self.recorder.control(id, command)?;
        self.latest = Some(id);
        Ok(())
    }
    async fn freeze_tools(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if let Some(group) = &mut self.overlay
            && group.drawing
        {
            self.restore_tools = true;
            group
                .set_drawing(false, &self.recorder, self.latest, cx)
                .await?;
        }
        Ok(())
    }
    pub(super) async fn restore_drawing(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if std::mem::take(&mut self.restore_tools)
            && let Some(group) = &mut self.overlay
        {
            group
                .set_drawing(true, &self.recorder, self.latest, cx)
                .await?;
        }
        Ok(())
    }
    pub(super) async fn advance(
        &mut self,
        event: Event,
        host: &mut Desktop,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let next = self.apply(event);
        self.run(next, host, cx).await
    }
    pub(super) async fn run(
        &mut self,
        mut next: Option<lexift_recorder::Command>,
        host: &mut Desktop,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        while let Some(command) = next.take() {
            let id = command.identity;
            let action = command.action;
            if id != self.state.identity {
                break;
            }
            if matches!(
                action,
                Action::PrepareBackend
                    | Action::Start
                    | Action::Resume
                    | Action::PresentFinalContent
            ) {
                if self.freeze_tools(cx).await.is_err() {
                    next = self.apply(
                        if matches!(action, Action::Resume | Action::PresentFinalContent) {
                            Event::Interrupted(Interruption::CaptureUnavailable)
                        } else {
                            Event::Fatal
                        },
                    );
                    continue;
                }
                if action == Action::PresentFinalContent {
                    self.disarm(host, cx).await;
                }
                let overlay = self.overlay.as_ref().ok_or(Error::Stale)?;
                if !overlay.current(cx) {
                    self.fence = Some((id, action));
                    let tx = self.send.clone();
                    self.timer = Some(cx.spawn(async move |cx| {
                        cx.background_executor().timer(Duration::from_secs(8)).await;
                        let _ = tx.send(Message::FenceTimeout(id)).await;
                    }));
                    return Ok(());
                }
                self.fence = None;
                self.timer = None;
                if !Monitor::all().is_ok_and(|list| list.contains(&self.monitor)) {
                    next = self.apply(Event::Interrupted(Interruption::LayoutChanged));
                    continue;
                }
                if controls::present(overlay.ink, cx).await.is_err() {
                    next = self.apply(Event::Interrupted(Interruption::CaptureUnavailable));
                    continue;
                }
                #[cfg(all(windows, feature = "recording-images"))]
                self.measure_ink(&host.profile, action, cx);
            }
            match action {
                Action::PrepareBackend => self.prepare(id, cx)?,
                Action::ConfigureVideo(video) => {
                    self.control(id, Control::ConfigureVideo(video))?
                }
                Action::ConfigureAudio(mode) => self.control(id, Control::ConfigureAudio(mode))?,
                Action::Start => {
                    self.shortcuts = host.arm_recording_keys(id.session, cx).await;
                    self.keys_armed = true;
                    self.control(id, Control::Start)?;
                }
                Action::Pause => self.control(id, Control::Pause)?,
                Action::Resume => self.control(id, Control::Resume)?,
                Action::PresentFinalContent => next = self.apply(Event::FinalContentPresented),
                Action::Finish(reason) => {
                    self.fence = None;
                    self.timer = None;
                    self.disarm(host, cx).await;
                    let control = match reason {
                        FinishReason::Completed => Control::Finish,
                        FinishReason::Interrupted(reason) => Control::Interrupt(reason),
                    };
                    self.control(id, control)?;
                }
                Action::PrepareCountdown(seconds) => {
                    self.freeze_tools(cx).await?;
                    let event = match self.prepare_delay(seconds, cx).await {
                        Ok(deadline) => Event::CountdownPrepared(deadline),
                        Err(_) => Event::CountdownFailed,
                    };
                    next = self.apply(event);
                }
                Action::WaitCountdown(deadline) => self.schedule_delay(deadline, cx),
                Action::RetireCountdown => {
                    if self.retire_delay(cx).await.is_err()
                        || self.send.try_send(Message::DelayRetired(id)).is_err()
                    {
                        next = self.apply(Event::CountdownFailed);
                    }
                }
                Action::RestoreReady => {
                    self.retire_delay(cx).await?;
                    self.restore_drawing(cx).await?;
                    next = self.apply(Event::ReadyRestored);
                }
                Action::Save(artifact) => {
                    let saved = self
                        .edit_to_save
                        .take()
                        .filter(|_| {
                            self.artifact
                                .as_ref()
                                .is_some_and(|a| a.info().id == artifact)
                        })
                        .is_some_and(|edit| self.save(edit, cx).is_ok());
                    if !saved {
                        let failure = self.saved(Err(Error::Unavailable), cx);
                        next = self.apply(failure);
                    }
                }
                Action::Release => {
                    self.disarm(host, cx).await;
                    self.close(cx);
                    self.fence = None;
                    if self.owns_backend && self.recorder.release(id).is_ok() {
                        self.latest = Some(id);
                    } else {
                        next = self.apply(Event::Retired);
                    }
                }
                Action::RestoreScreenshot => {
                    self.close(cx);
                    self.artifact = None;
                    host.restore_studio_after_recording(cx);
                    if self.missing_media {
                        host.recording_media_missing(cx);
                    }
                }
                Action::EndScreenshot => {
                    self.close(cx);
                    self.artifact = None;
                    host.end_studio(cx);
                }
            }
        }
        Ok(())
    }
}

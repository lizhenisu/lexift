//! A toolbar and a passive countdown occupy different lifetimes. Timers own
//! only the current deadline and session. No global Escape hook is installed.
use super::*;
use lexift_ui::Language;

pub(super) fn language(cx: &AsyncApp) -> Language {
    cx.update(|cx| cx.global::<Appearance>().language())
}
pub(super) fn exclude(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<()> {
    handle.update(cx, |_, w, _| {
        NativeWindow::from_window(w)?.set_capture_exclusion(true)
    })??;
    Ok(())
}
pub(super) fn token(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<WindowToken> {
    Ok(handle.update(cx, |_, w, _| {
        NativeWindow::from_window(w).map(|n| WindowToken(n.recording_token()))
    })??)
}
pub(super) fn visible(handle: Handle, show: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
    handle.update(cx, |_, w, _| {
        let native = NativeWindow::from_window(w)?;
        if show {
            native.reveal_passive()
        } else {
            native.hide_auxiliary()
        }
    })??;
    Ok(())
}
pub(super) fn draw(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<()> {
    AnyWindowHandle::from(handle).update(cx, |_, w, cx| {
        w.draw(cx).clear(cx);
        w.refresh();
    })?;
    Ok(())
}
/// A manual Window::draw only prepares the retained scene. Force a platform
/// frame on a visible window, wait for the *following* frame callback, then
/// fence the compositor off the UI thread. The timeout is failure, never a
/// guessed presentation timestamp.
pub(super) async fn present(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let (sent, received) = async_channel::bounded(1);
    AnyWindowHandle::from(handle).update(cx, move |_, w, _| {
        w.refresh();
        w.on_next_frame(move |w, _| {
            w.refresh();
            w.on_next_frame(move |_, _| {
                let _ = sent.try_send(());
            });
        });
    })?;
    let timeout = cx.background_executor().timer(Duration::from_secs(3));
    let visible =
        futures_lite::future::or(async move { received.recv().await.is_ok() }, async move {
            timeout.await;
            false
        })
        .await;
    anyhow::ensure!(visible, "frame presentation timed out");
    cx.background_spawn(async { lexift_platform::flush_compositor() })
        .await?;
    Ok(())
}
pub(super) fn child<T: Render>(handle: Handle, cx: &mut AsyncApp) -> anyhow::Result<Entity<T>> {
    handle
        .update(cx, |root, _, _| root.view().clone().downcast::<T>().ok())?
        .ok_or_else(|| anyhow::anyhow!("recording view retired"))
}
pub(super) fn floating() -> WindowOptions {
    WindowOptions {
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}
pub(super) fn abort_on_close(window: &mut Window, cx: &mut App, tx: SendEvent) {
    window.on_window_should_close(cx, move |_, _| {
        let _ = tx.try_send(Message::Abort);
        false
    })
}

impl Session {
    pub(super) async fn mount_toolbar(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let title = surface::Title::new("Lexift Next · 录制", "Lexift Next · Recording");
        let area = placement::toolbar(
            self.monitor,
            self.state.source,
            bar::WIDTH,
            bar::HEIGHT,
            false,
        );
        let presentation = self.presentation();
        let tx = self.send.clone();
        let handle = surface::prepare(
            cx,
            WindowRole::Overlay,
            title,
            area,
            floating(),
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let toolbar = cx.new(|cx| bar::Toolbar::new(presentation, cx));
                toolbar.focus_handle(cx).focus(w, cx);
                abort_on_close(w, cx, tx.clone());
                w.subscribe(
                    &toolbar,
                    cx,
                    move |_, event: &bar::ToolbarEvent, w, _| match event {
                        bar::ToolbarEvent::Drag => {
                            #[cfg(windows)]
                            let _ =
                                NativeWindow::from_window(w).and_then(|n| n.begin_recording_drag());
                            #[cfg(not(windows))]
                            w.start_window_move()
                        }
                        bar::ToolbarEvent::ControlsOpen(_)
                            if !cfg!(feature = "recording-images") => {}
                        _ => {
                            let _ = tx.try_send(Message::Toolbar(event.clone()));
                        }
                    },
                )
                .detach();
                toolbar
            },
        )
        .await?;
        self.toolbar = Some(handle);
        exclude(handle, cx)?;
        draw(handle, cx)?;
        visible(handle, true, cx)?;
        Ok(())
    }
    pub(super) fn sync_bar(&self, cx: &mut AsyncApp) {
        if let Some(handle) = self.toolbar
            && let Ok(bar) = child::<bar::Toolbar>(handle, cx)
        {
            bar.update(cx, |toolbar, cx| {
                toolbar.set_presentation(self.presentation(), cx)
            });
        }
    }
    pub(super) fn choosing(&self, cx: &mut AsyncApp) -> bool {
        self.toolbar
            .and_then(|h| child::<bar::Toolbar>(h, cx).ok())
            .is_some_and(|e| cx.update(|cx| e.read(cx).is_choosing()))
    }
    pub(super) fn report(
        &self,
        zh: impl Into<SharedString>,
        en: impl Into<SharedString>,
        cx: &mut AsyncApp,
    ) {
        let message = bar::Feedback::new(zh, en);
        if let Some(h) = self.view {
            let _ = h.update(cx, |_, w, cx| {
                let alert = Notification::new()
                    .id::<bar::Feedback>()
                    .with_type(NotificationType::Error)
                    .content(move |_, _, cx| {
                        let text = message.text(cx.global::<Appearance>().language());
                        div()
                            .id("record-preview-feedback")
                            .accessibility_id("record-preview-feedback")
                            .role(Role::Alert)
                            .aria_label(text.clone())
                            .text_sm()
                            .child(text)
                            .into_any_element()
                    });
                w.push_notification(alert, cx);
            });
        } else if let Some(h) = self.toolbar
            && let Ok(view) = child::<bar::Toolbar>(h, cx)
        {
            view.update(cx, |bar, cx| bar.report(message, cx));
        }
    }
    pub(super) async fn prepare_delay(
        &mut self,
        seconds: u8,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Instant> {
        let title = surface::Title::new("录制倒计时", "Recording countdown");
        let area = self
            .monitor
            .position(bar::COUNTDOWN_WIDTH, bar::COUNTDOWN_HEIGHT, 0.45);
        let tx = self.send.clone();
        let generation = self.state.identity.request;
        let handle = surface::prepare(
            cx,
            WindowRole::SelectionToolbar,
            title,
            area,
            floating(),
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let delay = cx.new(|_| bar::Countdown::new(seconds));
                let close = tx.clone();
                w.on_window_should_close(cx, move |_, _| {
                    let _ = close.try_send(Message::CancelDelay(generation));
                    false
                });
                w.subscribe(&delay, cx, move |_, event: &Event, _, _| {
                    if *event == Event::CountdownCancelled {
                        let _ = tx.try_send(Message::CancelDelay(generation));
                    }
                })
                .detach();
                delay
            },
        )
        .await?;
        self.countdown = Some(handle);
        exclude(handle, cx)?;
        if let Some(h) = self.toolbar {
            visible(h, false, cx)?;
        }
        draw(handle, cx)?;
        visible(handle, true, cx)?;
        // The timer starts only after the nonactivating surface reached DWM.
        present(handle, cx).await?;
        Ok(Instant::now() + Duration::from_secs(u64::from(seconds)))
    }
    pub(super) fn schedule_delay(&mut self, deadline: Instant, cx: &mut AsyncApp) {
        let id = self.state.identity;
        let tx = self.send.clone();
        self.timer = Some(cx.spawn(async move |cx| {
            loop {
                let now = Instant::now();
                let left = deadline.saturating_duration_since(now);
                let delay = left.saturating_sub(
                    Duration::from_secs(left.as_secs_f64().ceil() as u64)
                        .saturating_sub(Duration::from_secs(1)),
                );
                cx.background_executor().timer(delay).await;
                let done = Instant::now() >= deadline;
                if tx.send(Message::Tick(id)).await.is_err() || done {
                    break;
                }
            }
        }));
    }
    pub(super) fn update_delay(&self, deadline: Instant, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let delay = child::<bar::Countdown>(self.countdown.ok_or(Error::Stale)?, cx)?;
        let number = deadline
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
            .ceil()
            .clamp(1., 10.) as u8;
        delay.update(cx, |d, cx| d.set_seconds(number, cx));
        Ok(())
    }
    pub(super) async fn retire_delay(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.timer = None;
        if let Some(handle) = self.countdown.take() {
            let hidden = visible(handle, false, cx);
            remove(Some(handle), cx);
            hidden?;
            cx.background_spawn(async { lexift_platform::flush_compositor() })
                .await?;
        }
        if let Some(handle) = self.toolbar {
            draw(handle, cx)?;
            visible(handle, true, cx)?;
        }
        Ok(())
    }
}

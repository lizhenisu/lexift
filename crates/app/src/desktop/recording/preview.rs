//! The original artifact remains owned by the session until confirmed
//! publication or discard. A dialog choice cannot mutate the working edit.
use super::*;
use controls::{child, language, token};
use gpui_kit::component::TitleBar;

pub(super) struct Saving {
    cancel: Arc<AtomicBool>,
    _progress: Task<()>,
    _worker: Task<()>,
    _quit: Subscription,
}
impl Drop for Saving {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Session {
    pub(super) async fn open_preview(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if self.view.is_some() {
            return Ok(());
        }
        let artifact = self.artifact.clone().ok_or(Error::Stale)?;
        #[cfg(all(windows, feature = "native-tests"))]
        let artifact = artifact.with_preview_fixture_for_test(
            self.id(),
            placement::region(self.monitor.bounds()),
            lexift_recorder::recording_fixture_for_test,
        );
        let display = Monitor::all()?
            .into_iter()
            .find(|m| *m == self.monitor)
            .map(Ok)
            .unwrap_or_else(Monitor::at_cursor)?;
        let bounds = display.position(video::WIDTH, video::HEIGHT, 0.43);
        let options = WindowOptions {
            window_min_size: Some(size(
                px(video::MIN_WIDTH as f32),
                px(video::MIN_HEIGHT as f32),
            )),
            ..TitleBar::window_options()
        };
        let title =
            surface::Title::new("Lexift Next · 录制预览", "Lexift Next · Recording preview");
        let tx = self.send.clone();
        let foreground = Foreground::capture();
        let handle = surface::prepare(
            cx,
            WindowRole::RecordingPreview,
            title,
            bounds,
            options,
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let editor = cx.new(|cx| {
                    video::Editor::new(
                        artifact,
                        |window| {
                            NativeWindow::from_window(window).is_ok_and(|n| n.drag_cancelled())
                        },
                        w,
                        cx,
                    )
                });
                let owner = editor.downgrade();
                w.on_window_should_close(cx, move |w, cx| {
                    let Some(owner) = owner.upgrade() else {
                        return true;
                    };
                    owner.update(cx, |doc, cx| doc.request_close(w, cx));
                    false
                });
                w.subscribe(&editor, cx, move |view, event: &video::Event, w, cx| {
                    if matches!(event, video::Event::Drag) {
                        w.start_window_move();
                        return;
                    }
                    if tx.try_send(Message::Preview(*event)).is_err()
                        && matches!(event, video::Event::Save(_))
                    {
                        view.update(cx, |editor, cx| editor.save_failed(Error::Busy, cx));
                    }
                })
                .detach();
                editor
            },
        )
        .await?;
        self.view = Some(handle);
        self.foreground = foreground;
        controls::draw(handle, cx)?;
        // A lost renderer must not strand a sealed recording behind a hidden
        // window. A timeout only exposes the controls. It never acknowledges
        // a missed paint or pretends a converted frame was presented.
        let tx = self.send.clone();
        self.timer = Some(cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(8)).await;
            let _ = tx.send(Message::PreviewTimeout(handle)).await;
        }));
        Ok(())
    }
    pub(super) fn show_preview(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let handle = self.view.ok_or(Error::Stale)?;
        if self.shown {
            return Ok(());
        }
        controls::draw(handle, cx)?;
        let current = Foreground::capture();
        let can_activate = self.foreground == current
            && [self.toolbar, self.overlay.as_ref().map(|o| o.ink)]
                .into_iter()
                .flatten()
                .any(|h| {
                    h.update(cx, |_, w, _| {
                        NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
                    })
                    .unwrap_or(false)
                });
        handle.update(cx, |_, w, _| {
            let n = NativeWindow::from_window(w)?;
            if can_activate && n.show().is_ok() {
                return Ok(());
            }
            n.reveal_passive()
        })??;
        self.shown = true;
        Ok(())
    }
    fn editor(&self, cx: &mut AsyncApp) -> Option<Entity<video::Editor>> {
        self.view.and_then(|h| child::<video::Editor>(h, cx).ok())
    }
    pub(super) fn save(&mut self, edit: Edit, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if self.saving.is_some() {
            return Err(Error::Busy.into());
        }
        let owner = self.view.or(self.toolbar).ok_or(Error::Stale)?;
        let artifact = self.artifact.clone().ok_or(Error::Stale)?;
        let editor = self.editor(cx);
        if let Some(editor) = &editor {
            anyhow::ensure!(cx.update(|cx| editor.read(cx).edit() == edit), "stale edit");
        } else {
            anyhow::ensure!(artifact.edit() == edit, "unknown edit");
        }
        artifact.info().validate(edit)?;
        let chinese = language(cx) == lexift_ui::Language::SimplifiedChinese;
        let dialog = SaveDialog::new(
            token(owner, cx)?,
            chinese,
            artifact.info().gif_plan(edit).is_ok(),
        )?;
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let id = self.state.identity;
        let dispatch = self.send.clone();
        let (tx, rx) = async_channel::bounded(1);
        let weak = editor.map(|view| view.downgrade());
        let progress = cx.spawn(async move |cx| {
            while let Ok(value) = rx.recv().await {
                if let Some(weak) = &weak {
                    let _ = weak.update(cx, |editor, cx| editor.progress(value, cx));
                }
            }
        });
        // Signal after the Shell helper, encoder and unpublished TempPath
        // have been dropped. Shutdown cannot depend on UI message delivery
        // because GPUI clears its windows before awaiting quit observers.
        let (retired, completion) = async_channel::bounded(1);
        let publish = move || {
            let dest = dialog.choose(&signal)?.ok_or(Error::Cancelled)?;
            Export::new(artifact, edit, dest)?.run(&signal, |p| {
                let _ = tx.force_send(p);
            })
        };
        let job = cx.background_spawn(async move {
            let result = publish();
            let _ = retired.try_send(());
            result
        });
        let worker = cx.spawn(async move |_| {
            let result = job.await;
            let _ = dispatch.send(Message::Saved(id, result)).await;
        });
        let quit = cancel.clone();
        let shutdown = cx.update(|cx| {
            cx.on_app_quit(move |_| {
                quit.store(true, Ordering::Release);
                let completion = completion.clone();
                async move {
                    let _ = completion.recv().await;
                }
            })
        });
        self.saving = Some(Saving {
            cancel,
            _progress: progress,
            _worker: worker,
            _quit: shutdown,
        });
        Ok(())
    }
    pub(super) fn saved(&mut self, result: Result<(), Error>, cx: &mut AsyncApp) -> Event {
        self.saving = None;
        let Err(error) = result else {
            return Event::Saved;
        };
        if let Some(view) = self.editor(cx) {
            view.update(cx, |editor, cx| {
                if error == Error::Cancelled {
                    editor.save_cancelled(cx)
                } else {
                    editor.save_failed(error, cx)
                }
            });
        } else if error != Error::Cancelled {
            self.report(
                video::Editor::save_failure_message(error, lexift_ui::Language::SimplifiedChinese),
                video::Editor::save_failure_message(error, lexift_ui::Language::English),
                cx,
            );
        }
        if error == Error::Cancelled {
            Event::SaveCancelled
        } else {
            Event::SaveFailed
        }
    }
    pub(super) fn cancel_save(&self) {
        if let Some(job) = &self.saving {
            job.cancel.store(true, Ordering::Release);
        }
    }
}

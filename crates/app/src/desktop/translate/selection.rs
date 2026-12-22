use super::*;
use lexift_platform::selection::{self, SelectionSnapshot};

static READS: AtomicUsize = AtomicUsize::new(0);

enum Payload {
    Shortcut(Invocation, Result<Option<String>, selection::Error>),
    Gesture(SelectionTarget, Monitor, (i32, i32), SelectionSnapshot),
}

pub(super) struct Lookup {
    id: u64,
    _job: Task<()>,
    data: async_channel::Receiver<Payload>,
}

pub(super) struct Bar {
    pub window: WindowIdHandle,
    options: Option<BarAction>,
    _watcher: DismissWatcher,
    _close: Task<()>,
    _fade: Task<()>,
}

struct BarAction {
    target: SelectionTarget,
    monitor: Monitor,
    end: (i32, i32),
    snapshot: Arc<SelectionSnapshot>,
}

impl Desktop {
    pub(in crate::desktop) fn close_bar(&mut self, cx: &mut AsyncApp) {
        if let Some(bar) = self.translation.bar.take() {
            let _ = bar.window.update(cx, |_, window, _| window.remove_window());
        }
    }

    fn lookup(
        &mut self,
        read: impl FnOnce() -> Option<Payload> + Send + 'static,
        cx: &mut AsyncApp,
    ) {
        self.translation.pending = None;
        let Some(permit) = context::Permit::acquire(&READS, 2) else {
            return;
        };
        let id = self.translation.next();
        let send = self.dispatch.clone();
        let (out, data) = async_channel::bounded(1);
        let job = cx.spawn(async move |cx| {
            let answer = cx
                .background_spawn(async move {
                    let _permit = permit;
                    read()
                })
                .await;
            if let Some(response) = answer {
                let _ = out.try_send(response);
            }
            let _ = send
                .send(ActionRequest::Translation(Input::Ready(id)))
                .await;
        });
        self.translation.pending = Some(Lookup {
            id,
            _job: job,
            data,
        });
    }

    pub(in crate::desktop) fn read_selection(&mut self, invocation: Invocation, cx: &mut AsyncApp) {
        let invocation = self.replace_ocr(invocation, cx);
        self.close_bar(cx);
        self.lookup(
            move || {
                let read = match invocation.selection() {
                    Some(target) if target.process_id() != std::process::id() => target.read(),
                    _ => Ok(None),
                };
                Some(Payload::Shortcut(invocation, read))
            },
            cx,
        );
    }

    pub(super) fn gesture(&mut self, gesture: SelectionGesture, cx: &mut AsyncApp) {
        self.translation.pending = None;
        self.close_bar(cx);
        self.close_unpinned_history(cx);
        if let SelectionGesture::Completed {
            target,
            end,
            monitor,
            ..
        } = gesture
            && target.is_foreground()
            && !self.is_recording(cx)
        {
            self.lookup(
                move || {
                    let item = target.read_with_bounds().ok()??;
                    (!item.text.trim().is_empty())
                        .then_some(Payload::Gesture(target, monitor, end, item))
                },
                cx,
            );
        }
    }

    pub(super) async fn selection_ready(
        &mut self,
        id: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if !self
            .translation
            .pending
            .as_ref()
            .is_some_and(|lookup| lookup.id == id)
        {
            return Ok(());
        }
        let Some(data) = self
            .translation
            .pending
            .take()
            .and_then(|lookup| lookup.data.try_recv().ok())
        else {
            return Ok(());
        };
        match data {
            Payload::Shortcut(invocation, result) => {
                let (text, notice) = match result {
                    Ok(Some(value)) if !value.trim().is_empty() => (value, None),
                    Ok(_) => (String::new(), None),
                    Err(selection::Error::Protected) => (String::new(), Some(Notice::Protected)),
                    Err(selection::Error::Stale) => return Ok(()),
                    Err(_) => (String::new(), Some(Notice::ReadFailed)),
                };
                let monitor = match invocation.monitor() {
                    Some(m) => m,
                    None => Monitor::at_cursor()?,
                };
                let config = self.translation_defaults(cx).await;
                surface::set_rendering(cx, true).await?;
                if invocation.source() != Foreground::capture()
                    || invocation.selection().is_some_and(|t| !t.is_foreground())
                {
                    return Ok(());
                }
                self.open_translation(doc(&config, text, notice), monitor, invocation.cursor(), cx)
                    .await?;
            }
            Payload::Gesture(target, monitor, end, snapshot) => {
                let Some(bounds) =
                    selection::toolbar_bounds(monitor, &snapshot.rects, end, 120, 42)
                else {
                    return Ok(());
                };
                surface::set_rendering(cx, true).await?;
                if !target.is_foreground() {
                    return Ok(());
                }
                let send = self.dispatch.clone();
                let store = self.profile.translations.clone();
                let snapshot = Arc::new(snapshot);
                let original = snapshot.clone();
                #[cfg(feature = "native-tests")]
                let evidence = self.profile.evidence.clone();
                let window = self
                    .transient(
                        cx,
                        WindowRole::SelectionToolbar,
                        bounds,
                        options(),
                        move |window, cx| {
                            windows::sync_appearance(window, cx);
                            let view = cx.new(|_| SelectionBar::default());
                            window
                                .subscribe(
                                    &view,
                                    cx,
                                    move |view, event: &SelectionAction, window, cx| {
                                        let Some(front) = Foreground::capture()
                                            .filter(|_| target.is_foreground())
                                        else {
                                            window.remove_window();
                                            return;
                                        };
                                        if *event == SelectionAction::History {
                                            let action = ActionRequest::Translation(
                                                Input::History(window.window_handle()),
                                            );
                                            if send.try_send(action).is_err() {
                                                window.remove_window();
                                            }
                                            return;
                                        }
                                        let Some(permit) = context::Permit::acquire(&READS, 2)
                                        else {
                                            window.remove_window();
                                            return;
                                        };
                                        let destination =
                                            (*event == SelectionAction::Copy).then(|| {
                                                document::Destination::new(
                                                    &store,
                                                    front,
                                                    #[cfg(feature = "native-tests")]
                                                    evidence.clone(),
                                                )
                                            });
                                        let send = send.clone();
                                        let original = original.clone();
                                        view.update(cx, |bar, cx| {
                                            bar.set_busy(true, cx);
                                            let job =
                                                cx.spawn_in(window, async move |owner, cx| {
                                                    // A keyboard selection can change inside the same
                                                    // focused control without any mouse notification.
                                                    let current = cx
                                                        .background_spawn(async move {
                                                            let _permit = permit;
                                                            let now = target
                                                                .read_with_bounds()
                                                                .ok()??;
                                                            (now.text == original.text
                                                                && now.rects == original.rects)
                                                                .then_some(now.text)
                                                        })
                                                        .await;
                                                    let Some(text) =
                                                        current.filter(|_| target.is_foreground())
                                                    else {
                                                        let _ = cx.update(|window, _| {
                                                            window.remove_window()
                                                        });
                                                        return;
                                                    };
                                                    let Ok(id) = cx
                                                        .update(|window, _| window.window_handle())
                                                    else {
                                                        return;
                                                    };
                                                    if owner.upgrade().is_none() {
                                                        return;
                                                    }
                                                    if let Some(destination) = destination {
                                                        let answer = cx
                                                            .background_spawn(async move {
                                                                if target.is_foreground() {
                                                                    destination.write(&text)
                                                                } else {
                                                                    Err(Notice::FailedCopy)
                                                                }
                                                            })
                                                            .await;
                                                        let _ = cx.update(|window, _| {
                                                            window.remove_window()
                                                        });
                                                        let _ = send
                                                            .send(ActionRequest::Translation(
                                                                Input::Copied(answer),
                                                            ))
                                                            .await;
                                                    } else {
                                                        let _ = send
                                                            .send(ActionRequest::Translation(
                                                                Input::Bar(id),
                                                            ))
                                                            .await;
                                                    }
                                                });
                                            bar.attach(job);
                                        });
                                    },
                                )
                                .detach();
                            view
                        },
                    )
                    .await?;
                if !target.is_foreground() {
                    let _ = window.update(cx, |_, w, _| w.remove_window());
                    return Ok(());
                }
                let watcher = window.update(cx, |_, w, _| {
                    NativeWindow::from_window(w)?.watch_dismissal()
                })?;
                let watcher = match watcher {
                    Ok(watch) => watch,
                    Err(err) => {
                        let _ = window.update(cx, |_, w, _| w.remove_window());
                        return Err(err.into());
                    }
                };
                let events = watcher.events();
                let alpha = watcher.opacity();
                let close = cx.spawn(async move |cx| {
                    if events.recv().await.is_ok() {
                        let _ = window.update(cx, |_, w, _| w.remove_window());
                    }
                });
                let fade = cx.spawn(async move |cx| {
                    while let Ok(value) = alpha.recv().await {
                        if window
                            .update(cx, |root, _, cx| {
                                if let Ok(view) = root.view().clone().downcast::<SelectionBar>() {
                                    view.update(cx, |bar, cx| bar.set_opacity(value, cx));
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                });
                self.translation.bar = Some(Bar {
                    window,
                    options: Some(BarAction {
                        target,
                        monitor,
                        end,
                        snapshot,
                    }),
                    _watcher: watcher,
                    _close: close,
                    _fade: fade,
                });
            }
        }
        Ok(())
    }

    pub(super) async fn open_from_bar(
        &mut self,
        owner: AnyWindowHandle,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(bar) = &mut self.translation.bar else {
            return Ok(());
        };
        if AnyWindowHandle::from(bar.window) != owner {
            return Ok(());
        }
        let Some(BarAction {
            target,
            monitor,
            end,
            snapshot,
        }) = bar.options.take()
        else {
            return Ok(());
        };
        let config = self.translation_defaults(cx).await;
        let current = cx.update(|cx| cx.windows().contains(&owner)) && target.is_foreground();
        self.close_bar(cx);
        if current {
            self.open_translation(
                doc(&config, snapshot.text.clone(), None),
                monitor,
                Some(end),
                cx,
            )
            .await?;
        }
        Ok(())
    }
}

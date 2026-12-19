use super::*;
use lexift_platform::DismissWatcher;

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
struct Controller {
    dispatch: Dispatch,
    _events: Subscription,
    dismiss: Option<(DismissWatcher, Task<()>)>,
    transfer: Option<Task<()>>,
    #[cfg(feature = "native-tests")]
    evidence: Option<std::path::PathBuf>,
    #[cfg(all(windows, feature = "native-tests"))]
    test_selection: bool,
}

impl Controller {
    fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) -> std::io::Result<()> {
        let watcher = NativeWindow::from_window(window)?.watch_dismissal()?;
        let events = watcher.events();
        let task = cx.spawn_in(window, async move |owner, cx| {
            if events.recv().await.is_ok() {
                let _ = cx.update(|window, cx| {
                    let _ = owner.update(cx, |controller, _| {
                        if controller.dismiss.is_some() {
                            window.remove_window();
                        }
                    });
                });
            }
        });
        self.dismiss = Some((watcher, task));
        Ok(())
    }

    fn pin(
        &mut self,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> std::io::Result<()> {
        NativeWindow::from_window(window)?.set_history_pinned(pinned)?;
        if pinned {
            self.dismiss = None;
        } else {
            self.watch(window, cx)?;
        }
        Ok(())
    }

    fn send(
        &mut self,
        view: &Entity<ClipboardHistory>,
        request: ui::Request,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = cx
            .global::<ClipboardStatus>()
            .snapshot
            .get(request.id())
            .cloned()
        else {
            view.update(cx, |v, cx| v.complete(request, Err(Failure::Changed), cx));
            return;
        };
        let Some(permit) = context::Permit::acquire(&ACTIVE, 1) else {
            view.update(cx, |v, cx| v.complete(request, Err(Failure::Busy), cx));
            return;
        };
        let action = if request.paste() {
            native::Action::Paste
        } else {
            native::Action::Copy
        };
        #[cfg(not(feature = "native-tests"))]
        let endpoint = native::Transfer::capture(action);
        #[cfg(feature = "native-tests")]
        let proof = self.evidence.clone();
        #[cfg(all(windows, feature = "native-tests"))]
        let probe = (self.test_selection && action == native::Action::Paste)
            .then(native::EditorProbe::capture);
        let cancel = request.cancel();
        let view = view.downgrade();
        self.transfer = Some(cx.spawn(async move |_owner, cx| {
            let outcome = cx
                .background_spawn(async move {
                    let _permit = permit;
                    #[cfg(not(feature = "native-tests"))]
                    {
                        endpoint
                            .and_then(|target| target.perform(&entry, &cancel))
                            .map_err(failure)
                    }
                    #[cfg(feature = "native-tests")]
                    {
                        fixture::transfer(
                            proof.as_deref(),
                            action,
                            &entry,
                            &cancel,
                            #[cfg(windows)]
                            probe,
                        )
                    }
                })
                .await;
            let _ = view.update(cx, |page, cx| page.complete(request, outcome, cx));
        }));
    }

    fn route(
        &mut self,
        view: &Entity<ClipboardHistory>,
        event: &ClipboardEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = window.window_handle();
        match event {
            ClipboardEvent::Settings => queue(&self.dispatch, Input::Settings(owner), window, cx),
            ClipboardEvent::Enable => queue(&self.dispatch, Input::Enable(owner), window, cx),
            ClipboardEvent::Delete(id) => queue(
                &self.dispatch,
                Input::Delete(owner, *id, EventOrder::mark()),
                window,
                cx,
            ),
            ClipboardEvent::Close => window.remove_window(),
            ClipboardEvent::Drag => {
                let _ = NativeWindow::from_window(window).and_then(|n| n.start_drag());
            }
            ClipboardEvent::Pin(pinned) => {
                if self.pin(*pinned, window, cx).is_err() {
                    window.remove_window();
                }
            }
            ClipboardEvent::Transfer(request) => self.send(view, request.clone(), cx),
        }
    }
}

impl Desktop {
    pub(in crate::desktop) fn close_unpinned_history(&mut self, cx: &mut AsyncApp) {
        if let Some(window) = self.history.clipboard
            && window
                .update(cx, |root, w, cx| {
                    let Ok(view) = root.view().clone().downcast::<ClipboardHistory>() else {
                        return false;
                    };
                    if view.read(cx).pinned() {
                        return false;
                    }
                    view.update(cx, |page, _| page.cancel());
                    w.remove_window();
                    true
                })
                .unwrap_or(true)
        {
            self.history.clipboard = None;
        }
    }

    pub(in crate::desktop) async fn open_text_history(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.history_closed(cx);
        if let Some(window) = self.history.clipboard {
            window.update(cx, |_, w, _| NativeWindow::from_window(w)?.show())??;
            return Ok(());
        }
        if let Err(error) = self.ensure_history(cx).await {
            cx.update(|cx| cx.global_mut::<ClipboardStatus>().error = Some(error));
        }
        let title = cx.update(|cx| {
            cx.global::<Appearance>().language().text(
                "Lexift Next · 剪贴板历史",
                "Lexift Next · Clipboard history",
            )
        });
        let dispatch = self.history.dispatch.clone();
        let monitor = Monitor::at_cursor()?;
        let bounds = monitor.position(ui::CLIPBOARD_WIDTH, ui::CLIPBOARD_HEIGHT, 0.38);
        #[cfg(feature = "native-tests")]
        let evidence = self.profile.evidence.clone();
        #[cfg(all(windows, feature = "native-tests"))]
        let test_selection = self.profile.test_selection && !self.profile.live_clipboard;
        let handle = surface::prepare(
            cx,
            WindowRole::ClipboardHistory,
            title,
            bounds,
            options(),
            move |window, cx| {
                windows::sync_appearance(window, cx);
                let view = cx.new(|cx| ClipboardHistory::new(window, cx));
                let controller = cx.new(|cx: &mut Context<Controller>| {
                    let events = cx.subscribe_in(&view, window, |this, view, event, window, cx| {
                        this.route(view, event, window, cx)
                    });
                    Controller {
                        dispatch,
                        _events: events,
                        dismiss: None,
                        transfer: None,
                        #[cfg(feature = "native-tests")]
                        evidence,
                        #[cfg(all(windows, feature = "native-tests"))]
                        test_selection,
                    }
                });
                view.update(cx, |page, _| page.attach(controller.into_any()));
                view
            },
        )
        .await?;
        let result = handle.update(cx, |root, window, cx| -> anyhow::Result<()> {
            let view = root
                .view()
                .clone()
                .downcast::<ClipboardHistory>()
                .ok()
                .ok_or_else(|| anyhow::anyhow!("text history retired"))?;
            let owner = view
                .read(cx)
                .controller::<Controller>()
                .ok_or_else(|| anyhow::anyhow!("history controller retired"))?;
            NativeWindow::from_window(window)?
                .configure_history(ui::CLIPBOARD_MIN_WIDTH, ui::CLIPBOARD_MIN_HEIGHT)?;
            #[cfg(not(feature = "native-tests"))]
            NativeWindow::from_window(window)?.set_capture_exclusion(true)?;
            owner.update(cx, |controller, cx| controller.watch(window, cx))?;
            NativeWindow::from_window(window)?.show()?;
            window.refresh();
            Ok(())
        })?;
        if let Err(error) = result {
            let _ = handle.update(cx, |_, w, _| w.remove_window());
            return Err(error);
        }
        self.history.clipboard = Some(handle);
        Ok(())
    }
}

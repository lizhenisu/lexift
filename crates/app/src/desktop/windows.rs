use super::*;
use gpui_kit::component::TitleBar;
use lexift_panel::{Panel, PanelEvent};
use lexift_platform::{Monitor, NativeWindow, Rect, WindowRole};
use lexift_settings::{Settings, SettingsEvent};
use lexift_ui::Tip;

impl Desktop {
    pub(super) fn update_recents(&self, cx: &mut AsyncApp) {
        if let Some(handle) = self.panel {
            let _ = handle.update(cx, |root, _, cx| {
                if let Ok(view) = root.view().clone().downcast::<Panel>() {
                    view.update(cx, |panel, cx| {
                        panel.set_recents(self.profile.visible_recents(), cx)
                    });
                }
            });
        }
    }

    pub(super) fn is_recording(&self, cx: &AsyncApp) -> bool {
        cx.update(|cx| {
            self.settings
                .and_then(|handle| handle.read(cx).ok())
                .and_then(|root| root.view().clone().downcast::<Settings>().ok())
                .is_some_and(|view| view.read(cx).is_recording(cx))
        })
    }

    pub(super) fn dismiss_panel(&mut self, cx: &mut AsyncApp) -> bool {
        self.panel.take().is_some_and(|handle| {
            handle
                .update(cx, |_, window, _| {
                    if let Some(previous) = self.previous.take()
                        && let Ok(current) = NativeWindow::from_window(window)
                    {
                        let _ = previous.restore_if_owned(&current);
                    }
                    window.remove_window();
                })
                .is_ok()
        })
    }

    pub(super) async fn open_settings(
        &mut self,
        page: Option<Page>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if show_existing(self.settings, cx)? {
            if let (Some(handle), Some(page)) = (self.settings, page) {
                handle.update(cx, |root, _, cx| {
                    if let Ok(view) = root.view().clone().downcast::<Settings>() {
                        view.update(cx, |view, cx| view.show(page, cx));
                    }
                })?;
            }
            return Ok(());
        }
        let dispatch = self.dispatch.clone();
        let bounds = Monitor::at_cursor()?.position(888, 604, 0.44);
        let title = cx.update(|cx| lexift_settings::title(cx.global::<Appearance>().language()));
        let options = WindowOptions {
            window_min_size: Some(size(px(664.), px(470.))),
            ..TitleBar::window_options()
        };
        self.settings = Some(
            surface::open(
                cx,
                WindowRole::Settings,
                title,
                bounds,
                options,
                move |window, cx| {
                    sync_appearance(window, cx);
                    let view =
                        cx.new(|cx| Settings::new(page.unwrap_or(Page::Appearance), window, cx));
                    window
                        .subscribe(&view, cx, move |view, event: &SettingsEvent, window, cx| {
                            if view.read(cx).resetting() {
                                return;
                            }
                            let action = match *event {
                                SettingsEvent::Appearance(new) => {
                                    let Some(change) =
                                        profile::edit(*cx.global::<Appearance>(), new)
                                    else {
                                        return;
                                    };
                                    ActionRequest::Edit(
                                        cx.global::<profile::Pending>().prepare(change),
                                    )
                                }
                                SettingsEvent::OpenPanel => {
                                    ActionRequest::Panel(Invocation::capture())
                                }
                                SettingsEvent::Shortcut(event) => ActionRequest::Shortcut(event),
                                SettingsEvent::Operation(operation) => {
                                    ActionRequest::Manage(window.window_handle(), operation)
                                }
                                SettingsEvent::Panel(event) => ActionRequest::Preference(event),
                            };
                            if dispatch.try_send(action).is_ok() {
                                if matches!(event, SettingsEvent::Operation(Operation::Reset)) {
                                    view.update(cx, |editor, cx| editor.set_resetting(true, cx));
                                }
                                if let (SettingsEvent::Appearance(new), ActionRequest::Edit(edit)) =
                                    (*event, action)
                                {
                                    cx.global_mut::<profile::Pending>().accept(edit);
                                    new.install(cx);
                                }
                            } else {
                                if let SettingsEvent::Panel(request) = *event {
                                    let status = cx
                                        .global::<PanelStatus>()
                                        .with_busy(None)
                                        .with_error(Some(request));
                                    cx.set_global(status);
                                }
                                if matches!(event, SettingsEvent::Shortcut(_)) {
                                    let current = *cx.global::<ShortcutStatus>();
                                    cx.set_global(ShortcutStatus::new(
                                        current.configured(),
                                        current.active(),
                                        Some(ShortcutError::Unavailable),
                                        current.tray_error(),
                                    ));
                                }
                                let message =
                                    cx.global::<Appearance>().language().label(Msg::QueueFull);
                                window.push_notification(
                                    feedback(NotificationType::Error, message),
                                    cx,
                                );
                            }
                        })
                        .detach();
                    view
                },
            )
            .await?,
        );
        if self.profile.read_error.is_some() {
            notify(cx, Msg::SettingsReadFailed);
        }
        Ok(())
    }

    pub(super) async fn tip(
        &mut self,
        status: ShortcutStatus,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let monitor = Monitor::at_cursor()?;
        let work = monitor.work_area();
        let size = monitor.position(404, 128, 1.);
        let inset = (16 * monitor.dpi() as i32 + 48) / 96;
        let bounds = Rect::new(
            work.x() + (work.width() - size.width() - inset).max(0),
            work.y() + (work.height() - size.height() - inset).max(0),
            size.width(),
            size.height(),
        );
        let options = WindowOptions {
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let handle = surface::open(
            cx,
            WindowRole::Hint,
            "Lexift Next",
            bounds,
            options,
            move |window, cx| {
                sync_appearance(window, cx);
                cx.new(|_| {
                    Tip::new(
                        status.active().map(|key| key.to_string()),
                        status.tray_error().is_none(),
                        status.hotkey_error() == Some(ShortcutError::Conflict),
                    )
                })
            },
        )
        .await?;
        self.tip = Some((
            handle,
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }),
        ));
        self.profile.apply(Change::FirstTipShown(true), cx).await?;
        Ok(())
    }

    pub(super) fn hide_tip(&mut self, cx: &mut AsyncApp) {
        if let Some((handle, _task)) = self.tip.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    pub(super) async fn open_panel(
        &mut self,
        invocation: Invocation,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if show_existing(self.panel, cx)? {
            return Ok(());
        }
        let source = invocation.source();
        self.previous = source;
        let monitor = match invocation.monitor() {
            Some(display) => display,
            None => Monitor::at_cursor()?,
        };
        let catalog = self.catalog.clone();
        let height = cx.update(|cx| Panel::initial_height(&catalog, cx).round() as i32);
        let bounds = monitor.position(568, height, 0.23);
        let recents = self.profile.visible_recents();
        let dispatch = self.dispatch.clone();
        let options = WindowOptions {
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        self.panel = Some(
            surface::open(
                cx,
                WindowRole::Panel,
                "Lexift Next",
                bounds,
                options,
                move |window, cx| {
                    sync_appearance(window, cx);
                    let view = cx.new(|cx| {
                        cx.observe_window_activation(window, |_: &mut Panel, window, _| {
                            if !window.is_window_active()
                                && NativeWindow::from_window(window)
                                    .is_ok_and(|w| !w.is_foreground())
                            {
                                window.remove_window();
                            }
                        })
                        .detach();
                        let mut panel = Panel::new(catalog, window, cx);
                        panel.set_recents(recents, cx);
                        panel
                    });
                    window
                        .subscribe(
                            &view,
                            cx,
                            move |_, event: &PanelEvent, window, _| match *event {
                                PanelEvent::Dismiss => {
                                    if let Some(previous) = source
                                        && let Ok(native) = NativeWindow::from_window(window)
                                    {
                                        let _ = previous.restore_if_owned(&native);
                                    }
                                    window.remove_window();
                                }
                                PanelEvent::Run(id) => {
                                    let _ = dispatch.try_send(ActionRequest::Command(
                                        Some(window.window_handle()),
                                        id,
                                    ));
                                }
                            },
                        )
                        .detach();
                    window
                        .observe(&view, cx, |panel, window, cx| {
                            let Ok(native) = NativeWindow::from_window(window) else {
                                return;
                            };
                            let Ok(current) = native.bounds() else { return };
                            let height = (panel.read(cx).preferred_height() * window.scale_factor())
                                .round() as i32;
                            if current.height() != height {
                                let rect =
                                    Rect::new(current.x(), current.y(), current.width(), height);
                                let _ = surface::place(window, cx, rect);
                            }
                        })
                        .detach();
                    view
                },
            )
            .await?,
        );
        Ok(())
    }
}

fn sync_appearance(window: &mut Window, cx: &mut App) {
    Appearance::sync_system(window.appearance(), cx);
    window
        .observe_window_appearance(|window, cx| Appearance::sync_system(window.appearance(), cx))
        .detach();
}

fn show_existing(handle: Option<WindowHandle<Root>>, cx: &mut AsyncApp) -> std::io::Result<bool> {
    if let Some(handle) = handle
        && let Ok(result) =
            handle.update(cx, |_, window, _| NativeWindow::from_window(window)?.show())
    {
        result?;
        return Ok(true);
    }
    Ok(false)
}

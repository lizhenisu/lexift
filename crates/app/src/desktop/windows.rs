use super::*;
use gpui_kit::component::TitleBar;
use lexift_panel::{Panel, PanelEvent};
use lexift_platform::{Monitor, NativeWindow, Rect, WindowRole};
use lexift_settings::{Settings, SettingsEvent};
use lexift_ui::{Receipt, Tip};

fn logical_bounds(rect: Rect, dpi: u32) -> Bounds<Pixels> {
    let logical = |n: i32| px(n as f32 * 96. / dpi as f32);
    Bounds::new(
        point(logical(rect.x()), logical(rect.y())),
        size(logical(rect.width()), logical(rect.height())),
    )
}

// Give the backend the target display and logical size before it creates the
// swap chain. The final native placement still validates the physical rect.
fn panel_options(monitor: Monitor, rect: Rect, cx: &App) -> WindowOptions {
    let mut options = WindowOptions {
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let screen = logical_bounds(monitor.bounds(), monitor.dpi());
    let near = |a: Pixels, b: Pixels| (a - b).as_f32().abs() < 0.5;
    if let Some(display) = cx.displays().into_iter().find(|display| {
        let b = display.bounds();
        near(b.origin.x, screen.origin.x)
            && near(b.origin.y, screen.origin.y)
            && near(b.size.width, screen.size.width)
            && near(b.size.height, screen.size.height)
    }) {
        options.display_id = Some(display.id());
        options.window_bounds = Some(WindowBounds::Windowed(logical_bounds(rect, monitor.dpi())));
    }
    options
}

fn hint_bounds(width: i32, height: i32) -> std::io::Result<Rect> {
    let monitor = Monitor::at_cursor()?;
    let work = monitor.work_area();
    let size = monitor.position(width, height, 1.);
    let inset = (16 * monitor.dpi() as i32 + 48) / 96;
    Ok(Rect::new(
        work.x() + (work.width() - size.width() - inset).max(0),
        work.y() + (work.height() - size.height() - inset).max(0),
        size.width(),
        size.height(),
    ))
}

impl Desktop {
    pub(in crate::desktop) async fn transient<V: Render>(
        &self,
        cx: &mut AsyncApp,
        role: WindowRole,
        bounds: Rect,
        options: WindowOptions,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> anyhow::Result<WindowHandle<Root>> {
        let handle = surface::prepare(cx, role, "Lexift Next", bounds, options, build).await?;
        surface::reveal(cx, handle, self.recording_screen())
    }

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
        let Some(handle) = self.panel else {
            return false;
        };
        let result = handle.update(cx, |root, window, cx| {
            let Ok(panel) = root.view().clone().downcast::<Panel>() else {
                window.remove_window();
                return false;
            };
            context::Dismissal(self.previous).request(&panel, window, cx)
        });
        if !matches!(result, Ok(true)) {
            self.panel = None;
            self.previous = None;
        }
        result.is_ok()
    }

    #[cfg(feature = "native-tests")]
    fn is_software(handle: Option<WindowHandle<Root>>, cx: &mut AsyncApp) -> Option<bool> {
        handle?
            .update(cx, |_, w, _| {
                w.gpu_specs().map(|gpu| gpu.is_software_emulated)
            })
            .ok()
            .flatten()
    }

    #[cfg(feature = "native-tests")]
    async fn record_adapter(&self, event: &'static str, cx: &mut AsyncApp) {
        let Some(root) = self.profile.evidence.as_ref().filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("adapter-"))
        }) else {
            return;
        };
        let panel = Self::is_software(self.panel, cx);
        let settings = Self::is_software(self.settings, cx);
        let name = if event == "settings" {
            "adapter-settings.json"
        } else if settings.is_some() {
            "adapter-both.json"
        } else {
            "adapter-panel.json"
        };
        let file = root.join(name);
        cx.background_spawn(async move {
            let pending = file.with_extension("pending");
            if let Ok(f) = std::fs::File::create_new(&pending)
                && serde_json::to_writer(f, &serde_json::json!({"panel":panel,"settings":settings}))
                    .is_ok()
                && !file.exists()
            {
                let _ = std::fs::rename(pending, file);
            }
        })
        .await;
    }

    pub(super) async fn open_settings(
        &mut self,
        page: Option<Page>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if show_existing(self.settings, false, cx)? {
            if let (Some(handle), Some(page)) = (self.settings, page)
                && let Some(view) = self.editor(cx)
            {
                // WindowState reads the component root when resolving a
                // modal. Release the root lease before changing page focus.
                AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
                    view.update(cx, |view, cx| view.show(page, window, cx));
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
                            if view.read(cx).resetting() || view.read(cx).exiting() {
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
                                SettingsEvent::FeatureShortcut(feature, event) => {
                                    ActionRequest::FeatureShortcut(feature, event)
                                }
                                SettingsEvent::History(event) => {
                                    ActionRequest::HistoryPreference(window.window_handle(), event)
                                }
                                SettingsEvent::Capture => {
                                    ActionRequest::CaptureSettings(window.window_handle())
                                }
                                SettingsEvent::Ocr(event) => ActionRequest::Ocr(
                                    ocr::Input::Settings(window.window_handle(), event),
                                ),
                                SettingsEvent::SelectionToolbar(value) => {
                                    ActionRequest::Translation(translate::Input::Toolbar(value))
                                }
                                SettingsEvent::Operation(operation) => {
                                    ActionRequest::Manage(window.window_handle(), operation)
                                }
                                SettingsEvent::Panel(event) => ActionRequest::Preference(event),
                            };
                            if dispatch.try_send(action).is_ok() {
                                if matches!(event, SettingsEvent::Operation(Operation::Reset)) {
                                    view.update(cx, |editor, cx| editor.set_resetting(true, cx));
                                }
                                if let SettingsEvent::Operation(Operation::QuitConfirmed(
                                    reviewed,
                                )) = *event
                                {
                                    view.update(cx, |editor, cx| {
                                        editor.lock_reviewed_exit(reviewed, cx)
                                    });
                                }
                                if let (SettingsEvent::Appearance(new), ActionRequest::Edit(edit)) =
                                    (*event, action)
                                {
                                    cx.global_mut::<profile::Pending>().accept(edit);
                                    new.install(cx);
                                }
                            } else {
                                if matches!(event, SettingsEvent::Capture) {
                                    let state =
                                        cx.global_mut::<lexift_capture_settings::CaptureStatus>();
                                    state.error = state.busy.take();
                                }
                                if let SettingsEvent::Panel(request) = *event {
                                    let status = cx
                                        .global::<PanelStatus>()
                                        .with_busy(None)
                                        .with_error(Some(request));
                                    cx.set_global(status);
                                }
                                if let SettingsEvent::FeatureShortcut(feature, _) = *event {
                                    use lexift_settings::shortcuts::FeatureStatus;
                                    let mut state = *cx.global::<FeatureStatus>();
                                    let key = state.get(feature);
                                    state.set(
                                        feature,
                                        ShortcutStatus::new(
                                            key.configured(),
                                            key.active(),
                                            Some(ShortcutError::Unavailable),
                                            None,
                                        ),
                                    );
                                    cx.set_global(state);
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
                                window.push_notification(
                                    feedback(NotificationType::Error, Msg::QueueFull),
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
        #[cfg(feature = "native-tests")]
        self.record_adapter("settings", cx).await;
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
        let bounds = hint_bounds(404, 128)?;
        let options = WindowOptions {
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let handle = self
            .transient(cx, WindowRole::Hint, bounds, options, move |window, cx| {
                sync_appearance(window, cx);
                cx.new(|_| {
                    Tip::new(
                        status.active().map(|key| key.to_string()),
                        status.tray_error().is_none(),
                        status.hotkey_error() == Some(ShortcutError::Conflict),
                    )
                })
            })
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

    pub(super) async fn receipt(&mut self, message: Msg, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.hide_tip(cx);
        let receipt = Receipt(message);
        let warning = receipt.is_warning();
        let guidance = matches!(message, Msg::PinThroughEnabled);
        let bounds = if warning || guidance {
            hint_bounds(352, 96)?
        } else {
            hint_bounds(264, 72)?
        };
        let options = WindowOptions {
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let handle = self
            .transient(cx, WindowRole::Hint, bounds, options, move |window, cx| {
                sync_appearance(window, cx);
                cx.new(|_| receipt)
            })
            .await?;
        self.tip = Some((
            handle,
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(if warning {
                        3200
                    } else if guidance {
                        2600
                    } else {
                        1750
                    }))
                    .await;
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }),
        ));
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
        let invocation = self.replace_ocr(invocation, cx);
        if show_existing(self.panel, self.recording_screen(), cx)? {
            return Ok(());
        }
        #[cfg(feature = "native-tests")]
        let started = std::time::Instant::now();
        let restoring = cx.update(|cx| cx.graphical_environment().is_none());
        if restoring {
            surface::resume_panel(cx).await?;
        }
        #[cfg(feature = "native-tests")]
        let device_us = started.elapsed().as_micros();
        let source = invocation.source();
        self.previous = source;
        let monitor = match invocation.monitor() {
            Some(display) => display,
            None => Monitor::at_cursor()?,
        };
        let catalog = Arc::new(self.catalog.filtered(|id| self.window_eligible(id)));
        let work = monitor.work_area();
        let work_height = work.height() as f32 * 96. / monitor.dpi() as f32;
        let height =
            cx.update(|cx| Panel::initial_height_in(&catalog, work_height, cx).round() as i32);
        let bounds = monitor.position(568, height, 0.23);
        let available = (work.y() + work.height() - bounds.y()).max(1);
        let backend = context::backend(invocation, &self.profile, self.standalone);
        let recents = self.profile.visible_recents();
        let dispatch = self.dispatch.clone();
        let options = cx.update(|cx| panel_options(monitor, bounds, cx));
        #[cfg(feature = "native-tests")]
        let prepared_us = started.elapsed().as_micros();
        self.panel = Some(
            self.transient(cx, WindowRole::Panel, bounds, options, move |window, cx| {
                sync_appearance(window, cx);
                let view = cx.new(|cx| {
                    cx.observe_window_activation(window, |panel: &mut Panel, window, _| {
                        if !panel.keep_on_blur()
                            && !window.is_window_active()
                            && NativeWindow::from_window(window).is_ok_and(|w| !w.is_foreground())
                        {
                            window.remove_window();
                        }
                    })
                    .detach();
                    let mut panel = Panel::new(catalog, window, cx);
                    panel.set_max_height(available as f32 * 96. / monitor.dpi() as f32);
                    panel.set_recents(recents, cx);
                    panel
                });
                if let Some(backend) = backend {
                    context::Session::attach(&view, backend, dispatch.clone(), window, cx);
                }
                window
                    .subscribe(
                        &view,
                        cx,
                        move |view, event: &PanelEvent, window, cx| match *event {
                            PanelEvent::Context(_) => {}
                            PanelEvent::Dismiss => {
                                context::Dismissal(source).request(&view, window, cx);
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
                    .observe(&view, cx, move |panel, window, cx| {
                        let Ok(native) = NativeWindow::from_window(window) else {
                            return;
                        };
                        let Ok(current) = native.bounds() else { return };
                        let height = (panel.read(cx).preferred_height() * window.scale_factor())
                            .round() as i32;
                        let height = height.clamp(1, available);
                        if current.height() != height {
                            let rect = Rect::new(current.x(), current.y(), current.width(), height);
                            let _ = surface::place(window, cx, rect);
                        }
                    })
                    .detach();
                view
            })
            .await?,
        );
        #[cfg(feature = "native-tests")]
        self.record_adapter("panel", cx).await;
        #[cfg(feature = "native-tests")]
        if restoring
            && let Some(root) = self.profile.evidence.clone()
            && root
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|name| name.starts_with("perf-"))
        {
            let shown_us = started.elapsed().as_micros();
            let panel_adapter = Self::is_software(self.panel, cx);
            cx.background_spawn(async move {
                use std::io::Write as _;
                let record=if root.join("headless").is_file(){"panel-recovery.json"}else{"panel-initial.json"};
                if let Ok(mut output) = std::fs::File::create_new(root.join(record))
                {
                    let _ = writeln!(
                        output,
                        "{}",
                        serde_json::json!({
                            "device_us": device_us, "prepared_us": prepared_us, "shown_us": shown_us, "panel_adapter":panel_adapter
                        })
                    );
                }
            })
            .await;
        }
        Ok(())
    }
}

pub(super) fn sync_appearance(window: &mut Window, cx: &mut App) {
    Appearance::sync_system(window.appearance(), cx);
    window
        .observe_window_appearance(|window, cx| Appearance::sync_system(window.appearance(), cx))
        .detach();
}

fn show_existing(
    handle: Option<WindowHandle<Root>>,
    exclude: bool,
    cx: &mut AsyncApp,
) -> std::io::Result<bool> {
    if let Some(handle) = handle
        && let Ok(result) = handle.update(cx, |_, window, _| surface::show(window, exclude))
    {
        result?;
        return Ok(true);
    }
    Ok(false)
}

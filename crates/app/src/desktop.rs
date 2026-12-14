//! The shell is the only place where feature events meet native windows.
use crate::surface;
use gpui_kit::{
    base::Root,
    component::{ActiveTheme, TitleBar, WindowExt, notification::Notification},
    *,
};
use lexift_commands::{Catalog, CommandId, InFlight, OPEN_SETTINGS, QUIT, Source, TOGGLE_THEME};
use lexift_panel::{Panel, PanelEvent};
use lexift_platform::{Foreground, Monitor, NativeWindow, Rect, WindowRole};
use lexift_settings::{Page, Settings, SettingsEvent};
use lexift_ui::{Appearance, Mode};
use std::sync::Arc;

#[derive(Clone, Copy)]
enum ActionRequest {
    OpenSettings,
    OpenPanel,
    Command(AnyWindowHandle, CommandId),
}
type Dispatch = async_channel::Sender<ActionRequest>;

struct Desktop {
    settings: Option<WindowHandle<Root>>,
    panel: Option<WindowHandle<Root>>,
    catalog: Arc<Catalog>,
    dispatch: Dispatch,
    active: InFlight,
}

pub(super) fn run(settings: bool, cx: &mut App) {
    let (dispatch, receive) = async_channel::bounded(16);
    let mut desktop = Desktop {
        settings: None,
        panel: None,
        catalog: Arc::new(Catalog::builtins()),
        dispatch,
        active: InFlight::default(),
    };
    cx.spawn(async move |cx| {
        let mut action = if settings {
            ActionRequest::OpenSettings
        } else {
            ActionRequest::OpenPanel
        };
        loop {
            if desktop.perform(action, cx).await.is_err() {
                cx.update(|cx| {
                    let message = cx.global::<Appearance>().language().text(
                        "无法打开窗口，请重试。",
                        "Couldn’t open the window. Try again.",
                    );
                    if let Some(handle) = cx.active_window() {
                        let _ = handle.update(cx, |_, window, cx| {
                            window.push_notification(Notification::error(message), cx);
                        });
                    } else if cx.windows().is_empty() {
                        cx.quit();
                    }
                });
            }
            let Ok(next) = receive.recv().await else {
                break;
            };
            action = next;
        }
    })
    .detach();
}

impl Desktop {
    async fn perform(&mut self, action: ActionRequest, cx: &mut AsyncApp) -> anyhow::Result<()> {
        match action {
            ActionRequest::OpenSettings => self.open_settings(cx).await,
            ActionRequest::OpenPanel => self.open_panel(cx).await,
            ActionRequest::Command(owner, id) => {
                if self.panel.map(Into::into) != Some(owner)
                    || !cx.update(|cx| cx.windows().contains(&owner))
                {
                    return Ok(());
                }
                let source = Source::App;
                if !self
                    .catalog
                    .get(id)
                    .is_some_and(|entry| entry.is_available(source))
                {
                    return Ok(());
                }
                let Some(request) = self.active.begin(id, source) else {
                    return Ok(());
                };
                let result = match id {
                    OPEN_SETTINGS => self.open_settings(cx).await,
                    TOGGLE_THEME => {
                        cx.update(|cx| {
                            let mode = if cx.theme().is_dark() {
                                Mode::Light
                            } else {
                                Mode::Dark
                            };
                            cx.global::<Appearance>().with_mode(mode).install(cx);
                        });
                        Ok(())
                    }
                    QUIT => {
                        cx.update(|cx| cx.quit());
                        Ok(())
                    }
                    _ => Err(anyhow::anyhow!("command unavailable")),
                };
                if self.active.finish(request) && result.is_ok() && id == OPEN_SETTINGS {
                    let _ = owner.update(cx, |_, window, _| window.remove_window());
                }
                result
            }
        }
    }

    async fn open_settings(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if show_existing(self.settings, cx)? {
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
                    let view = cx.new(|cx| Settings::new(Page::Appearance, window, cx));
                    cx.subscribe(&view, move |_, event: &SettingsEvent, cx| match *event {
                        SettingsEvent::Appearance(appearance) => appearance.install(cx),
                        SettingsEvent::OpenPanel => {
                            let _ = dispatch.try_send(ActionRequest::OpenPanel);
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

    async fn open_panel(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if show_existing(self.panel, cx)? {
            return Ok(());
        }
        let source = Foreground::capture();
        let bounds = Monitor::at_cursor()?.position(568, 280, 0.23);
        let catalog = self.catalog.clone();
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
                        Panel::new(catalog, window, cx)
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
                                        window.window_handle(),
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

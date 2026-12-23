//! Hidden creation is the only path to the first visible frame.
use gpui_kit::{base::Root, *};
use lexift_platform::{NativeWindow, Rect, WindowRole};

/// Window content and the native caption must switch languages together.
/// A fixed caption (brand, non-localized probe, or a self-managed window)
/// needs no observer. Never derive the new language from rendered text.
#[derive(Clone, Copy)]
pub(crate) struct Title {
    zh: &'static str,
    en: &'static str,
}

impl Title {
    pub(crate) const fn new(zh: &'static str, en: &'static str) -> Self {
        Self { zh, en }
    }

    fn bind(self, window: &mut Window, cx: &mut Context<Root>) {
        if self.zh == self.en {
            window.set_window_title(self.zh);
            return;
        }
        let initial = cx.global::<lexift_ui::Appearance>().language();
        window.set_window_title(initial.text(self.zh, self.en));
        let current = std::cell::Cell::new(initial);
        let changes = window.observe_global::<lexift_ui::Appearance>(cx, move |window, cx| {
            let next = cx.global::<lexift_ui::Appearance>().language();
            if current.replace(next) != next {
                window.set_window_title(next.text(self.zh, self.en));
            }
        });
        // The observer holds only a WindowHandle and its title pair. Release
        // immediately with the root, even if the language never changes again.
        cx.on_release(move |_, _| drop(changes)).detach();
    }
}

impl From<lexift_ui::Msg> for Title {
    fn from(message: lexift_ui::Msg) -> Self {
        Self::new(
            lexift_ui::Language::SimplifiedChinese.label(message),
            lexift_ui::Language::English.label(message),
        )
    }
}

impl From<&'static str> for Title {
    fn from(value: &'static str) -> Self {
        Self::new(value, value)
    }
}

/// Does not own graphics. Only new renderers consult this session request.
struct PanelGraphics(Option<lexift_rendering::Panel>);
impl Global for PanelGraphics {}

pub(crate) async fn set_rendering(cx: &mut AsyncApp, enabled: bool) -> anyhow::Result<()> {
    rendering(cx, enabled, false).await
}

pub(crate) async fn resume_panel(cx: &mut AsyncApp) -> anyhow::Result<()> {
    rendering(cx, true, true).await
}

async fn rendering(cx: &mut AsyncApp, enabled: bool, panel: bool) -> anyhow::Result<()> {
    let current = cx.update(|cx| cx.graphical_environment().is_some());
    if current && enabled {
        if !panel {
            cx.update(|cx| {
                if let Some(session) = cx.try_global::<PanelGraphics>().and_then(|g| g.0.as_ref()) {
                    session.prefer_standard();
                }
            });
        }
        return Ok(());
    }
    if !enabled {
        if current {
            cx.update(|cx| cx.request_windowing(WindowingRequest::Headless))
                .await?;
            cx.update(|cx| cx.set_global(PanelGraphics(None)));
        }
        return Ok(());
    }
    let (task, ticket) = cx.update(|cx| {
        let attach =
            || cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect()));
        if panel && cfg!(windows) {
            lexift_rendering::transient(attach)
        } else {
            (attach(), None)
        }
    });
    task.await?;
    cx.update(|cx| cx.set_global(PanelGraphics(ticket)));
    Ok(())
}

pub(crate) async fn open<V: Render>(
    cx: &mut AsyncApp,
    role: WindowRole,
    title: impl Into<Title>,
    bounds: Rect,
    base: WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> anyhow::Result<WindowHandle<Root>> {
    let handle = prepare(cx, role, title, bounds, base, build).await?;
    reveal(cx, handle, false)
}

// Use the same one-shot reveal for auxiliary controls created while
// recording. Never present an unprotected first frame on an API failure.
pub(crate) fn reveal(
    cx: &mut AsyncApp,
    handle: WindowHandle<Root>,
    exclude_from_capture: bool,
) -> anyhow::Result<WindowHandle<Root>> {
    handle.update(cx, |_, window, _| {
        let result = show(window, exclude_from_capture);
        if result.is_err() {
            window.remove_window();
        }
        window.refresh();
        result
    })??;
    Ok(handle)
}

pub(crate) fn show(window: &Window, exclude_from_capture: bool) -> std::io::Result<()> {
    let native = NativeWindow::from_window(window)?;
    if exclude_from_capture {
        protect(&native)?;
    }
    native.show()
}

pub(crate) fn protect(native: &NativeWindow<'_>) -> std::io::Result<()> {
    native.set_capture_exclusion(true)?;
    if !native.excluded_from_capture() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

/// Multi-monitor clients must be prepared and rendered as one group before
/// any member can appear. The caller is responsible for rollback and reveal.
pub(crate) async fn prepare<V: Render>(
    cx: &mut AsyncApp,
    role: WindowRole,
    title: impl Into<Title>,
    bounds: Rect,
    base: WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> anyhow::Result<WindowHandle<Root>> {
    if role == WindowRole::Panel {
        resume_panel(cx).await?;
    } else {
        set_rendering(cx, true).await?;
    }
    let auxiliary = !role.taskbar();
    let clear = role == WindowRole::Overlay
        || base.window_background == WindowBackgroundAppearance::Transparent;
    let options = WindowOptions {
        show: false,
        focus: false,
        kind: if auxiliary {
            WindowKind::PopUp
        } else {
            WindowKind::Normal
        },
        titlebar: if auxiliary { None } else { base.titlebar },
        is_resizable: !auxiliary,
        is_minimizable: !auxiliary,
        window_background: if clear {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        },
        app_id: Some("LexiftNext".into()),
        ..base
    };
    let title = title.into();
    let handle = cx
        .update(|cx| {
            cx.open_window(options, move |window, cx| {
                let view = build(window, cx);
                cx.new(|cx| {
                    title.bind(window, cx);
                    let root = Root::new(view, window, cx);
                    // Override the component plugin's opaque root on the drawing surface only.
                    if clear {
                        root.bg(transparent_black())
                    } else {
                        root
                    }
                })
            })
        })
        .await?;
    handle.update(cx, |_, window, cx| {
        let result = (|| {
            let native = NativeWindow::prepare(window, role)?;
            if role == WindowRole::Hint {
                native.set_passthrough(true)?;
            }
            native.place(bounds)?;
            window.bounds_changed(cx);

            Ok::<_, std::io::Error>(())
        })();
        if result.is_err() {
            window.remove_window();
        }
        result
    })??;
    Ok(handle)
}

pub(crate) fn place(window: &mut Window, cx: &mut App, bounds: Rect) -> std::io::Result<()> {
    NativeWindow::from_window(window)?.place(bounds)?;
    window.bounds_changed(cx);
    Ok(())
}

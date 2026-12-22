//! Hidden creation is the only path to the first visible frame.
use gpui_kit::{base::Root, *};
use lexift_platform::{NativeWindow, Rect, WindowRole};

/// The Windows backend owns D3D and vsync for the entire event loop. Switch
/// only when no window is alive. Repeated requests are idempotent.
pub(crate) async fn set_rendering(cx: &mut AsyncApp, enabled: bool) -> anyhow::Result<()> {
    let change = cx.update(|cx| {
        if cx.graphical_environment().is_some() == enabled {
            return None;
        }
        Some(cx.request_windowing(if enabled {
            WindowingRequest::Windowed(GraphicalEnvironment::detect())
        } else {
            WindowingRequest::Headless
        }))
    });
    if let Some(task) = change {
        task.await?;
    }
    Ok(())
}

pub(crate) async fn open<V: Render>(
    cx: &mut AsyncApp,
    role: WindowRole,
    title: &'static str,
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
    title: &'static str,
    bounds: Rect,
    base: WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> anyhow::Result<WindowHandle<Root>> {
    set_rendering(cx, true).await?;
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
    let handle = cx
        .update(|cx| {
            cx.open_window(options, move |window, cx| {
                window.set_window_title(title);
                let view = build(window, cx);
                cx.new(|cx| {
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

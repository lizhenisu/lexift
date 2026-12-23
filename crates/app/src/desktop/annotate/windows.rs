//! Passive first reveal, followed by ordinary focus only on user input.
//! The native HWND never leaves the UI thread.
use super::*;
use lexift_annotation_ui::{DesktopEvent, ToolbarEvent, ViewEvent};

pub(super) fn remove(handle: Handle, cx: &mut AsyncApp) {
    let _ = handle.update(cx, |_, w, _| w.remove_window());
}
pub(super) fn draw(h: Handle, cx: &mut AsyncApp) -> anyhow::Result<()> {
    AnyWindowHandle::from(h).update(cx, |_, w, cx| {
        w.draw(cx).clear(cx);
        w.refresh();
    })?;
    Ok(())
}

fn adjust(size: Size<Pixels>, w: &mut Window, cx: &mut App) -> std::io::Result<()> {
    let native = NativeWindow::from_window(w)?;
    let b = native.bounds()?;
    let monitor = Monitor::at_point(b.x() + b.width() / 2, b.y() + b.height() / 2)?;
    let work = monitor.work_area();
    let limit = monitor.position(
        size.width.as_f32().ceil() as i32,
        size.height.as_f32().ceil() as i32,
        0.,
    );
    let x = b
        .x()
        .clamp(work.x(), work.x() + work.width() - limit.width());
    let y = b
        .y()
        .clamp(work.y(), work.y() + work.height() - limit.height());
    let next = Rect::new(x, y, limit.width(), limit.height());
    if b != next {
        surface::place(w, cx, next)?;
    }
    Ok(())
}
fn width(m: Monitor) -> f32 {
    m.work_area().width() as f32 * 96. / m.dpi() as f32 - 24.
}

pub(super) fn display(m: Monitor) -> (Area, f32) {
    let b = m.bounds();
    (
        Area::new(b.x(), b.y(), b.x() + b.width(), b.y() + b.height()),
        m.dpi() as f32 / 96.,
    )
}

impl Session {
    async fn prepare_tools(
        &mut self,
        target: Monitor,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let id = self.id;
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 标注工具", "Lexift Next · Annotation tools")
        });
        let canvas = self.canvas.clone();
        let bounds = target.position(956, 56, 0.047);
        let handle = surface::prepare(
            cx,
            WindowRole::AnnotationToolbar,
            title,
            bounds,
            WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |w, cx| {
                super::super::windows::sync_appearance(w, cx);
                let tools = cx.new(|cx| {
                    let mut bar = Toolbar::new(canvas, w, cx);
                    bar.enable_desktop_actions(cx);
                    bar.set_max_width(width(target), cx);
                    bar
                });
                tools.read(cx).focus_handle(cx).focus(w, cx);
                let tx = dispatch.clone();
                w.subscribe(&tools, cx, move |_, event: &DesktopAction, w, _| {
                    if matches!(event, DesktopAction::Drag | DesktopAction::RequestFocus) {
                        let _ = NativeWindow::from_window(w).and_then(|n| {
                            n.activate_for_edit()?;
                            if *event == DesktopAction::Drag {
                                n.begin_recording_drag()?;
                            }
                            Ok(())
                        });
                    } else {
                        send(&tx, id, Signal::Capture(*event));
                    }
                })
                .detach();
                let tx = dispatch.clone();
                w.subscribe(
                    &tools,
                    cx,
                    move |_, event: &ToolbarEvent, w, cx| match *event {
                        ToolbarEvent::Action(action) => send(&tx, id, Signal::Tool(action)),
                        ToolbarEvent::Resized(extent) => {
                            #[cfg(all(windows, feature = "recording-images"))]
                            send(&tx, id, Signal::Inspect);
                            if adjust(extent, w, cx).is_err() {
                                send(&tx, id, Signal::Lost)
                            }
                        }
                        ToolbarEvent::MoveBy(_) => {}
                    },
                )
                .detach();
                tools.update(cx, |_, cx| {
                    let mut last = None;
                    cx.observe_window_bounds(w, move |tools, w, cx| {
                        let Ok(n) = NativeWindow::from_window(w) else {
                            return;
                        };
                        let Ok(b) = n.bounds() else {
                            return;
                        };
                        let Ok(m) =
                            Monitor::at_point(b.x() + b.width() / 2, b.y() + b.height() / 2)
                        else {
                            return;
                        };
                        if last != Some(m) {
                            last = Some(m);
                            tools.set_max_width(width(m), cx);
                        }
                    })
                    .detach();
                });
                tools
            },
        )
        .await?;
        self.tools = Some(handle);
        handle.update(cx, |root, w, cx| -> anyhow::Result<()> {
            let tools = root
                .view()
                .clone()
                .downcast::<Toolbar>()
                .map_err(|_| anyhow::anyhow!("annotation toolbar retired"))?;
            let extent = tools.read(cx).preferred_size();
            adjust(extent, w, cx)?;
            Ok(())
        })??;
        draw(handle, cx)
    }

    async fn prepare_display(
        &mut self,
        monitor: Monitor,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let id = self.id;
        let canvas = self.canvas.clone();
        let (area, scale) = display(monitor);
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 屏幕标注", "Lexift Next · Screen annotations")
        });
        let handle = surface::prepare(
            cx,
            WindowRole::Overlay,
            title,
            monitor.bounds(),
            WindowOptions::default(),
            move |w, cx| {
                super::super::windows::sync_appearance(w, cx);
                let layer = cx.new(|cx| DesktopPlane::new(canvas.clone(), area, scale, w, cx));
                let tx = dispatch.clone();
                let document = canvas.clone();
                w.subscribe(&layer, cx, move |_, event: &DesktopEvent, _, cx| {
                    let msg = match *event {
                        DesktopEvent::ReturnToPointer => Signal::Pointer,
                        DesktopEvent::Save => Signal::Tool(ToolAction::Save),
                        DesktopEvent::View(ViewEvent::Ready { revision }) => {
                            let canvas = document.read(cx);
                            if canvas.revision() != revision || !canvas.requires_frame() {
                                return;
                            }
                            Signal::Frame(revision)
                        }
                        DesktopEvent::View(ViewEvent::FrameRequired { revision }) => {
                            Signal::Frame(revision)
                        }
                        DesktopEvent::View(ViewEvent::Failed { revision }) => {
                            Signal::Failed(revision)
                        }
                    };
                    send(&tx, id, msg);
                })
                .detach();
                layer.update(cx, |_, cx| {
                    let tx = dispatch.clone();
                    // Activating a topmost plane can raise it above the tools.
                    // Reassert their z-order without moving keyboard focus.
                    cx.observe_window_activation(w, move |_, w, _| {
                        if w.is_window_active() {
                            send(&tx, id, Signal::Raised);
                        }
                    })
                    .detach();
                    cx.observe_window_bounds(w, move |_, w, _| {
                        let correct = NativeWindow::from_window(w).is_ok_and(|n| {
                            n.bounds().ok() == Some(monitor.bounds())
                                && n.dpi().ok() == Some(monitor.dpi())
                        });
                        if !correct {
                            send(&dispatch, id, Signal::CheckDisplays);
                        }
                    })
                    .detach();
                });
                layer
            },
        )
        .await?;
        let layer = handle
            .update(cx, |root, _, _| {
                root.view().clone().downcast::<DesktopPlane>().ok()
            })?
            .ok_or_else(|| anyhow::anyhow!("annotation layer retired"));
        let layer = match layer {
            Ok(v) => v,
            Err(e) => {
                remove(handle, cx);
                return Err(e);
            }
        };
        self.planes.push((handle, layer));
        handle.update(cx, |_, w, _| {
            NativeWindow::from_window(w)?.set_passthrough(true)
        })??;
        draw(handle, cx)
    }

    pub(super) async fn mount(
        &mut self,
        target: Monitor,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        for monitor in self.displays.clone() {
            self.prepare_display(monitor, dispatch.clone(), cx).await?;
        }
        self.prepare_tools(target, dispatch, cx).await?;
        anyhow::ensure!(
            self.valid(cx) && self.previous == Foreground::capture(),
            "annotation launch target changed"
        );
        self.show(cx)
    }
    pub(super) fn handles(&self) -> impl Iterator<Item = Handle> + '_ {
        self.planes.iter().map(|(h, _)| *h).chain(self.tools)
    }
    pub(super) fn valid(&self, cx: &mut AsyncApp) -> bool {
        self.tools.is_some()
            && self.planes.len() == self.displays.len()
            && Monitor::all().is_ok_and(|now| {
                now.len() == self.displays.len() && self.displays.iter().all(|m| now.contains(m))
            })
            && self.planes.iter().zip(&self.displays).all(|((h, _), m)| {
                h.update(cx, |_, w, _| {
                    NativeWindow::from_window(w).is_ok_and(|n| {
                        n.bounds().ok() == Some(m.bounds()) && n.dpi().ok() == Some(m.dpi())
                    })
                })
                .unwrap_or(false)
            })
    }
    pub(super) fn show(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for h in self.handles() {
            h.update(cx, |_, w, _| {
                let n = NativeWindow::from_window(w)?;
                n.reveal_passive()?;
                n.set_topmost(true)?;
                n.set_capture_exclusion(true)
            })??;
        }
        Ok(())
    }
    pub(super) fn restore_owned(&self, cx: &mut AsyncApp) {
        if let Some(prev) = self.previous {
            for h in self.handles() {
                if h.update(cx, |_, w, _| {
                    NativeWindow::from_window(w)
                        .and_then(|n| prev.restore_if_owned(&n))
                        .unwrap_or(false)
                })
                .unwrap_or(false)
                {
                    break;
                }
            }
        }
    }
    pub(super) fn restack(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for h in self.handles() {
            h.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_topmost(true)
            })??;
        }
        Ok(())
    }
    pub(super) fn plane_input(&self, drawing: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
        for (h, _) in &self.planes {
            h.update(cx, |_, w, _| {
                let n = NativeWindow::from_window(w)?;
                n.set_passthrough(!drawing)?;
                n.set_capture_exclusion(true)
            })??;
        }
        Ok(())
    }
    pub(super) fn input(&self, drawing: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.plane_input(drawing, cx)?;
        if !drawing {
            // Restoring an already topmost source can lift it above every
            // annotation HWND. Restack passively after that handoff.
            self.restore_owned(cx);
            return self.restack(cx);
        }
        if let Some(tools) = self.tools {
            tools.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.set_topmost(true)
            })??;
        }
        Ok(())
    }
    pub(super) fn hide(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.restore_owned(cx);
        for h in self.handles() {
            h.update(cx, |_, w, _| NativeWindow::from_window(w)?.hide_auxiliary())??;
        }
        Ok(())
    }
    pub(super) fn excluded(&self, cx: &mut AsyncApp) -> Option<Vec<isize>> {
        self.handles()
            .map(|h| {
                h.update(cx, |_, w, _| {
                    let n = NativeWindow::from_window(w).ok()?;
                    n.excluded_from_capture().then(|| n.recording_token())
                })
                .ok()
                .flatten()
            })
            .collect()
    }
}

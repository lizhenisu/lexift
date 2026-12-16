use super::*;
use lexift_capture::Frame;
use lexift_platform::freeze;

pub(super) fn region(rect: Rect) -> Region {
    Region::new(
        rect.x(),
        rect.y(),
        rect.x() + rect.width(),
        rect.y() + rect.height(),
    )
}
pub(in crate::desktop) fn native(rect: Region) -> Rect {
    Rect::new(
        rect.left,
        rect.top,
        rect.width() as i32,
        rect.height() as i32,
    )
}
pub(in crate::desktop) fn current(source: &Frozen) -> bool {
    Monitor::all().is_ok_and(|monitors| {
        monitors.len() == source.frames().len()
            && source.frames().iter().all(|frame| {
                monitors.iter().any(|display| {
                    display.bounds() == native(frame.bounds()) && display.dpi() == frame.dpi()
                })
            })
    })
}

pub(super) fn freeze(
    engine: &LocalOcr,
    strategy: Strategy,
    front: Option<Foreground>,
    cancel: &AtomicBool,
) -> Result<Prepared, Failure> {
    let resources = engine.resources().map_err(|error| {
        if error == Error::Busy {
            Failure::Busy
        } else {
            Failure::Resources
        }
    })?;
    if resources.required(strategy).is_some() {
        return Err(Failure::Resources);
    }
    if cancel.load(Ordering::Acquire) || Foreground::capture() != front {
        return Err(Failure::Cancelled);
    }
    let desktop = freeze::desktop().map_err(|_| Failure::Capture)?;
    let mut frames = Vec::with_capacity(desktop.frames().len());
    let mut surfaces = Vec::with_capacity(desktop.frames().len());
    for frame in desktop.frames() {
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        let source = Frame::new(region(frame.bounds()), frame.dpi(), frame.shared_rgba())
            .map_err(|_| Failure::Capture)?;
        let surface = Surface::from_frame(&source).ok_or(Failure::Capture)?;
        frames.push(source);
        surfaces.push(surface);
    }
    let source = Frozen::new(frames).map_err(|_| Failure::Capture)?;
    if !current(&source) {
        return Err(Failure::Capture);
    }
    Ok(Prepared { source, surfaces })
}

pub(super) struct Group {
    pub source: Frozen,
    windows: Vec<(Handle, Rect)>,
    session: Entity<screen::Session>,
    _listener: Subscription,
}
impl Group {
    pub fn lost(&self, cx: &mut AsyncApp) -> bool {
        cx.update(|cx| {
            self.windows
                .iter()
                .any(|(handle, _)| handle.read(cx).is_err())
        })
    }
    pub fn owns_focus(&self, cx: &mut AsyncApp) -> bool {
        self.windows.iter().any(|(handle, _)| {
            handle
                .update(cx, |_, window, _| {
                    NativeWindow::from_window(window).is_ok_and(|n| n.is_foreground())
                })
                .unwrap_or(false)
        })
    }
    pub fn valid(&self, cx: &mut AsyncApp) -> bool {
        self.windows.iter().all(|(handle, bounds)| {
            handle
                .update(cx, |_, window, _| {
                    NativeWindow::from_window(window)
                        .and_then(|native| native.bounds())
                        .ok()
                        == Some(*bounds)
                })
                .unwrap_or(false)
        })
    }
    pub fn close(self, source: Option<Foreground>, cx: &mut AsyncApp) {
        for (handle, _) in self.windows {
            let _ = handle.update(cx, |_, window, _| {
                if let Some(front) = source
                    && let Ok(native) = NativeWindow::from_window(window)
                {
                    let _ = front.restore_if_owned(&native);
                }
                window.remove_window();
            });
        }
    }
    async fn prepare(
        &mut self,
        surfaces: Vec<Surface>,
        workflow: &Workflow,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let origin = workflow.monitor.bounds();
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .label(Msg::OcrRegionWindow)
        });
        surface::set_rendering(cx, true).await?;
        anyhow::ensure!(Foreground::capture() == workflow.source, "stale foreground");
        for surface in surfaces {
            let bounds = native(surface.bounds());
            let model = self.session.clone();
            let primary = origin == bounds;
            let handle = surface::prepare(
                cx,
                WindowRole::Overlay,
                title,
                bounds,
                WindowOptions::default(),
                move |window, cx| {
                    windows::sync_appearance(window, cx);
                    cx.new(|cx| Screen::new(model, surface, primary, window, cx))
                },
            )
            .await?;
            self.windows.push((handle, bounds));
            // Avoid re-entering the typed Root lease while drawing. No surface
            // is revealed until *all* frozen clients have painted a full frame.
            AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                // request_animation_frame requires an active rendering view.
                // The manual draw is complete, so invalidate the window itself.
                window.refresh();
            })?;
            let ready = handle.update(cx, |root, _, cx| {
                root.view()
                    .clone()
                    .downcast::<Screen>()
                    .is_ok_and(|screen| screen.read(cx).presented())
            })?;
            anyhow::ensure!(ready, "frozen frame unavailable");
        }
        anyhow::ensure!(
            self.valid(cx) && current(&self.source) && Foreground::capture() == workflow.source,
            "capture topology changed"
        );
        let active = self
            .windows
            .iter()
            .position(|(_, bounds)| *bounds == origin)
            .ok_or_else(|| anyhow::anyhow!("display removed"))?;
        for (index, (handle, _)) in self.windows.iter().enumerate() {
            if index != active {
                handle.update(cx, |_, window, _| {
                    NativeWindow::from_window(window)?.reveal_passive()
                })??;
            }
        }
        self.windows[active]
            .0
            .update(cx, |_, window, _| NativeWindow::from_window(window)?.show())??;
        self.session.update(cx, |state, _| state.arm());
        Ok(())
    }
}

pub(super) async fn open(
    prepared: Prepared,
    workflow: &Workflow,
    dispatch: Dispatch,
    cx: &mut AsyncApp,
) -> anyhow::Result<Group> {
    let id = workflow.id;
    let session = cx.new(|_| screen::Session::default());
    let listener = cx.update(|cx| {
        cx.subscribe(&session, move |_, event: &screen::Event, cx| {
            let message = ActionRequest::Ocr(Input::Surface(id, *event));
            if let Err(async_channel::TrySendError::Full(_)) = dispatch.try_send(message)
                && !matches!(event, screen::Event::CheckFocus)
            {
                // A terminal event is one-shot. A busy dispatcher must not strand
                // a full-screen capture after Esc.
                let dispatch = dispatch.clone();
                cx.spawn(async move |_| {
                    let _ = dispatch.send(message).await;
                })
                .detach();
            }
        })
    });
    let mut group = Group {
        source: prepared.source,
        windows: Vec::new(),
        session,
        _listener: listener,
    };
    if let Err(error) = group.prepare(prepared.surfaces, workflow, cx).await {
        group.close(workflow.source, cx);
        return Err(error);
    }
    Ok(group)
}

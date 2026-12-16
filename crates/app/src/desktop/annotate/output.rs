//! Dynamic privacy effects have one in-flight request, and wait for the
//! previous image to present before issuing another. Still output uses a
//! separate, immutable snapshot and a fresh desktop.
use super::*;
use lexift_platform::freeze;
use pictures::save::Picker;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{cell::Cell, rc::Rc};

pub(super) struct Reading {
    pub(super) serial: u64,
    pub(super) result: async_channel::Receiver<Option<Frozen>>,
    guard: Guard,
}
pub(super) struct Saving {
    pub(super) serial: u64,
    window: Rc<Cell<Option<Handle>>>,
    guard: Guard,
}
struct Guard {
    stop: Arc<AtomicBool>,
    _task: Task<()>,
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Saving {
    pub(super) fn close(self, cx: &mut AsyncApp) {
        self.guard.stop.store(true, Ordering::Release);
        if let Some(h) = self.window.take() {
            windows::remove(h, cx);
        }
    }
}

fn read_frame(handles: Vec<isize>, cancelled: &AtomicBool) -> Option<Frozen> {
    if cancelled.load(Ordering::Acquire) || handles.is_empty() {
        return None;
    }
    let run = || {
        lexift_platform::flush_compositor().ok()?;
        if cancelled.load(Ordering::Acquire) {
            return None;
        }
        let frame = lexift_desktop_capture::Scene::from_desktop(freeze::desktop().ok()?)
            .frozen()
            .ok()?;
        (ocr::overlay::current(&frame) && !cancelled.load(Ordering::Acquire)).then_some(frame)
    };
    #[cfg(all(windows, feature = "native-tests"))]
    return freeze::with_refresh_windows(handles, run);
    #[cfg(not(all(windows, feature = "native-tests")))]
    run()
}

impl Session {
    pub(super) fn schedule(
        &mut self,
        revision: u64,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.reading.is_some() || self.paused.is_some() || self.saving.is_some() || self.failed {
            return Ok(());
        }
        let initial = cx.update(|cx| {
            let c = self.canvas.read(cx);
            if c.revision() != revision || !c.requires_frame() {
                return None;
            }
            let first = c.source().is_none();
            (first
                || self
                    .planes
                    .iter()
                    .all(|(_, p)| p.read(cx).revision(cx) == Some(revision)))
            .then_some(first)
        });
        let Some(first) = initial else {
            return Ok(());
        };
        let handles = self
            .excluded(cx)
            .ok_or_else(|| anyhow::anyhow!("drawing surface not excluded"))?;
        let (send, result) = async_channel::bounded(1);
        let id = self.id;
        let serial = self.next();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let task = cx.spawn(async move |cx| {
            if !first {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
            }
            let frame = cx
                .background_spawn(async move { read_frame(handles, &cancel) })
                .await;
            if send.try_send(frame).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Annotation(Input(
                        id,
                        Signal::Sampled(serial),
                    )))
                    .await;
            }
        });
        self.reading = Some(Reading {
            serial,
            result,
            guard: Guard { stop, _task: task },
        });
        Ok(())
    }
    pub(super) fn stop_effects(&mut self, cx: &mut AsyncApp) {
        if let Some(request) = self.reading.take() {
            request.guard.stop.store(true, Ordering::Release);
        }
        self.canvas.update(cx, |c, cx| {
            if c.source().is_some() {
                c.replace_source(None, cx);
            }
        });
    }

    fn snapshot(&self, cx: &AsyncApp) -> Option<lexift_annotation::Session> {
        cx.update(|cx| {
            let doc = self.canvas.read(cx);
            if doc.text_editing() {
                self.planes
                    .iter()
                    .find_map(|(_, p)| p.read(cx).draft_snapshot(cx))
            } else {
                Some(doc.snapshot())
            }
        })
    }

    pub(super) fn save(
        &mut self,
        profile: &Profile,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.saving.is_some() || self.paused.is_some() {
            return Ok(());
        }
        let session = self
            .snapshot(cx)
            .ok_or_else(|| anyhow::anyhow!("text not ready"))?;
        let h = self
            .tools
            .ok_or_else(|| anyhow::anyhow!("toolbar retired"))?;
        let b = h.update(cx, |_, w, _| NativeWindow::from_window(w)?.bounds())??;
        let screen = Monitor::at_point(b.x() + b.width() / 2, b.y() + b.height() / 2)?;
        anyhow::ensure!(
            self.displays.contains(&screen) && self.valid(cx),
            "display changed"
        );
        let area = windows::display(screen).0;
        let handles = self
            .excluded(cx)
            .ok_or_else(|| anyhow::anyhow!("drawing surface not excluded"))?;
        let id = self.id;
        let serial = self.next();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let picker = Picker::new(profile).restore_focus(Foreground::capture());
        let window = picker.dialog();
        let task = cx.spawn(async move |cx| {
            let guard = cancel.clone();
            let image = cx
                .background_spawn(async move {
                    let frame = read_frame(handles, &guard)?;
                    let image = lexift_annotation::render(&session, &frame, area, &guard);
                    lexift_annotation::clear_render_cache();
                    image.ok()
                })
                .await;
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let message = if let Some(image) = image {
                match picker.run(Arc::new(image), None, cancel, cx).await {
                    Ok(_) => Some(Msg::SaveSucceeded),
                    Err(lexift_picture::Error::Cancelled) => None,
                    Err(_) => Some(Msg::SaveFailed),
                }
            } else {
                Some(Msg::CaptureFailed)
            };
            let _ = dispatch
                .send(ActionRequest::Annotation(Input(
                    id,
                    Signal::Saved(serial, message),
                )))
                .await;
        });
        self.saving = Some(Saving {
            serial,
            window,
            guard: Guard { stop, _task: task },
        });
        Ok(())
    }
}

/// Replace the source pixels only after every display succeeds. Metadata,
/// current selection candidates and pointer identity stay with the fresh scene.
pub(in crate::desktop) fn flatten(
    scene: &mut lexift_desktop_capture::Scene,
    marks: Option<&lexift_annotation::Session>,
    cancelled: &AtomicBool,
) -> Option<()> {
    let Some(marks) = marks.filter(|s| s.has_content()) else {
        return Some(());
    };
    let raw = scene.frozen().ok()?;
    if raw.layout().len() != marks.displays.len()
        || !raw
            .frames()
            .iter()
            .all(|f| marks.displays.contains(&f.bounds()))
    {
        return None;
    }
    let next = raw
        .frames()
        .iter()
        .map(|frame| {
            let area = frame.bounds();
            let image = lexift_annotation::render(marks, &raw, area, cancelled).ok()?;
            if image.bounds != area {
                return None;
            }
            freeze::Frame::with_dpi(ocr::overlay::native(area), frame.dpi(), image.pixels).ok()
        })
        .collect::<Option<Vec<_>>>();
    lexift_annotation::clear_render_cache();
    scene.desktop = freeze::Desktop::from_frames(next?).ok()?;
    Some(())
}

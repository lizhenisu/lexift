//! Full-desktop refresh and chronological browsing. The live source is held
//! separately from historical pixels and is never replaced by a replay.
use super::*;
use display::Geometry;
use lexift_history::captures::{Capture, SelectionId, Step};
use lexift_studio_ui::{FrameUpdate, Scene};

#[cfg(test)]
mod tests;

type Recall = Option<(SelectionId, Capture)>;
enum Plan {
    Refresh,
    Replay(Recall),
}

pub(super) struct Switch {
    serial: u64,
    visible: bool,
    pub(super) exposed: bool,
    repeat: Option<u64>,
    owner: Option<Foreground>,
    stop: Arc<AtomicBool>,
    done: async_channel::Receiver<Option<PreparedFrame>>,
    _task: Task<()>,
}
impl Drop for Switch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}
struct PreparedFrame {
    prepared: Prepared,
    plan: Plan,
}

impl PreparedFrame {
    fn run(
        plan: Plan,
        live: Arc<capture::Scene>,
        stop: &AtomicBool,
        marks: Option<Arc<lexift_annotation::Session>>,
    ) -> Option<Self> {
        if matches!(plan, Plan::Refresh) {
            lexift_platform::flush_compositor().ok()?;
            let prepared = Prepared::desktop(stop, marks)?;
            return Some(Self { prepared, plan });
        }
        let current = live.frozen().ok()?;
        // The same layout may be enumerated in another order or have new
        // scaling. The source is immutable, presentation uses today's DPI.
        let frozen = if let Plan::Replay(Some((_, prior))) = &plan {
            let frames = current
                .frames()
                .iter()
                .map(|target| {
                    let old = prior
                        .source()
                        .frames()
                        .iter()
                        .find(|f| f.bounds() == target.bounds())?;
                    lexift_capture::Frame::new(target.bounds(), target.dpi(), old.shared_rgba())
                        .ok()
                })
                .collect::<Option<Vec<_>>>()?;
            Frozen::new(frames).ok()?
        } else {
            current
        };
        let mut surfaces = Vec::new();
        for frame in frozen.frames() {
            if stop.load(Ordering::Acquire) {
                return None;
            }
            surfaces.push(Surface::from_frame(frame)?);
        }
        Some(Self {
            prepared: Prepared {
                scene: live,
                desktop: None,
                frozen,
                surfaces,
            },
            plan,
        })
    }
}

fn draw(h: Handle, cx: &mut AsyncApp) -> bool {
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .is_ok()
}

impl Group {
    fn exclude(&self, exclude: bool, cx: &mut AsyncApp) -> Option<Vec<isize>> {
        let mut handles = Vec::with_capacity(self.windows.len());
        for (h, _) in &self.windows {
            if let Ok(Some(raw)) = h.update(cx, |_, w, _| {
                let native = NativeWindow::from_window(w).ok()?;
                native.set_capture_exclusion(exclude).ok()?;
                (!exclude || native.excluded_from_capture()).then(|| native.recording_token())
            }) {
                handles.push(raw)
            }
        }
        (handles.len() == self.windows.len() && !handles.is_empty()).then_some(handles)
    }
    fn pressing(&self, cx: &mut AsyncApp) -> bool {
        self.windows.iter().any(|(h, _)| {
            h.update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.holding_primary())
            })
            .unwrap_or(false)
        })
    }
    fn swap_frames(&mut self, frame: PreparedFrame, id: u64, cx: &mut AsyncApp) -> bool {
        let Prepared {
            frozen,
            scene,
            desktop,
            surfaces,
        } = frame.prepared;
        if !self.valid(cx)
            || !ocr::overlay::current(&frozen)
            || surfaces.len() != self.windows.len()
        {
            return false;
        }
        let mut views = Vec::new();
        for ((h, rect), surface) in self.windows.iter().zip(&surfaces) {
            if *rect != ocr::overlay::native(surface.bounds()) {
                return false;
            }
            let Ok(Some(view)) =
                h.update(cx, |r, _, _| r.view().clone().downcast::<Viewport>().ok())
            else {
                return false;
            };
            views.push((*h, view));
        }
        let mut old = Vec::with_capacity(views.len());
        let mut complete = true;
        for ((h, v), next) in views.iter().zip(surfaces) {
            let previous = v.update(cx, |v, cx| v.swap_surface(next, cx));
            old.push(previous);
            if !draw(*h, cx) || !cx.update(|cx| v.read(cx).painted()) {
                complete = false;
                break;
            }
        }
        let last = match &frame.plan {
            Plan::Replay(s) => s.clone(),
            Plan::Refresh => None,
        };
        let origin = last.as_ref().map(|(_, c)| c);
        let update = match &frame.plan {
            Plan::Refresh => FrameUpdate::Refresh,
            Plan::Replay(None) => FrameUpdate::Live,
            Plan::Replay(Some((_, item))) => {
                let region = item.region();
                FrameUpdate::Recall {
                    bounds: region.bounds,
                    mode: region.mode,
                    mask: region.mask.clone(),
                    show_cursor: item.include_cursor(),
                }
            }
        };
        let point = Invocation::capture()
            .cursor()
            .map(|(x, y)| Physical { x, y })
            .unwrap_or_else(|| cx.update(|cx| self.board.read(cx).pointer()));
        let state = Scene {
            id,
            frozen,
            point,
            windows: origin.map_or_else(|| scene.windows.clone(), |c| c.windows().to_vec()),
            layers: origin.map_or_else(
                || scene.layers.clone().unwrap_or_default(),
                |c| c.layers().to_vec(),
            ),
            cursor: match origin {
                Some(c) => c.cursor().cloned(),
                None => scene.cursor.clone(),
            },
            elements: origin
                .is_none()
                .then(|| Arc::new(Geometry(scene.clone())) as Arc<dyn lexift_studio_ui::Elements>),
            sample: cx.update(|cx| self.board.read(cx).sample_options()),
        };
        if !complete || !self.board.update(cx, |b, cx| b.reframe(state, update, cx)) {
            for ((h, v), prior) in views.iter().zip(old) {
                v.update(cx, |v, cx| v.swap_surface(prior, cx).retire(cx));
                draw(*h, cx);
            }
            return false;
        }
        self.recalled = last;
        self.scene = scene;
        if matches!(frame.plan, Plan::Replay(_)) {
            self.region = None;
        } else {
            // Never replace the suspended live desktop with historical data.
            self.desktop = desktop;
        }
        for ((h, v), previous) in views.iter().zip(old) {
            v.update(cx, |v, cx| {
                v.sync_pointer(cx);
                previous.retire(cx)
            });
            draw(*h, cx);
        }
        true
    }
}

impl Desktop {
    pub(super) async fn switch_studio(
        &mut self,
        action: Action,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.studio.switching.is_some() || self.studio.write.is_some() {
            return Ok(());
        }
        let marks = self.desktop_marks();
        let serial = self.studio.next();
        let Some(group) = self.studio.live.as_mut() else {
            return Ok(());
        };
        let board = group.board.clone();
        if group.suspended || !cx.update(|cx| board.read(cx).can_change_frame(cx)) {
            return Ok(());
        }
        let repeat = if let Action::RepeatRefresh(token) = action {
            if !group.pressing(cx) || !cx.update(|cx| board.read(cx).held_refresh() == Some(token))
            {
                board.update(cx, |b, _| b.stop_refresh());
                return Ok(());
            }
            Some(token)
        } else {
            None
        };
        let plan = match action {
            Action::Refresh | Action::RepeatRefresh(_) if group.recalled.is_none() => Plan::Refresh,
            Action::Frame { newer } => {
                let layout = cx.update(|cx| board.read(cx).selection().frozen().layout());
                let cursor = group.recalled.as_ref().map(|(id, _)| *id);
                match self.studio.regions.frame(cursor, newer, &layout) {
                    Step::Frame(id, c) => Plan::Replay(Some((id, c.clone()))),
                    Step::Live => Plan::Replay(None),
                    Step::Boundary => {
                        board.update(cx, |b, cx| {
                            b.note(
                                "没有更多可用画面",
                                "No more frames for this display layout",
                                cx,
                            )
                        });
                        return Ok(());
                    }
                }
            }
            _ => return Ok(()),
        };
        let Some(permit) = context::Permit::acquire(&FREEZING, 1) else {
            board.update(cx, |b, cx| {
                b.note("上次刷新正在结束", "Finishing the previous refresh", cx)
            });
            return Ok(());
        };
        let id = group.id;
        if !group.owns_focus(cx) || !group.valid(cx) {
            self.end_studio(cx);
            return Ok(());
        }
        let refreshing = matches!(plan, Plan::Refresh);
        let windows = if refreshing {
            group.exclude(true, cx)
        } else {
            None
        };
        let visible = windows.is_some();
        if refreshing && !visible {
            group.exclude(false, cx);
            board.update(cx, |b, _| b.stop_refresh());
            if !group.hide(cx) {
                self.end_studio(cx);
                return self.receipt(Msg::CaptureFailed, cx).await;
            }
        }
        let scene = group.scene.clone();
        board.update(cx, |b, cx| b.pause(cx));
        let owner = Foreground::capture();
        let exposed = refreshing && self.studio.pins_hidden;
        if exposed && self.expose_pins_for_refresh(cx).is_err() {
            if let Some(group) = &mut self.studio.live {
                group.exclude(false, cx);
                if !group.resume(cx) {
                    self.end_studio(cx);
                    return Ok(());
                }
                board.update(cx, |b, cx| {
                    b.stop_refresh();
                    b.arm(cx);
                    b.note(
                        "未能刷新，已保留原画面",
                        "Could not refresh. Original kept.",
                        cx,
                    );
                });
            }
            return Ok(());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let (tx, done) = async_channel::bounded(1);
        let dispatch = self.dispatch.clone();
        let task = cx.spawn(async move |cx| {
            let res = cx
                .background_spawn(async move {
                    let _permit = permit;
                    #[cfg(all(windows, feature = "native-tests"))]
                    return lexift_platform::freeze::with_refresh_windows(
                        windows.unwrap_or_default(),
                        || PreparedFrame::run(plan, scene, &cancel, marks),
                    );
                    #[cfg(not(all(windows, feature = "native-tests")))]
                    PreparedFrame::run(plan, scene, &cancel, marks)
                })
                .await;
            if tx.try_send(res).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Studio(Input::Switched(id, serial)))
                    .await;
            }
        });
        self.studio.switching = Some(Switch {
            serial,
            visible,
            exposed,
            repeat,
            owner,
            stop,
            done,
            _task: task,
        });
        Ok(())
    }

    pub(super) async fn studio_switched(
        &mut self,
        id: u64,
        serial: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self
            .studio
            .switching
            .as_ref()
            .is_none_or(|j| j.serial != serial)
        {
            return Ok(());
        }
        let Some(job) = self.studio.switching.take() else {
            return Ok(());
        };
        if job.exposed && self.retire_pins_after_refresh(cx).is_err() {
            self.end_studio(cx);
            return self.receipt(Msg::CaptureFailed, cx).await;
        }
        let Some(g) = self.studio.live.as_mut().filter(|g| g.id == id) else {
            return Ok(());
        };
        if job.visible {
            g.exclude(false, cx);
        }
        if job.owner != Foreground::capture() || (!job.visible && !g.suspended && !g.hide(cx)) {
            self.end_studio(cx);
            return Ok(());
        }
        let owner = Foreground::capture();
        let held = job.visible && g.pressing(cx);
        let released = job.repeat.is_some_and(|token| {
            !held || cx.update(|cx| g.board.read(cx).held_refresh() != Some(token))
        });
        let success = released
            || job
                .done
                .try_recv()
                .ok()
                .flatten()
                .is_some_and(|frame| g.swap_frames(frame, serial, cx));
        if owner != Foreground::capture() || !g.resume(cx) {
            self.end_studio(cx);
            return self.receipt(Msg::CaptureChanged, cx).await;
        }
        g.board.update(cx, |b, cx| {
            b.arm(cx);
            if success && !released && held && b.held_refresh().is_some() {
                b.schedule_refresh(cx);
            } else {
                b.stop_refresh()
            }
            if !success {
                b.note(
                    "未能切换，已保留原画面",
                    "Could not switch frames. Original kept.",
                    cx,
                );
            }
        });
        Ok(())
    }
}

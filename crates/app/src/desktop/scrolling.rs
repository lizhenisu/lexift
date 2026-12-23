//! The originating screenshot stays recoverable until the first fresh,
//! validated viewport arrives. Only a disposable worker owns the stitcher.
mod display;
mod guard;
mod output;
#[cfg(all(windows, feature = "recording-images"))]
mod proof;
mod worker;

use super::*;
use lexift_capture::{
    Rect as Region, WindowToken,
    long_capture::{Axis, auto_scroll::Mode},
};
use lexift_platform::Monitor;
use lexift_studio_ui::scroll::{self as ui, Action, Notice, Phase, State};
use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Instant,
};

// Only disposable, explicitly armed input probes receive an empty category
// marker. No input data, external window metadata or error text is persisted.
#[cfg(all(windows, feature = "native-tests"))]
fn mark_loss(root: &std::path::Path, loss: worker::SampleLoss) {
    use std::{fs::OpenOptions, os::windows::fs::MetadataExt, path::Path};
    let Some(id) = root.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let Some(repo) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2) else {
        return;
    };
    if id.len() != 32
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || root != repo.join("target/m3/profiles").join(id)
        || !root.ancestors().take(4).all(|dir| {
            dir.symlink_metadata()
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
        })
        || !root
            .join("scroll-loss-probe")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == 0 && m.file_attributes() & 0x400 == 0)
    {
        return;
    }
    let _ = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(loss.marker()));
}

#[derive(Default)]
pub(super) struct Hub {
    serial: u64,
    session: Option<Session>,
}
impl Hub {
    pub(super) fn active(&self) -> bool {
        self.session.is_some()
    }
    pub(super) fn recognizing(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.job.as_ref().is_some_and(|job| job.reading))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Input {
    View(u64, Action, Option<u32>),
    Frame(u64),
    SourceReturned(u64),
    Preview(u64, u64),
    Delivered(u64, u64),
}
struct Session {
    id: u64,
    bounds: Region,
    source: Option<WindowToken>,
    controls: State,
    windows: display::Windows,
    worker: worker::Link,
    accepted: bool,
    serial: u64,
    plan: Option<output::Plan>,
    job: Option<output::Job>,
    #[cfg(all(windows, feature = "recording-images"))]
    proof: proof::Scenes,
}

impl Session {
    fn busy(&self) -> bool {
        self.plan.is_some() || self.job.is_some()
    }
    fn sync(&self, cx: &mut AsyncApp) {
        let mut state = self.controls;
        if self.busy() {
            state.phase = Phase::Busy;
            state.notice = Notice::Normal;
        }
        self.windows.update(state, cx);
    }
    fn command(&mut self, action: Action, cx: &mut AsyncApp) {
        if !self.worker.send(action, self.bounds, self.source) {
            self.plan = None;
            self.controls.notice = Notice::Failed;
        }
        self.sync(cx);
    }
    fn receive(&mut self, packet: &mut worker::Packet, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let state = &packet.state;
        self.controls.axis = state.axis;
        self.controls.phase = state.phase;
        self.controls.automatic = state.automatic;
        self.controls.dimensions = state.dimensions;
        self.controls.locked = state.locked;
        self.controls.can_trim = state.can_trim;
        self.controls.notice = state.notice;
        if packet.failed {
            self.plan = None;
            self.controls.notice = Notice::Failed;
        }
        if self.controls.phase == Phase::Waiting {
            self.windows.clear(cx);
        } else if let Some(frame) = packet.preview.take() {
            self.windows.paint(self.bounds, frame, cx)?;
        }
        self.sync(cx);
        Ok(())
    }
}

impl Desktop {
    pub(super) async fn begin_scrolling(
        &mut self,
        bounds: Region,
        source: Option<WindowToken>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.scrolling.active() && bounds.valid(),
            "invalid scroll request"
        );
        let id = self
            .scrolling
            .serial
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("session limit"))?;
        self.scrolling.serial = id;
        let prefs = &self.profile.capture;
        let state = State {
            entry: prefs.entry,
            axis: prefs.entry.initial_axis(),
            locked: false,
            phase: Phase::Waiting,
            automatic: Mode::Manual,
            dimensions: [bounds.width(), bounds.height()],
            can_trim: [false; 2],
            auto_trim: prefs.auto_trim,
            shortcuts: prefs.shortcuts,
            confirm_clear: prefs.confirm_clear_long,
            notice: Notice::Normal,
        };
        #[cfg(feature = "native-tests")]
        let reject_exclusion = pictures::inject_fault(
            pictures::save::destination::Scope::new(&self.profile),
            "exclude",
            cx,
        )
        .await;
        let mut windows = display::Windows::open(
            bounds,
            state,
            guard::Gate::new(id, prefs.pin_copy, self.dispatch.clone()),
            #[cfg(feature = "native-tests")]
            reject_exclusion,
            cx,
        )
        .await?;
        if let Some(token) = source {
            windows.observe_source(token, id, self.dispatch.clone(), cx);
        }
        let worker = worker::spawn(id, &windows, state, self.dispatch.clone(), cx);
        let mut session = Session {
            id,
            bounds,
            source,
            controls: state,
            windows,
            worker,
            accepted: false,
            serial: 0,
            plan: None,
            job: None,
            #[cfg(all(windows, feature = "recording-images"))]
            proof: proof::Scenes::default(),
        };
        if !state.entry.waits_for_start() {
            session.command(Action::Start { automatic: false }, cx);
        }
        #[cfg(all(windows, feature = "recording-images"))]
        session.prove(&self.profile, cx);
        self.scrolling.session = Some(session);
        Ok(())
    }

    pub(super) fn end_scrolling(&mut self, cx: &mut AsyncApp) {
        if let Some(mut session) = self.scrolling.session.take() {
            drop(session.worker);
            if let Some(job) = session.job.take() {
                let reading = job.reading;
                job.close(cx);
                if reading {
                    self.refresh_capture_status(cx);
                    self.ocr.schedule(&self.dispatch, cx);
                }
            }
            session.windows.close(cx);
        }
    }

    fn leave_scroll(&mut self, cx: &mut AsyncApp) {
        let accepted = self.scrolling.session.as_ref().is_some_and(|s| s.accepted);
        self.end_scrolling(cx);
        if accepted {
            self.end_studio(cx);
        } else {
            self.scroll_back(cx);
        }
    }
    pub(super) fn scroll_closed(&mut self, cx: &mut AsyncApp) {
        if self
            .scrolling
            .session
            .as_ref()
            .is_some_and(|s| s.windows.lost(cx))
        {
            self.leave_scroll(cx);
        }
    }
    pub(super) async fn scroll_input(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let id = match input {
            Input::View(id, _, _)
            | Input::Frame(id)
            | Input::SourceReturned(id)
            | Input::Preview(id, _)
            | Input::Delivered(id, _) => id,
        };
        let Some(s) = self.scrolling.session.as_mut().filter(|s| s.id == id) else {
            return Ok(());
        };
        // A queued frame or completion can get here before the terminal
        // dispatch. The signal from the originating toolbar is authoritative.
        if s.windows.gate.exiting() {
            self.leave_scroll(cx);
            return Ok(());
        }
        if !s.windows.gate.accepts() && !matches!(input, Input::Preview(..) | Input::Delivered(..))
        {
            return Ok(());
        }
        match input {
            Input::View(_, Action::Exit, _) => self.leave_scroll(cx),
            Input::SourceReturned(_) => {
                if !s.busy() && s.windows.source_returned() {
                    s.windows.reassert(cx);
                    #[cfg(all(windows, feature = "recording-images"))]
                    if s.controls.phase == Phase::Paused && s.controls.notice == Notice::Lost {
                        s.prove(&self.profile, cx);
                    }
                }
            }
            Input::View(_, Action::LostFocus, _) => {
                if !s.busy() && !s.windows.hidden() {
                    s.windows.reassert(cx);
                }
            }
            Input::Preview(_, request) => {
                if s.job.as_ref().is_some_and(|job| job.opened(request)) {
                    s.worker.retire();
                    s.windows.close(cx);
                }
            }
            Input::Delivered(_, request) => return self.deliver_scroll(request, cx).await,
            Input::Frame(_) => {
                let Ok(mut packet) = s.worker.packets.try_recv() else {
                    return Ok(());
                };
                if (packet.failed && !s.accepted) || s.receive(&mut packet, cx).is_err() {
                    self.leave_scroll(cx);
                    notify(cx, Msg::CaptureChanged);
                    return Ok(());
                }
                let ready = packet.first && !s.accepted;
                s.accepted |= ready;
                #[cfg(all(windows, feature = "native-tests"))]
                let loss = packet.loss;
                #[cfg(all(windows, feature = "recording-images"))]
                s.prove(&self.profile, cx);
                if ready {
                    self.scroll_ready(cx);
                }
                self.start_scroll_output(packet, cx);
                #[cfg(all(windows, feature = "native-tests"))]
                if let Some(loss) = loss
                    && self.profile.test_selection
                    && let Some(root) = self.profile.evidence.clone()
                {
                    cx.background_spawn(async move { mark_loss(&root, loss) })
                        .await;
                }
            }
            Input::View(_, action, version) => {
                if s.busy() || !s.controls.permits(action) || !s.windows.active(cx) {
                    return Ok(());
                }
                match action {
                    Action::ShiftBar { .. } | Action::Move { commit: false, .. } => return Ok(()),
                    Action::Move {
                        dx,
                        dy,
                        commit: true,
                    } => {
                        let moved = s.bounds.offset(lexift_capture::Point { x: dx, y: dy });
                        if s.windows.covered(moved) {
                            if s.bounds != moved {
                                s.source = None;
                                s.windows.forget_source();
                            }
                            s.bounds = moved;
                            s.controls.notice = Notice::Normal;
                        } else {
                            s.controls.notice = Notice::Moved;
                        }
                        s.sync(cx);
                        return Ok(());
                    }
                    Action::AutoTrim(_) | Action::Clear { remember: true } => {
                        let mut prefs = self.profile.capture.clone();
                        if let Action::AutoTrim(enabled) = action {
                            prefs.auto_trim = enabled;
                        } else {
                            prefs.confirm_clear_long = false;
                        }
                        if self.profile.save_capture(prefs, cx).await.is_err() {
                            s.controls.notice = Notice::Preferences;
                            s.sync(cx);
                            return Ok(());
                        }
                        s.controls.auto_trim = self.profile.capture.auto_trim;
                        s.controls.confirm_clear = self.profile.capture.confirm_clear_long;
                        s.command(action, cx);
                        self.capture_saved(None, cx);
                        return Ok(());
                    }
                    Action::Directory | Action::Finish(_) => {
                        return self.plan_scroll(action, version, cx);
                    }
                    _ => {}
                }
                s.command(action, cx);
            }
        }
        Ok(())
    }
}

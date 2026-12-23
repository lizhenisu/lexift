//! A single live desktop document owns its toolbar, per-display viewports,
//! effect source and still-output request. Static captures keep their own editor.
mod output;
mod picture;
use picture::Pause;
#[cfg(all(windows, feature = "recording-images"))]
mod proof;
mod windows;
pub(super) use output::flatten;

use super::*;
use lexift_annotation_ui::{
    Action as ToolAction, Canvas, CanvasEvent, DesktopAction, DesktopPlane, Host, Tool, Toolbar,
};
use lexift_capture::{Frozen, Rect as Area};
use lexift_platform::{Monitor, NativeWindow, Rect, WindowRole};

type Handle = WindowHandle<Root>;
type Marks = Arc<lexift_annotation::Session>;

#[derive(Clone, Copy)]
pub(super) struct Input(u64, Signal);
#[derive(Clone, Copy)]
enum Signal {
    Capture(DesktopAction),
    Tool(ToolAction),
    InputMode,
    Raised,
    #[cfg(all(windows, feature = "recording-images"))]
    Inspect,
    Pointer,
    ReleaseFrame,
    Frame(u64),
    Sampled(u64),
    Failed(u64),
    Saved(u64, Option<Msg>),
    Lost,
    CheckDisplays,
}
fn send(tx: &Dispatch, id: u64, event: Signal) {
    let request = ActionRequest::Annotation(Input(id, event));
    let kind = match event {
        Signal::Tool(ToolAction::Close) | Signal::Lost => Transition::InkClose,
        Signal::InputMode | Signal::Pointer => Transition::InkMode,
        Signal::Raised => Transition::InkRaise,
        Signal::CheckDisplays => Transition::InkLayout,
        Signal::Failed(_) => Transition::InkFault,
        Signal::Frame(_) => Transition::InkFrame,
        Signal::ReleaseFrame => Transition::InkRelease,
        _ => {
            let _ = tx.try_send(request);
            return;
        }
    };
    tx.post(kind, request);
}

#[derive(Default)]
pub(super) struct Hub {
    serial: u64,
    session: Option<Session>,
}

struct Session {
    id: u64,
    serial: u64,
    previous: Option<Foreground>,
    displays: Vec<Monitor>,
    canvas: Entity<Canvas>,
    tools: Option<Handle>,
    planes: Vec<(Handle, Entity<DesktopPlane>)>,
    paused: Option<Pause>,
    reading: Option<output::Reading>,
    saving: Option<output::Saving>,
    failed: bool,
    _listener: Subscription,
    #[cfg(all(windows, feature = "recording-images"))]
    proof: proof::Scenes,
}

impl Session {
    fn next(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
    fn create(
        id: u64,
        previous: Option<Foreground>,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Self> {
        let displays = Monitor::all()?;
        anyhow::ensure!(
            !displays.is_empty() && displays.len() <= 64,
            "invalid display set"
        );
        let layout = displays.iter().copied().map(windows::display).collect();
        let canvas = cx.new(|cx| Canvas::new(layout, Host::Desktop, cx));
        let mut sampling = false;
        let listener = cx.update(|cx| {
            cx.subscribe(&canvas, move |view, e: &CanvasEvent, cx| {
                if matches!(e, CanvasEvent::ToolChanged(_)) {
                    send(&dispatch, id, Signal::InputMode);
                }
                let needs_source = view.read(cx).requires_frame();
                if sampling && !needs_source {
                    send(&dispatch, id, Signal::ReleaseFrame);
                }
                sampling = needs_source;
            })
        });
        Ok(Self {
            id,
            serial: 0,
            previous,
            displays,
            canvas,
            tools: None,
            planes: Vec::new(),
            paused: None,
            reading: None,
            saving: None,
            failed: false,
            _listener: listener,
            #[cfg(all(windows, feature = "recording-images"))]
            proof: proof::Scenes::default(),
        })
    }
    fn close(mut self, cx: &mut AsyncApp) {
        self.reading = None;
        if let Some(save) = self.saving.take() {
            save.close(cx);
        }
        self.restore_owned(cx);
        for h in self.handles() {
            windows::remove(h, cx);
        }
    }
    fn settle(&self, cx: &mut AsyncApp) -> bool {
        if self.saving.is_some() || cx.update(|cx| self.canvas.read(cx).dragging()) {
            return false;
        }
        let Some(h) = self.tools else {
            return false;
        };
        if !h
            .update(cx, |root, w, cx| {
                root.view()
                    .clone()
                    .downcast::<Toolbar>()
                    .is_ok_and(|bar| bar.update(cx, |v, cx| v.commit_for_recording(w, cx)))
            })
            .unwrap_or(false)
        {
            return false;
        }
        for (_, plane) in &self.planes {
            if cx.update(|cx| self.canvas.read(cx).text_editing()) {
                plane.update(cx, |v, cx| v.commit_input(cx));
            }
        }
        self.canvas.update(cx, |doc, cx| {
            doc.finish_polyline(cx);
            !doc.editor().has_draft()
        })
    }
    fn pause(
        &mut self,
        cx: &mut AsyncApp,
        suspend: impl FnOnce(&Canvas) -> Pause,
    ) -> anyhow::Result<()> {
        if self.paused.is_some() {
            return Ok(());
        }
        anyhow::ensure!(
            self.valid(cx) && self.settle(cx),
            "finish the current edit first"
        );
        let document = self.canvas.update(cx, |c, cx| {
            let owner = suspend(c);
            c.set_tool(Tool::Select, cx);
            owner
        });
        self.paused = Some(document);
        self.stop_effects(cx);
        for (_, plane) in &self.planes {
            plane.update(cx, |p, cx| p.pause(cx));
        }
        self.hide(cx)
    }
    fn resume(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if self.paused.take().is_none() {
            return Ok(());
        }
        anyhow::ensure!(self.valid(cx), "annotation display retired");
        self.failed = false;
        self.input(false, cx)?;
        for (h, plane) in &self.planes {
            plane.update(cx, |p, cx| p.resume(cx));
            windows::draw(*h, cx)?;
        }
        self.show(cx)
    }
    fn source_received(&mut self, serial: u64, cx: &mut AsyncApp) -> bool {
        if self.reading.as_ref().is_none_or(|q| q.serial != serial) {
            return true;
        }
        let frame = self
            .reading
            .take()
            .and_then(|q| q.result.try_recv().ok().flatten());
        if self.paused.is_some() || !cx.update(|cx| self.canvas.read(cx).requires_frame()) {
            return true;
        }
        let Some(frame) = frame.filter(|f| ocr::overlay::current(f) && self.valid(cx)) else {
            return false;
        };
        self.canvas
            .update(cx, |doc, cx| doc.replace_source(Some(frame), cx));
        true
    }
}

impl Desktop {
    /// Freezing hides every ink surface. Resolve those HWNDs to the
    /// borrowed source while their window and session identities are live.
    pub(super) fn ink_capture_windows(&self) -> impl Iterator<Item = studio::CaptureWindow> + '_ {
        self.annotation
            .session
            .iter()
            .filter(|session| session.paused.is_none())
            .flat_map(|session| session.handles().map(|h| (h, session.previous)))
    }
    pub(super) fn annotation_publishing(&self) -> bool {
        self.annotation
            .session
            .as_ref()
            .is_some_and(|s| s.saving.is_some())
    }
    pub(super) fn ink_passthrough(&self, cx: &AsyncApp) -> bool {
        self.annotation.session.as_ref().is_some_and(|s| {
            s.paused.is_none() && cx.update(|cx| s.canvas.read(cx).tool() == Tool::Select)
        })
    }
    pub(super) fn ink_target(&self, cx: &AsyncApp) -> Option<(u64, Foreground)> {
        let session = self.annotation.session.as_ref()?;
        self.ink_passthrough(cx)
            .then_some((session.id, session.previous?))
    }
    pub(super) fn restore_ink_order(&self, cx: &mut AsyncApp) {
        // An always-on-top source can rise above both ink and its toolbar on
        // reactivation. Only restack for that very source, without focusing it.
        if let Some(s) = &self.annotation.session
            && let Some(source) = s.previous
            && Some(source) == Foreground::capture()
            && self.ink_passthrough(cx)
        {
            self.restore_pin_order(source, cx);
            let _ = s.restack(cx);
        }
    }
    pub(super) fn close_annotation(&mut self, cx: &mut AsyncApp) {
        if let Some(session) = self.annotation.session.take() {
            session.close(cx);
            let _ = self.sync_image_layer(cx);
        }
    }
    pub(super) fn resume_annotation(&mut self, cx: &mut AsyncApp) {
        let Some(session) = self
            .annotation
            .session
            .as_mut()
            .filter(|s| s.paused.is_some())
        else {
            return;
        };
        if self.pictures.editing() {
            // A scroll result can open an editor while the original desktop
            // is still suspended by capture. Do not reuse that snapshot later.
            session.paused = Some(Pause::Picture);
            return;
        }
        if self.studio.active() || self.scrolling.active() || self.recording_busy() {
            return;
        }
        if self
            .annotation
            .session
            .as_mut()
            .is_some_and(|s| s.resume(cx).is_err())
        {
            self.close_annotation(cx);
            notify(cx, Msg::CaptureChanged);
        } else {
            let _ = self.sync_image_layer(cx);
        }
    }
    pub(super) fn annotation_closed(&mut self, cx: &mut AsyncApp) {
        if self
            .annotation
            .session
            .as_ref()
            .is_some_and(|s| cx.update(|cx| s.handles().any(|h| h.read(cx).is_err())))
        {
            self.close_annotation(cx);
        }
    }
    pub(super) fn pause_annotation(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if let Some(s) = &mut self.annotation.session {
            s.pause(cx, |canvas| Pause::Capture(Arc::new(canvas.snapshot())))?;
        }
        Ok(())
    }
    pub(super) fn desktop_marks(&self) -> Option<Marks> {
        self.annotation
            .session
            .as_ref()
            .and_then(|s| s.paused.as_ref()?.marks())
    }
    pub(super) async fn toggle_annotation(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if self.pictures.editing() {
            return self.receipt(Msg::ImageBusy, cx).await;
        }
        if self.standalone
            || self.studio.active()
            || self.scrolling.active()
            || self.recording_busy()
        {
            self.studio_busy(cx);
            return Ok(());
        }
        self.dismiss_panel(cx);
        if self.panel.is_some() {
            return Ok(());
        }
        if self.annotation.session.is_some() {
            self.close_annotation(cx);
            return Ok(());
        }
        self.close_bar(cx);
        self.close_unpinned_history(cx);
        let invocation = self.replace_ocr(Invocation::capture(), cx);
        let target = invocation
            .monitor()
            .ok_or_else(|| anyhow::anyhow!("monitor unavailable"))?;
        self.annotation.serial = self.annotation.serial.wrapping_add(1);
        let id = self.annotation.serial;
        let mut session = Session::create(id, invocation.source(), self.dispatch.clone(), cx)?;
        if let Err(e) = session.mount(target, self.dispatch.clone(), cx).await {
            session.close(cx);
            return Err(e);
        }
        #[cfg(all(windows, feature = "recording-images"))]
        session.observe_tools(&self.profile, cx);
        self.annotation.session = Some(session);
        self.sync_image_layer(cx)?;
        if self
            .profile
            .record(lexift_studio_ui::ANNOTATE, cx)
            .await
            .is_err()
        {
            notify(cx, Msg::HistorySaveFailed);
        }
        self.sync_system(None, cx);
        Ok(())
    }
    pub(super) async fn annotation_event(
        &mut self,
        Input(id, event): Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let recording = matches!(event, Signal::Capture(_)) && self.recording_busy();
        let Some(s) = self
            .annotation
            .session
            .as_mut()
            .filter(|s| s.id == id && s.paused.is_none())
        else {
            return Ok(());
        };
        let failure = match event {
            Signal::Lost | Signal::CheckDisplays
                if matches!(event, Signal::Lost) || !s.valid(cx) =>
            {
                self.close_annotation(cx);
                return self.receipt(Msg::CaptureChanged, cx).await;
            }
            Signal::CheckDisplays | Signal::Lost => return Ok(()),
            Signal::Capture(action) if s.saving.is_none() => {
                if self.studio.active() || self.scrolling.active() || recording {
                    return Ok(());
                }
                return match action {
                    DesktopAction::Capture => self.capture_screen(Invocation::capture(), cx).await,
                    DesktopAction::Delay(sec @ (3 | 5 | 10)) => {
                        self.schedule_capture(
                            lexift_capture::CustomPreferences {
                                fixed_size: false,
                                fixed_position: false,
                                delay_ms: u32::from(sec) * 1000,
                                ..Default::default()
                            },
                            cx,
                        )
                        .await
                    }
                    DesktopAction::Custom => self.custom_capture(cx).await,
                    DesktopAction::Regions => self.region_library(false, cx).await,
                    DesktopAction::Multiple => self.capture_multiple(cx).await,
                    DesktopAction::ImageHistory => {
                        if !s.settle(cx) {
                            return Ok(());
                        }
                        s.canvas.update(cx, |c, cx| c.set_tool(Tool::Select, cx));
                        s.input(false, cx)?;
                        self.window_command(None, actions::IMAGES, cx).await
                    }
                    DesktopAction::Delay(_) | DesktopAction::Drag | DesktopAction::RequestFocus => {
                        Ok(())
                    }
                };
            }
            Signal::Capture(_) => return Ok(()),
            Signal::Pointer => {
                s.canvas.update(cx, |c, cx| c.set_tool(Tool::Select, cx));
                return Ok(());
            }
            Signal::Raised => {
                if let Some(h) = s.tools {
                    h.update(cx, |_, w, _| {
                        NativeWindow::from_window(w)?.set_topmost(true)
                    })??;
                }
                return Ok(());
            }
            #[cfg(all(windows, feature = "recording-images"))]
            Signal::Inspect => {
                s.observe_tools(&self.profile, cx);
                return Ok(());
            }
            Signal::InputMode => {
                let draw = cx.update(|cx| s.canvas.read(cx).tool() != Tool::Select);
                if s.input(draw, cx).is_err() {
                    self.close_annotation(cx);
                    return self.receipt(Msg::ActionFailed, cx).await;
                }
                s.failed = false;
                // Input-mode changes may have raised the transparent planes.
                self.sync_image_layer(cx)?;
                return Ok(());
            }
            Signal::Tool(ToolAction::Close) => {
                self.close_annotation(cx);
                return Ok(());
            }
            Signal::Tool(ToolAction::Save) => {
                return s.save(&self.profile, self.dispatch.clone(), cx);
            }
            Signal::Tool(action @ (ToolAction::OpenImage | ToolAction::ClipboardPin)) => {
                if !s.settle(cx) {
                    return Ok(());
                }
                // Missing data or a cancelled picker must not change tools.
                // The prepared window performs the actual handoff.
                return self
                    .window_command(
                        None,
                        if action == ToolAction::OpenImage {
                            actions::OPEN
                        } else {
                            actions::PIN
                        },
                        cx,
                    )
                    .await;
            }
            Signal::Tool(_) => return Ok(()),
            Signal::ReleaseFrame => {
                if !cx.update(|cx| s.canvas.read(cx).requires_frame()) {
                    s.stop_effects(cx);
                    s.failed = false;
                }
                return Ok(());
            }
            Signal::Failed(rev) => cx.update(|cx| s.canvas.read(cx).revision() == rev),
            Signal::Frame(rev) => s.schedule(rev, self.dispatch.clone(), cx).is_err(),
            Signal::Sampled(serial) => !s.source_received(serial, cx),
            Signal::Saved(serial, msg) => {
                if s.saving.as_ref().is_none_or(|q| q.serial != serial) {
                    return Ok(());
                }
                s.saving = None;
                let rev = cx.update(|cx| s.canvas.read(cx).revision());
                s.schedule(rev, self.dispatch.clone(), cx)?;
                if let Some(msg) = msg {
                    self.receipt(msg, cx).await?;
                }
                return Ok(());
            }
        };
        if failure && !s.failed {
            s.failed = true;
            s.reading = None;
            return self.receipt(Msg::CaptureFailed, cx).await;
        }
        Ok(())
    }
}

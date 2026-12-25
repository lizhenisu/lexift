//! Recognition is serialized across screen, editor and history. The ordinary
//! dispatcher carries only opaque identities. Physical pixels never enter it.
#[cfg(all(windows, feature = "native-tests"))]
mod audit;
pub(super) mod overlay;
mod result;
mod settings;
use super::*;
use lexift_capture::{Frozen, Rect as Region};
use lexift_ocr::{Error, LocalOcr, Strategy};
use lexift_ocr_settings::{OcrChange, OcrEvent, OcrStatus};
use lexift_ocr_ui::{self as ui, OcrProgress, OcrResult};
use lexift_platform::{Monitor, NativeWindow, Rect, WindowRole};
use lexift_screen_ui::{self as screen, Screen, Surface};
use std::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};

static WORKERS: AtomicUsize = AtomicUsize::new(0);
const IDLE: Duration = Duration::from_secs(120);
type Handle = WindowHandle<Root>;

#[derive(Clone, Copy)]
pub(super) enum Input {
    Settings(AnyWindowHandle, OcrEvent),
    Surface(u64, screen::Event),
    Ready(u64),
    Slow(u64),
    Cancel(u64),
    Retire,
    Result(AnyWindowHandle, ui::Event),
}

struct Job {
    stopped: Arc<AtomicBool>,
    _task: Task<()>,
    done: async_channel::Receiver<Work>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

struct Prepared {
    source: Frozen,
    surfaces: Vec<Surface>,
}
enum Work {
    Frozen(Result<Prepared, Failure>),
    Recognized(Result<String, Error>),
}
enum Failure {
    Cancelled,
    Resources,
    Capture,
    Busy,
}

enum Phase {
    Freezing(Job),
    Selecting(overlay::Group),
    Reading {
        job: Job,
        progress: Option<Handle>,
        _hint: Task<()>,
    },
}
struct Workflow {
    id: u64,
    source: Option<Foreground>,
    monitor: Monitor,
    cursor: Option<(i32, i32)>,
    strategy: Strategy,
    phase: Phase,
}

#[derive(Default)]
pub(super) struct Hub {
    serial: u64,
    pub(super) resources_busy: bool,
    capture: std::cell::Cell<bool>,
    running: Option<Workflow>,
    idle: Option<Task<()>>,
    deadline: Option<Instant>,
    output: Option<Handle>,
    retry_source: Option<Foreground>,
    #[cfg(feature = "native-tests")]
    fixture: Option<entry::OcrFixture>,
}

impl Hub {
    pub(super) fn new(profile: &Profile, cx: &mut App) -> Self {
        let hub = Self::default();
        cx.set_global(settings::status(profile, false));
        hub
    }
    fn next(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
    pub(super) fn schedule(&mut self, dispatch: &Dispatch, cx: &AsyncApp) {
        self.deadline = Some(Instant::now() + IDLE);
        self.alarm(dispatch, cx);
    }
    fn alarm(&mut self, dispatch: &Dispatch, cx: &AsyncApp) {
        if self.idle.is_some() {
            return;
        }
        let Some(end) = self.deadline else { return };
        let send = dispatch.clone();
        self.idle = Some(cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(end.saturating_duration_since(Instant::now()))
                .await;
            let _ = send.send(ActionRequest::Ocr(Input::Retire)).await;
        }));
    }
}

fn work(
    id: u64,
    dispatch: Dispatch,
    cx: &AsyncApp,
    perform: impl FnOnce(&AtomicBool) -> Work + Send + 'static,
) -> Option<Job> {
    // A provider may take time to return after cancellation. Its permit is
    // held until the worker actually exits, across close/reopen cycles.
    let permit = context::Permit::acquire(&WORKERS, 2)?;
    let (tx, done) = async_channel::bounded(1);
    let stopped = Arc::new(AtomicBool::new(false));
    let cancel = stopped.clone();
    let task = cx.spawn(async move |cx| {
        let payload = cx
            .background_spawn(async move {
                let _permit = permit;
                perform(&cancel)
            })
            .await;
        if tx.try_send(payload).is_ok() {
            let _ = dispatch.send(ActionRequest::Ocr(Input::Ready(id))).await;
        }
    });
    Some(Job {
        stopped,
        _task: task,
        done,
    })
}

impl Desktop {
    pub(super) async fn initialize_ocr(&self, cx: &mut AsyncApp) {
        if self.standalone {
            return;
        }
        let engine = self.profile.ocr.clone();
        // A failed cleanup deliberately leaves the intent and blocks model
        // activation. Resource manager exposes retry and full diagnostics.
        let _ = cx
            .background_spawn(async move { engine.resume_removal() })
            .await;
    }

    pub(super) fn result_has_focus(&self, cx: &mut AsyncApp) -> bool {
        self.ocr.output.is_some_and(|h| {
            h.update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            })
            .unwrap_or(false)
        })
    }

    pub(super) fn ocr_closed(&mut self, cx: &mut AsyncApp) {
        if self
            .ocr
            .output
            .is_some_and(|w| cx.update(|cx| w.read(cx).is_err()))
        {
            self.ocr.output = None;
            self.ocr.retry_source = None;
        }
        let lost = self
            .ocr
            .running
            .as_ref()
            .is_some_and(|active| match &active.phase {
                Phase::Selecting(group) => group.lost(cx),
                Phase::Reading {
                    progress: Some(w), ..
                } => cx.update(|cx| w.read(cx).is_err()),
                _ => false,
            });
        if lost {
            self.end_ocr(cx);
        }
    }

    pub(super) fn replace_ocr(&mut self, invocation: Invocation, cx: &mut AsyncApp) -> Invocation {
        let selecting = matches!(
            self.ocr.running.as_ref().map(|flow| &flow.phase),
            Some(Phase::Selecting(_))
        );
        self.end_ocr(cx);
        if selecting {
            Invocation::capture()
        } else {
            invocation
        }
    }

    pub(super) fn end_ocr(&mut self, cx: &mut AsyncApp) {
        if let Some(active) = self.ocr.running.take() {
            match active.phase {
                Phase::Selecting(group) => group.close(active.source, cx),
                Phase::Reading { progress, .. } => {
                    if let Some(w) = progress {
                        let _ = w.update(cx, |_, w, _| w.remove_window());
                    }
                    self.ocr.schedule(&self.dispatch, cx);
                }
                Phase::Freezing(_) => {}
            }
            self.capture_status(false, cx);
        }
    }

    pub(super) fn capture_status(&self, busy: bool, cx: &AsyncApp) {
        self.ocr.capture.set(busy);
        self.refresh_capture_status(cx);
    }

    pub(super) fn screen_ocr_active(&self) -> bool {
        self.ocr.capture.get()
    }

    fn ocr_busy(&self) -> bool {
        self.screen_ocr_active() || self.pictures.recognizing() || self.scrolling.recognizing()
    }

    // A retiring source must not re-enable model removal while another
    // window still owns inference. Keep the settings page's other state.
    pub(super) fn refresh_capture_status(&self, cx: &AsyncApp) {
        let busy = self.ocr_busy();
        cx.update(|cx| {
            let current = cx.global::<OcrStatus>();
            if current.capture_busy() != busy {
                cx.set_global(current.clone().with_capture_busy(busy));
            }
        });
    }

    pub(super) async fn toggle_ocr(
        &mut self,
        invocation: Invocation,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.studio.active() || self.scrolling.active() {
            self.studio_busy(cx);
            return Ok(());
        }
        if self.ocr.running.is_some() {
            self.end_ocr(cx);
            return Ok(());
        }
        if !self.profile.saved.ocr_enabled() || self.standalone {
            self.open_settings(Some(Page::Ocr), cx).await?;
            return Ok(());
        }
        if self.ocr.resources_busy {
            self.open_settings(Some(Page::Ocr), cx).await?;
            notify(cx, Msg::OcrBusy);
            return Ok(());
        }
        let invocation = if self.panel.is_some() {
            self.dismiss_panel(cx);
            if self.panel.is_some() {
                return Ok(());
            }
            Invocation::capture()
        } else {
            invocation
        };
        self.translation.cancel_lookup();
        self.close_bar(cx);
        let source = invocation.source();
        let monitor = match invocation.monitor() {
            Some(value) => value,
            None => Monitor::at_cursor()?,
        };
        let strategy = self.ocr_strategy()?;
        let engine = self.profile.ocr.clone();
        let id = self.ocr.next();
        let Some(job) = work(id, self.dispatch.clone(), cx, move |cancel| {
            Work::Frozen(overlay::freeze(&engine, strategy, source, cancel))
        }) else {
            return self.ocr_error(Error::Busy, monitor, cx).await;
        };
        self.ocr.running = Some(Workflow {
            id,
            source,
            monitor,
            cursor: invocation.cursor(),
            strategy,
            phase: Phase::Freezing(job),
        });
        self.capture_status(true, cx);
        Ok(())
    }

    pub(super) async fn ocr_input(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        match input {
            Input::Settings(w, event) => self.ocr_settings(w, event, cx).await,
            Input::Result(owner, event) => self.result_action(owner, event, cx).await?,
            Input::Retire => {
                self.ocr.idle = None;
                if self
                    .ocr
                    .deadline
                    .is_some_and(|until| Instant::now() >= until)
                {
                    self.ocr.deadline = None;
                    let engine = self.profile.ocr.clone();
                    #[cfg(all(windows, feature = "native-tests"))]
                    let profile = audit::profile(&self.profile);
                    cx.background_spawn(async move {
                        engine.release();
                        #[cfg(all(windows, feature = "native-tests"))]
                        if let Some(root) = profile {
                            // The diagnostic driver separately requires a complete
                            // receipt. A probe failure cannot block retirement.
                            let _ = audit::after_release(&root);
                        }
                    })
                    .await;
                    #[cfg(feature = "native-tests")]
                    self.profile.mark("ocr-released", cx).await;
                } else {
                    self.ocr.alarm(&self.dispatch, cx);
                }
            }
            Input::Slow(id) if self.owns_ocr(id) => {
                if let Some(Workflow {
                    monitor,
                    phase:
                        Phase::Reading {
                            progress: None,
                            job,
                            ..
                        },
                    ..
                }) = &self.ocr.running
                    && job.done.is_empty()
                    && let Ok(handle) = self.open_ocr_progress(id, *monitor, cx).await
                    && let Some(Workflow {
                        phase: Phase::Reading { progress, .. },
                        ..
                    }) = self.ocr.running.as_mut()
                {
                    *progress = Some(handle);
                }
            }
            Input::Cancel(id) if self.owns_ocr(id) => self.end_ocr(cx),
            Input::Ready(id) if self.owns_ocr(id) => self.ocr_ready(cx).await?,
            Input::Surface(id, event) if self.owns_ocr(id) => match event {
                screen::Event::Cancel | screen::Event::DisplayChanged => self.end_ocr(cx),
                screen::Event::CheckFocus => {
                    if let Some(Workflow {
                        phase: Phase::Selecting(group),
                        ..
                    }) = &self.ocr.running
                        && !group.owns_focus(cx)
                    {
                        self.end_ocr(cx);
                    }
                }
                screen::Event::Submit(rect) => self.read_region(rect, cx).await?,
            },
            _ => {}
        }
        Ok(())
    }

    fn owns_ocr(&self, id: u64) -> bool {
        self.ocr.running.as_ref().is_some_and(|w| w.id == id)
    }

    async fn ocr_ready(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let Some(mut workflow) = self.ocr.running.take() else {
            return Ok(());
        };
        let job = match &workflow.phase {
            Phase::Reading { job, .. } | Phase::Freezing(job) => job,
            Phase::Selecting(_) => {
                self.ocr.running = Some(workflow);
                return Ok(());
            }
        };
        let payload = job.done.try_recv();
        let monitor = workflow.monitor;
        match payload {
            Ok(Work::Frozen(Ok(prepared))) => {
                if workflow.source == Foreground::capture() {
                    let opened =
                        overlay::open(prepared, &workflow, self.dispatch.clone(), cx).await;
                    match opened {
                        Ok(group) => {
                            workflow.phase = Phase::Selecting(group);
                            self.ocr.running = Some(workflow);
                            return Ok(());
                        }
                        Err(_) => {
                            self.capture_status(false, cx);
                            return self.receipt(Msg::CaptureFailed, cx).await;
                        }
                    }
                }
                self.capture_status(false, cx);
            }
            Ok(Work::Frozen(Err(error))) => {
                self.capture_status(false, cx);
                match error {
                    Failure::Resources => self.open_settings(Some(Page::Ocr), cx).await?,
                    Failure::Busy => self.ocr_error(Error::Busy, monitor, cx).await?,
                    Failure::Capture => self.receipt(Msg::CaptureFailed, cx).await?,
                    Failure::Cancelled => {}
                }
            }
            Ok(Work::Recognized(answer)) => {
                self.ocr.schedule(&self.dispatch, cx);
                self.capture_status(false, cx);
                if let Phase::Reading {
                    progress: Some(handle),
                    ..
                } = &workflow.phase
                    && handle.update(cx, |_, w, _| w.remove_window()).is_err()
                {
                    return Ok(());
                }
                // The result can initiate a network request. A later foreground
                // owner must not inherit the previous selection.
                if Foreground::capture() != workflow.source {
                    return Ok(());
                }
                match answer {
                    Ok(text) if !text.trim().is_empty() => {
                        self.translate_recognized(text, monitor, workflow.cursor, cx)
                            .await?;
                        if self
                            .profile
                            .record(screen::OCR_TRANSLATE, cx)
                            .await
                            .is_err()
                        {
                            notify(cx, Msg::HistorySaveFailed);
                        }
                        self.sync_system(None, cx);
                    }
                    Err(Error::Cancelled) => {}
                    Ok(_) => self.ocr_error(Error::NoText, monitor, cx).await?,
                    Err(error) => self.ocr_error(error, monitor, cx).await?,
                }
            }
            Err(_) => {
                self.capture_status(false, cx);
                self.receipt(Msg::OcrFailed, cx).await?;
            }
        }
        Ok(())
    }

    async fn read_region(&mut self, rect: Region, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let Some(Workflow {
            id,
            source,
            strategy,
            phase: Phase::Selecting(group),
            ..
        }) = self.ocr.running.take()
        else {
            return Ok(());
        };
        let target = group.source.clone();
        let valid = group.owns_focus(cx) && group.valid(cx);
        group.close(source, cx);
        self.capture_status(false, cx);
        if !valid || !target.bounds().contains_rect(rect) {
            return self.receipt(Msg::CaptureChanged, cx).await;
        }
        let monitor = Monitor::at_point(rect.right - 1, rect.bottom - 1)?;
        let engine = self.profile.ocr.clone();
        #[cfg(all(windows, feature = "native-tests"))]
        let proof = audit::profile(&self.profile);
        let Some(job) = work(id, self.dispatch.clone(), cx, move |cancel| {
            Work::Recognized((|| {
                if !overlay::current(&target) {
                    return Err(Error::Cancelled);
                }
                let image = target
                    .crop_cancellable(rect, cancel)
                    .map_err(|_| Error::InvalidImage)?;
                #[cfg(all(windows, feature = "native-tests"))]
                let held = audit::before(proof.as_deref(), id, &target, &image)?;
                drop(target);
                let answer =
                    engine.recognize(rect.width(), rect.height(), &image.pixels, strategy, cancel);
                // Hold only the completed response. The ordinary application
                // ownership checks must reject a successful but retired task.
                #[cfg(all(windows, feature = "native-tests"))]
                if let Some(gate) = held {
                    gate.wait(&answer, cancel)?;
                }
                answer
            })())
        }) else {
            return self.ocr_error(Error::Busy, monitor, cx).await;
        };
        let dispatch = self.dispatch.clone();
        let hint = cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            let _ = dispatch.send(ActionRequest::Ocr(Input::Slow(id))).await;
        });
        self.ocr.running = Some(Workflow {
            id,
            source,
            strategy,
            monitor,
            cursor: Some((rect.right, rect.bottom)),
            phase: Phase::Reading {
                job,
                progress: None,
                _hint: hint,
            },
        });
        self.capture_status(true, cx);
        Ok(())
    }
}

//! One live viewport, one read or export in flight, no raw frames in the
//! desktop command queue. The worker sleeps entirely while waiting or paused.
use super::*;
use lexift_capture::{
    Image,
    long_capture::{
        Feedback, Growth, Stitcher, Trim,
        auto_scroll::{self, Next, Steps},
    },
};
use lexift_desktop_capture::scroll::{Status, Target, Viewport};

#[cfg(all(windows, feature = "native-tests"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SampleLoss {
    OverSelection,
    Elsewhere,
    Unverified,
    Read,
    Stitch,
}

#[cfg(all(windows, feature = "native-tests"))]
impl SampleLoss {
    fn classify(error: &std::io::Error) -> Self {
        match Viewport::fixture_overlap(error) {
            Some(true) => Self::OverSelection,
            Some(false) => Self::Elsewhere,
            None if error.kind() == std::io::ErrorKind::PermissionDenied => Self::Unverified,
            None => Self::Read,
        }
    }

    pub(super) fn marker(self) -> &'static str {
        match self {
            Self::OverSelection => "scroll-loss-selection",
            Self::Elsewhere => "scroll-loss-elsewhere",
            Self::Unverified => "scroll-loss-unverified",
            Self::Read => "scroll-loss-read",
            Self::Stitch => "scroll-loss-stitch",
        }
    }
}

pub(super) struct Request {
    pub action: Action,
    pub bounds: Region,
    pub source: Option<WindowToken>,
    pub epoch: u64,
}

pub(super) struct Packet {
    #[cfg(all(windows, feature = "native-tests"))]
    pub loss: Option<SampleLoss>,
    pub state: Snapshot,
    pub preview: Option<ui::Thumbnail>,
    pub image: Option<Arc<Image>>,
    pub first: bool,
    pub failed: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Snapshot {
    pub axis: Axis,
    pub phase: Phase,
    pub automatic: Mode,
    pub notice: Notice,
    pub dimensions: [u32; 2],
    pub locked: bool,
    pub can_trim: [bool; 2],
    position: Option<usize>,
}

pub(super) struct Link {
    pub commands: async_channel::Sender<Request>,
    pub packets: async_channel::Receiver<Packet>,
    epoch: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    _job: Task<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.retire();
    }
}
impl Link {
    pub fn retire(&self) {
        self.stop.store(true, Ordering::Release);
        self.commands.close();
    }
    pub fn send(&self, action: Action, bounds: Region, source: Option<WindowToken>) -> bool {
        let epoch = self.epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.commands
            .try_send(Request {
                action,
                bounds,
                source,
                epoch,
            })
            .is_ok()
    }
}
struct Auto {
    epoch: u64,
    start: Instant,
    source: Option<WindowToken>,
    target: Option<Target>,
    steps: Steps,
}

struct Engine {
    #[cfg(all(windows, feature = "native-tests"))]
    loss: Option<SampleLoss>,
    snapshot: Snapshot,
    viewport: Option<Viewport>,
    excluded: Vec<WindowToken>,
    control: WindowToken,
    stitch: Option<Stitcher>,
    cached: Option<Arc<Image>>,
    auto_trim: bool,
    auto: Option<Auto>,
    deferred: Option<Action>,
    uncertain: Option<Instant>,
    last_wheel: Option<Instant>,
    epoch: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thumb_side: [usize; 2],
}

const READ_INTERVAL: Duration = Duration::from_millis(60);
const AUTO_INTERVAL: Duration = Duration::from_millis(26);

pub(super) fn spawn(
    id: u64,
    windows: &display::Windows,
    state: State,
    dispatch: Dispatch,
    cx: &mut AsyncApp,
) -> Link {
    let stop = Arc::new(AtomicBool::new(false));
    let epoch = Arc::new(AtomicU64::new(0));
    let mut worker = Engine {
        #[cfg(all(windows, feature = "native-tests"))]
        loss: None,
        snapshot: Snapshot {
            axis: state.axis,
            phase: Phase::Waiting,
            automatic: Mode::Manual,
            notice: Notice::Normal,
            dimensions: state.dimensions,
            locked: false,
            can_trim: [false; 2],
            position: None,
        },
        viewport: None,
        excluded: windows.excluded.clone(),
        control: windows.control,
        stitch: None,
        cached: None,
        auto_trim: state.auto_trim,
        auto: None,
        deferred: None,
        uncertain: None,
        last_wheel: None,
        epoch: epoch.clone(),
        stop: stop.clone(),
        thumb_side: windows.thumb_side,
    };
    let (commands, input) = async_channel::bounded(4);
    let (output, packets) = async_channel::bounded(1);
    let job = cx.spawn(async move |cx| {
        let mut deadline = Instant::now();
        loop {
            let request = if worker.snapshot.phase == Phase::Running {
                let timer = cx
                    .background_executor()
                    .timer(deadline.saturating_duration_since(Instant::now()));
                match futures_lite::future::or(async { input.recv().await.map(Some) }, async {
                    timer.await;
                    Ok(None)
                })
                .await
                {
                    Ok(value) => value,
                    Err(_) => return,
                }
            } else {
                let Ok(command) = input.recv().await else {
                    return;
                };
                Some(command)
            };
            if worker.stop.load(Ordering::Acquire) {
                return;
            }
            let interval = if worker.auto.is_some() || worker.deferred.is_some() {
                AUTO_INTERVAL
            } else {
                READ_INTERVAL
            };
            deadline = Instant::now() + interval;
            let (next, packet) = cx
                .background_spawn(async move {
                    let packet = worker.drive(request);
                    (worker, packet)
                })
                .await;
            worker = next;
            if let Some(packet) = packet
                && (output.send(packet).await.is_err()
                    || dispatch
                        .send(ActionRequest::Scroll(Input::Frame(id)))
                        .await
                        .is_err())
            {
                return;
            }
        }
    });
    Link {
        commands,
        packets,
        epoch,
        stop,
        _job: job,
    }
}

impl Engine {
    fn drive(&mut self, request: Option<Request>) -> Option<Packet> {
        self.drive_with(request, Self::sample)
    }

    fn drive_with(
        &mut self,
        request: Option<Request>,
        sample: impl FnOnce(&mut Self),
    ) -> Option<Packet> {
        #[cfg(all(windows, feature = "native-tests"))]
        {
            // Evidence belongs to exactly this poll, even when a previous
            // packet was cancelled or suppressed as an unchanged snapshot.
            self.loss = None;
        }
        let prior = self.snapshot;
        let mut image = None;
        let mut first = false;
        let mut failed = false;
        let command = request.is_some();
        // A missed frame invalidates the stitcher's current position. Read
        // the recovered viewport before acknowledging Resume. Otherwise the
        // user can scroll beyond the last anchor in the next 60 ms.
        let poll = request
            .as_ref()
            .is_none_or(|request| matches!(request.action, Action::Resume));
        if let Some(request) = request {
            self.stop_auto();
            match request.action {
                Action::Clear { .. } => {
                    self.viewport = None;
                    self.stitch = None;
                    self.cached = None;
                    self.uncertain = None;
                    self.deferred = None;
                    self.snapshot.locked = false;
                    self.snapshot.phase = Phase::Waiting;
                    self.snapshot.notice = Notice::Normal;
                }
                Action::Start { automatic } => {
                    if self.stitch.is_none() {
                        first = self.first(request.bounds);
                        failed = !first;
                    }
                    if automatic && self.snapshot.phase == Phase::Running && !failed {
                        self.begin_auto(request);
                    }
                }
                Action::Pause => self.pause(Notice::Normal),
                Action::Resume if self.stitch.is_some() => {
                    self.snapshot.phase = Phase::Running;
                    self.snapshot.notice = Notice::Normal;
                    self.uncertain = None;
                }
                Action::ChangeAxis if !self.snapshot.locked => {
                    let new = match self.snapshot.axis {
                        Axis::Vertical => Axis::Horizontal,
                        Axis::Horizontal => Axis::Vertical,
                    };
                    if self
                        .stitch
                        .as_mut()
                        .is_none_or(|s| s.change_axis(new, &self.stop).unwrap_or(false))
                    {
                        self.snapshot.axis = new;
                        self.snapshot.notice = Notice::Normal;
                    }
                }
                Action::AutoTrim(enabled) => self.auto_trim = enabled,
                Action::Trim(_) | Action::Finish(_) | Action::Directory => {
                    self.deferred = Some(request.action)
                }
                _ => {}
            }
        }
        if !first
            && !failed
            && self.snapshot.phase == Phase::Running
            && (poll || self.deferred.is_some())
        {
            sample(self);
        }
        if let Some(action) = self.deferred
            && !self.settling()
        {
            self.deferred = None;
            match action {
                Action::Trim(direction) => {
                    if self.snapshot.phase == Phase::Running
                        && self.uncertain.is_none()
                        && self.stitch.as_mut().is_some_and(|s| s.trim(direction))
                    {
                        self.cached = None;
                        self.snapshot.notice = Notice::Normal;
                    } else if self.snapshot.phase == Phase::Running {
                        self.snapshot.notice = Notice::NoTrim;
                    }
                }
                Action::Finish(_) | Action::Directory => {
                    self.pause(self.snapshot.notice);
                    if matches!(action, Action::Finish(_)) {
                        if self.cached.is_none() {
                            self.cached = self
                                .stitch
                                .as_ref()
                                .and_then(|s| s.flatten(&self.stop).ok())
                                .map(|r| {
                                    Arc::new(Image {
                                        bounds: r.bounds,
                                        pixels: r.pixels,
                                    })
                                });
                        }
                        image = self.cached.clone();
                        failed = image.is_none();
                    }
                }
                _ => {}
            }
        }
        let mut preview = None;
        if let Some(stitch) = &self.stitch {
            let (w, h) = stitch.size();
            self.snapshot.dimensions = [w as u32, h as u32];
            self.snapshot.position = stitch.position();
            self.snapshot.locked |= [w, h] != stitch_frame(self.viewport.as_ref());
            if first
                || prior.dimensions != self.snapshot.dimensions
                || prior.position != self.snapshot.position
                || prior.axis != self.snapshot.axis
            {
                let [short, long] = self.thumb_side;
                let view = match self.snapshot.axis {
                    Axis::Vertical => stitch.preview(short, long),
                    Axis::Horizontal => stitch.preview(long, short),
                };
                self.snapshot.can_trim =
                    [Trim::Above, Trim::Below].map(|d| view.can_trim_on(self.snapshot.axis, d));
                preview = ui::Thumbnail::prepare(view);
            }
        } else {
            self.snapshot.position = None;
            self.snapshot.can_trim = [false; 2];
        }
        if self.stop.load(Ordering::Acquire)
            || (prior == self.snapshot && image.is_none() && !command && !failed)
        {
            return None;
        }
        Some(Packet {
            #[cfg(all(windows, feature = "native-tests"))]
            loss: self.loss.take().filter(|_| {
                self.snapshot.phase == Phase::Paused && self.snapshot.notice == Notice::Lost
            }),
            state: self.snapshot,
            preview,
            image,
            first,
            failed,
        })
    }
    fn first(&mut self, bounds: Region) -> bool {
        let Ok(viewport) = Viewport::new(bounds, &self.excluded) else {
            return false;
        };
        let Ok(frame) = viewport.read_raster(&self.stop) else {
            return false;
        };
        let Ok(stitch) = Stitcher::from_capture(Arc::new(frame), self.snapshot.axis, &self.stop)
        else {
            return false;
        };
        self.stitch = Some(stitch);
        self.viewport = Some(viewport);
        self.snapshot.phase = Phase::Running;
        self.snapshot.notice = Notice::Normal;
        true
    }
    fn pause(&mut self, notice: Notice) {
        self.stop_auto();
        self.snapshot.phase = Phase::Paused;
        self.snapshot.notice = notice;
    }
    fn stop_auto(&mut self) {
        self.auto = None;
        self.snapshot.automatic = Mode::Manual;
        // Moving back inside can only restart an armed target. Once the
        // user stops it, the manual guidance must match the actual input.
        if self.snapshot.notice == Notice::Outside {
            self.snapshot.notice = Notice::Normal;
        }
    }
    fn begin_auto(&mut self, request: Request) {
        if self.stitch.as_ref().is_none_or(|s| !s.at_tail()) {
            self.snapshot.notice = Notice::Uncertain;
            return;
        }
        self.snapshot.automatic = Mode::Waiting;
        self.snapshot.notice = Notice::Normal;
        self.auto = Some(Auto {
            start: Instant::now(),
            source: request.source,
            epoch: request.epoch,
            target: None,
            steps: Steps::default(),
        });
    }
    fn settling(&self) -> bool {
        self.snapshot.phase == Phase::Running
            && self.last_wheel.is_some_and(|sent| {
                let age = sent.elapsed();
                age < auto_scroll::UNSTABLE_FRAME_WAIT
                    || (age < auto_scroll::STEP_TIMEOUT && self.uncertain.is_some())
            })
    }

    fn sample(&mut self) {
        let Some(viewport) = &self.viewport else {
            return;
        };
        let Some(stitch) = self.stitch.as_mut() else {
            return;
        };
        let read = viewport.read_raster(&self.stop);
        #[cfg(all(windows, feature = "native-tests"))]
        if let Err(error) = &read {
            self.loss = Some(SampleLoss::classify(error));
        }
        let Ok(frame) = read else {
            stitch.invalidate_position();
            self.pause(Notice::Lost);
            return;
        };
        let frame = Arc::new(frame);
        let sample = if self.auto.is_some() {
            stitch.sample(frame, Growth::TailOnly, &self.stop)
        } else if self.auto_trim {
            stitch.sample_with_reverse_trim(frame, &self.stop)
        } else {
            stitch.sample(frame, Growth::Both, &self.stop)
        };
        let feedback = sample.unwrap_or(Feedback::CaptureLost);
        match feedback {
            Feedback::CaptureLost | Feedback::Limit => {
                #[cfg(all(windows, feature = "native-tests"))]
                if feedback == Feedback::CaptureLost {
                    self.loss = Some(SampleLoss::Stitch);
                }
                stitch.invalidate_position();
                self.pause(if feedback == Feedback::Limit {
                    Notice::Limit
                } else {
                    Notice::Lost
                });
                return;
            }
            Feedback::Cancelled => return,
            Feedback::Uncertain => {
                let since = self.uncertain.get_or_insert_with(Instant::now);
                if since.elapsed() >= auto_scroll::UNSTABLE_FRAME_WAIT {
                    if self.auto.is_none() {
                        stitch.invalidate_position();
                    }
                    self.snapshot.notice = Notice::Uncertain;
                }
            }
            _ => {
                let (w, h) = stitch.size();
                if feedback == Feedback::Accepted
                    || self.snapshot.dimensions != [w as u32, h as u32]
                {
                    self.cached = None;
                    self.snapshot.notice = Notice::Normal;
                }
                if self.uncertain.take().is_some() || self.snapshot.notice == Notice::Uncertain {
                    self.snapshot.notice = Notice::Normal;
                }
            }
        }
        let bounds = viewport.bounds();
        let aligned = stitch.at_tail() && self.uncertain.is_none();
        if let Some(notice) = self.next_step(bounds, aligned, feedback) {
            self.stop_auto();
            self.snapshot.notice = notice;
            if self.uncertain.is_some()
                && let Some(stitch) = &mut self.stitch
            {
                stitch.invalidate_position();
            }
        }
    }

    fn next_step(&mut self, bounds: Region, aligned: bool, feedback: Feedback) -> Option<Notice> {
        let auto = self.auto.as_mut()?;
        let live = || {
            !self.stop.load(Ordering::Acquire) && auto.epoch == self.epoch.load(Ordering::Acquire)
        };
        if !live() {
            return Some(Notice::Normal);
        }
        if auto.target.is_none() {
            if auto.start.elapsed() >= auto_scroll::TARGET_WAIT {
                return Some(Notice::Target);
            }
            if !aligned {
                return Some(Notice::Uncertain);
            }
            match Target::arm_for(bounds, Some(self.control), auto.source) {
                Ok(target) => {
                    auto.target = Some(target);
                    self.snapshot.automatic = Mode::Running;
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::NotFound
                    ) => {}
                Err(_) => return Some(Notice::Target),
            }
            return None;
        }
        let target = auto.target.as_mut()?;
        let now = auto.start.elapsed();
        auto.steps.frame(feedback, now);
        match target.status() {
            Status::Outside => {
                self.snapshot.notice = Notice::Outside;
                return None;
            }
            Status::TargetChanged => return Some(Notice::Target),
            Status::Ready => {
                if self.snapshot.notice == Notice::Outside {
                    // Time spent outside a still-valid window is not an
                    // unacknowledged wheel step. Preserve the native rate
                    // floor even when this pause was very short.
                    if aligned {
                        auto.steps = Steps::default();
                    }
                    self.snapshot.notice = Notice::Normal;
                }
            }
        }
        match auto.steps.next(now, aligned) {
            Next::Wait => None,
            Next::Stop(_) => Some(Notice::Uncertain),
            Next::Scroll => {
                if !live()
                    || self
                        .last_wheel
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(110))
                {
                    return None;
                }
                let amount = auto_scroll::wheel_amount(bounds, self.snapshot.axis, target.dpi());
                match target.step(self.snapshot.axis, amount) {
                    Ok(Status::Ready) => {
                        self.last_wheel = Some(Instant::now());
                        auto.steps.sent(auto.start.elapsed());
                        None
                    }
                    Ok(Status::Outside) => None,
                    Ok(Status::TargetChanged) => Some(Notice::Target),
                    Err(_) => Some(Notice::Step),
                }
            }
        }
    }
}
fn stitch_frame(view: Option<&Viewport>) -> [usize; 2] {
    view.map(|v| [v.bounds().width() as usize, v.bounds().height() as usize])
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{
        Action, Arc, AtomicBool, AtomicU64, Axis, Duration, Engine, Feedback, Instant, Mode,
        Notice, Ordering, Phase, Region, Request, Snapshot, Stitcher, WindowToken, auto_scroll, ui,
    };
    fn frozen() -> Engine {
        let frame = lexift_capture::Raster {
            bounds: Region::new(-100, 0, -4, 170),
            pixels: vec![0x18; 96 * 170 * 4],
        };
        let stitch = Stitcher::new(Arc::new(frame)).unwrap();
        Engine {
            #[cfg(all(windows, feature = "native-tests"))]
            loss: None,
            snapshot: Snapshot {
                axis: Axis::Vertical,
                phase: Phase::Paused,
                automatic: Mode::Manual,
                notice: Notice::Normal,
                dimensions: [96, 170],
                locked: true,
                can_trim: [false; 2],
                position: Some(0),
            },
            viewport: None,
            excluded: Vec::new(),
            control: WindowToken(0),
            stitch: Some(stitch),
            cached: None,
            auto_trim: false,
            auto: None,
            deferred: None,
            uncertain: None,
            last_wheel: None,
            epoch: Arc::new(AtomicU64::new(1)),
            stop: Arc::new(AtomicBool::new(false)),
            thumb_side: [128, 400],
        }
    }
    fn command(action: Action) -> Option<Request> {
        Some(Request {
            action,
            bounds: Region::new(-100, 0, -4, 170),
            source: None,
            epoch: 1,
        })
    }
    #[test]
    #[cfg(all(windows, feature = "native-tests"))]
    fn synthetic_read_loss_is_private_to_the_rejected_sample() {
        use super::SampleLoss;
        use std::io::ErrorKind;
        assert_eq!(
            SampleLoss::classify(&ErrorKind::PermissionDenied.into()),
            SampleLoss::Unverified
        );
        assert_eq!(
            SampleLoss::classify(&ErrorKind::Interrupted.into()),
            SampleLoss::Read
        );
        let mut engine = frozen();
        let failed = engine
            .drive_with(command(Action::Resume), |s| {
                s.loss = Some(SampleLoss::OverSelection);
                s.pause(Notice::Lost);
            })
            .unwrap();
        assert_eq!(failed.loss, Some(SampleLoss::OverSelection));
        let unrelated = engine.drive(command(Action::Pause)).unwrap();
        assert_eq!(unrelated.loss, None);
        let later = engine
            .drive_with(command(Action::Resume), |s| {
                s.pause(Notice::Lost);
            })
            .unwrap();
        assert_eq!(later.loss, None);
        let invalid = engine
            .drive_with(command(Action::Resume), |s| {
                s.loss = Some(SampleLoss::Elsewhere);
                s.pause(Notice::Normal);
            })
            .unwrap();
        assert_eq!(invalid.loss, None);
    }

    #[test]
    fn retries_reuse_one_frozen_result_and_clear_keeps_the_readout() {
        let mut engine = frozen();
        let first = engine
            .drive(command(Action::Finish(ui::Output::Copy)))
            .unwrap()
            .image
            .unwrap();
        let again = engine
            .drive(command(Action::Finish(ui::Output::Save)))
            .unwrap()
            .image
            .unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        let cleared = engine
            .drive(command(Action::Clear { remember: true }))
            .unwrap();
        assert_eq!(cleared.state.dimensions, [96, 170]);
        assert_eq!(cleared.state.phase, Phase::Waiting);
        assert!(engine.cached.is_none() && engine.stitch.is_none() && cleared.preview.is_none());
    }
    #[test]
    fn stopping_outside_the_area_drops_only_the_automatic_hint() {
        let mut engine = frozen();
        engine.snapshot.phase = Phase::Running;
        engine.begin_auto(command(Action::Start { automatic: true }).unwrap());
        engine.snapshot.notice = Notice::Outside;
        let stopped = engine.drive(command(Action::StopAutomatic)).unwrap();
        assert_eq!(stopped.state.automatic, Mode::Manual);
        assert_eq!(stopped.state.notice, Notice::Normal);
        assert!(engine.auto.is_none());
        engine.snapshot.notice = Notice::Uncertain;
        engine.stop_auto();
        assert_eq!(engine.snapshot.notice, Notice::Uncertain);
    }
    #[test]
    fn stale_automatic_epoch_exits_before_resolving_a_target() {
        let mut engine = frozen();
        engine.begin_auto(command(Action::Start { automatic: true }).unwrap());
        engine.epoch.fetch_add(1, Ordering::Release);
        assert_eq!(
            engine.next_step(Region::default(), true, Feedback::Unchanged),
            Some(Notice::Normal)
        );
        engine.stop.store(true, Ordering::Release);
        assert!(
            engine
                .drive(command(Action::Finish(ui::Output::Pin)))
                .is_none()
        );
    }
    #[test]
    fn settling_waits_for_a_recent_wheel_and_expires_on_uncertainty() {
        let mut engine = frozen();
        engine.snapshot.phase = Phase::Running;
        engine.last_wheel = Some(Instant::now());
        assert!(engine.settling());
        engine.last_wheel = Some(Instant::now() - Duration::from_millis(500));
        assert!(!engine.settling());
        engine.uncertain = Some(Instant::now());
        assert!(engine.settling());
        engine.last_wheel = Some(Instant::now() - auto_scroll::STEP_TIMEOUT);
        assert!(!engine.settling());
    }

    #[test]
    fn resume_revalidates_the_last_anchor_before_reporting_a_running_state() {
        let mut engine = frozen();
        engine.snapshot.notice = Notice::Lost;
        engine.snapshot.position = None;
        engine.stitch.as_mut().unwrap().invalidate_position();
        let denied = engine
            .drive_with(command(Action::Resume), |s| s.pause(Notice::Lost))
            .unwrap();
        assert_eq!(denied.state.phase, Phase::Paused);
        assert_eq!(denied.state.notice, Notice::Lost);
        assert_eq!(denied.state.position, None);
        let restored = engine
            .drive_with(command(Action::Resume), |s| {
                let frame = lexift_capture::Raster {
                    bounds: Region::new(-100, 0, -4, 170),
                    pixels: vec![0x18; 96 * 170 * 4],
                };
                let feedback = s
                    .stitch
                    .as_mut()
                    .unwrap()
                    .sample(Arc::new(frame), super::Growth::Both, &s.stop)
                    .unwrap();
                assert_eq!(feedback, Feedback::Unchanged);
            })
            .unwrap();
        assert_eq!(restored.state.phase, Phase::Running);
        assert_eq!(restored.state.position, Some(0));
        assert_eq!(restored.state.dimensions, [96, 170]);
        assert_eq!(restored.state.notice, Notice::Normal);
    }
}

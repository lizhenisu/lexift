//! One bounded capture state machine. A single pending video slot remains replaceable until the last presentation fence.
use super::audio_failure::failure;
use super::*;
use crate::{AudioFailure, AudioFault, AudioMode};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Preparing,
    Ready,
    Starting,
    Recording,
    Pausing,
    Paused,
    Resuming,
    Finishing,
    Sealed,
    Failed,
}
/// Resolve the layer before submitting the previous sample. A rejected layer
/// must leave the last accepted NV12 frame available for recovery.
enum Update {
    Repeat,
    Clean(Duration),
    Composed(Duration),
}

struct Job {
    workspace: PathBuf,
    #[cfg(feature = "prepare-profile")]
    probe: Option<Box<preparation::Host>>,
    #[cfg(feature = "prepare-profile")]
    prepare_only: bool,
    #[cfg(feature = "native-tests")]
    audio_proof: Option<guarded::AudioProof>,
    #[cfg(feature = "native-tests")]
    device_hold: Option<device_probe::Hold>,
    #[cfg(feature = "native-tests")]
    device_ticket: Option<crate::DeviceTicket>,
    runtime: Option<Runtime>,
    estimated_texture_bytes: u64,
    wake: Option<SyncSender<Message>>,
    audio: audio::Sources,
    audio_configuration: Option<(lexift_media::audio::Mode, Identity, Instant)>,
    diagnostics: diagnostics::Diagnostics,
    encoder: Option<Writer>,
    capture: Option<Capture>,
    request: Prepare,
    layer: Option<crate::layer::Active>,
    listener: Listener,
    phase: Phase,
    clock: Option<Clock>,
    origin: Instant,
    fresh: i64,
    window_epoch: u64,
    frames: u64,
    audio_target: u64,
    sequence: u64,
    current: Vec<u8>,
    next: Vec<u8>,
    pending: Vec<u8>,
    changed: bool,
    have_frame: bool,
    source_time: i64,
    progress_at: Instant,
    start_deadline: Instant,
    stop_wait: Option<Instant>,

    interrupted: Option<Interruption>,
}
impl Job {
    fn prepare(request: Prepare, listener: Listener, workspace: PathBuf) -> Self {
        Self {
            #[cfg(feature = "prepare-profile")]
            probe: None,
            #[cfg(feature = "prepare-profile")]
            prepare_only: false,
            #[cfg(feature = "native-tests")]
            audio_proof: None,
            #[cfg(feature = "native-tests")]
            device_hold: None,
            #[cfg(feature = "native-tests")]
            device_ticket: None,
            workspace,
            runtime: None,
            estimated_texture_bytes: 0,
            wake: None,
            audio: audio::Sources::default(),
            audio_configuration: None,
            diagnostics: diagnostics::Diagnostics::default(),
            encoder: None,
            capture: None,
            request,
            layer: None,
            listener,
            phase: Phase::Preparing,
            clock: None,
            origin: Instant::now(),
            fresh: 0,
            window_epoch: 0,
            frames: 0,
            audio_target: 0,
            sequence: 0,
            current: Vec::new(),
            next: Vec::new(),
            pending: Vec::new(),
            changed: true,
            have_frame: false,
            source_time: 0,
            progress_at: Instant::now(),
            start_deadline: Instant::now(),
            stop_wait: None,

            interrupted: None,
        }
    }
    fn arrival_notice(&self) -> Arc<arrival::Notice> {
        let sender = self.wake.clone();
        arrival::Notice::new(move || {
            if let Some(sender) = &sender {
                let _ = sender.try_send(Message::Wake);
            }
        })
    }
    fn begin_capture(&mut self, gate: &Mutex<Gate>) -> Result<bridge::PendingCapture> {
        let pending = Capture::begin(
            self.request.bounds,
            self.request.monitor_bounds,
            self.arrival_notice(),
            self.layer.is_some(),
            #[cfg(feature = "native-tests")]
            self.device_hold.take(),
            #[cfg(feature = "prepare-profile")]
            self.probe.as_deref_mut(),
        )
        .map_err(err)?;
        gate.lock()
            .unwrap()
            .register_capture(self.request.identity, pending.interrupt_handle())?;
        Ok(pending)
    }
    fn accept_capture(&mut self, pending: bridge::PendingCapture) -> Result<()> {
        self.capture = Some(
            pending
                .wait(
                    #[cfg(feature = "prepare-profile")]
                    self.probe.as_deref_mut(),
                )
                .map_err(err)?,
        );
        Ok(())
    }
    fn authorize(&mut self, gate: &Mutex<Gate>, finishing: bool) -> Result<()> {
        if self.capture.is_none() {
            let pending = self.begin_capture(gate)?;
            self.accept_capture(pending)?;
        }
        self.capture
            .as_mut()
            .ok_or(Error::SourceLost)?
            .check_device(true)
            .map_err(err)?;
        exclusions(&self.request)?;
        self.fresh = self
            .capture
            .as_mut()
            .ok_or(Error::SourceLost)?
            .authorize(finishing)
            .map_err(err)?;
        Ok(())
    }

    /// Called only for a validated, admitted even region. The worker
    /// mapping is the third BGRA allocation and never aliases these two.
    fn allocate_frames(&mut self, w: u32, h: u32) {
        self.current = vec![0; w as usize * h as usize * 4];
        self.next = vec![0; self.current.len()];
        self.pending = vec![0; w as usize * h as usize * 3 / 2];
    }

    fn initialize(&mut self, gate: &Mutex<Gate>) -> Result<()> {
        self.request.validate()?;
        exclusions(&self.request)?;
        #[cfg(feature = "native-tests")]
        {
            self.audio_proof = guarded::AudioProof::new(&self.workspace, &self.request);
            if self.device_hold.is_none() && guarded::device_timeout(&self.workspace, &self.request)
            {
                let (hold, ticket) = device_probe::Hold::arm(&self.request)?;
                self.device_hold = Some(hold);
                self.device_ticket = Some(ticket);
            }
        }
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut self.probe {
            profile.stamp(preparation::Phase::Checked);
        }
        // Only create the worker and its device here. Opening a target and
        // starting capture require a later, separately validated command.
        let pending = self.begin_capture(gate)?;
        #[cfg(feature = "native-tests")]
        if guarded::missing_media(&self.workspace, &self.request) {
            // Resolve the real missing-library error with a live, unarmed
            // worker. Do not report successful recovery if the process
            // was already gone or survived the ordinary drop path.
            let missing = Runtime::missing_for_test();
            pending.verify_exit().map_err(|_| Error::Stale)?;
            missing?;
            return Err(Error::Stale);
        }
        self.runtime = Some(Runtime::start()?);
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut self.probe {
            profile.stamp(preparation::Phase::Runtime);
        }
        let b = self.request.bounds;
        let (w, h) = ((b.right - b.left) as u32, (b.bottom - b.top) as u32);
        self.runtime
            .as_ref()
            .ok_or(Error::Unavailable)?
            .validate(w, h, self.request.video)?;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut self.probe {
            profile.stamp(preparation::Phase::Validated);
        }
        self.allocate_frames(w, h);
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut self.probe {
            profile.stamp(preparation::Phase::Buffers);
        }
        // The monitor and adapter have been checked. The user may request
        // Start, but the worker can only prepare its device until then.
        // Surface driver failure even if the user never presses Start.
        self.accept_capture(pending)?;
        self.capture
            .as_mut()
            .ok_or(Error::SourceLost)?
            .check_device(false)
            .map_err(err)?;
        self.phase = Phase::Ready;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = self.probe.take() {
            profile.ready(self.request.identity)?;
        }
        (self.listener)(Notice::Prepared(self.request.identity));
        Ok(())
    }
    fn fail(&mut self, error: Error) {
        self.phase = Phase::Failed;
        self.layer.take();
        self.capture.take();
        self.audio = audio::Sources::default();
        self.encoder.take();
        self.audio_configuration = None;
        self.runtime.take();
        self.current = Vec::new();
        self.next = Vec::new();
        self.pending = Vec::new();

        (self.listener)(Notice::Failed {
            identity: self.request.identity,
            error,
        });
    }
    fn progress(&mut self) {
        if let Some(clock) = &self.clock {
            self.sequence += 1;
            (self.listener)(Notice::Progress(Progress {
                session: self.request.identity.session,
                operation: self.request.identity.operation,
                sequence: self.sequence,
                active_time: clock.active(self.origin.elapsed()),
                submitted_frames: self.frames.saturating_sub(1),
            }));
            self.progress_at = Instant::now();
        }
    }
    fn control(
        &mut self,
        id: Identity,
        action: Control,
        window_epoch: u64,
        presentation: Option<crate::service::PresentationWait>,
        gate: &Mutex<Gate>,
    ) -> Result<()> {
        #[cfg(feature = "prepare-profile")]
        if self.prepare_only {
            // Cancellation and shutdown retire through the existing gate.
            // No audio configuration, encoder or frame grant is possible.
            return Err(Error::PermissionDenied);
        }
        if id.session != self.request.identity.session
            || id.operation != self.request.identity.operation
            || id.request < self.request.identity.request
        {
            return Ok(());
        }
        self.request.identity = id;
        #[cfg(feature = "native-tests")]
        if let Some(proof) = self.audio_proof.as_mut() {
            proof.action(action)?;
        }
        if let Control::Interrupt(reason) = action {
            self.diagnostics.stopping = Some(Instant::now());
            self.audio.stop();
            self.capture.take();
            if let Some(clock) = &mut self.clock {
                clock.stop(self.origin.elapsed());
            }
            self.interrupted.get_or_insert(reason);
            self.phase = Phase::Finishing;
            return Ok(());
        }
        if let Some(reason) = self.interrupted {
            if action == Control::Finish {
                self.audio.stop();
                self.capture.take();
                self.phase = Phase::Finishing;
                return Ok(());
            }
            (self.listener)(Notice::Interrupted {
                identity: id,
                reason,
            });
            return Ok(());
        }
        match (self.phase, action) {
            (Phase::Ready, Control::ConfigureVideo(video)) => {
                if self.audio_configuration.is_some() {
                    return Err(Error::new("Recording audio preparation is pending"));
                }
                let b = self.request.bounds;
                let result = self
                    .runtime
                    .as_ref()
                    .ok_or(Error::Unavailable)?
                    .validate((b.right - b.left) as u32, (b.bottom - b.top) as u32, video)
                    .map(|()| video);
                if result.is_ok() {
                    self.request.video = video;
                }
                (self.listener)(Notice::VideoConfigured {
                    identity: id,
                    result,
                });
            }
            (Phase::Ready, Control::ConfigureAudio(mode)) => {
                if self.audio_configuration.is_some() {
                    return Err(Error::new("Recording audio preparation is pending"));
                }
                match self.audio.prepare(mode) {
                    Ok(()) => self.audio_configuration = Some((mode, id, Instant::now())),
                    Err(error) => {
                        self.audio.retain(self.audio.mode);
                        (self.listener)(Notice::AudioConfigured {
                            devices: self.audio.devices(),
                            identity: id,
                            result: Err(error),
                        });
                    }
                }
            }
            (Phase::Ready, Control::Start) => {
                self.window_epoch = window_epoch;
                self.diagnostics.started = Some(Instant::now());
                #[cfg(feature = "native-tests")]
                {
                    self.diagnostics.opening = guarded::Opening {
                        control: qpc_100ns().unwrap_or_default(),
                        ..Default::default()
                    };
                }
                if self.audio_configuration.is_some() {
                    return Err(Error::new("Recording audio preparation is pending"));
                }
                let b = self.request.bounds;
                let prepared = (|| -> Result<()> {
                    if let Some(input) = self.audio.preparing(self.audio.mode)? {
                        return Err(failure(input, AudioFault::InitializationFailed));
                    }
                    exclusions(&self.request)?;
                    // Only after the explicit Start and exclusion check.
                    // A failed writer must retire this worker without ever
                    // issuing BEGIN. Retry creates a fresh worker below.
                    if let Some(capture) = &mut self.capture {
                        capture.bind().map_err(err)?;
                    }
                    self.encoder = Some(Writer::new(
                        &self.workspace,
                        b.width(),
                        b.height(),
                        self.audio.mode,
                        self.request.video,
                    )?);
                    #[cfg(feature = "native-tests")]
                    {
                        self.diagnostics.opening.writer = qpc_100ns().unwrap_or_default();
                    }
                    Ok(())
                })();
                // Wait even on a failed bind or writer. Its rejection belongs
                // to the very same Start, not to a closing or replaced UI.
                if let Some(wait) = presentation {
                    wait.confirm(gate, id, window_epoch)?;
                }
                let started = prepared.and_then(|()| {
                    self.authorize(gate, false)?;
                    #[cfg(feature = "native-tests")]
                    {
                        self.diagnostics.opening.permit = self.fresh;
                        self.diagnostics.opening.grant = qpc_100ns().unwrap_or_default();
                    }
                    Ok(())
                });
                if let Err(error) = started {
                    self.capture.take();
                    self.encoder.take();
                    #[cfg(feature = "native-tests")]
                    if let Some(ticket) = self.device_ticket.take() {
                        ticket.rejected()?;
                        if error != Error::SourceLost {
                            return Err(Error::Stale);
                        }
                    }
                    (self.listener)(Notice::StartRejected {
                        identity: id,
                        error,
                    });
                    return Ok(());
                }
                self.estimated_texture_bytes = self.capture.as_ref().unwrap().texture_bytes();
                self.audio.start();
                self.phase = Phase::Starting;
                self.start_deadline = Instant::now() + Duration::from_secs(5);
            }
            (Phase::Recording, Control::Pause) => {
                self.audio.stop();
                self.clock.as_mut().unwrap().pause(self.origin.elapsed());
                self.capture.take();
                self.phase = Phase::Pausing;
            }
            (Phase::Paused, Control::Resume) => {
                self.window_epoch = window_epoch;
                self.audio.clear_segment();
                self.authorize(gate, false)?;
                self.audio.start();
                self.phase = Phase::Resuming;
                self.start_deadline = Instant::now() + Duration::from_secs(5);
            }
            (
                Phase::Recording | Phase::Paused | Phase::Resuming | Phase::Starting,
                Control::Finish,
            ) => {
                self.diagnostics.stopping = Some(Instant::now());
                if self.frames == 0 {
                    return Err(Error::new("Recording has no accepted frames"));
                }
                // The final presentation fence precedes this command. Waiting
                // for a fresh WGC tail must not extend the recorded duration.
                self.window_epoch = window_epoch;
                self.clock.as_mut().unwrap().stop(self.origin.elapsed());
                self.audio.stop();
                if self.authorize(gate, true).is_err() {
                    self.capture.take();
                    self.interrupted = Some(Interruption::CaptureUnavailable);
                    self.phase = Phase::Finishing;
                    return Ok(());
                }
                #[cfg(feature = "native-tests")]
                {
                    self.diagnostics.final_grant = Some(Instant::now());
                }
                self.phase = Phase::Finishing;
                self.start_deadline = Instant::now() + Duration::from_secs(5);
            }
            (_, Control::Cancel) => {}
            _ => return Err(Error::new("Recording control is unavailable in this phase")),
        }
        Ok(())
    }
    fn seal(&mut self, interrupted: Option<Interruption>) -> Result<()> {
        // End permission first. The child can release D3D and WGC while
        // the encoder submits our last owned sample. The recording is not
        // acknowledged until the producer and its pipe reader have retired.
        #[cfg(feature = "native-tests")]
        let tail_at = Instant::now();
        let mut closing = self.capture.take();
        self.layer.take();
        if let Some(producer) = &mut closing {
            let _ = producer.request_exit();
        }
        self.audio.stop();
        if self.frames == 0 {
            return Err(Error::new("Recording has no accepted frames"));
        }
        let (pts, duration) = self
            .clock
            .as_ref()
            .unwrap()
            .sample(self.frames - 1)
            .unwrap();
        self.submit_pending(pts, duration, true)?;
        let finalize_started = Instant::now();
        self.observe_encoded();
        #[cfg(feature = "native-tests")]
        if guarded::active(guarded::Fault::Finalize) {
            return Err(Error::Finalize);
        }
        let artifact = self
            .encoder
            .take()
            .ok_or(Error::Unavailable)?
            .finish(interrupted)?;
        let writer_done = Instant::now();
        let finalize = writer_done.duration_since(finalize_started);
        drop(closing);
        #[cfg(feature = "native-tests")]
        let retired = Instant::now();
        #[cfg(feature = "native-tests")]
        let sealed_qpc = qpc_100ns().ok();
        #[cfg(feature = "native-tests")]
        if let Some(sealed) = sealed_qpc {
            guarded::ink_tail(
                &self.workspace,
                &self.request,
                guarded::InkTail {
                    slot: &self.pending,
                    frames: self.frames,
                    pts,
                    fresh: self.fresh,
                    source: self.source_time,
                    sealed,
                    interrupted,
                },
            );
        }
        let audio_samples = self.audio.written;
        self.audio = audio::Sources::default();
        self.phase = Phase::Sealed;
        self.current = Vec::new();
        self.next = Vec::new();
        self.pending = Vec::new();
        self.runtime.take();
        let d = &self.diagnostics;
        let metrics = Metrics {
            source_frames: d.source_frames,
            content_updates: d.content_updates,
            audio_samples,
            first_submitted: d.first_submitted,
            first_encoded: d.first_encoded,
            finalize,
            stop_to_sealed: d.stopping.map(|t| t.elapsed()),
            #[cfg(feature = "native-tests")]
            stop_checkpoints_us: d.stopping.zip(d.final_grant).map(|(stop, grant)| {
                [grant, tail_at, finalize_started, writer_done, retired].map(|at| {
                    u32::try_from(at.duration_since(stop).as_micros()).unwrap_or(u32::MAX)
                })
            }),
            read_p95_ms: d.read.p95_ms(),
            delivery_p95_ms: d.delivery.p95_ms(),
            conversion_p95_ms: d.conversion.p95_ms(),
            submit_p95_ms: d.submit.p95_ms(),
            estimated_texture_bytes: self.estimated_texture_bytes,
        };
        #[cfg(feature = "native-tests")]
        guarded::timing(
            &self.workspace,
            &self.request,
            d.first_encoded_qpc,
            sealed_qpc,
            &d.opening,
        );
        (self.listener)(Notice::Finished {
            identity: self.request.identity,
            artifact,
            metrics,
        });
        Ok(())
    }
    fn tick(&mut self, gate: &Mutex<Gate>) -> Result<()> {
        if self.phase == Phase::Ready
            && let Some(source) = &mut self.capture
        {
            source.check_device(false).map_err(err)?;
        }
        if let Some((mode, identity, since)) = self.audio_configuration {
            let result = self
                .audio
                .preparing(mode)
                .and_then(|pending| match pending {
                    None => Ok(Some(mode)),
                    Some(input) if since.elapsed() >= Duration::from_secs(5) => {
                        Err(failure(input, AudioFault::InitializationFailed))
                    }
                    Some(_) => Ok(None),
                });
            match result {
                Ok(None) => return Ok(()),
                Ok(Some(mode)) => {
                    self.audio.mode = mode;
                    self.audio.retain(mode);
                    self.audio_configuration = None;
                    (self.listener)(Notice::AudioConfigured {
                        devices: self.audio.devices(),
                        identity,
                        result: Ok(mode),
                    });
                }
                Err(error) => {
                    self.audio.retain(self.audio.mode);
                    self.audio_configuration = None;
                    (self.listener)(Notice::AudioConfigured {
                        devices: self.audio.devices(),
                        identity,
                        result: Err(error),
                    });
                }
            }
        }
        if matches!(
            self.phase,
            Phase::Starting
                | Phase::Recording
                | Phase::Pausing
                | Phase::Paused
                | Phase::Resuming
                | Phase::Finishing
        ) {
            self.audio.collect()?;
        }
        if self.phase == Phase::Paused {
            return self.refresh_pause(gate);
        }
        if matches!(self.phase, Phase::Pausing | Phase::Finishing) {
            if !self.audio_stopped(Instant::now())? {
                return Ok(());
            }
            // Stop publishes tail PCM before its stopped flag. Observe the
            // flag before the second drain. Both drains and both transitions
            // go through the same interruption handler.
            self.audio.collect()?;
            if self.phase == Phase::Pausing {
                self.write_audio_to(
                    self.frames * 48_000 / u64::from(self.request.video.frame_rate.get()),
                )?;
                self.phase = Phase::Paused;
                self.progress();
                (self.listener)(Notice::Paused(self.request.identity));
                return self.refresh_pause(gate);
            }
        }
        if self.phase == Phase::Finishing && self.capture.is_none() {
            return self.seal(self.interrupted);
        }
        if self.phase == Phase::Recording {
            self.write_ready_audio()?;
        }
        if matches!(
            self.phase,
            Phase::Starting | Phase::Resuming | Phase::Recording
        ) && !self.audio_started(Instant::now())?
        {
            return Ok(());
        }
        if !matches!(
            self.phase,
            Phase::Starting | Phase::Recording | Phase::Resuming | Phase::Finishing
        ) {
            return Ok(());
        }
        let capture = self
            .capture
            .as_mut()
            .ok_or_else(|| Error::new("Recording capture is unavailable"))?;
        let result = protected_sample(
            || gate.lock().unwrap().window_ticket(self.request.identity),
            || exclusions(&self.request),
            |epoch| {
                if epoch != self.window_epoch {
                    if self.phase != Phase::Recording {
                        return Err(windows::core::Error::from_hresult(
                            windows::Win32::Foundation::E_ACCESSDENIED,
                        ));
                    }
                    // Reuse the device, but never the previous WGC frame pool.
                    // The encoder and both media clocks stay in the same segment.
                    self.fresh = capture.refresh()?;
                    self.window_epoch = epoch;
                }
                capture.read(&mut self.next, self.fresh, self.phase == Phase::Finishing)
            },
        );
        #[cfg(feature = "native-tests")]
        let result = if guarded::active(guarded::Fault::SourceClosed) {
            Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::RO_E_CLOSED,
            ))
        } else if guarded::active(guarded::Fault::DisplayChanged) {
            Err(windows::core::Error::new(
                windows::Win32::Foundation::E_FAIL,
                "layout",
            ))
        } else if guarded::active(guarded::Fault::CaptureLost) {
            Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ))
        } else {
            result
        };
        match result {
            Ok(Some(timing)) => {
                if timing.source_100ns < self.source_time {
                    return Err(Error::new("Recording source clock moved backwards"));
                }
                self.source_time = timing.source_100ns;
                self.diagnostics.source_frames += 1;
                self.diagnostics.delivery.record(timing.received.elapsed());
                self.diagnostics
                    .read
                    .record(Duration::from_secs_f64(timing.read_ms / 1000.));
                self.have_frame = true;
                if self.current != self.next {
                    std::mem::swap(&mut self.current, &mut self.next);
                    self.changed = true;
                }
                if self.phase == Phase::Finishing {
                    let now = self.origin.elapsed();
                    self.clock.as_mut().unwrap().stop(now);
                    let target = self.clock.as_ref().unwrap().frames(now).max(self.frames);
                    // Repeat the previously accepted pixels for late slots, then
                    // encode the freshly presented content exactly at the tail.
                    while self.frames < target {
                        self.write_pixels(Update::Repeat)?;
                    }
                    match self.resolve_frame(gate) {
                        Ok(Some(update)) => self.install(update),
                        Ok(None) => return self.seal(Some(Interruption::CaptureUnavailable)),
                        Err(error) => return self.layer_failed(error),
                    }
                    return self.seal(None);
                }
                if self.phase == Phase::Starting {
                    #[cfg(feature = "native-tests")]
                    {
                        self.diagnostics.opening.first_frame = qpc_100ns().unwrap_or_default();
                    }
                    // Media time zero is the WGC sample's QPC, not the later
                    // moment GPU readback/initialization happened to finish.
                    let offset = lexift_media::clock::capture_offset(
                        qpc_100ns().map_err(err)?,
                        timing.source_100ns,
                        self.request.video.frame_rate.get(),
                    )
                    .ok_or_else(|| Error::new("Invalid recording capture timestamp"))?;
                    let observed = Instant::now();
                    self.origin = if offset >= 0 {
                        observed.checked_sub(Duration::from_nanos(offset as u64))
                    } else {
                        observed.checked_add(Duration::from_nanos(offset.unsigned_abs()))
                    }
                    .ok_or_else(|| Error::new("Recording capture timestamp overflow"))?;
                    self.clock = Clock::new(self.request.video.frame_rate.get(), Duration::ZERO);
                    self.audio.segment(timing.source_100ns, 0);
                    self.phase = Phase::Recording;
                    (self.listener)(Notice::Started(self.request.identity));
                } else if self.phase == Phase::Resuming {
                    let offset = lexift_media::clock::capture_offset(
                        qpc_100ns().map_err(err)?,
                        timing.source_100ns,
                        self.request.video.frame_rate.get(),
                    )
                    .ok_or_else(|| Error::new("Invalid recording capture timestamp"))?;
                    let now = self.origin.elapsed();
                    let at = if offset >= 0 {
                        now.checked_sub(Duration::from_nanos(offset as u64))
                    } else {
                        now.checked_add(Duration::from_nanos(offset.unsigned_abs()))
                    }
                    .ok_or_else(|| Error::new("Recording capture predates media origin"))?;
                    self.clock.as_mut().unwrap().resume(at);
                    let sample = self.clock.as_ref().unwrap().audio_sample(at)?;
                    self.audio.segment(timing.source_100ns, sample);
                    self.phase = Phase::Recording;
                    (self.listener)(Notice::Resumed(self.request.identity));
                }
            }
            Ok(None) => {}
            Err(e) => {
                let reason = if e.code() == windows::Win32::Foundation::RO_E_CLOSED {
                    Interruption::CaptureClosed
                } else if e.message().contains("layout") {
                    Interruption::LayoutChanged
                } else {
                    Interruption::CaptureUnavailable
                };
                let finishing = self.phase == Phase::Finishing;
                self.capture.take();
                self.interrupted = Some(reason);
                if let Some(clock) = self.clock.as_mut() {
                    clock.stop(self.origin.elapsed());
                }
                if finishing {
                    return self.seal(Some(reason));
                }
                (self.listener)(Notice::Interrupted {
                    identity: self.request.identity,
                    reason,
                });
                // Core issues Finish with its new request identity; no more source frames are accepted.
                self.phase = Phase::Paused;
                return Ok(());
            }
        }
        if self.phase == Phase::Finishing && Instant::now() >= self.start_deadline {
            return self.seal(Some(Interruption::CaptureUnavailable));
        }
        if matches!(self.phase, Phase::Starting | Phase::Resuming) {
            if Instant::now() >= self.start_deadline {
                return Err(Error::new("Fresh recording frame timed out"));
            }
            return Ok(());
        }
        if !self.have_frame {
            return Ok(());
        }
        let clock = self.clock.as_ref().unwrap();
        let now = self.origin.elapsed();
        if clock.backlog_exceeded(now, self.frames) {
            self.capture.take();
            self.audio.stop();
            self.clock.as_mut().unwrap().stop(now);
            self.interrupted = Some(Interruption::CaptureUnavailable);
            self.phase = Phase::Paused;
            (self.listener)(Notice::Interrupted {
                identity: self.request.identity,
                reason: Interruption::CaptureUnavailable,
            });
            return Ok(());
        }
        // Keep the existing single tail slot available for a fresh arrival.
        // Sampling an unchanged source immediately at every CFR boundary can
        // alias two independent 60Hz clocks into duplicate/dropped pairs. A
        // static/late source still advances at the next absolute frame deadline.
        if clock.frame_ready(now, self.frames, self.changed) {
            let update = if self.phase == Phase::Finishing {
                Update::Repeat
            } else {
                match self.resolve_frame(gate) {
                    Ok(Some(update)) => update,
                    Ok(None) => return Ok(()),
                    Err(error) => return self.layer_failed(error),
                }
            };
            self.write_pixels(update)?;
        }
        if self.progress_at.elapsed() >= Duration::from_millis(250) {
            self.progress();
        }
        Ok(())
    }
    fn refresh_pause(&mut self, gate: &Mutex<Gate>) -> Result<()> {
        if self.interrupted.is_some() || !self.have_frame {
            return Ok(());
        }
        let Some(layer) = &mut self.layer else {
            return Ok(());
        };
        let owner = self.request.identity;
        let Some(window_epoch) = gate.lock().unwrap().take_repaint(owner) else {
            return Ok(());
        };
        let sample = crate::LayerSample {
            owner,
            region: self.request.bounds,
            window_epoch,
            source_100ns: self.source_time,
            changed: false,
            finishing: false,
            preview_only: true,
        };
        // No media clock advance, device access, cursor read, or writes to
        // the retained NV12 tail while the user is editing a paused scene.
        if let Err(error) = layer.render(sample, &self.current, &mut self.next) {
            return self.layer_failed(error);
        }
        Ok(())
    }

    /// A live render is allowed to use only the current, clean WGC crop.
    /// Never feed a composed image into a later lens, eraser or mosaic.
    fn resolve_frame(&mut self, gate: &Mutex<Gate>) -> Result<Option<Update>> {
        use crate::{LayerOutput, LayerSample};
        let started = Instant::now();
        let region = self.request.bounds;
        let output = if let Some(layer) = &mut self.layer {
            let owner = self.request.identity;
            let valid = || gate.lock().unwrap().window_ticket(owner);
            let epoch = self.window_epoch;
            if valid()? != Some(epoch) {
                return Ok(None);
            }
            let sample = LayerSample {
                owner,
                region,
                window_epoch: epoch,
                source_100ns: self.source_time,
                changed: self.changed,
                finishing: self.phase == Phase::Finishing,
                preview_only: false,
            };
            // The next WGC receive replaces its full destination. Use that
            // storage as scratch here instead of keeping a third BGRA image.
            let source = layer.render(sample, &self.current, &mut self.next)?;
            if valid()? != Some(epoch) {
                self.changed = true;
                return Ok(None);
            }
            source
        } else if self.changed {
            LayerOutput::Source
        } else {
            LayerOutput::Unchanged
        };
        Ok(match output {
            LayerOutput::Superseded => {
                self.changed = true;
                None
            }
            LayerOutput::Unchanged => Some(Update::Repeat),
            LayerOutput::Source => Some(Update::Clean(started.elapsed())),
            LayerOutput::Composed => Some(Update::Composed(started.elapsed())),
        })
    }

    /// A single replaceable slot is sufficient once the previous sample has
    /// been submitted (or the final presentation replaces it). Conversion
    /// time excludes the intervening writer and audio drain.
    fn install(&mut self, update: Update) {
        let (pixels, render) = match update {
            Update::Repeat => return,
            Update::Clean(elapsed) => (&self.current, elapsed),
            Update::Composed(elapsed) => (&self.next, elapsed),
        };
        let started = Instant::now();
        let region = self.request.bounds;
        nv12(
            pixels,
            (region.right - region.left) as usize,
            (region.bottom - region.top) as usize,
            &mut self.pending,
        );
        self.diagnostics
            .conversion
            .record(render + started.elapsed());
        self.diagnostics.content_updates += 1;
        self.changed = false;
    }

    /// A failed mask is a capture interruption, never permission to encode
    /// the unprocessed frame. Preserve the existing pending video sample.
    fn layer_failed(&mut self, error: Error) -> Result<()> {
        if self.frames == 0 {
            return Err(error);
        }
        let reason = Interruption::CaptureUnavailable;
        if self.phase == Phase::Finishing {
            return self.seal(Some(reason));
        }
        self.capture.take();
        self.audio.stop();
        if let Some(clock) = self.clock.as_mut() {
            clock.stop(self.origin.elapsed());
        }
        self.interrupted = Some(reason);
        self.phase = Phase::Paused;
        (self.listener)(Notice::Interrupted {
            identity: self.request.identity,
            reason,
        });
        Ok(())
    }
    fn write_pixels(&mut self, update: Update) -> Result<()> {
        // Keep one unsubmitted slot so Finish can install the final presented
        // annotation frame without adding pause time or rewriting encoded samples.
        if self.frames > 0 {
            let (pts, duration) = self
                .clock
                .as_ref()
                .unwrap()
                .sample(self.frames - 1)
                .ok_or_else(|| Error::new("Recording timeline overflow"))?;
            self.submit_pending(pts, duration, false)?;
        }
        self.install(update);
        self.frames += 1;
        Ok(())
    }
    fn submit_pending(&mut self, pts: i64, duration: i64, final_audio: bool) -> Result<()> {
        let end = ((pts + duration) as u128 * 48_000).div_ceil(10_000_000) as u64;
        self.audio_target = end;
        if final_audio {
            // The stop/drain fence has completed. Apply the explicit tail
            // padding rule without re-entering the running backlog guard.
            self.write_audio_to(end)?;
        } else {
            self.write_ready_audio()?;
        }
        let started = Instant::now();
        #[cfg(feature = "native-tests")]
        {
            use guarded::{Fault, active};
            if active(Fault::Write) {
                return Err(Error::Encode);
            }
            for (f, ms) in [
                (Fault::Delay20, 20),
                (Fault::Delay50, 50),
                (Fault::Delay100, 100),
            ] {
                if active(f) {
                    std::thread::sleep(Duration::from_millis(ms));
                }
            }
        }
        self.encoder
            .as_ref()
            .unwrap()
            .write(&self.pending, pts, duration)?;
        self.diagnostics.submit.record(started.elapsed());
        if self.diagnostics.first_submitted.is_none() {
            self.diagnostics.first_submitted = self.diagnostics.started.map(|s| s.elapsed());
            #[cfg(feature = "native-tests")]
            {
                self.diagnostics.opening.submitted = qpc_100ns().unwrap_or_default();
            }
        }
        self.observe_encoded();
        Ok(())
    }
    fn write_audio_to(&mut self, target: u64) -> Result<()> {
        if self.audio.mode == lexift_media::audio::Mode::Silent {
            return Ok(());
        }
        // The tick/stop boundary collects once. Rendering never calls back into
        // a source that could fail midway through submitting an accepted frame.
        while self.audio.written < target {
            let count = (target - self.audio.written).min(480) as usize;
            let samples = self.audio.render(count)?;
            self.encoder
                .as_ref()
                .unwrap()
                .write_audio(&samples, self.audio.written)?;
            self.audio.written += count as u64;
        }
        Ok(())
    }
    fn write_ready_audio(&mut self) -> Result<()> {
        if self.audio.mode == lexift_media::audio::Mode::Silent {
            return Ok(());
        }
        if self.audio_target.saturating_sub(self.audio.written) > 24_000 {
            return Err(failure(self.audio.mode, AudioFault::Backlog));
        }
        let now = qpc_100ns().map_err(err)?;
        while self.audio.written < self.audio_target {
            let requested = (self.audio_target - self.audio.written).min(480) as usize;
            let count = self.audio.ready_count(requested, now);
            if count == 0 {
                break;
            }
            self.write_audio_to(self.audio.written + count as u64)?;
        }
        Ok(())
    }
    fn audio_stopped(&mut self, now: Instant) -> Result<bool> {
        if let Some(input) = self.audio.stopping()? {
            let waiting = *self.stop_wait.get_or_insert(now);
            if now.saturating_duration_since(waiting) >= AUDIO_RESPONSE_LIMIT {
                return Err(failure(input, AudioFault::Unresponsive));
            }
            return Ok(false);
        }
        self.stop_wait = None;
        Ok(true)
    }
    fn audio_started(&self, now: Instant) -> Result<bool> {
        if let Some(input) = self.audio.starting()? {
            if self.phase == Phase::Recording {
                return Err(failure(input, AudioFault::DeviceDisconnected));
            }
            if now >= self.start_deadline {
                return Err(failure(input, AudioFault::InitializationFailed));
            }
            return Ok(false);
        }
        if self.phase != Phase::Recording && !self.audio.media_ready() {
            if now >= self.start_deadline {
                return Err(failure(AudioMode::Microphone, AudioFault::NoSamples));
            }
            return Ok(false);
        }
        Ok(true)
    }

    // Returning a reason means Finish was already requested and must seal
    // immediately. Other phases wait for the host's next request identity.
    fn audio_interrupted(&mut self, cause: AudioFailure) -> Option<Interruption> {
        self.stop_wait = None;
        self.audio.stop();
        self.audio.retire_sources();
        self.capture.take();
        if self.phase == Phase::Starting {
            // A rejected start must not let a later retry reuse validated PCM
            // from the retired endpoint as its new readiness acknowledgement.
            self.audio.clear_segment();
            self.encoder.take();

            self.phase = Phase::Ready;
            (self.listener)(Notice::StartRejected {
                identity: self.request.identity,
                error: Error::AudioCapture(cause),
            });
            return None;
        }
        if let Some(clock) = &mut self.clock {
            clock.stop(self.origin.elapsed());
        }
        let reason = Interruption::Audio(cause);
        self.interrupted = Some(reason);
        if self.phase == Phase::Finishing {
            return Some(reason);
        }
        self.phase = Phase::Paused;
        (self.listener)(Notice::Interrupted {
            identity: self.request.identity,
            reason,
        });
        None
    }
    fn observe_encoded(&mut self) {
        if self.diagnostics.first_encoded.is_some()
            || self.diagnostics.encoded_statistics_unavailable
        {
            return;
        }
        // Observe at existing sample/finalization boundaries, without another
        // polling loop. Optional statistics cannot fail a working recording.
        match self.encoder.as_ref().unwrap().encoded_samples() {
            Ok(0) => {}
            Ok(_) => {
                self.diagnostics.first_encoded = self.diagnostics.started.map(|s| s.elapsed());
                #[cfg(feature = "native-tests")]
                {
                    self.diagnostics.first_encoded_qpc = qpc_100ns().ok();
                }
            }
            Err(_) => self.diagnostics.encoded_statistics_unavailable = true,
        }
    }
}

impl Job {
    fn wake_after(&self) -> Option<Duration> {
        if self.audio_configuration.is_some()
            || matches!(
                self.phase,
                Phase::Starting | Phase::Pausing | Phase::Resuming | Phase::Finishing
            )
        {
            return Some(Duration::from_millis(5));
        }
        if self.phase == Phase::Ready {
            return self.capture.as_ref().and_then(Capture::device_deadline);
        }
        if self.phase != Phase::Recording {
            return None;
        }
        // FrameArrived normally wakes us first. Static sources wake at the
        // next absolute CFR boundary, not an always-on timer.
        let clock = self.clock.as_ref()?;
        let elapsed = clock.active(self.origin.elapsed());
        let next = clock.sample(self.frames)?.0;
        let interval =
            Duration::from_nanos(1_000_000_000 / u64::from(self.request.video.frame_rate.get()));
        let due = Duration::from_nanos((next as u64).saturating_mul(100));
        let next = if due <= elapsed
            && !clock.frame_ready(self.origin.elapsed(), self.frames, self.changed)
        {
            due.saturating_add(interval)
        } else {
            due
        };
        Some(
            next.saturating_sub(elapsed)
                .clamp(Duration::from_micros(500), Duration::from_millis(22)),
        )
    }
}

pub(crate) fn run(
    receiver: Receiver<Message>,
    sender: SyncSender<Message>,
    gate: Arc<Mutex<Gate>>,
    workspace: PathBuf,
) {
    let mut job: Option<Job> = None;
    loop {
        let message = match job.as_ref().and_then(Job::wake_after) {
            Some(wait) => receiver.recv_timeout(wait),
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let cancelled = gate.lock().unwrap().cancelling;
        match message {
            Ok(Message::Prepare {
                request,
                listener,
                layer,
                #[cfg(feature = "native-tests")]
                device_hold,
                #[cfg(feature = "prepare-profile")]
                probe,
            }) => {
                let mut next = Job::prepare(request, listener, workspace.clone());
                #[cfg(feature = "prepare-profile")]
                if let Some(mut probe) = probe {
                    probe.stamp(preparation::Phase::Dispatch);
                    next.prepare_only = true;
                    next.probe = Some(probe);
                }
                #[cfg(feature = "native-tests")]
                {
                    next.device_hold = device_hold;
                }
                next.layer = layer;
                next.wake = Some(sender.clone());
                if !cancelled && let Err(error) = next.initialize(&gate) {
                    next.fail(error);
                }
                job = Some(next)
            }
            Ok(Message::Control(id, action, epoch, presentation)) => {
                if !cancelled
                    && let Some(current) = &mut job
                    && let Err(e) = current.control(id, action, epoch, presentation, &gate)
                {
                    current.fail(e);
                }
            }
            Ok(Message::Wake) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let release = {
            let g = gate.lock().unwrap();
            if g.cancelling && job.is_some() {
                g.latest
            } else {
                None
            }
        };
        if let Some(id) = release {
            let listener = job.as_ref().unwrap().listener.clone();
            drop(job.take());
            gate.lock().unwrap().latest = None;
            listener(Notice::Retired(id));
        } else if let Some(current) = job.as_mut()
            && let Err(error) = current.tick(&gate)
        {
            if let Error::AudioCapture(cause) = error {
                if let Some(reason) = current.audio_interrupted(cause)
                    && let Err(e) = current.seal(Some(reason))
                {
                    current.fail(e)
                }
            } else {
                current.fail(error);
            }
        }
        let callback = {
            let mut g = gate.lock().unwrap();
            if g.latest.is_none() && job.is_none() {
                g.shutdown.take()
            } else {
                None
            }
        };
        if let Some(done) = callback {
            done();
            return;
        }
    }
}

#[cfg(all(test, not(feature = "native-tests")))]
mod audio_tests;

#[cfg(test)]
mod frame_tests;

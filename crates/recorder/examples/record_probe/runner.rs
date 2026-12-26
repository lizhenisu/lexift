use lexift_capture::Rect;
use lexift_media::{Destination, Export, Format};
use lexift_recorder::*;
use std::{
    env, fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub(super) struct Camera {
    host: Recorder,
    sources: [isize; 2],
    pid: u32,
    out: PathBuf,
    seq: u64,
}
#[cfg(feature = "prepare-profile")]
mod preparation;
mod resilience;
#[cfg(feature = "heap-stats")]
mod soak;
fn next(id: &mut Identity) -> Identity {
    id.request += 1;
    *id
}
fn receive(rx: &Receiver<Notice>, name: &'static str) -> Result<Notice> {
    receive_progress(rx, name, &mut None)
}
fn receive_progress(
    rx: &Receiver<Notice>,
    name: &'static str,
    progress: &mut Option<Duration>,
) -> Result<Notice> {
    loop {
        match rx
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| Error::new(name))?
        {
            Notice::Progress(p) => *progress = Some(p.active_time),
            Notice::Failed { error, .. } | Notice::StartRejected { error, .. } => {
                return Err(error);
            }
            other => return Ok(other),
        }
    }
}

// Keep the observer on the controller side. No new notices, extra frame
// reads or clock adjustments in the recorder. A Progress timestamp is
// sampled slightly before receipt, so its derived offsets are estimates.
#[derive(Default)]
struct Interval {
    held: Duration,
    last: Option<(Duration, Duration)>,
}

impl Interval {
    fn report(
        &self,
        part: usize,
        elapsed: Duration,
        active: Duration,
        prior: Duration,
    ) -> Result<()> {
        let Some((after, estimate)) = self.last else {
            return Err(Error::new("missing progress observation"));
        };
        if estimate < prior || active < estimate || elapsed < self.held || self.held < after {
            return Err(Error::new("non-monotonic observation"));
        }
        println!(
            "interval {} {} {} {} {} {}",
            part,
            self.held.as_micros(),
            elapsed.as_micros(),
            after.as_micros(),
            estimate.as_micros(),
            active.as_micros()
        );
        Ok(())
    }
}

fn wait_for(rx: &Receiver<Notice>, duration: Duration) -> Result<()> {
    observe(rx, duration, Instant::now(), false).map(|_| ())
}

fn observe(
    rx: &Receiver<Notice>,
    duration: Duration,
    began: Instant,
    segmented: bool,
) -> Result<Interval> {
    let mut span = Interval::default();
    let until = Instant::now() + duration;
    loop {
        let remaining = until.saturating_duration_since(Instant::now());
        // A Windows channel timeout can round up by a scheduler tick.
        // In the six-part timing comparison keep receiving for all but
        // the last 32 ms. Never shorten the actual commanded interval.
        let timeout = if segmented {
            remaining.saturating_sub(Duration::from_millis(32))
        } else {
            remaining
        };
        match rx.recv_timeout(timeout) {
            Ok(Notice::Progress(p)) => {
                span.last = Some((began.elapsed(), p.active_time));
                if p.sequence.is_multiple_of(100) {
                    println!("progress {}", p.submitted_frames)
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if segmented {
                    let tail = until.saturating_duration_since(Instant::now());
                    if !tail.is_zero() {
                        // The Windows standard library first tries a high
                        // resolution timer. No spin or timer period change.
                        // Any notices stay queued for receive_progress.
                        std::thread::sleep(tail);
                    }
                }
                if Instant::now() < until {
                    continue;
                }
                span.held = began.elapsed();
                return Ok(span);
            }
            Ok(Notice::Failed { error, .. }) => return Err(error),
            Ok(Notice::Interrupted { reason, .. }) => {
                println!("interrupted {reason:?}");
                return Err(Error::SourceLost);
            }
            _ => return Err(Error::Stale),
        }
    }
}

impl Camera {
    fn command(&self, index: usize, value: usize) -> Result<()> {
        let hwnd = HWND(self.sources[index] as _);
        let mut owner = 0;
        let mut answer = 0;
        // SAFETY: Only a private command within the authenticated fixture.
        unsafe {
            if GetWindowThreadProcessId(hwnd, Some(&mut owner)) == 0
                || owner != self.pid
                || SendMessageTimeoutW(
                    hwnd,
                    0x8371,
                    WPARAM(value),
                    LPARAM(0),
                    SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                    600,
                    Some(&mut answer),
                )
                .0 == 0
                || answer != 1
            {
                return Err(Error::PermissionDenied);
            }
        }
        Ok(())
    }
    fn request(&mut self, index: usize, video: Video, high_res: bool) -> Result<Prepare> {
        let hwnd = HWND(self.sources[index] as _);
        self.command(index, 2)?;
        let mut r = RECT::default();
        // SAFETY: This handle was just checked against the controlled PID.
        unsafe {
            GetWindowRect(hwnd, &mut r).map_err(|_| Error::SourceLost)?;
            if GetDpiForWindow(hwnd) != [96, 120][index] {
                return Err(Error::new("dpi mismatch"));
            }
        }
        let (w, h) = if high_res { (1920, 1080) } else { (640, 360) };
        self.seq += 1;
        let identity = Identity {
            session: 1,
            operation: self.seq,
            request: 1,
        };
        Ok(Prepare {
            identity,
            video,
            bounds: Rect::new(r.left, r.top, r.left + w, r.top + h),
            monitor_bounds: Rect::new(r.left, r.top, r.right, r.bottom),
            excluded_windows: vec![],
        })
    }
    fn empty_scratch(&self) -> Result<()> {
        let scratch = self.out.join("scratch");
        if scratch.exists() && fs::read_dir(scratch)?.next().is_some() {
            return Err(Error::new("temporary stream leak"));
        }
        Ok(())
    }
    fn prepare(
        &mut self,
        index: usize,
        video: Video,
        high_res: bool,
    ) -> Result<(Identity, Receiver<Notice>)> {
        let request = self.request(index, video, high_res)?;
        let identity = request.identity;
        let (send, rx) = sync_channel(64);
        self.host.prepare(
            request,
            Arc::new(move |n| {
                let _ = send.try_send(n);
            }),
        )?;
        if !matches!(receive(&rx,"prepare")?,Notice::Prepared(i) if i==identity) {
            return Err(Error::Stale);
        }
        self.empty_scratch()?;
        self.command(index, 1)?;
        Ok((identity, rx))
    }
    fn capture(
        &mut self,
        index: usize,
        video: Video,
        mode: AudioMode,
        segments: usize,
        seconds: f64,
        large: bool,
    ) -> Result<()> {
        let (mut id, rx) = self.prepare(index, video, large)?;
        if mode != AudioMode::Silent {
            self.host
                .control(next(&mut id), Control::ConfigureAudio(mode))?;
            if !matches!(receive(&rx,"audio")?,Notice::AudioConfigured{identity,result:Ok(selected),..} if identity==id && selected==mode)
            {
                return Err(Error::Audio);
            }
        }
        self.host.control(next(&mut id), Control::Start)?;
        if !matches!(receive(&rx,"start")?,Notice::Started(i) if i==id) {
            return Err(Error::new("start"));
        }
        let mut previous = Duration::ZERO;
        let mut began = Instant::now();
        let mut span = Interval::default();
        for part in 0..segments {
            if part != 0 {
                let elapsed = began.elapsed();
                self.host.control(next(&mut id), Control::Pause)?;
                let mut progress = None;
                if !matches!(receive_progress(&rx,"pause", &mut progress)?,Notice::Paused(i) if i==id)
                {
                    return Err(Error::Stale);
                }
                if segments == 6 {
                    let active = progress.ok_or(Error::Stale)?;
                    span.report(part, elapsed, active, previous)?;
                    previous = active;
                }
                self.command(index, 2)?;
                wait_for(&rx, Duration::from_millis(360))?;
                self.command(index, 1)?;
                self.host.control(next(&mut id), Control::Resume)?;
                if !matches!(receive(&rx,"resume")?,Notice::Resumed(i) if i==id) {
                    return Err(Error::Stale);
                }
                began = Instant::now();
            }
            span = observe(&rx, Duration::from_secs_f64(seconds), began, segments == 6)?;
        }
        self.command(index, 3)?;
        let elapsed = began.elapsed();
        self.host.control(next(&mut id), Control::Finish)?;
        let Notice::Finished {
            identity,
            artifact,
            metrics: m,
        } = receive(&rx, "finish")?
        else {
            return Err(Error::new("finish"));
        };
        let info = artifact.info();
        if identity != id || info.interrupted.is_some() || info.video != video || info.audio != mode
        {
            return Err(Error::new("finish identity"));
        }
        if segments == 6 {
            // The last end is the actual output duration (frame-rounded).
            span.report(segments, elapsed, info.duration, previous)?;
        }
        let name = format!("clip-{:03}", self.seq);
        let destination =
            Destination::new(self.out.join(format!("{name}.mp4")), Format::Mp4, false)?;
        Export::new(artifact.clone(), artifact.edit(), destination)?
            .run(&AtomicBool::new(false), |_| {})?;
        drop(artifact);
        self.host.release(next(&mut id))?;
        if !matches!(receive(&rx,"release")?,Notice::Retired(i) if i==id) {
            return Err(Error::Stale);
        }
        self.command(index, 0)?;
        let us = |d: Option<Duration>| d.map_or(0, |n| n.as_micros());
        println!(
            "clip {} {} {} {:?} {:?} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            self.seq,
            [96, 120][index],
            video.frame_rate.get(),
            video.quality,
            mode,
            info.width,
            info.height,
            info.frames,
            info.duration.as_micros(),
            m.source_frames,
            m.content_updates,
            m.audio_samples,
            us(m.first_submitted),
            us(m.first_encoded),
            us(m.stop_to_sealed),
            m.finalize.as_micros(),
            m.read_p95_ms,
            m.conversion_p95_ms,
            m.submit_p95_ms,
            m.estimated_texture_bytes
        );
        let phases = m.stop_checkpoints_us.ok_or(Error::Stale)?;
        let total = us(m.stop_to_sealed);
        if !phases.is_sorted()
            || phases[0] == 0
            || phases[4] == u32::MAX
            || u128::from(phases[4]) > total
        {
            return Err(Error::Stale);
        }
        println!(
            "seal {} {} {} {} {} {} {}",
            self.seq, phases[0], phases[1], phases[2], phases[3], phases[4], total
        );
        Ok(())
    }
    fn drive(&mut self, mode: &str) -> Result<()> {
        let full = Video {
            frame_rate: FrameRate::Fps60,
            quality: Quality::High,
        };
        match mode {
            #[cfg(feature = "prepare-profile")]
            "Prepare" => self.measure_preparation(),
            "Readiness" => self.readiness(),
            "Presentation" => self.presentation(),
            "Faults" => self.faults(),
            "Lifecycle" => self.lifecycle(),
            #[cfg(feature = "heap-stats")]
            "Soak" => self.soak(false),
            #[cfg(feature = "heap-stats")]
            "SoakTrim" => self.soak(true),
            "Smoke" => {
                self.capture(0, Video::default(), AudioMode::Silent, 1, 1.6, false)?;
                self.capture(1, full, AudioMode::Mixed, 2, 1.25, true)
            }
            "Segments" => self.capture(1, full, AudioMode::Mixed, 6, 4., true),
            "Long" => self.capture(1, full, AudioMode::Mixed, 6, 100., true),
            "Matrix" => {
                for index in 0..2 {
                    for frame_rate in [FrameRate::Fps30, FrameRate::Fps60] {
                        for quality in [Quality::Standard, Quality::High] {
                            for turn in 0..10 {
                                let audio = if turn % 2 == 1 {
                                    AudioMode::System
                                } else {
                                    AudioMode::Silent
                                };
                                self.capture(
                                    index,
                                    Video {
                                        frame_rate,
                                        quality,
                                    },
                                    audio,
                                    1,
                                    2.2,
                                    false,
                                )?;
                            }
                        }
                    }
                }
                Ok(())
            }
            _ => Err(Error::Unsupported),
        }
    }
}

pub fn run() -> Result<()> {
    if env::var("LEXIFT_RECORDING_FIXTURE").as_deref() != Ok("controlled") {
        return Err(Error::PermissionDenied);
    }
    let args: Vec<_> = env::args().collect();
    if args.len() != 6
        || args[1].len() != 24
        || !args[1]
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'T' | b'.' | b'Z'))
    {
        return Err(Error::PermissionDenied);
    }
    // Do not mix allocation counters into latency or codec measurements.
    let soak_mode = matches!(args[2].as_str(), "Soak" | "SoakTrim");
    if soak_mode != cfg!(feature = "heap-stats")
        || (soak_mode
            && cfg!(any(
                debug_assertions,
                feature = "adapter-profile",
                feature = "prepare-profile"
            )))
    {
        return Err(Error::PermissionDenied);
    }
    let out = env::current_dir()?
        .join("target/m14")
        .join(&args[1])
        .join("clips");
    #[cfg(feature = "prepare-profile")]
    if args[2] == "Prepare" {
        preparation::verify_root(&out, &args[1])?;
    }
    fs::create_dir(&out)?;
    let pid = args[3].parse().map_err(|_| Error::PermissionDenied)?;
    let sources = [
        args[4].parse().map_err(|_| Error::PermissionDenied)?,
        args[5].parse().map_err(|_| Error::PermissionDenied)?,
    ];
    restrict_recording_for_test(pid, &sources)?;
    // SAFETY: This is the new verification process prior to any window.
    if unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        .0
        .is_null()
    {
        return Err(Error::new("dpi"));
    }
    let scratch = out.join("scratch");
    let mut camera = Camera {
        host: Recorder::new(scratch.clone())?,
        sources,
        pid,
        out,
        seq: 0,
    };
    let outcome = camera.drive(&args[2]);
    let (stop, done) = sync_channel(1);
    camera.host.shutdown(Box::new(move || {
        let _ = stop.try_send(());
    }))?;
    done.recv_timeout(Duration::from_secs(8))
        .map_err(|_| Error::new("shutdown"))?;
    outcome?;
    if fs::read_dir(scratch)?.next().is_some() {
        return Err(Error::new("workspace leak"));
    }
    #[cfg(feature = "heap-stats")]
    {
        drop(camera);
        soak::after_shutdown()?;
    }
    println!("passed release");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segmented_wait_keeps_the_entire_required_duration() {
        let (_tx, rx) = sync_channel(1);
        for ms in [8, 32, 65] {
            let requested = Duration::from_millis(ms);
            let began = Instant::now();
            let segment = observe(&rx, requested, began, true).unwrap();
            assert!(segment.held >= requested && began.elapsed() >= segment.held);
        }
    }

    #[test]
    fn a_lost_or_unexpected_sender_is_not_a_completed_wait() {
        let (tx, rx) = sync_channel(1);
        tx.send(Notice::Prepared(Identity {
            session: 1,
            operation: 1,
            request: 1,
        }))
        .unwrap();
        assert!(observe(&rx, Duration::from_millis(8), Instant::now(), true).is_err());
        drop(tx);
        for ms in [8, 65] {
            assert!(observe(&rx, Duration::from_millis(ms), Instant::now(), true).is_err());
        }
    }
}

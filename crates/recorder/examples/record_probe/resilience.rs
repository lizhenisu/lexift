//! All failures are explicit injections within the disposable, silent test build.
use super::*;
use std::io::{self, Write};

fn event(rx: &Receiver<Notice>) -> Result<Notice> {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let e = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| Error::new("event timeout"))?;
        if !matches!(e, Notice::Progress(_)) {
            return Ok(e);
        }
    }
}

fn fault_video() -> Video {
    Video {
        frame_rate: FrameRate::Fps60,
        quality: Quality::High,
    }
}

fn cause(source: AudioMode, kind: AudioFault) -> AudioFailure {
    AudioFailure { source, kind }
}

fn observed(tag: &str, step: &str, fault: AudioFailure) {
    println!(
        "audio-error {tag} {step} {:?} {:?}",
        fault.source, fault.kind
    );
}

// Keep a full second clear of the AAC priming/tail for both channels.
const SOUND_SEGMENT: Duration = Duration::from_millis(1350);

pub(super) fn checkpoint(sequence: usize, tag: &str) -> Result<()> {
    println!("retired {sequence} {tag}");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    if input.trim() != "ok" {
        return Err(Error::Cancelled);
    }
    Ok(())
}
impl Camera {
    fn awake(&mut self, index: usize, mode: AudioMode) -> Result<(Identity, Receiver<Notice>)> {
        let (mut id, rx) = self.prepare(index, fault_video(), false)?;
        if mode != AudioMode::Silent {
            self.select_audio(&mut id, &rx, mode)?;
        }
        self.host.control(next(&mut id), Control::Start)?;
        if !matches!(receive(&rx,"start")?,Notice::Started(i) if i==id) {
            return Err(Error::new("start"));
        }
        let other = Identity {
            request: id.request + 1,
            ..id
        };
        if self
            .host
            .control(other, Control::ConfigureVideo(Video::default()))
            != Err(Error::Busy)
            || self
                .host
                .control(other, Control::ConfigureAudio(AudioMode::Silent))
                != Err(Error::Busy)
        {
            return Err(Error::new("settings unlocked"));
        }
        Ok((id, rx))
    }

    fn dispose(&self, mut id: Identity, rx: Receiver<Notice>) -> Result<()> {
        self.host.release(next(&mut id))?;
        if !matches!(event(&rx)?,Notice::Retired(i) if i==id) {
            return Err(Error::Stale);
        }
        if self.out.join("scratch").exists()
            && fs::read_dir(self.out.join("scratch"))?.next().is_some()
        {
            return Err(Error::new("temporary stream leak"));
        }
        Ok(())
    }

    pub(super) fn retire_recording(&mut self, i: usize, cancel: bool) -> Result<()> {
        let index = i % 2;
        let mode = if index == 0 {
            AudioMode::Silent
        } else {
            AudioMode::Mixed
        };
        let (mut id, rx) = self.awake(index, mode)?;
        if !cancel {
            wait_for(&rx, Duration::from_millis(76))?;
            self.command(index, 3)?;
            self.host.control(next(&mut id), Control::Finish)?;
            if !matches!(event(&rx)?,Notice::Finished{artifact,..} if artifact.info().frames>0 && artifact.info().interrupted.is_none())
            {
                return Err(Error::Finalize);
            }
        }
        self.dispose(id, rx)?;
        self.command(index, 0)
    }

    pub(super) fn lifecycle(&mut self) -> Result<()> {
        for i in 1..=120 {
            self.retire_recording(i, i <= 20)?;
            checkpoint(i, if i <= 20 { "cancel" } else { "seal" })?;
        }
        std::thread::sleep(Duration::from_secs(2));
        checkpoint(121, "idle")
    }

    fn persist(&self, artifact: lexift_media::Artifact, tag: &str) -> Result<()> {
        let info = artifact.info();
        let to = Destination::new(self.out.join(format!("{tag}.mp4")), Format::Mp4, false)?;
        Export::new(artifact.clone(), artifact.edit(), to)?.run(&AtomicBool::new(false), |_| {})?;
        println!(
            "artifact {tag} {} {:?} {}",
            info.frames,
            info.audio,
            info.duration.as_micros()
        );
        Ok(())
    }
    fn finish(
        &self,
        id: &mut Identity,
        rx: &Receiver<Notice>,
        reason: Option<Interruption>,
        tag: &str,
    ) -> Result<()> {
        self.host.control(next(id), Control::Finish)?;
        let Notice::Finished {
            artifact, identity, ..
        } = event(rx)?
        else {
            return Err(Error::Finalize);
        };
        if identity != *id || artifact.info().interrupted != reason {
            return Err(Error::Stale);
        }
        self.persist(artifact, tag)
    }

    fn select_audio(
        &self,
        id: &mut Identity,
        rx: &Receiver<Notice>,
        mode: AudioMode,
    ) -> Result<Devices> {
        self.host.control(next(id), Control::ConfigureAudio(mode))?;
        match event(rx)? {
            Notice::AudioConfigured {
                identity,
                result: Ok(actual),
                devices,
            } if identity == *id
                && mode == actual
                && devices.system.is_some() == mode.system()
                && devices.microphone.is_some() == mode.microphone() =>
            {
                Ok(devices)
            }
            _ => Err(Error::Audio),
        }
    }

    fn save_retry(
        &self,
        tag: &str,
        mut id: Identity,
        rx: Receiver<Notice>,
        mode: AudioMode,
    ) -> Result<()> {
        let wait = if mode == AudioMode::Silent {
            Duration::from_millis(130)
        } else {
            SOUND_SEGMENT
        };
        wait_for(&rx, wait)?;
        self.command(0, 3)?;
        self.finish(&mut id, &rx, None, &format!("retry-{tag}"))?;
        self.dispose(id, rx)?;
        println!("recovered {tag}");
        Ok(())
    }

    fn retry(&mut self, tag: &str, mode: AudioMode) -> Result<()> {
        let (id, rx) = self.awake(0, mode)?;
        self.save_retry(tag, id, rx, mode)
    }

    fn prepare_failure(&mut self, fault: Fault, kind: AudioFault) -> Result<()> {
        let tag = format!("{fault:?}");
        let (mut id, rx) = self.prepare(0, fault_video(), false)?;
        let mut previous = Devices::default();
        for (mode, input) in [
            (AudioMode::System, AudioMode::System),
            (AudioMode::Mixed, AudioMode::Microphone),
        ] {
            let expected = cause(input, kind);
            inject_recording_fault_for_test(fault)?;
            self.host
                .control(next(&mut id), Control::ConfigureAudio(mode))?;
            let outcome = event(&rx)?;
            inject_recording_fault_for_test(Fault::None)?;
            if !matches!(outcome, Notice::AudioConfigured {
                identity, result: Err(Error::AudioCapture(error)), devices,
            } if identity == id && error == expected && devices == previous)
            {
                return Err(Error::new("unconfirmed audio preparation failure"));
            }
            observed(&tag, "configure", expected);
            let devices = self.select_audio(&mut id, &rx, mode)?;
            if mode == AudioMode::Mixed && devices.system != previous.system {
                return Err(Error::new("working audio input was replaced"));
            }
            previous = devices;
        }
        self.host.control(next(&mut id), Control::Start)?;
        if !matches!(event(&rx)?, Notice::Started(identity) if identity == id) {
            return Err(Error::new("audio configuration retry"));
        }
        self.save_retry(&tag, id, rx, AudioMode::Mixed)
    }

    fn start_failure(&mut self, fault: Fault, kind: AudioFault) -> Result<()> {
        let tag = format!("{fault:?}");
        let (mut id, rx) = self.prepare(0, fault_video(), false)?;
        let mode = AudioMode::Microphone;
        let original = self.select_audio(&mut id, &rx, mode)?;
        let expected = cause(mode, kind);
        inject_recording_fault_for_test(fault)?;
        self.host.control(next(&mut id), Control::Start)?;
        let rejected = event(&rx)?;
        inject_recording_fault_for_test(Fault::None)?;
        if !matches!(rejected, Notice::StartRejected { identity, error: Error::AudioCapture(error) }
            if identity == id && error == expected)
        {
            return Err(Error::new("unconfirmed start rejection"));
        }
        observed(&tag, "start", expected);
        if self.select_audio(&mut id, &rx, mode)? == original {
            return Err(Error::new("startup reused a retired source"));
        }
        self.host.control(next(&mut id), Control::Start)?;
        if !matches!(event(&rx)?, Notice::Started(identity) if identity == id) {
            return Err(Error::new("start retry failed"));
        }
        self.save_retry(&tag, id, rx, mode)
    }

    fn boundary_failure(
        &mut self,
        tag: &str,
        command: Control,
        fault: Fault,
        kind: AudioFault,
    ) -> Result<()> {
        let input = if command == Control::Resume {
            AudioMode::Microphone
        } else {
            AudioMode::Mixed
        };
        let (mut id, rx) = self.awake(1, input)?;
        wait_for(&rx, SOUND_SEGMENT)?;
        if command == Control::Resume {
            self.host.control(next(&mut id), Control::Pause)?;
            if !matches!(event(&rx)?, Notice::Paused(identity) if identity == id) {
                return Err(Error::Stale);
            }
        }
        let expected = cause(AudioMode::Microphone, kind);
        let reason = Interruption::Audio(expected);
        inject_recording_fault_for_test(fault)?;
        self.host.control(next(&mut id), command)?;
        let outcome = event(&rx)?;
        inject_recording_fault_for_test(Fault::None)?;
        match outcome {
            Notice::Interrupted {
                identity,
                reason: actual,
            } if command != Control::Finish && identity == id && actual == reason => {
                self.finish(&mut id, &rx, Some(reason), tag)?;
            }
            Notice::Finished {
                identity, artifact, ..
            } if command == Control::Finish
                && identity == id
                && artifact.info().interrupted == Some(reason) =>
            {
                self.persist(artifact, tag)?;
            }
            _ => return Err(Error::new("lost accepted audio at boundary")),
        }
        let step = match command {
            Control::Finish => "finish",
            Control::Pause => "pause",
            Control::Resume => "resume",
            _ => return Err(Error::Stale),
        };
        observed(tag, step, expected);
        self.dispose(id, rx)?;
        self.retry(tag, AudioMode::System)
    }

    pub(super) fn faults(&mut self) -> Result<()> {
        let (mut id, rx) = self.awake(0, AudioMode::Microphone)?;
        self.command(0, 4)?;
        wait_for(&rx, Duration::from_millis(1300))?;
        self.command(0, 3)?;
        self.finish(&mut id, &rx, None, "held")?;
        self.dispose(id, rx)?;
        let (mut id, rx) = self.awake(1, AudioMode::System)?;
        wait_for(&rx, Duration::from_millis(1200))?;
        self.host.control(next(&mut id), Control::Pause)?;
        if !matches!(event(&rx)?, Notice::Paused(_)) {
            return Err(Error::Stale);
        }
        self.command(1, 2)?;
        wait_for(&rx, Duration::from_millis(500))?;
        self.command(1, 3)?;
        self.finish(&mut id, &rx, None, "paused")?;
        self.dispose(id, rx)?;

        for (fault, kind) in [
            (Fault::AudioUnavailable, AudioFault::MissingEndpoint),
            (Fault::AudioDenied, AudioFault::PermissionDenied),
            (Fault::AudioInitialization, AudioFault::InitializationFailed),
            (Fault::AudioFormat, AudioFault::UnsupportedFormat),
        ] {
            self.prepare_failure(fault, kind)?;
        }
        self.start_failure(Fault::AudioStartTimeout, AudioFault::InitializationFailed)?;
        self.start_failure(Fault::AudioNoSamples, AudioFault::NoSamples)?;
        self.boundary_failure(
            "PauseTail",
            Control::Pause,
            Fault::AudioTail,
            AudioFault::DeviceDisconnected,
        )?;
        self.boundary_failure(
            "FinishTail",
            Control::Finish,
            Fault::AudioTail,
            AudioFault::DeviceDisconnected,
        )?;
        self.boundary_failure(
            "ResumeTimeout",
            Control::Resume,
            Fault::AudioStartTimeout,
            AudioFault::InitializationFailed,
        )?;
        self.boundary_failure(
            "ResumeNoSamples",
            Control::Resume,
            Fault::AudioNoSamples,
            AudioFault::NoSamples,
        )?;
        for failure in [Fault::Write, Fault::Finalize] {
            let (mut id, rx) = self.awake(0, AudioMode::Silent)?;
            wait_for(&rx, Duration::from_millis(200))?;
            inject_recording_fault_for_test(failure)?;
            if failure == Fault::Finalize {
                self.host.control(next(&mut id), Control::Finish)?;
            }
            if !matches!(
                event(&rx)?,
                Notice::Failed {
                    error: Error::Encode | Error::Finalize,
                    ..
                }
            ) {
                return Err(Error::new("missing fault"));
            }
            inject_recording_fault_for_test(Fault::None)?;
            self.dispose(id, rx)?;
            self.retry(&format!("{failure:?}"), AudioMode::Silent)?;
        }
        for (fault, expected) in [
            (
                Fault::DeviceChanged,
                Interruption::Audio(cause(AudioMode::System, AudioFault::DeviceChanged)),
            ),
            (
                Fault::DeviceDisconnected,
                Interruption::Audio(cause(AudioMode::Microphone, AudioFault::DeviceDisconnected)),
            ),
            (
                Fault::ServiceStopped,
                Interruption::Audio(cause(AudioMode::System, AudioFault::ServiceUnavailable)),
            ),
            (
                Fault::AudioBacklog,
                Interruption::Audio(cause(AudioMode::Microphone, AudioFault::Backlog)),
            ),
            (Fault::DisplayChanged, Interruption::LayoutChanged),
            (Fault::SourceClosed, Interruption::CaptureClosed),
            (Fault::CaptureLost, Interruption::CaptureUnavailable),
            (Fault::Delay100, Interruption::CaptureUnavailable),
            (Fault::Delay50, Interruption::CaptureUnavailable),
            (Fault::Delay20, Interruption::CaptureUnavailable),
        ] {
            let mode = if matches!(expected, Interruption::Audio(_)) {
                AudioMode::Mixed
            } else {
                AudioMode::Silent
            };
            let (mut id, rx) = self.awake(1, mode)?;
            wait_for(
                &rx,
                if mode == AudioMode::Mixed {
                    SOUND_SEGMENT
                } else {
                    Duration::from_millis(240)
                },
            )?;
            inject_recording_fault_for_test(fault)?;
            let outcome = event(&rx)?;
            inject_recording_fault_for_test(Fault::None)?;
            if !matches!(outcome,Notice::Interrupted{identity,reason} if identity == id && reason==expected)
            {
                return Err(Error::new("missing interruption"));
            }
            let tag = format!("{fault:?}");
            self.finish(&mut id, &rx, Some(expected), &tag)?;
            self.dispose(id, rx)?;
            let retry = match expected {
                Interruption::Audio(error) => {
                    observed(&tag, "record", error);
                    if error.source == AudioMode::System {
                        AudioMode::Microphone
                    } else {
                        AudioMode::System
                    }
                }
                _ => AudioMode::Silent,
            };
            self.retry(&tag, retry)?;
        }
        Ok(())
    }
}

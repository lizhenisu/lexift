//! All failures are explicit injections within the disposable, silent test build.
use super::*;
use std::io::{self, Write};

fn event(rx: &Receiver<Notice>) -> Result<Notice> {
    loop {
        let e = rx
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| Error::new("event timeout"))?;
        if !matches!(e, Notice::Progress(_)) {
            return Ok(e);
        }
    }
}

fn checkpoint(sequence: usize, tag: &str) -> Result<()> {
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
        let (mut id, rx) = self.prepare(
            index,
            Video {
                frame_rate: FrameRate::Fps60,
                quality: Quality::High,
            },
            false,
        )?;
        if mode != AudioMode::Silent {
            self.host
                .control(next(&mut id), Control::ConfigureAudio(mode))?;
            if !matches!(event(&rx)?, Notice::AudioConfigured{result:Ok(m),..} if m==mode) {
                return Err(Error::Audio);
            }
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

    pub(super) fn lifecycle(&mut self) -> Result<()> {
        for i in 1..=120 {
            let index = i % 2;
            let mode = if index == 0 {
                AudioMode::Silent
            } else {
                AudioMode::Mixed
            };
            let (mut id, rx) = self.awake(index, mode)?;
            if i > 20 {
                wait_for(&rx, Duration::from_millis(76))?;
                self.command(index, 3)?;
                self.host.control(next(&mut id), Control::Finish)?;
                if !matches!(event(&rx)?,Notice::Finished{artifact,..} if artifact.info().frames>0 && artifact.info().interrupted.is_none())
                {
                    return Err(Error::Finalize);
                }
            }
            self.dispose(id, rx)?;
            self.command(index, 0)?;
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

    fn retry(&mut self, tag: &str) -> Result<()> {
        let (mut id, rx) = self.awake(0, AudioMode::Silent)?;
        wait_for(&rx, Duration::from_millis(130))?;
        self.command(0, 3)?;
        self.finish(&mut id, &rx, None, &format!("retry-{tag}"))?;
        self.dispose(id, rx)?;
        println!("recovered {tag}");
        Ok(())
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

        for failure in [Fault::AudioUnavailable, Fault::AudioDenied] {
            let (mut id, rx) = self.prepare(0, Video::default(), false)?;
            inject_recording_fault_for_test(failure)?;
            self.host
                .control(next(&mut id), Control::ConfigureAudio(AudioMode::System))?;
            if !matches!(event(&rx)?, Notice::AudioConfigured { result: Err(_), .. }) {
                return Err(Error::Audio);
            }
            inject_recording_fault_for_test(Fault::None)?;
            self.host
                .control(next(&mut id), Control::ConfigureAudio(AudioMode::Mixed))?;
            if !matches!(
                event(&rx)?,
                Notice::AudioConfigured {
                    result: Ok(AudioMode::Mixed),
                    ..
                }
            ) {
                return Err(Error::Audio);
            }
            self.dispose(id, rx)?;
            self.retry(&format!("{failure:?}"))?;
        }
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
            self.retry(&format!("{failure:?}"))?;
        }
        for (fault, expected) in [
            (Fault::DeviceChanged, Interruption::AudioUnavailable),
            (Fault::ServiceStopped, Interruption::AudioUnavailable),
            (Fault::AudioBacklog, Interruption::AudioUnavailable),
            (Fault::DisplayChanged, Interruption::LayoutChanged),
            (Fault::SourceClosed, Interruption::CaptureClosed),
            (Fault::CaptureLost, Interruption::CaptureUnavailable),
            (Fault::Delay100, Interruption::CaptureUnavailable),
            (Fault::Delay50, Interruption::CaptureUnavailable),
            (Fault::Delay20, Interruption::CaptureUnavailable),
        ] {
            let mode = if expected == Interruption::AudioUnavailable {
                AudioMode::Mixed
            } else {
                AudioMode::Silent
            };
            let (mut id, rx) = self.awake(1, mode)?;
            wait_for(&rx, Duration::from_millis(240))?;
            inject_recording_fault_for_test(fault)?;
            let outcome = event(&rx)?;
            inject_recording_fault_for_test(Fault::None)?;
            if !matches!(outcome,Notice::Interrupted{reason,..} if reason==expected) {
                return Err(Error::new("missing interruption"));
            }
            let tag = format!("{fault:?}");
            self.finish(&mut id, &rx, Some(expected), &tag)?;
            self.dispose(id, rx)?;
            self.retry(&tag)?;
        }
        Ok(())
    }
}

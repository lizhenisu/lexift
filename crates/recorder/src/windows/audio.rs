//! Endpoint ownership and asynchronous preparation. Configuration acknowledges
//! only initialized devices, and never starts a capture stream.
use super::audio_failure::failure;
use super::audio_source::Source;
use lexift_media::{
    AudioFault, Error, Result,
    audio::{Mode, SAMPLE_RATE, Stream, mix},
};

#[derive(Default)]
pub(super) struct Sources {
    pub mode: Mode,
    pub system: Option<Source>,
    pub microphone: Option<Source>,
    streams: [Stream; 2],
    origin: f64,
    segment_sample: u64,
    pub written: u64,
    system_silence_committed: Option<f64>,
}

impl Sources {
    /// Microphone Start acknowledges a running client before its clock has
    /// necessarily stabilized. Media may begin only after validated PCM exists.
    pub fn media_ready(&self) -> bool {
        !self.mode.microphone() || self.streams[1].covered_until().is_some()
    }
    pub fn devices(&self) -> lexift_media::audio::Devices {
        lexift_media::audio::Devices {
            system: self.system.as_ref().map(|s| s.token),
            microphone: self.microphone.as_ref().map(|s| s.token),
        }
    }
    pub fn prepare(&mut self, mode: Mode) -> Result<()> {
        if self.system.as_ref().is_some_and(|s| s.status().is_err()) {
            self.system.take();
        }
        if self
            .microphone
            .as_ref()
            .is_some_and(|s| s.status().is_err())
        {
            self.microphone.take();
        }
        if mode.system() && self.system.is_none() {
            self.system = Some(Source::prepare(true)?);
        }
        if mode.microphone() && self.microphone.is_none() {
            self.microphone = Some(Source::prepare(false)?);
        }
        Ok(())
    }
    // Keep checking the other input while one is pending so its explicit
    // error takes precedence over a later timeout.
    fn pending(&self, mode: Mode, ready: impl Fn((bool, bool)) -> bool) -> Result<Option<Mode>> {
        let mut pending = None;
        for (input, enabled, source) in [
            (Mode::System, mode.system(), &self.system),
            (Mode::Microphone, mode.microphone(), &self.microphone),
        ] {
            if enabled {
                let source = source
                    .as_ref()
                    .ok_or_else(|| failure(input, AudioFault::MissingEndpoint))?;
                if !ready(source.status()?) {
                    pending.get_or_insert(input);
                }
            }
        }
        Ok(pending)
    }
    pub fn preparing(&self, mode: Mode) -> Result<Option<Mode>> {
        self.pending(mode, |(ready, _)| ready)
    }
    pub fn retain(&mut self, mode: Mode) {
        if !mode.system() {
            self.system.take();
        }
        if !mode.microphone() {
            self.microphone.take();
        }
    }
    pub fn start(&self) {
        for source in [&self.system, &self.microphone].into_iter().flatten() {
            source.start();
        }
    }
    pub fn clear_segment(&mut self) {
        for stream in &mut self.streams {
            stream.clear();
        }
        self.system_silence_committed = None;
    }
    pub fn retire_sources(&mut self) {
        self.system.take();
        self.microphone.take();
    }
    pub fn stop(&self) {
        for source in [&self.system, &self.microphone].into_iter().flatten() {
            source.stop();
        }
    }
    pub fn starting(&self) -> Result<Option<Mode>> {
        self.pending(self.mode, |(_, running)| running)
    }
    pub fn stopping(&self) -> Result<Option<Mode>> {
        let mut pending = None;
        for (mode, input) in [
            (Mode::System, &self.system),
            (Mode::Microphone, &self.microphone),
        ] {
            if let Some(input) = input
                && input.status()?.1
            {
                pending.get_or_insert(mode);
            }
        }
        Ok(pending)
    }
    pub fn segment(&mut self, qpc: i64, sample: u64) {
        self.origin = qpc as f64;
        self.segment_sample = sample;
    }
    pub fn collect(&mut self) -> Result<()> {
        for (index, (source, stream)) in [&self.system, &self.microphone]
            .into_iter()
            .zip(&mut self.streams)
            .enumerate()
        {
            if let Some(source) = source {
                let input = super::audio_failure::source(index == 0);
                for packet in source.drain()? {
                    if index == 0
                        && let Some(committed) = self.system_silence_committed
                        && crosses_silence(committed, packet.qpc, &packet.frames)
                    {
                        return Err(failure(input, AudioFault::Timing));
                    }
                    let result = if packet.silence_gap {
                        stream.push_after_silence(packet.position, packet.qpc, packet.frames)
                    } else {
                        stream.push(
                            packet.position,
                            packet.qpc,
                            packet.frames,
                            packet.discontinuity,
                        )
                    };
                    result.map_err(|e| {
                        failure(
                            input,
                            match e {
                                Error::Invalid("Audio queue exceeded 500ms") => AudioFault::Backlog,
                                _ => AudioFault::Timing,
                            },
                        )
                    })?;
                }
            }
        }
        Ok(())
    }
    /// Admit received PCM immediately. A valid idle loopback has no packets;
    /// keep a bounded 100ms reorder horizon before committing that silence.
    /// Microphone data must arrive, or the native watchdog interrupts capture.
    pub fn ready_count(&mut self, requested: usize, now_qpc: i64) -> usize {
        let mut target = self.written.saturating_add(requested as u64);
        for index in 0..2 {
            if !(if index == 0 {
                self.mode.system()
            } else {
                self.mode.microphone()
            }) {
                continue;
            }
            let coverage = self.streams[index]
                .covered_until()
                .unwrap_or(f64::NEG_INFINITY);
            let through = if index == 0 {
                coverage.max(now_qpc as f64 - 1_000_000.)
            } else {
                coverage
            };
            let samples = ((through - self.origin) * f64::from(SAMPLE_RATE) / 10_000_000.
                + self.segment_sample as f64
                - 1e-6)
                .ceil()
                .max(0.) as u64;
            target = target.min(samples);
        }
        let count = target.saturating_sub(self.written).min(requested as u64) as usize;
        if self.mode.system() && count > 0 {
            let last = self.origin
                + (self.written as f64 + count as f64 - 1. - self.segment_sample as f64)
                    * 10_000_000.
                    / f64::from(SAMPLE_RATE);
            if self.streams[0]
                .covered_until()
                .is_none_or(|end| last >= end)
            {
                self.system_silence_committed = Some(last);
            }
        }
        count
    }
    pub fn render(&mut self, count: usize) -> Result<Vec<[f32; 2]>> {
        let mut output = Vec::with_capacity(count);
        for sample in self.written..self.written + count as u64 {
            let qpc = self.origin
                + (sample as f64 - self.segment_sample as f64) * 10_000_000.
                    / f64::from(SAMPLE_RATE);
            output.push(mix(
                self.mode,
                self.streams[0].sample(qpc)?,
                self.streams[1].sample(qpc)?,
            ));
        }
        Ok(output)
    }
}

// ready_count records the timestamp of the last sample actually admitted
// as silence. A late sample at exactly that instant is also a conflict.
fn crosses_silence(last: f64, qpc: u64, frames: &[[f32; 2]]) -> bool {
    frames
        .iter()
        .enumerate()
        .take_while(|(index, _)| {
            qpc as f64 + *index as f64 * 10_000_000. / f64::from(SAMPLE_RATE) <= last
        })
        .any(|(_, stereo)| stereo.iter().any(|v| v.abs() > f32::EPSILON))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_media::clock::Clock;
    use std::time::Duration;

    #[test]
    fn committed_silence_includes_exact_first_and_last_samples() {
        let signal = [0., -0.75];
        let quiet = [0.; 2];
        assert!(crosses_silence(1_000_000., 1_000_000, &[signal]));
        assert!(crosses_silence(
            1_000_625.,
            1_000_000,
            &[quiet, quiet, quiet, signal]
        ));
        assert!(crosses_silence(1_000_625., 1_000_624, &[signal]));
        assert!(!crosses_silence(1_000_625., 1_000_626, &[signal]));
        assert!(!crosses_silence(1_000_625., 1_000_625, &[quiet, signal]));
    }

    #[test]
    fn recording_clock_preserves_the_loopback_horizon_across_pause_and_resume() {
        for fps in [30, 60] {
            let mut clock = Clock::new(fps, Duration::ZERO).unwrap();
            let mut audio = Sources {
                mode: Mode::System,
                ..Default::default()
            };
            for start in [0, 5300] {
                let now = Duration::from_millis(start);
                if start > 0 {
                    assert_eq!(clock.audio_sample(now).unwrap(), 14_400);
                    assert!(clock.resume(now));
                    audio.clear_segment();
                }
                let origin = 10_000_000 + start * 10_000;
                audio.segment(origin as i64, clock.audio_sample(now).unwrap());
                assert!(audio.system_silence_committed.is_none());
                assert_eq!(audio.ready_count(4, origin as i64 + 1_000_000), 0);
                assert_eq!(audio.ready_count(4, origin as i64 + 1_000_626), 4);
                let last = audio.system_silence_committed.unwrap();
                assert_eq!(last, origin as f64 + 625.);
                assert!(crosses_silence(last, origin + 625, &[[1., 0.]]));
                assert!(!crosses_silence(last, origin + 626, &[[1., 0.]]));
                assert_eq!(audio.render(4).unwrap(), [[0.; 2]; 4]);
                audio.written += 4;

                let end = now + Duration::from_millis(300);
                let (pts, duration) = clock.sample(clock.frames(end) - 1).unwrap();
                let target = ((pts + duration) as u64 * 48_000).div_ceil(10_000_000);
                while audio.written < target {
                    let count = (target - audio.written).min(480) as usize;
                    assert_eq!(audio.ready_count(count, origin as i64 + 4_000_000), count);
                    assert!(
                        audio
                            .render(count)
                            .unwrap()
                            .iter()
                            .all(|sample| *sample == [0.; 2])
                    );
                    audio.written += count as u64;
                }
                assert_eq!(audio.written, clock.audio_sample(end).unwrap());
                assert!(clock.pause(end));
            }
            assert_eq!(
                clock.stop(Duration::from_secs(20)),
                Duration::from_millis(600)
            );
            assert_eq!(audio.written, 28_800);
        }
    }
}

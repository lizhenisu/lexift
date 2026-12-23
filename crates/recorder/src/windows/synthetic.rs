//! The test build has no access to an audio endpoint. Synthesize independent
//! tones on the same QPC timeline used by the real capture and PCM mixer.
use super::{
    audio_failure::{classify, failure, source},
    capture::qpc_100ns,
    guarded::{Fault, active},
};
use crate::{AudioFault, AudioMode, Result};
use lexift_media::audio::MAX_QUEUE_FRAMES;
use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering},
};
use windows::{
    Win32::{Foundation::*, Media::Audio::*},
    core::HRESULT,
};

pub(super) struct Packet {
    pub silence_gap: bool,
    pub qpc: u64,
    pub position: u64,
    pub discontinuity: bool,
    pub frames: Vec<[f32; 2]>,
}
pub(super) struct Source {
    pub token: u64,
    mode: AudioMode,
    stopped_drain: Cell<bool>,
    frequency: f64,
    start: Cell<i64>,
    stop: Cell<Option<i64>>,
    position: Cell<u64>,
}
impl Source {
    pub fn prepare(system: bool) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mode = source(system);
        for (fault, code) in [
            (Fault::AudioDenied, E_ACCESSDENIED),
            (
                Fault::AudioUnavailable,
                HRESULT::from_win32(ERROR_NOT_FOUND.0),
            ),
            (Fault::AudioInitialization, AUDCLNT_E_ENDPOINT_CREATE_FAILED),
            (Fault::AudioFormat, AUDCLNT_E_UNSUPPORTED_FORMAT),
        ] {
            if active(fault) {
                return Err(failure(mode, classify(code, false)));
            }
        }
        Ok(Self {
            token: NEXT.fetch_add(1, Ordering::Relaxed),
            mode,
            stopped_drain: Cell::new(false),
            frequency: if system { 440. } else { 660. },
            start: Cell::new(0),
            stop: Cell::new(Some(0)),
            position: Cell::new(0),
        })
    }
    pub fn status(&self) -> Result<(bool, bool)> {
        for (fault, input, code) in [
            (
                Fault::DeviceChanged,
                AudioMode::System,
                AUDCLNT_E_RESOURCES_INVALIDATED,
            ),
            (
                Fault::DeviceDisconnected,
                AudioMode::Microphone,
                AUDCLNT_E_DEVICE_INVALIDATED,
            ),
            (
                Fault::ServiceStopped,
                AudioMode::System,
                AUDCLNT_E_SERVICE_NOT_RUNNING,
            ),
            (
                Fault::AudioBacklog,
                AudioMode::Microphone,
                AUDCLNT_E_BUFFER_TOO_LARGE,
            ),
        ] {
            if input == self.mode && active(fault) {
                return Err(failure(input, classify(code, true)));
            }
        }
        Ok((
            true,
            self.stop.get().is_none() && !active(Fault::AudioStartTimeout),
        ))
    }
    pub fn start(&self) {
        self.stopped_drain.set(false);
        self.position.set(0);
        self.start.set(qpc_100ns().unwrap_or_default());
        self.stop.set(None)
    }
    pub fn stop(&self) {
        if self.stop.get().is_none() {
            self.stop.set(qpc_100ns().ok())
        }
    }
    pub fn drain(&self) -> Result<Vec<Packet>> {
        self.status()?;
        let origin = self.start.get();
        if origin == 0 || active(Fault::AudioStartTimeout) || active(Fault::AudioNoSamples) {
            return Ok(vec![]);
        }
        // The first drain and the stopped flag succeed. Fail only the
        // second drain to exercise the exact pause/finalization race.
        if active(Fault::AudioTail)
            && self.mode == AudioMode::Microphone
            && self.stop.get().is_some()
            && self.stopped_drain.replace(true)
        {
            return Err(failure(self.mode, AudioFault::DeviceDisconnected));
        }
        let end = self
            .stop
            .get()
            .unwrap_or_else(|| qpc_100ns().unwrap_or_default());
        let available = ((end - origin).max(0) as u128 * 48000 / 10_000_000) as u64;
        let first = self.position.get();
        if available <= first {
            return Ok(vec![]);
        }
        if (available - first) > MAX_QUEUE_FRAMES as u64 {
            return Err(failure(self.mode, AudioFault::Backlog));
        }
        let samples = (first..available)
            .map(|i| {
                let phase = i as f64 * std::f64::consts::TAU * self.frequency / 48_000.;
                let tick = origin as u64 + i * 10_000_000 / 48_000;
                let amp = if tick % 20_000_000 < 1_800_000 {
                    0.46
                } else {
                    0.08
                };
                [phase.sin() as f32 * amp; 2]
            })
            .collect();
        self.position.set(available);
        Ok(vec![Packet {
            silence_gap: false,
            qpc: origin as u64 + first * 10_000_000 / 48000,
            position: first,
            discontinuity: false,
            frames: samples,
        }])
    }
}

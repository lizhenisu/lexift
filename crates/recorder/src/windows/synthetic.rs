//! The test build has no access to an audio endpoint. Synthesize independent
//! tones on the same QPC timeline used by the real capture and PCM mixer.
use super::{
    capture::qpc_100ns,
    guarded::{Fault, active},
};
use crate::{Error, Result};
use lexift_media::audio::MAX_QUEUE_FRAMES;
use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering},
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
    frequency: f64,
    start: Cell<i64>,
    stop: Cell<Option<i64>>,
    position: Cell<u64>,
}
impl Source {
    pub fn prepare(system: bool) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if active(Fault::AudioDenied) {
            return Err(Error::PermissionDenied);
        }
        if active(Fault::AudioUnavailable) {
            return Err(Error::Unavailable);
        }
        Ok(Self {
            token: NEXT.fetch_add(1, Ordering::Relaxed),
            frequency: if system { 440. } else { 660. },
            start: Cell::new(0),
            stop: Cell::new(Some(0)),
            position: Cell::new(0),
        })
    }
    pub fn status(&self) -> Result<(bool, bool)> {
        if active(Fault::DeviceChanged) {
            return Err(Error::new("Recording audio device changed"));
        }
        if active(Fault::ServiceStopped) {
            return Err(Error::new("Recording audio service unavailable"));
        }
        if active(Fault::AudioBacklog) {
            return Err(Error::new("Recording audio queue is full"));
        }
        Ok((true, self.stop.get().is_none()))
    }
    pub fn start(&self) {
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
        if origin == 0 {
            return Ok(vec![]);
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
            return Err(Error::new("Recording audio queue is full"));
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

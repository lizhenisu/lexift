//! Isolated per-request checkpoints. Never carry handles, image bytes, paths
//! or process IDs in a timing frame. The original private pipes are mandatory.
use super::capture::{DeviceObserver, DeviceStep, qpc_100ns};
use crate::{Error, Identity, Prepare, Result};
use std::{
    io::{self, ErrorKind, Read, Write},
    sync::{
        Arc, OnceLock,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::Duration,
};

pub(super) const ONLY: &str = "--recording-prepare-only";
#[cfg(not(feature = "adapter-profile"))]
const VERSION: &[u8; 8] = b"LXPREP01";
const N: usize = 16;
const M: usize = 14;

#[repr(usize)]
pub(crate) enum Phase {
    Begin,
    Submit,
    Dispatch,
    Checked,
    Guard,
    Spawn,
    Spawned,
    Assigned,
    Pump,
    Sent,
    Runtime,
    Validated,
    Buffers,
    // Stamped by the reader thread, possibly before Sent or Buffers.
    ReadyRead,
    Prepared,
    Observed,
}

#[repr(usize)]
pub(super) enum Worker {
    Entry,
    Parent,
    ConfigRead,
    ConfigChecked,
    Mapping,
    Dpi,
    Apartment,
    Monitor,
    Device,
    Dxgi,
    WinRt,
    WgcLibrary,
    Staging,
    Ready,
}

fn now() -> i64 {
    // A failed clock read will reject the sample, never the security checks.
    qpc_100ns().unwrap_or(0)
}

#[derive(Clone, Copy, Default)]
struct Sample {
    host: [i64; N],
    worker: [i64; M],
    #[cfg(feature = "adapter-profile")]
    adapter: [u8; 3],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WaitPoint {
    Host,
    Reader,
}

/// One signal proves the real reader received the validated device reply.
/// The other proves that the controller has reached its bounded wait.
pub struct PreparationWait {
    arrivals: Receiver<WaitPoint>,
}
impl PreparationWait {
    pub fn blocked(self) -> Result<()> {
        let receive = || {
            self.arrivals
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| Error::Unavailable)
        };
        let first = receive()?;
        let second = receive()?;
        if first == second {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

pub(crate) struct Host {
    pub(super) hold: Option<SyncSender<WaitPoint>>,
    owner: Identity,
    sample: Sample,
    result: Arc<OnceLock<Sample>>,
}

/// A single snapshot tied to the same prepare and the same worker. Neither
/// the recorder nor any process handle is retained after cancellation.
pub struct PreparationTicket {
    owner: Identity,
    result: Arc<OnceLock<Sample>>,
}

/// Elapsed 100 ns QPC ticks from the host request. Host setup overlaps the
/// worker's initial instructions. Do not add both branches of the handshake.
#[derive(Debug, Clone, Copy)]
pub struct PreparationTiming {
    pub host: [i64; N],
    pub worker: [i64; M],
    /// Actual DXGI ordinal, first minimum-power hardware, owns the output.
    #[cfg(feature = "adapter-profile")]
    pub adapter: [u8; 3],
}

impl Sample {
    fn timing(self) -> Result<PreparationTiming> {
        let start = self.host[0];
        let host = self.host;
        let worker = self.worker;
        // The pump may receive the reply before the writing thread gets
        // scheduled again. Only require real happens-before relationships.
        if start <= 0
            || !host[..=Phase::Buffers as usize].is_sorted()
            || !host[Phase::ReadyRead as usize..].is_sorted()
            || host[Phase::Buffers as usize] > host[Phase::Prepared as usize]
            || !worker.is_sorted()
            || worker[Worker::Entry as usize] < host[Phase::Spawn as usize]
            || worker[Worker::ConfigRead as usize] < host[Phase::Pump as usize]
            || worker[Worker::Ready as usize] > host[Phase::ReadyRead as usize]
        {
            return Err(Error::Stale);
        }
        Ok(PreparationTiming {
            host: host.map(|tick| tick - start),
            worker: worker.map(|tick| tick - start),
            #[cfg(feature = "adapter-profile")]
            adapter: self.adapter,
        })
    }
}

impl PreparationTicket {
    pub fn observed(self, identity: Identity) -> Result<PreparationTiming> {
        let time = now();
        if self.owner != identity {
            return Err(Error::Stale);
        }
        let mut sample = *self.result.get().ok_or(Error::Stale)?;
        sample.host[Phase::Observed as usize] = time;
        sample.timing()
    }
}

impl Host {
    pub(crate) fn arm(request: &Prepare) -> Result<(Box<Self>, PreparationTicket)> {
        if request.identity.session == 0
            || request.identity.operation == 0
            || request.identity.request != 1
            || !request.excluded_windows.is_empty()
            || (request.bounds.width(), request.bounds.height()) != (640, 360)
            || !super::guarded::approved(request.monitor_bounds)
        {
            return Err(Error::PermissionDenied);
        }
        let owner = request.identity;
        let result = Arc::new(OnceLock::new());
        let mut probe = Box::new(Self {
            hold: None,
            owner,
            sample: Sample::default(),
            result: result.clone(),
        });
        probe.stamp(Phase::Begin);
        Ok((probe, PreparationTicket { owner, result }))
    }
    pub(crate) fn withhold(&mut self) -> PreparationWait {
        let (send, arrivals) = sync_channel(2);
        self.hold = Some(send);
        PreparationWait { arrivals }
    }

    pub(crate) fn stamp(&mut self, phase: Phase) {
        self.sample.host[phase as usize] = now();
    }
    pub(super) fn accept(&mut self, packet: &Packet) {
        self.sample.host[Phase::ReadyRead as usize] = packet.received;
        self.sample.worker = packet.worker;
        #[cfg(feature = "adapter-profile")]
        {
            self.sample.adapter = packet.adapter;
        }
    }
    pub(super) fn ready(mut self, owner: Identity) -> Result<()> {
        if self.owner != owner {
            return Err(Error::Stale);
        }
        self.stamp(Phase::Prepared);
        self.result.set(self.sample).map_err(|_| Error::Stale)
    }
}

pub(super) struct Producer([i64; M], #[cfg(feature = "adapter-profile")] [u8; 8]);

impl DeviceObserver for Producer {
    fn approved(&self, monitor: lexift_capture::Rect) -> bool {
        super::guarded::approved(monitor)
    }

    fn stamp(&mut self, step: DeviceStep) {
        self.stamp(match step {
            DeviceStep::Dpi => Worker::Dpi,
            DeviceStep::Apartment => Worker::Apartment,
            DeviceStep::Monitor => Worker::Monitor,
            DeviceStep::Device => Worker::Device,
            DeviceStep::Dxgi => Worker::Dxgi,
            DeviceStep::WinRt => Worker::WinRt,
            DeviceStep::WgcLibrary => Worker::WgcLibrary,
            DeviceStep::Staging => Worker::Staging,
        });
    }
}

impl Producer {
    pub(super) fn enter() -> Option<Self> {
        let mut args = std::env::args_os().skip(1);
        if args.next()?.as_os_str() != "--recording-source-worker"
            || args.next()?.as_os_str() != ONLY
            || args.next().is_some()
        {
            return None;
        }
        let mut data = Self(
            [0; M],
            #[cfg(feature = "adapter-profile")]
            [0; 8],
        );
        data.stamp(Worker::Entry);
        Some(data)
    }
    pub(super) fn stamp(&mut self, point: Worker) {
        self.0[point as usize] = now();
    }
    #[cfg(feature = "adapter-profile")]
    pub(super) fn adapter(&mut self, header: [u8; 8]) {
        self.1 = header;
    }
    pub(super) fn write(&mut self, pipe: &mut impl Write, ready: i64) -> io::Result<()> {
        self.0[Worker::Ready as usize] = ready;
        let mut packet = [0u8; 8 + M * 8];
        #[cfg(not(feature = "adapter-profile"))]
        packet[..8].copy_from_slice(VERSION);
        #[cfg(feature = "adapter-profile")]
        packet[..8].copy_from_slice(&self.1);
        for (dst, tick) in packet[8..].as_chunks_mut::<8>().0.iter_mut().zip(self.0) {
            *dst = tick.to_le_bytes();
        }
        pipe.write_all(&packet)?;
        pipe.flush()
    }
}

/// One bounded extension after the original three-word READY, before any
/// grant. The original five-second watchdog also covers an incomplete frame.
pub(super) struct Packet {
    received: i64,
    worker: [i64; M],
    #[cfg(feature = "adapter-profile")]
    adapter: [u8; 3],
}
impl Packet {
    pub(super) fn read(pipe: &mut impl Read, ready: i64) -> io::Result<Self> {
        let received = now();
        let mut packet = [0u8; 8 + M * 8];
        pipe.read_exact(&mut packet)?;
        let ticks = packet[8..].as_chunks::<8>().0;
        let worker = std::array::from_fn(|i| i64::from_le_bytes(ticks[i]));
        #[cfg(not(feature = "adapter-profile"))]
        let valid = &packet[..8] == VERSION;
        #[cfg(feature = "adapter-profile")]
        let valid = super::adapter::valid(&packet[..8]);
        if !valid
            || worker[0] <= 0
            || !worker.is_sorted()
            || worker[Worker::Ready as usize] != ready
            || ready > received
        {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(Self {
            received,
            worker,
            #[cfg(feature = "adapter-profile")]
            adapter: [packet[5], packet[6], packet[7]],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_reply_requires_every_tick_in_order_and_the_same_ready_clock() {
        let mut producer = Producer(
            std::array::from_fn(|i| i as i64 + 1),
            #[cfg(feature = "adapter-profile")]
            super::super::adapter::FIXTURE,
        );
        let mut bytes = Vec::new();
        producer.write(&mut bytes, 20).unwrap();
        assert_eq!(bytes.len(), 120);
        assert_eq!(
            Packet::read(&mut &bytes[..], 20).unwrap().worker,
            producer.0
        );
        for n in 0..bytes.len() {
            assert!(Packet::read(&mut &bytes[..n], 20).is_err());
        }
        assert!(Packet::read(&mut &bytes[..], 21).is_err());
        for index in [0, 8, 40, 112] {
            let mut bad = bytes.clone();
            bad[index] = 0;
            assert!(Packet::read(&mut &bad[..], 20).is_err());
        }
    }

    #[test]
    fn withheld_reply_requires_both_independent_signals_in_either_order() {
        use WaitPoint::{Host, Reader};
        for first in [Host, Reader] {
            for second in [Some(Reader), Some(Host), None] {
                let (tx, arrivals) = sync_channel(2);
                tx.try_send(first).unwrap();
                if let Some(point) = second {
                    tx.try_send(point).unwrap();
                }
                drop(tx);
                assert_eq!(
                    PreparationWait { arrivals }.blocked().is_ok(),
                    second.is_some_and(|other| other != first)
                );
            }
        }
    }

    #[test]
    fn overlap_is_permitted_but_neither_side_can_precede_its_source() {
        let sample = Sample {
            #[cfg(feature = "adapter-profile")]
            adapter: [0, 1, 1],
            host: [
                100, 110, 120, 130, 140, 180, 220, 230, 240, 470, 480, 490, 500, 480, 510, 520,
            ],
            worker: [
                190, 200, 250, 260, 270, 280, 290, 300, 405, 420, 430, 440, 450, 460,
            ],
        };
        let result = sample.timing().unwrap();
        assert_eq!(result.host[0], 0);
        assert_eq!(result.worker[0], 90);
        // Both early and late READY deliveries are legal. A caller cannot
        // report Prepared before the worker and the codec have both finished.
        for at in [465, 478, 491, 509] {
            let mut race = sample;
            race.host[Phase::ReadyRead as usize] = at;
            assert!(race.timing().is_ok());
        }
        for (worker, index, tick) in [
            (true, 0, 175),
            (true, 2, 235),
            (true, 13, 481),
            (false, 10, 469),
            (false, 12, 511),
            (false, 13, 511),
            (false, 3, 0),
            (false, 15, 505),
        ] {
            let mut invalid = sample;
            if worker {
                invalid.worker[index] = tick;
            } else {
                invalid.host[index] = tick;
            }
            assert!(invalid.timing().is_err());
        }
    }
}

//! One request, two acknowledgements. Only BIND may overlap device creation.
use super::{
    Authority, BEGIN, BIND, CAN_BIND, FINAL, PAUSED_FINAL, READY, REFRESH, capture, denied,
};
use lexift_capture::Rect;
use std::{
    io::{self, ErrorKind, Read},
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    thread,
    time::{Duration, Instant},
};

pub(super) enum Wake {
    Arrived,
    Bound(i64, capture::Target),
    Authorize(u8, i64),
    Release,
    Exit,
}

/// Validate a first BIND before touching WGC, even while the render thread
/// is still in the driver. The normal authority also checks the queued event.
fn early_binding(first: Option<i64>, time: i64, now: i64) -> io::Result<()> {
    let start = first.ok_or(ErrorKind::PermissionDenied)?;
    Authority::Prepared(start).grant(BIND, time, now)?;
    Ok(())
}

pub(super) fn commands(
    events: SyncSender<Wake>,
    mut first: Option<i64>,
    roi: Rect,
    bounds: Rect,
) -> io::Result<()> {
    thread::Builder::new()
        .name("lexift-source-ack".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                let mut command = [0];
                let permit = first.take();
                let event = match input.read_exact(&mut command).map(|()| command[0]) {
                    Ok(1) => Wake::Release,
                    Ok(op @ (BIND | BEGIN | FINAL | PAUSED_FINAL | REFRESH)) => {
                        let mut bytes = [0; 8];
                        if input.read_exact(&mut bytes).is_err() {
                            break;
                        }
                        let time = i64::from_le_bytes(bytes);
                        if op == BIND {
                            let Ok(now) = capture::qpc_100ns() else { break };
                            if early_binding(permit, time, now).is_err() {
                                break;
                            }
                            let Ok(item) = capture::Target::bind_requested(roi, bounds, None)
                            else {
                                break;
                            };
                            Wake::Bound(time, item)
                        } else {
                            Wake::Authorize(op, time)
                        }
                    }
                    _ => break,
                };
                if events.send(event).is_err() {
                    return;
                }
            }
            let _ = events.send(Wake::Exit);
        })?;
    Ok(())
}

pub(super) const PREPARE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub(super) struct DeviceWait {
    armed_at: i64,
    sent: Instant,
}
impl DeviceWait {
    pub(super) fn new(armed_at: i64, sent: Instant) -> Self {
        Self { armed_at, sent }
    }
    pub(super) fn remaining(&self) -> Duration {
        PREPARE_TIMEOUT.saturating_sub(self.sent.elapsed())
    }
    /// Keep one deadline across media negotiation, the pipe
    /// exchange and D3D initialization. Reject a late reply even if queued.
    pub(super) fn complete(
        &self,
        rx: &Receiver<[i64; 3]>,
        wait: bool,
        now: impl FnOnce() -> i64,
    ) -> io::Result<bool> {
        let reply = if wait {
            rx.recv_timeout(self.remaining())
                .map_err(|error| match error {
                    RecvTimeoutError::Timeout => ErrorKind::TimedOut,
                    RecvTimeoutError::Disconnected => ErrorKind::BrokenPipe,
                })?
        } else {
            match rx.try_recv() {
                Ok(value) => value,
                Err(TryRecvError::Empty) if !self.remaining().is_zero() => return Ok(false),
                Err(TryRecvError::Empty) => return Err(ErrorKind::TimedOut.into()),
                Err(TryRecvError::Disconnected) => return Err(ErrorKind::BrokenPipe.into()),
            }
        };
        match reply {
            [READY, 0, at] if at >= self.armed_at && at <= now() && !self.remaining().is_zero() => {
                Ok(true)
            }
            _ => denied(),
        }
    }
}

pub(super) fn admission(
    ack: [i64; 3],
    sent: Instant,
    measured: bool,
    now: i64,
) -> io::Result<Option<DeviceWait>> {
    match ack {
        [_, _, at] if at <= 0 || at > now || sent.elapsed() >= PREPARE_TIMEOUT => denied(),
        // The diagnostic probe waits for all driver work and cannot bind.
        [READY, 0, _] if measured => Ok(None),
        [CAN_BIND, 0, at] if !measured => Ok(Some(DeviceWait::new(at, sent))),
        _ => denied(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::bridge::{ERROR, FRAME, GRANTED};
    use std::sync::mpsc::sync_channel;

    #[test]
    fn only_the_first_fresh_authorization_can_open_the_target() {
        let mut first = Some(20);
        assert!(early_binding(first, 19, 21).is_err());
        assert!(early_binding(first, 22, 21).is_err());
        assert!(early_binding(first.take(), 20, 21).is_ok());
        assert!(early_binding(first, 21, 22).is_err());
        assert!(early_binding(None, 0, 0).is_err());
    }

    #[test]
    fn the_device_probe_and_a_real_session_cannot_swap_handshakes() {
        let now = Instant::now();
        let pending = admission([CAN_BIND, 0, 40], now, false, 41).unwrap();
        assert!(pending.is_some());
        assert!(admission([READY, 0, 40], now, true, 41).unwrap().is_none());
        assert!(admission([READY, 0, 40], now, false, 41).is_err());
        assert!(admission([CAN_BIND, 0, 40], now, true, 41).is_err());
        for bad in [
            [ERROR, 0, 41],
            [CAN_BIND, 1, 40],
            [CAN_BIND, 0, 0],
            [CAN_BIND, 0, 42],
        ] {
            assert!(admission(bad, now, false, 41).is_err());
        }
        assert!(admission([CAN_BIND, 0, 40], now - PREPARE_TIMEOUT, false, 41).is_err());
    }

    #[test]
    fn readiness_requires_a_fresh_reply_on_the_same_deadline() {
        let pending = DeviceWait::new(100, Instant::now());
        let (tx, rx) = sync_channel(1);
        assert!(!pending.complete(&rx, false, || 150).unwrap());
        for bad in [
            [CAN_BIND, 0, 100],
            [READY, 0, 99],
            [READY, 0, 151],
            [READY, 1, 102],
            [GRANTED, 0, 100],
            [ERROR, 0, 0],
            [FRAME, 0, 100],
        ] {
            tx.try_send(bad).unwrap();
            assert!(pending.complete(&rx, true, || 150).is_err());
        }
        for block in [true, false] {
            tx.try_send([READY, 0, 120]).unwrap();
            assert!(pending.complete(&rx, block, || 150).unwrap());
        }
        let expired = DeviceWait::new(100, Instant::now() - PREPARE_TIMEOUT);
        assert!(expired.complete(&rx, false, || 150).is_err());
        tx.try_send([READY, 0, 110]).unwrap();
        assert!(expired.complete(&rx, true, || 150).is_err());
        drop(tx);
        for block in [false, true] {
            assert_eq!(
                pending.complete(&rx, block, || 150).unwrap_err().kind(),
                ErrorKind::BrokenPipe
            );
        }
    }
}

//! Private, fixed-width transport. All boundaries are validated independently
//! in both processes. Frames use one unnamed section; the command pipe contains
//! identities, versions, sizes and per-frame hand-offs only.
use crate::{Failure, Pause, Rect, Request, SLOT_BYTES};
use lexift_capture::{WindowCandidate, WindowToken};
use std::io::{self, ErrorKind, Read, Write};

const MAGIC: i64 = i64::from_le_bytes(*b"LXTP\0\0\0\x02");
pub(super) fn denied<T>() -> io::Result<T> {
    Err(ErrorKind::PermissionDenied.into())
}
fn read<const N: usize>(from: &mut impl Read) -> io::Result<[i64; N]> {
    let mut words = [0; N];
    for word in &mut words {
        let mut buf = [0; 8];
        from.read_exact(&mut buf)?;
        *word = i64::from_le_bytes(buf);
    }
    Ok(words)
}
fn send(to: &mut impl Write, words: &[i64]) -> io::Result<()> {
    for word in words {
        to.write_all(&word.to_le_bytes())?;
    }
    to.flush()
}

#[derive(Clone, Copy)]
pub(super) struct Config {
    pub request: Request,
    pub nonce: [i64; 2],
    pub memory: isize,
    pub target: isize,
    pub stop: isize,
    pub thread: u32,
}
impl Config {
    pub fn transmit(self, to: &mut impl Write) -> io::Result<()> {
        let window = self.request.candidate;
        let mut values = [0; 18];
        values[..9].copy_from_slice(&[
            MAGIC,
            self.nonce[0],
            self.nonce[1],
            self.memory as i64,
            self.target as i64,
            window.window.0 as i64,
            i64::from(window.process_id),
            i64::from(self.thread),
            i64::from(self.request.region.is_some()),
        ]);
        values[17] = self.stop as i64;
        for (slot, area) in values[9..17]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip([window.bounds, self.request.region.unwrap_or_default()])
        {
            *slot = [area.left, area.top, area.right, area.bottom].map(i64::from);
        }
        send(to, &values)
    }
    pub fn receive(from: &mut impl Read) -> io::Result<Self> {
        let wire = read::<18>(from)?;
        let invalid = |_| io::Error::from(ErrorKind::InvalidData);
        if wire[0] != MAGIC
            || wire[1..3] == [0, 0]
            || wire[3] <= 0
            || wire[4] <= 0
            || wire[3] == wire[4]
            || wire[17] <= 0
            || wire[3..5].contains(&wire[17])
            || wire[7] <= 0
            || !(0..=1).contains(&wire[8])
        {
            return denied();
        }
        let rect = |base: usize| -> io::Result<Rect> {
            let mut edges = [0; 4];
            for (v, n) in edges.iter_mut().zip(&wire[base..base + 4]) {
                *v = i32::try_from(*n).map_err(invalid)?;
            }
            Ok(Rect::new(edges[0], edges[1], edges[2], edges[3]))
        };
        let candidate = WindowCandidate {
            window: WindowToken(isize::try_from(wire[5]).map_err(invalid)?),
            process_id: u32::try_from(wire[6]).map_err(invalid)?,
            bounds: rect(9)?,
            order: 0,
        };
        let region = if wire[8] == 1 { Some(rect(13)?) } else { None };
        let request = Request::new(candidate, region).map_err(|_| ErrorKind::InvalidData)?;
        Ok(Self {
            request,
            nonce: [wire[1], wire[2]],
            memory: isize::try_from(wire[3]).map_err(invalid)?,
            target: isize::try_from(wire[4]).map_err(invalid)?,
            stop: isize::try_from(wire[17]).map_err(invalid)?,
            thread: u32::try_from(wire[7]).map_err(invalid)?,
        })
    }
    pub fn signal(self, to: &mut impl Write, serial: i64, event: Message) -> io::Result<()> {
        let [code, w, h] = match event {
            Message::Frame(w, h) => [1, w.into(), h.into()],
            Message::Pause(Pause::Minimized) => [2, 0, 0],
            Message::Pause(Pause::OutsideClient) => [3, 0, 0],
            Message::Pause(Pause::Limit) => [4, 0, 0],
            Message::End(failure) => [
                match failure {
                    Failure::Selection => 5,
                    Failure::Limit => 6,
                    Failure::Changed => 7,
                    _ => 8,
                },
                0,
                0,
            ],
        };
        send(to, &[self.nonce[0], self.nonce[1], serial, code, w, h])
    }
    pub fn event(self, from: &mut impl Read, serial: i64) -> io::Result<Message> {
        let [a, b, seq, code, w, h] = read(from)?;
        if [a, b] != self.nonce || seq != serial || seq <= 0 {
            return denied();
        }
        match (code, w, h) {
            (1, 1..=16384, 1..=16384) if w * h * 4 <= SLOT_BYTES as i64 => {
                Ok(Message::Frame(w as u32, h as u32))
            }
            (2, 0, 0) => Ok(Message::Pause(Pause::Minimized)),
            (3, 0, 0) => Ok(Message::Pause(Pause::OutsideClient)),
            (4, 0, 0) => Ok(Message::Pause(Pause::Limit)),
            (5, 0, 0) => Ok(Message::End(Failure::Selection)),
            (6, 0, 0) => Ok(Message::End(Failure::Limit)),
            (7, 0, 0) => Ok(Message::End(Failure::Changed)),
            (8, 0, 0) => Ok(Message::End(Failure::Unavailable)),
            _ => denied(),
        }
    }
    pub fn release(self, to: &mut impl Write, serial: i64) -> io::Result<()> {
        send(to, &[self.nonce[1], self.nonce[0], serial])
    }
    pub fn check_release(self, from: &mut impl Read, serial: i64) -> io::Result<()> {
        if read::<3>(from)? == [self.nonce[1], self.nonce[0], serial] {
            Ok(())
        } else {
            denied()
        }
    }
}
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub(super) enum Message {
    Frame(u32, u32),
    Pause(Pause),
    End(Failure),
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> Config {
        let candidate = WindowCandidate {
            window: WindowToken(413),
            process_id: 2,
            bounds: Rect::new(-100, 50, 525, 566),
            order: 9,
        };
        Config {
            request: Request::new(candidate, Some(Rect::new(8, 90, 31, 466))).unwrap(),
            nonce: [10, 20],
            memory: 123,
            target: 789,
            stop: 456,
            thread: 24,
        }
    }
    #[test]
    fn a_session_requires_its_distinct_wait_only_handle() {
        let config = setup();
        let mut packet = Vec::new();
        config.transmit(&mut packet).unwrap();
        assert_eq!(packet.len(), 18 * 8);
        assert_eq!(Config::receive(&mut &packet[..]).unwrap().stop, config.stop);
        for length in 0..packet.len() {
            assert!(Config::receive(&mut &packet[..length]).is_err());
        }
        for bad in [0, -1, config.memory, config.target] {
            let mut invalid = Vec::new();
            Config {
                stop: bad,
                ..config
            }
            .transmit(&mut invalid)
            .unwrap();
            assert!(Config::receive(&mut &invalid[..]).is_err());
        }
        packet[7] = 1;
        assert!(Config::receive(&mut &packet[..]).is_err());
    }
    #[test]
    fn reject_unidentified_or_replayed_frames() {
        let config = setup();
        let mut packet = Vec::new();
        config.transmit(&mut packet).unwrap();
        let decoded = Config::receive(&mut &packet[..]).unwrap();
        assert_eq!(decoded.request.region, config.request.region);
        packet[0] ^= 1;
        assert!(Config::receive(&mut &packet[..]).is_err());
        let mut response = Vec::new();
        config
            .signal(&mut response, 1, Message::Frame(200, 120))
            .unwrap();
        assert_eq!(
            decoded.event(&mut &response[..], 1).unwrap(),
            Message::Frame(200, 120)
        );
        assert!(decoded.event(&mut &response[..], 2).is_err());
        response[3] ^= 77;
        assert!(decoded.event(&mut &response[..], 1).is_err());
        response.clear();
        config
            .signal(&mut response, 2, Message::Frame(3840, 2160))
            .unwrap();
        assert!(decoded.event(&mut &response[..], 2).is_err());
        response.clear();
        config.release(&mut response, 3).unwrap();
        assert!(decoded.check_release(&mut &response[..], 3).is_ok());
        assert!(decoded.check_release(&mut &response[..], 4).is_err());
    }
}

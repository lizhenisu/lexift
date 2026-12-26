//! Reduce owned-process loopback immediately to timing, amplitude and zero
//! crossing counts. Do not retain PCM buffers or write sample data.
pub const RATE: u64 = 48_000;
const BLOCK: u32 = 48;
const LIMIT: usize = 320;

#[derive(Debug, Default, Clone, Copy)]
pub struct Pulse {
    pub at: u64,
    pub frames: u32,
    pub energy: [u64; 2],
    pub crossings: [u32; 2],
}

#[derive(Default)]
pub struct Meter {
    pub pulses: Vec<Pulse>,
    pub frames: u64,
    pub packets: u32,
    pub amplitude: u16,
    pub gaps: u32,
    pub first: u64,
    pub last: u64,
    count: u32,
    start: u64,
    activity: [u64; 2],
    flips: [u32; 2],
    prior: [i16; 2],
    quiet: u32,
    current: Option<Pulse>,
}

impl Meter {
    pub fn packet(&mut self, at: u64, gap: bool, samples: &[[i16; 2]]) -> Result<(), &'static str> {
        if at == 0
            || at <= self.last
            || samples.is_empty()
            || samples.len() > RATE as usize
            || self.frames + samples.len() as u64 > 640 * RATE
            || self.packets >= 160_000
        {
            return Err("packet-bounds");
        }
        if self.packets == 0 {
            self.first = at;
        }
        if gap && self.packets > 0 {
            self.gaps += 1;
            if self.current.is_some() {
                return Err("lost-active-block");
            }
            self.count = 0;
            self.flips = [0; 2];
            self.activity = [0; 2];
            self.prior = [0; 2];
        }
        self.last = at;
        self.packets += 1;
        self.frames += samples.len() as u64;
        for (i, sample) in samples.iter().enumerate() {
            if self.count == 0 {
                self.start = at + i as u64 * 10_000_000 / RATE;
            }
            for (ch, &value) in sample.iter().enumerate() {
                self.amplitude = self.amplitude.max(value.unsigned_abs());
                self.activity[ch] += u64::from(value.unsigned_abs()).pow(2);
                if value.unsigned_abs() > 5 {
                    if (self.prior[ch] < 0) != (value < 0) {
                        self.flips[ch] += 1;
                    }
                    self.prior[ch] = value;
                }
            }
            self.count += 1;
            if self.count == BLOCK {
                self.block()?;
            }
        }
        Ok(())
    }
    fn block(&mut self) -> Result<(), &'static str> {
        let energy = std::mem::take(&mut self.activity);
        let flips = std::mem::take(&mut self.flips);
        self.count = 0;
        if energy.iter().any(|v| *v >= u64::from(BLOCK) * 9 * 9) {
            if self.pulses.len() >= LIMIT {
                return Err("too-many-onsets");
            }
            let p = self.current.get_or_insert(Pulse {
                at: self.start,
                ..Pulse::default()
            });
            if p.frames >= RATE as u32 / 5 {
                return Err("unexpected-sustained-signal");
            }
            self.quiet = 0;
            p.frames += BLOCK;
            for ch in 0..2 {
                p.energy[ch] += energy[ch];
                p.crossings[ch] += flips[ch];
            }
        } else if self.current.is_some() {
            self.quiet += 1;
            if self.quiet == 12 {
                self.pulses.push(self.current.take().unwrap());
            }
        }
        Ok(())
    }
    pub fn complete(&self) -> bool {
        self.current.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::signal;
    #[test]
    fn aggregate_rejects_gaps_during_a_pulse_and_detects_gain_on_both_channels() {
        let mut readings = Vec::new();
        for gain in [1., 0.5, 0.] {
            let mut meter = Meter::default();
            for i in 0..400 {
                let packet: Vec<_> = (0..480)
                    .map(|j| {
                        signal(480 * i + j, 96_000).map(|v| (v * 32767. * gain).round() as i16)
                    })
                    .collect();
                meter
                    .packet(1 + i as u64 * 100_000, false, &packet)
                    .unwrap();
            }
            assert_eq!(meter.packets, 400);
            assert_eq!(meter.first, 1);
            assert_eq!(meter.frames, 192000);
            assert!(meter.complete());
            assert!(meter.amplitude <= 131);
            if gain == 0. {
                assert!(meter.pulses.is_empty());
                continue;
            }
            assert_eq!(meter.pulses.len(), 2);
            let [p, q] = [meter.pulses[0], meter.pulses[1]];
            assert_eq!(q.at - p.at, 20_000_000);
            assert!(p.at.abs_diff(10_000_001) < 40_000);
            assert!((3500..=3840).contains(&p.frames));
            assert!(p.crossings[1] > p.crossings[0]);
            readings.push(p.energy);
        }
        for j in 0..2 {
            assert!((0.23..0.27).contains(&(readings[1][j] as f64 / readings[0][j] as f64)));
        }
        let mut meter = Meter::default();
        meter.packet(100, false, &[[64, 64]; 48]).unwrap();
        assert!(meter.packet(50, false, &[[0, 0]; 48]).is_err());
        assert!(meter.packet(200, true, &[[0, 0]; 48]).is_err());
        assert!(!meter.complete());
        assert_eq!(meter.gaps, 1);
    }
}

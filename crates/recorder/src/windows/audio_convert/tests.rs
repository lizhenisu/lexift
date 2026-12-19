//! Run the actual Media Foundation transform against generated PCM only.
//! These tests create no WASAPI clients and do not query a default device.
use super::*;
use lexift_media::codec::Runtime;
use std::f64::consts::TAU;
use windows::Win32::Media::Audio::{WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0};

struct Fixture {
    rate: u32,
    channels: u16,
    bits: u16,
    mask: u32,
}

impl Fixture {
    fn converter(&self) -> Converter {
        let block = self.channels * self.bits / 8;
        let format = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: 0xfffe,
                nChannels: self.channels,
                nSamplesPerSec: self.rate,
                nAvgBytesPerSec: self.rate * u32::from(block),
                nBlockAlign: block,
                wBitsPerSample: self.bits,
                cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: self.bits,
            },
            dwChannelMask: self.mask,
            SubFormat: if self.bits != 32 {
                MFAudioFormat_PCM
            } else {
                MFAudioFormat_Float
            },
        };
        // SAFETY: The packed header has a complete extension and lives until
        // the transform has copied its media type.
        unsafe { Converter::new(&raw const format.Format) }.unwrap()
    }

    fn pcm(&self, block: u32) -> Vec<u8> {
        let mut pcm = Vec::new();
        // Alternating 220/221-frame packets at 22.05 kHz must retain
        // their sample positions instead of losing half a frame per block.
        for i in block * self.rate / 100..(block + 1) * self.rate / 100 {
            let phase = f64::from(i) * TAU / f64::from(self.rate);
            for ch in 0..self.channels {
                let value = match ch {
                    0 => (phase * 440.).sin() * 0.24,
                    1 => (phase * 660.).sin() * 0.24,
                    _ => 0.,
                };
                if self.bits == 16 {
                    pcm.extend_from_slice(&((value * 32767.).round() as i16).to_le_bytes());
                } else if self.bits == 24 {
                    let signed = (value * 8_388_607.).round() as i32;
                    pcm.extend_from_slice(&signed.to_le_bytes()[..3]);
                } else {
                    pcm.extend_from_slice(&(value as f32).to_le_bytes());
                }
            }
        }
        pcm
    }

    fn verify(&self) {
        let mut converter = self.converter();
        let count = self.rate / 100;
        let first = self.pcm(0);
        assert!(
            converter
                .input(&first[..first.len() - 1], count, 1)
                .is_err()
        );
        assert!(converter.input(&first, count, u64::MAX).is_err());
        assert!(converter.input(&first, count, i64::MAX as u64 - 1).is_err());
        assert!(converter.input(&[], 0, 0).is_err());
        assert!(converter.input(&first, self.rate / 2 + 1, 0).is_err());
        let mut audio = Vec::new();
        let mut timestamps = Vec::new();
        let start = 10_000_000;
        for block in 0..50 {
            let at = block * self.rate / 100;
            let frames = (block + 1) * self.rate / 100 - at;
            let now = start + u64::from(at) * 10_000_000 / u64::from(self.rate);
            for (pts, samples) in converter.input(&self.pcm(block), frames, now).unwrap() {
                timestamps.push(pts);
                audio.extend(samples);
            }
        }
        let before = audio.len();
        for (pts, samples) in converter.finish().unwrap() {
            timestamps.push(pts);
            audio.extend(samples);
        }
        println!(
            "MF {} Hz {} ch {} bits, before drain {before}, total {}, first PTS {}",
            self.rate,
            self.channels,
            self.bits,
            audio.len(),
            timestamps[0]
        );
        assert!(timestamps[0].abs_diff(start) <= 10_000);
        assert!(timestamps.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(audio.len(), 24_000);
        assert!(
            audio
                .iter()
                .flatten()
                .all(|sample| sample.is_finite() && sample.abs() < 0.9)
        );
        // The 400 ms interior contains an integer number of periods for
        // both pitches. Check channel routing independently of the resampler.
        let part = &audio[2400..21_600];
        let amplitude = |channel: usize, frequency: f64| {
            let mut re = 0.0_f64;
            let mut im = 0.0_f64;
            for (i, pair) in part.iter().enumerate() {
                let phase = i as f64 * frequency * TAU / 48_000.;
                re += f64::from(pair[channel]) * phase.cos();
                im += f64::from(pair[channel]) * phase.sin();
            }
            re.hypot(im) * 2. / part.len() as f64
        };
        for channel in 0..2 {
            let tone = if channel == 0 || self.channels == 1 {
                440.
            } else {
                660.
            };
            let power = amplitude(channel, tone);
            assert!(power > 0.02 && power > 20. * amplitude(channel, 1100. - tone));
        }
        converter.reset().unwrap();
        converter.input(&self.pcm(8), count, 30_000_000).unwrap();
        converter.reset().unwrap();
        let mut drained = Vec::new();
        for block in 0..10 {
            let at = block * self.rate / 100;
            let frames = (block + 1) * self.rate / 100 - at;
            let now = 50_000_000 + u64::from(at) * 10_000_000 / u64::from(self.rate);
            let silence =
                vec![0; (frames * u32::from(self.channels) * u32::from(self.bits) / 8) as usize];
            drained.extend(converter.input(&silence, frames, now).unwrap());
        }
        drained.extend(converter.finish().unwrap());
        let total = drained.iter().map(|(_, pcm)| pcm.len()).sum::<usize>();
        assert_eq!(total, 4800);
        for (pts, pcm) in drained {
            assert!(pts >= 49_990_000 && pcm.iter().flatten().all(|v| v.abs() < 0.0001));
        }
    }
}

#[test]
fn tail_extension_never_fills_a_lost_native_sample() {
    assert_eq!(last_period(8_000, 4_000, 23_995), 5);
    assert_eq!(last_period(8_000, 4_000, 23_994), 0);
    assert_eq!(last_period(8_000, 4_000, 24_001), 0);
    assert_eq!(last_period(22_050, 11_025, 23_998), 2);
    assert_eq!(last_period(48_000, 24_000, 23_999), 0);
    assert_eq!(last_period(96_000, 48_000, 23_999), 0);
    assert_eq!(last_period(44_100, u64::MAX, 0), 0);
}

#[test]
fn resampler_converts_pcm_float_and_surround_and_flushes_previous_audio() {
    let _runtime = Runtime::start().unwrap();
    for fixture in [
        Fixture {
            rate: 8_000,
            channels: 1,
            bits: 16,
            mask: 4,
        },
        Fixture {
            rate: 22_050,
            channels: 1,
            bits: 16,
            mask: 4,
        },
        Fixture {
            rate: 48_000,
            channels: 2,
            bits: 24,
            mask: 3,
        },
        Fixture {
            rate: 192_000,
            channels: 8,
            bits: 32,
            mask: 0x63f,
        },
        Fixture {
            rate: 44_100,
            channels: 1,
            bits: 16,
            mask: 4,
        },
        Fixture {
            rate: 48_000,
            channels: 2,
            bits: 32,
            mask: 3,
        },
        Fixture {
            rate: 96_000,
            channels: 6,
            bits: 32,
            mask: 63,
        },
    ] {
        fixture.verify();
    }
}

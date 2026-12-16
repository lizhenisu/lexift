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
            SubFormat: if self.bits == 16 {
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
        let count = self.rate / 100;
        let mut pcm = Vec::new();
        for i in block * count..(block + 1) * count {
            let phase = f64::from(i) * TAU / f64::from(self.rate);
            for ch in 0..self.channels {
                let value = match ch {
                    0 => (phase * 440.).sin() * 0.24,
                    1 => (phase * 660.).sin() * 0.24,
                    _ => 0.,
                };
                if self.bits == 16 {
                    pcm.extend_from_slice(&((value * 32767.).round() as i16).to_le_bytes());
                } else {
                    pcm.extend_from_slice(&(value as f32).to_le_bytes());
                }
            }
        }
        pcm
    }

    fn verify(&self) {
        let converter = self.converter();
        let count = self.rate / 100;
        let first = self.pcm(0);
        assert!(
            converter
                .input(&first[..first.len() - 1], count, 1)
                .is_err()
        );
        assert!(converter.input(&first, count, u64::MAX).is_err());
        assert!(converter.input(&[], 0, 0).is_err());
        assert!(converter.input(&first, self.rate / 2 + 1, 0).is_err());
        let mut audio = Vec::new();
        let mut timestamps = Vec::new();
        let start = 10_000_000;
        for block in 0..50 {
            let now = start + u64::from(block) * 100_000;
            for (pts, samples) in converter.input(&self.pcm(block), count, now).unwrap() {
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
        assert!(audio.len().abs_diff(24_000) <= 2);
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
        converter.input(&self.pcm(9), count, 30_000_000).unwrap();
        converter.reset().unwrap();
        let silence = vec![0; first.len()];
        let mut drained = Vec::new();
        for block in 0..10 {
            drained.extend(
                converter
                    .input(&silence, count, 50_000_000 + block * 100_000)
                    .unwrap(),
            );
        }
        drained.extend(converter.finish().unwrap());
        let total = drained.iter().map(|(_, pcm)| pcm.len()).sum::<usize>();
        assert!(total.abs_diff(4800) <= 2);
        for (pts, pcm) in drained {
            assert!(pts >= 49_990_000 && pcm.iter().flatten().all(|v| v.abs() < 0.0001));
        }
    }
}

#[test]
fn resampler_converts_pcm_float_and_surround_and_flushes_previous_audio() {
    let _runtime = Runtime::start().unwrap();
    for fixture in [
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

//! Synthetic numbered frames and very quiet, windowed calibration tones.
pub const W: usize = 640;
pub const H: usize = 360;
pub const RATE: usize = 48000;
const PULSE: usize = RATE * 8 / 100;
const RAMP: usize = RATE / 200;
// -48 dBFS peak. No level changes on the user's device or other sessions.
const PEAK: f32 = 0.00398;

pub fn signal(at: usize, period: usize) -> [f32; 2] {
    let n = (at + period / 2) % period;
    if n >= PULSE {
        return [0.; 2];
    }
    let window = 0.5
        - 0.5 * (std::f32::consts::PI * n.min(PULSE - 1 - n).min(RAMP) as f32 / RAMP as f32).cos();
    [440., 660.]
        .map(|hz| PEAK * window * (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin())
}

fn block(frame: &mut [u8], x: usize, y: usize, w: usize, h: usize, [luma, u, v]: [u8; 3]) {
    let (plane, colors) = frame.split_at_mut(W * H);
    for line in y..y + h {
        plane[line * W + x..line * W + x + w].fill(luma);
    }
    for line in y / 2..(y + h) / 2 {
        for pair in colors[line * W + x..line * W + x + w]
            .as_chunks_mut::<2>()
            .0
        {
            pair.copy_from_slice(&[u, v]);
        }
    }
}
fn bw(on: bool) -> [u8; 3] {
    [if on { 234 } else { 17 }, 128, 128]
}

pub fn image(n: usize, fps: usize, frame: &mut [u8]) {
    let (y, uv) = frame.split_at_mut(W * H);
    y.fill(88);
    for pair in uv.as_chunks_mut::<2>().0 {
        pair.copy_from_slice(&[169, 110]);
    }
    for i in 0..18 {
        let value = bw(n & (1 << i) != 0);
        block(frame, 2 + i * 32, 8, 28, 30, value);
        block(frame, 96 + i * 24, 200, 20, 28, value);
    }
    let flash = (n + fps) % (2 * fps) < fps / 10;
    for (x, v) in [
        (36, bw(flash)),
        (160, [63, 102, 240]),
        (290, [173, 42, 26]),
        (420, [32, 240, 118]),
    ] {
        block(frame, x, 72, 88, 72, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flashes_and_start_of_each_test_pulse_share_the_two_second_grid() {
        let mut frame = vec![0; W * H * 3 / 2];
        for fps in [30, 60] {
            for n in [0, 1, fps - 1, fps, fps + 1, 2 * fps, 3 * fps, 600 * fps - 1] {
                image(n, fps, &mut frame);
                let active = frame[105 * W + 72] > 200;
                assert_eq!(active, (n + fps) % (fps * 2) < fps / 10);
                for i in 0..18 {
                    let bit = (n >> i) & 1 == 1;
                    assert_eq!(frame[23 * W + 16 + 32 * i] > 200, bit);
                    assert_eq!(frame[214 * W + 106 + 24 * i] > 200, bit);
                }
            }
        }
        let mut channels = [0f32; 2];
        for n in 0..RATE * 4 {
            let sample = signal(n, 2 * RATE);
            if !(RATE..RATE + PULSE).contains(&(n % (RATE * 2))) {
                assert_eq!(sample, [0.; 2]);
            }
            for channel in 0..2 {
                assert!(sample[channel].abs() <= 0.004);
                channels[channel] = channels[channel].max(sample[channel].abs());
            }
        }
        assert!(channels.iter().all(|n| *n > 0.00395));
    }
}

//! Independent renderer for the same QPC numbers and 200-field chart as
//! scripts/recorder/Surface.cs. Pixels are opaque BGRA in little endian.
use super::fail;
use windows::core::Result;

pub(super) struct Chart {
    width: usize,
    height: usize,
    pub(super) pixels: Vec<u32>,
}

const BACK: u32 = 0x3355aa;
const WHITE: u32 = 0xffffff;
impl Chart {
    pub(super) fn new(width: usize, height: usize) -> Result<Self> {
        if !(640..=4096).contains(&width)
            || !(360..=2400).contains(&height)
            || width * height > 8_388_608
        {
            return Err(fail());
        }
        Ok(Self {
            width,
            height,
            pixels: vec![BACK | 0xff000000; width * height],
        })
    }
    fn block(&mut self, x: usize, y: usize, w: usize, h: usize, rgb: u32) {
        let right = (x + w).min(self.width);
        if x >= right {
            return;
        }
        for line in y..(y + h).min(self.height) {
            let i = line * self.width;
            self.pixels[i + x..i + right].fill(0xff000000 | rgb);
        }
    }
    pub(super) fn draw(&mut self, tick: u64, mode: u8) {
        let id = match mode {
            1 => {
                let n = ((tick / 50_000) & 0x3ffff) as u32;
                if n >= 262142 { 0 } else { n }
            }
            2 => 262142,
            3 => 262143,
            _ => 12345,
        };
        for i in 0..18 {
            self.block(
                10 + i * 32,
                10,
                28,
                36,
                if id & (1 << i) != 0 { WHITE } else { 0 },
            );
        }
        let bright = mode == 1 && tick % 20_000_000 < 1_800_000;
        self.block(32, 70, 104, 88, if bright { WHITE } else { 0 });
        for (x, color) in [(160, 0xff0000), (288, 0x00ff00), (416, 0x0000ff)] {
            self.block(x, 70, 104, 88, color);
        }
        for i in 0..200 {
            let x = (i % 20) * 96;
            let y = 224 + (i / 20) * 80;
            let mix = id
                .wrapping_mul(374761393)
                .wrapping_add((i as u32).wrapping_mul(668265263));
            let mix = (mix ^ (mix >> 13)).wrapping_mul(1274126177);
            let mix = mix ^ (mix >> 16);
            let grey = 38 + 60 * (mix >> 30);
            self.block(x, y, 96, 80, grey * 0x010101);
            let u = (id as usize * 7 + i * 3) % 66;
            let accent = if mix & 16 == 0 { 0xf0c030 } else { 0x3064ea };
            self.block(x + u, y + 6, 28, 18, accent);
            self.block(x + 68 - u, y + 56, 28, 18, WHITE - accent);
        }
    }
}

pub(super) fn measure(image: &[u8]) -> Result<(u32, [u16; 200])> {
    if image.len() != 1920 * 1080 * 4 {
        return Err(fail());
    }
    let pixel = |x: usize, y: usize| -> &[u8] {
        let i = (y * 1920 + x) * 4;
        &image[i..i + 3]
    };
    for (x, bgr) in [
        (212, [0, 0, 255]),
        (344, [0, 255, 0]),
        (468, [255, 0, 0]),
        (560, [170, 85, 51]),
    ] {
        if pixel(x, 108)
            .iter()
            .zip(bgr)
            .any(|(&a, b)| a.abs_diff(b) > 4)
        {
            return Err(fail());
        }
    }
    let mut id = 0u32;
    for i in 0..18 {
        let color = pixel(26 + i * 32, 26);
        if color.iter().all(|&v| v >= 251) {
            id |= 1 << i;
        } else if color.iter().any(|&v| v > 4) {
            return Err(fail());
        }
    }
    // The same four source coordinates selected by the independent FFmpeg
    // nearest-neighbor review at 120x100. Emit one sum per cell, no image.
    let mut values = [0u16; 200];
    for (i, value) in values.iter_mut().enumerate() {
        for dx in [40, 56] {
            for dy in [36, 44] {
                let color = pixel((i % 20) * 96 + dx, 224 + (i / 20) * 80 + dy);
                *value += color.iter().map(|&v| u16::from(v)).sum::<u16>();
            }
        }
    }
    Ok((id, values))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_id_wrap_and_center_values() {
        let mut chart = Chart::new(1920, 1080).unwrap();
        for (tick, mode, id) in [
            (0, 1, 0),
            (262141, 1, 262141),
            (262142, 1, 0),
            (1, 2, 262142),
            (1, 3, 262143),
        ] {
            chart.draw(tick * 50_000, mode);
            let bytes: Vec<u8> = chart.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
            let (actual, sums) = measure(&bytes).unwrap();
            assert_eq!(id, actual);
            assert!(
                sums.iter()
                    .all(|&v| [38, 98, 158, 218].contains(&(v / 12)) && v % 12 == 0)
            );
            let expected = match id {
                0 => [456, 2616, 1896, 2616, 1176, 1176, 2616, 2616, 1896],
                262141 => [1896, 2616, 456, 456, 456, 2616, 456, 1896, 1896],
                262142 => [456, 2616, 2616, 1896, 1176, 456, 1176, 2616, 456],
                262143 => [2616, 1176, 456, 1176, 1176, 1896, 1176, 456, 456],
                _ => unreachable!(),
            };
            assert_eq!(
                [0, 1, 2, 19, 20, 177, 180, 198, 199].map(|i| sums[i]),
                expected
            );
        }
        assert!(measure(&[]).is_err());
        assert!(Chart::new(4096, 2400).is_err());
    }
}

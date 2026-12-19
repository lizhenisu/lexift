//! Adjust only the display crop in the software encoder's own H.264 High
//! sequence parameter set. Reject any format apart from progressive 8-bit
//! 4:2:0. The VUI, color, timing and reference-picture information survive.
use crate::{Error, Result};

struct Bits {
    data: Vec<bool>,
    offset: usize,
}

impl Bits {
    fn take(&mut self) -> Result<bool> {
        let value = *self.data.get(self.offset).ok_or(Error::Finalize)?;
        self.offset += 1;
        Ok(value)
    }

    fn unsigned(&mut self) -> Result<u32> {
        let mut leading = 0;
        while !self.take()? {
            leading += 1;
            if leading > 30 {
                return Err(Error::Finalize);
            }
        }
        let mut n = 1;
        for _ in 0..leading {
            n = (n << 1) | u32::from(self.take()?);
        }
        Ok(n - 1)
    }

    fn crop_range(&mut self, source: (u32, u32)) -> Result<(usize, (u32, u32))> {
        self.unsigned()?; // sequence ID
        if self.unsigned()? != 1 || self.unsigned()? != 0 || self.unsigned()? != 0 {
            return Err(Error::Finalize);
        }
        self.take()?; // qpprime_y_zero_transform_bypass_flag
        if self.take()? {
            // custom scaling lists
            return Err(Error::Finalize);
        }
        self.unsigned()?; // frame number size
        match self.unsigned()? {
            0 => {
                self.unsigned()?;
            }
            1 => {
                self.take()?;
                self.unsigned()?;
                self.unsigned()?;
                let offsets = self.unsigned()?;
                if offsets > 255 {
                    return Err(Error::Finalize);
                }
                for _ in 0..offsets {
                    self.unsigned()?;
                }
            }
            2 => (),
            _ => return Err(Error::Finalize),
        }
        self.unsigned()?; // reference count
        self.take()?; // frame number gaps
        let cols = self.unsigned()? + 1;
        let rows = self.unsigned()? + 1;
        if cols != source.0.div_ceil(16) || rows != source.1.div_ceil(16) || !self.take()? {
            return Err(Error::Finalize);
        }
        let coded = (cols * 16, rows * 16);
        self.take()?; // direct_8x8_inference_flag
        let start = self.offset;
        let (right, bottom) = if self.take()? {
            if self.unsigned()? != 0 {
                return Err(Error::Finalize);
            }
            let right = self.unsigned()?;
            if self.unsigned()? != 0 {
                return Err(Error::Finalize);
            }
            (right, self.unsigned()?)
        } else {
            (0, 0)
        };
        if right != (coded.0 - source.0) / 2 || bottom != (coded.1 - source.1) / 2 {
            return Err(Error::Finalize);
        }
        Ok((start, coded))
    }
}

fn code(bits: &mut Vec<bool>, value: u32) {
    let number = value + 1;
    let n = number.ilog2();
    bits.extend(std::iter::repeat_n(false, n as usize));
    bits.extend((0..=n).rev().map(|shift| number >> shift & 1 != 0));
}

pub(super) fn crop(nal: &[u8], source: (u32, u32), visible: (u32, u32)) -> Result<Vec<u8>> {
    if nal.len() > 512
        || !nal.starts_with(&[0x67, 100])
        || visible.0 > source.0
        || visible.1 > source.1
        || [source.0, source.1, visible.0, visible.1]
            .into_iter()
            .any(|n| !(2..=65534).contains(&n) || !n.is_multiple_of(2))
    {
        return Err(Error::Finalize);
    }
    let mut data = Vec::with_capacity(nal.len() * 8);
    let mut zeros = 0;
    for (index, &byte) in nal.iter().enumerate().skip(1) {
        if zeros == 2 && byte == 3 {
            if nal.get(index + 1).is_none_or(|v| *v > 3) {
                return Err(Error::Finalize);
            }
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        data.extend((0..8).rev().map(|shift| byte >> shift & 1 != 0));
    }
    let mut bits = Bits { data, offset: 24 };
    let (start, coded) = bits.crop_range(source)?;
    let last = bits.data.iter().rposition(|b| *b).ok_or(Error::Finalize)?;
    if last <= bits.offset {
        return Err(Error::Finalize);
    }
    let mut result = bits.data[..start].to_vec();
    result.push(true);
    for value in [0, (coded.0 - visible.0) / 2, 0, (coded.1 - visible.1) / 2] {
        code(&mut result, value);
    }
    result.extend_from_slice(&bits.data[bits.offset..=last]);
    result.resize(result.len().next_multiple_of(8), false);
    let mut out = vec![nal[0]];
    for chunk in result.as_chunks::<8>().0 {
        let octet = chunk.iter().fold(0u8, |n, &bit| (n << 1) | u8::from(bit));
        if octet <= 3 && out.ends_with(&[0, 0]) {
            out.push(3);
        }
        out.push(octet);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const INPUT: &[u8] = &[
        0x67, 0x64, 0x00, 0x1e, 0xac, 0x2b, 0x46, 0xf6, 0x02, 0x20, 0x00, 0x00, 0x03, 0x00, 0x20,
        0x00, 0x00, 0x0f, 0x01, 0xb4, 0x11, 0x08, 0xd4,
    ];

    #[test]
    fn replaces_display_crop_without_losing_timing_or_emulation_prevention() {
        let result = crop(INPUT, (48, 48), (16, 16)).unwrap();
        assert_eq!(
            result,
            &[
                0x67, 0x64, 0x00, 0x1e, 0xac, 0x2b, 0x46, 0xfc, 0x23, 0x08, 0xe0, 0x22, 0x00, 0x00,
                0x03, 0x00, 0x02, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x1b, 0x41, 0x10, 0x8d, 0x40
            ]
        );
    }

    #[test]
    fn rejects_wrong_source_unexpected_format_and_missing_fields() {
        for data in [
            &INPUT[..2],
            &INPUT[..5],
            &INPUT[..7],
            &[0x68, 100],
            &[0x67, 66],
            &[0x67, 100, 0, 0, 3, 9],
        ] {
            assert_eq!(crop(data, (48, 48), (16, 16)), Err(Error::Finalize));
        }
        for source in [
            (64, 48),
            (48, 34),
            (48, 47),
            (48, 10),
            (0, 0),
            (u32::MAX, 48),
        ] {
            assert_eq!(crop(INPUT, source, (16, 16)), Err(Error::Finalize));
        }
    }
}

//! Packed clipboard DIBs. No system codec, profile loading, or file paths.
use super::{Error, allocate, length};

fn word(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let part = bytes.get(offset..offset + 2).ok_or(Error::Invalid)?;
    Ok(u16::from_le_bytes([part[0], part[1]]))
}
fn long(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let part = bytes.get(offset..offset + 4).ok_or(Error::Invalid)?;
    Ok(u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
}

pub(super) struct Layout {
    pub width: u32,
    pub height: u32,
    bottom_up: bool,
    bits: usize,
    offset: usize,
    stride: usize,
    palette: usize,
    masks: [u32; 4],
}

impl Layout {
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let header = long(bytes, 0)? as usize;
        if !matches!(header, 40 | 52 | 56 | 108 | 124) {
            return Err(Error::Unsupported);
        }
        if bytes.len() < header || word(bytes, 12)? != 1 {
            return Err(Error::Invalid);
        }
        let w = long(bytes, 4)? as i32;
        let h = long(bytes, 8)? as i32;
        if w <= 0 || h == i32::MIN {
            return Err(Error::Invalid);
        }
        let (width, height) = (w as u32, h.unsigned_abs());
        length(width, height)?;
        let bits = word(bytes, 14)? as usize;
        let encoding = long(bytes, 16)?;
        if !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32)
            || !matches!(encoding, 0 | 3 | 6)
            || (encoding != 0 && !matches!(bits, 16 | 32))
        {
            return Err(Error::Unsupported);
        }

        let mut palette = header;
        let masks = if encoding == 0 {
            if bits == 16 {
                [0x7c00, 0x3e0, 0x1f, 0]
            } else {
                [
                    0xff0000,
                    0xff00,
                    0xff,
                    if bits == 32 && header >= 108 {
                        long(bytes, 52)?
                    } else {
                        0
                    },
                ]
            }
        } else {
            if header == 40 {
                palette += if encoding == 6 { 16 } else { 12 };
            }
            if encoding == 6 && palette < 56 {
                return Err(Error::Invalid);
            }
            [
                long(bytes, 40)?,
                long(bytes, 44)?,
                long(bytes, 48)?,
                if palette >= 56 { long(bytes, 52)? } else { 0 },
            ]
        };
        if bits >= 16 {
            let mut used = 0;
            for (index, &mask) in masks.iter().enumerate() {
                if mask == 0 && index == 3 && encoding != 6 {
                    continue;
                }
                if mask == 0 || (bits < 32 && mask >> bits != 0) || used & mask != 0 {
                    return Err(Error::Invalid);
                }
                let shifted = mask >> mask.trailing_zeros();
                if shifted & shifted.wrapping_add(1) != 0 {
                    return Err(Error::Invalid);
                }
                used |= mask;
            }
        }
        let mut colors = long(bytes, 32)? as usize;
        if bits <= 8 {
            let maximum = 1 << bits;
            if colors == 0 {
                colors = maximum;
            }
            if colors > maximum {
                return Err(Error::Invalid);
            }
        }
        let mut offset = palette
            .checked_add(colors.checked_mul(4).ok_or(Error::Invalid)?)
            .ok_or(Error::Invalid)?;
        let stride = (width as usize * bits).div_ceil(32) * 4;
        let size = stride.checked_mul(height as usize).ok_or(Error::Invalid)?;
        let tail = bytes.len().checked_sub(size).ok_or(Error::Invalid)?;
        if offset > tail {
            return Err(Error::Invalid);
        }
        if header == 124 {
            let profile = long(bytes, 112)? as usize;
            let profile_size = long(bytes, 116)? as usize;
            if profile_size != 0
                && (profile < offset + size
                    || profile
                        .checked_add(profile_size)
                        .is_none_or(|end| end > bytes.len()))
            {
                return Err(Error::Invalid);
            }
            // A synthesized V5 can retain the original 40-byte DIB's external
            // RGB masks. Do not discard genuine pixels that only resemble masks.
            if encoding == 3
                && colors == 0
                && masks[3] == 0
                && profile == 0
                && profile_size == 0
                && long(bytes, 20)? as usize == size
                && tail - offset == 12
                && bytes[offset..tail] == bytes[40..52]
            {
                offset = tail;
            }
        }
        Ok(Self {
            width,
            height,
            bottom_up: h > 0,
            bits,
            offset,
            stride,
            palette,
            masks,
        })
    }

    pub fn unpack(&self, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let mut pixels = allocate(length(self.width, self.height)?)?;
        for (y, destination) in pixels.chunks_exact_mut(self.width as usize * 4).enumerate() {
            let index = if self.bottom_up {
                self.height as usize - 1 - y
            } else {
                y
            };
            let start = self.offset + index * self.stride;
            let row = &bytes[start..start + self.stride];
            for (x, pixel) in destination.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let rgba = match self.bits {
                    1 | 4 | 8 => {
                        let shift = 8 - self.bits - (x * self.bits % 8);
                        let entry =
                            (usize::from(row[x * self.bits / 8]) >> shift) & ((1 << self.bits) - 1);
                        let p = self.palette + 4 * entry;
                        if p + 4 > self.offset {
                            return Err(Error::Invalid);
                        }
                        [bytes[p + 2], bytes[p + 1], bytes[p], 255]
                    }
                    24 => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                    _ => {
                        let value = if self.bits == 16 {
                            u32::from(word(row, x * 2)?)
                        } else {
                            long(row, x * 4)?
                        };
                        self.masks.map(|m| channel(value, m))
                    }
                };
                *pixel = rgba;
            }
        }
        Ok(pixels)
    }
}

fn channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 255;
    }
    let shift = mask.trailing_zeros();
    let peak = u64::from(mask >> shift);
    ((u64::from((value & mask) >> shift) * 255 + peak / 2) / peak) as u8
}

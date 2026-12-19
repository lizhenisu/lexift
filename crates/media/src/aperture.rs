//! The Windows software H.264 transform rejects either side <= 32.
//! Only for such crops, pad with selected edge pixels, then describe
//! the intended display window in the encoder's own finished MP4. The
//! sample data and chunk positions never change. Unexpected layout is
//! a failed export and the unpublished staging file is retired.
mod sps;
use crate::{Error, Result, export::check};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    sync::atomic::AtomicBool,
};

type Size = (u32, u32);
pub(crate) fn encode_size((width, height): Size) -> Size {
    let side = |n| if n <= 32 { 48 } else { n };
    (side(width), side(height))
}

fn read<const N: usize>(file: &mut File, start: u64) -> Result<[u8; N]> {
    file.seek(SeekFrom::Start(start))?;
    let mut data = [0u8; N];
    file.read_exact(&mut data)?;
    Ok(data)
}

fn write(file: &mut File, start: u64, data: &[u8]) -> Result<()> {
    file.seek(SeekFrom::Start(start))?;
    file.write_all(data)?;
    Ok(())
}

#[derive(Clone, Copy)]
struct Atom {
    start: u64,
    end: u64,
}
impl Atom {
    /// Locate one box within its parent, skipping e.g. the extended mdat
    /// header. The MF sink emits ordinary 32-bit sizes for the moov tree.
    fn find(self, file: &mut File, skip: u64, tag: &[u8; 4]) -> Result<Self> {
        let mut start = self.start.checked_add(skip).ok_or(Error::Finalize)?;
        for _ in 0..64 {
            if self.end.saturating_sub(start) < 8 {
                break;
            }
            let bytes = read::<8>(file, start)?;
            let n = u32::from_be_bytes(bytes[..4].try_into().unwrap());
            let length = if n == 1 && self.end - start >= 16 {
                u64::from_be_bytes(read(file, start + 8)?)
            } else {
                u64::from(n)
            };
            if length < 8 || length > self.end - start {
                return Err(Error::Finalize);
            }
            if &bytes[4..] == tag && n != 1 {
                return Ok(Self {
                    start,
                    end: start + length,
                });
            }
            start += length;
        }
        Err(Error::Finalize)
    }
    fn child(self, file: &mut File, tag: &[u8; 4]) -> Result<Self> {
        self.find(file, 8, tag)
    }
    fn payload(self) -> u64 {
        self.end - self.start - 8
    }
}

fn fixed((w, h): Size) -> [u8; 8] {
    ((u64::from(w) << 48) | (u64::from(h) << 16)).to_be_bytes()
}
fn dimensions((w, h): Size) -> [u8; 4] {
    ((w << 16) | h).to_be_bytes()
}

/// Change the length of the SPS without buffering an unbounded sample table.
/// Right shifts copy from the end, left shifts copy from the beginning.
fn shift(
    reader: &mut File,
    writer: &mut File,
    from: u64,
    end: u64,
    delta: i64,
    cancel: &AtomicBool,
) -> Result<()> {
    if delta == 0 {
        return Ok(());
    }
    let final_len = end.checked_add_signed(delta).ok_or(Error::Finalize)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut left = end.checked_sub(from).ok_or(Error::Finalize)?;
    while left > 0 {
        check(cancel)?;
        let n = left.min(buffer.len() as u64);
        let start = if delta > 0 {
            from + left - n
        } else {
            end - left
        };
        reader.seek(SeekFrom::Start(start))?;
        let bytes = &mut buffer[..n as usize];
        reader.read_exact(bytes)?;
        write(
            writer,
            start.checked_add_signed(delta).ok_or(Error::Finalize)?,
            bytes,
        )?;
        left -= n;
    }
    writer.set_len(final_len)?;
    Ok(())
}

pub(crate) fn finish(
    reader: &mut File,
    writer: &mut File,
    visible: Size,
    cancel: &AtomicBool,
) -> Result<()> {
    check(cancel)?;
    let source = encode_size(visible);
    let end = reader.metadata()?.len();
    let root = Atom { start: 0, end };
    let moov = root.find(reader, 0, b"moov")?;
    if moov.end != end || moov.start == 0 {
        return Err(Error::Finalize);
    }
    let trak = moov.child(reader, b"trak")?;
    let header = trak.child(reader, b"tkhd")?;
    let mdia = trak.child(reader, b"mdia")?;
    let handler = mdia.child(reader, b"hdlr")?;
    if header.payload() < 84
        || header.end > mdia.start
        || handler.payload() < 12
        || read::<4>(reader, handler.start + 16)? != *b"vide"
        || read::<8>(reader, header.end - 8)? != fixed(source)
    {
        return Err(Error::Finalize);
    }
    let minf = mdia.child(reader, b"minf")?;
    let table = minf.child(reader, b"stbl")?;
    let stsd = table.child(reader, b"stsd")?;
    let video = stsd.find(reader, 16, b"avc1")?;
    let config = video.find(reader, 86, b"avcC")?;
    if read::<4>(reader, video.start + 32)? != dimensions(source)
        || u32::from_be_bytes(read(reader, stsd.start + 12)?) != 1
        || config.payload() < 12
    {
        return Err(Error::Finalize);
    }
    let [1, 100, _, _, 0xff, 0xe1, hi, lo] = read(reader, config.start + 8)? else {
        return Err(Error::Finalize);
    };
    let len = u16::from_be_bytes([hi, lo]);
    let start = config.start + 16;
    if len > 512 || start + u64::from(len) + 4 > config.end {
        return Err(Error::Finalize);
    }
    let mut raw = vec![0; usize::from(len)];
    reader.read_exact(&mut raw)?;
    let corrected = sps::crop(&raw, source, visible)?;
    let size = u16::try_from(corrected.len()).map_err(|_| Error::Finalize)?;
    let delta = i64::from(size) - i64::from(len);
    check(cancel)?;
    shift(reader, writer, start + u64::from(len), end, delta, cancel)?;
    for item in [moov, trak, mdia, minf, table, stsd, video, config] {
        let size = (item.end - item.start)
            .checked_add_signed(delta)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(Error::Finalize)?;
        write(writer, item.start, &size.to_be_bytes())?;
    }
    write(writer, header.end - 8, &fixed(visible))?;
    write(writer, video.start + 32, &dimensions(visible))?;
    write(writer, start - 2, &size.to_be_bytes())?;
    write(writer, start, &corrected)?;
    check(cancel)
}

/// Pad a packed NV12 surface with its own right and bottom edge samples.
/// A decoder ignoring the H.264 display crop must never expose anything
/// from beyond the selected rectangle, including in the chroma plane.
pub(crate) fn pad_nv12(source: &[u8], visible: Size, output: &mut [u8]) {
    let (width, height) = visible;
    let (out_w, out_h) = encode_size(visible);
    let (w, h) = (width as usize, height as usize);
    let (pitch, rows) = (out_w as usize, out_h as usize);
    let (src_y, src_uv) = source.split_at(w * h);
    let (luma, chroma) = output.split_at_mut(pitch * rows);
    for (i, row) in luma.chunks_exact_mut(pitch).enumerate() {
        let at = i.min(h - 1) * w;
        row[..w].copy_from_slice(&src_y[at..at + w]);
        row[w..].fill(src_y[at + w - 1]);
    }
    for (i, row) in chroma.chunks_exact_mut(pitch).enumerate() {
        let at = i.min(h / 2 - 1) * w;
        row[..w].copy_from_slice(&src_uv[at..at + w]);
        for pair in row[w..].as_chunks_mut::<2>().0 {
            pair.copy_from_slice(&src_uv[at + w - 2..at + w]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn padding_never_samples_beyond_selected_luma_or_chroma() {
        for size in [
            (2, 2),
            (2, 78),
            (16, 16),
            (18, 30),
            (62, 20),
            (32, 32),
            (32, 64),
            (64, 32),
        ] {
            let (w, h) = size;
            let (pitch, rows) = encode_size(size);
            let bytes = (w * h * 3 / 2) as usize;
            let source = (0..bytes).map(|v| (v % 251) as u8).collect::<Vec<_>>();
            let mut padded = vec![255u8; (pitch * rows * 3 / 2) as usize];
            pad_nv12(&source, size, &mut padded);
            for row in 0..rows {
                for x in 0..pitch {
                    let input = row.min(h - 1) * w + x.min(w - 1);
                    assert_eq!(padded[(row * pitch + x) as usize], source[input as usize]);
                }
            }
            for row in 0..rows / 2 {
                for x in 0..pitch {
                    let input = w * h + row.min(h / 2 - 1) * w + (x / 2).min(w / 2 - 1) * 2 + x % 2;
                    assert_eq!(
                        padded[((row + rows) * pitch + x) as usize],
                        source[input as usize]
                    );
                }
            }
        }
        assert_eq!(encode_size((34, 34)), (34, 34));
        assert_eq!(encode_size((1920, 1080)), (1920, 1080));
    }

    #[test]
    fn shifting_sample_tables_across_chunks_preserves_every_byte() {
        let original = (0..160_327).map(|i| (i % 239) as u8).collect::<Vec<_>>();
        for delta in [-3, 0, 5] {
            let mut file = tempfile::tempfile().unwrap();
            file.write_all(&original).unwrap();
            let mut reader = file.try_clone().unwrap();
            shift(
                &mut reader,
                &mut file,
                123,
                original.len() as u64,
                delta,
                &AtomicBool::new(false),
            )
            .unwrap();
            let mut actual = Vec::new();
            file.rewind().unwrap();
            file.read_to_end(&mut actual).unwrap();
            assert_eq!(&actual[..120], &original[..120]);
            assert_eq!(&actual[(123 + delta) as usize..], &original[123..]);
        }
    }

    #[test]
    fn malformed_or_cancelled_metadata_never_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.mp4");
        let mut file = File::create_new(&path).unwrap();
        let bytes = b"\x00\x00\x00\x01mdat\xff\xff\xff\xff\xff\xff\xff\xff";
        file.write_all(bytes).unwrap();
        let mut input = File::open(&path).unwrap();
        assert_eq!(
            finish(&mut input, &mut file, (16, 16), &AtomicBool::new(false)),
            Err(Error::Finalize)
        );
        assert_eq!(
            shift(
                &mut input,
                &mut file,
                0,
                bytes.len() as u64,
                5,
                &AtomicBool::new(true)
            ),
            Err(Error::Cancelled)
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

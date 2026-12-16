//! Streaming GIF export with one global palette. Never keep a frame history
//! and never use the RGB32 video processor's chroma interpolation across a crop.
use crate::{
    ArtifactInfo, Edit, Error, ExportStage, FrameCrop, GifPlan, Result, export::check,
    gif::palette::Mapping, reader::Reader,
};
use gif::{DisposalMethod, Encoder, Frame, Repeat};
use lexift_capture::Image;
use std::{
    borrow::Cow,
    cell::Cell,
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy)]
struct Bucket {
    count: u32,
    sums: [u32; 3],
}
impl Bucket {
    fn rgb(self) -> [u8; 3] {
        self.sums.map(|n| ((n + self.count / 2) / self.count) as u8)
    }
    fn merge(mut self, other: Self) -> Self {
        self.count += other.count;
        for i in 0..3 {
            self.sums[i] += other.sums[i];
        }
        self
    }
}
fn accumulate(hist: &mut [Bucket], image: &Image) {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let columns = w.min(96);
    let rows = h.min(96);
    // Include both outer edges even on high-contrast, thin selections.
    for r in 0..rows {
        let y = r * (h - 1) / (rows - 1).max(1);
        for c in 0..columns {
            let x = c * (w - 1) / (columns - 1).max(1);
            let offset = (y * w + x) * 4;
            let mut key = 0;
            let rgb = std::array::from_fn(|i| {
                let value = image.pixels[offset + i];
                key = (key << 5) + usize::from(value >> 3);
                u32::from(value)
            });
            hist[key] = hist[key].merge(Bucket {
                count: 1,
                sums: rgb,
            });
        }
    }
}

fn split_score(group: &[Bucket]) -> (u64, usize) {
    let mut lo = [255u8; 3];
    let mut hi = [0u8; 3];
    let mut weight = 0u64;
    for c in group {
        let rgb = c.rgb();
        weight += u64::from(c.count);
        for k in 0..3 {
            lo[k] = lo[k].min(rgb[k]);
            hi[k] = hi[k].max(rgb[k]);
        }
    }
    (0..3)
        .map(|k| {
            let span = u64::from(hi[k] - lo[k]);
            (span * span * weight, k)
        })
        .max()
        .unwrap()
}

/// Weighted median cuts operate on at most 32768 nonempty 5-bit RGB bins.
fn palette(hist: Vec<Bucket>, cancel: &AtomicBool) -> Result<Vec<[u8; 3]>> {
    let mut bins = hist
        .into_iter()
        .filter(|c| c.count != 0)
        .collect::<Vec<_>>();
    if bins.is_empty() {
        return Err(Error::Decode);
    }
    let mut groups = vec![(0, bins.len(), split_score(&bins))];
    while groups.len() < 254 {
        check(cancel)?;
        let Some((index, &(begin, end, (_, channel)))) = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.1 - g.0 > 1)
            .max_by_key(|(_, g)| g.2.0)
        else {
            break;
        };
        bins[begin..end].sort_unstable_by_key(|v| v.rgb()[channel]);
        let total = bins[begin..end].iter().map(|c| c.count).sum::<u32>();
        let mut count = 0;
        let mut mid = begin;
        while mid < end - 1 && count < total.div_ceil(2) {
            count += bins[mid].count;
            mid += 1;
        }
        groups[index] = (begin, mid, split_score(&bins[begin..mid]));
        groups.push((mid, end, split_score(&bins[mid..end])));
    }
    let mut result = vec![[0u8; 3], [255u8; 3]];
    for (start, end, _) in groups {
        let color = bins[start..end]
            .iter()
            .copied()
            .fold(Bucket::default(), Bucket::merge)
            .rgb();
        if !result.contains(&color) {
            result.push(color)
        }
    }
    Ok(result)
}

fn mapped(
    image: &Image,
    plan: &GifPlan,
    map: &Mapping,
    output: &mut [u8],
    cancel: &AtomicBool,
) -> Result<()> {
    let (w, h) = (plan.width as usize, plan.height as usize);
    let (src_w, src_h) = (image.width() as usize, image.height() as usize);
    let mut bgra = vec![255; w * 4];
    for (y, indices) in output.chunks_exact_mut(w).enumerate() {
        check(cancel)?;
        let top = y * src_h / h;
        let bottom = (y + 1) * src_h / h;
        for (x, staged) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let left = x * src_w / w;
            let right = (x + 1) * src_w / w;
            let count = ((bottom - top) * (right - left)) as u32;
            let (mut r, mut g, mut b) = (count / 2, count / 2, count / 2);
            for row in top..bottom {
                for i in left..right {
                    let p = (row * src_w + i) * 4;
                    r += u32::from(image.pixels[p]);
                    g += u32::from(image.pixels[p + 1]);
                    b += u32::from(image.pixels[p + 2]);
                }
            }
            *staged = [(b / count) as u8, (g / count) as u8, (r / count) as u8, 255];
        }
        map.row(&bgra, y, indices)?;
    }
    Ok(())
}

/// For low-motion clips reuse an index absent from the changed pixels.
/// Keep disposal restores unchanged pixels from the composited canvas. The
/// old index buffer doubles as scratch, then becomes the next output buffer.
fn sparse_update(previous: &mut [u8], current: &[u8], colors: usize) -> Option<u8> {
    let mut used = [false; 256];
    let mut changed = 0;
    for (&old, &new) in previous.iter().zip(current) {
        if old != new {
            changed += 1;
            if changed > current.len() / 4 {
                return None;
            }
            used[usize::from(new)] = true;
        }
    }
    let clear = used[..colors].iter().position(|&present| !present)? as u8;
    for (old, &new) in previous.iter_mut().zip(current) {
        *old = if *old == new { clear } else { new };
    }
    Some(clear)
}

fn pixel_budget((cw, ch): (u32, u32), (w, h): (u32, u32)) -> u128 {
    // One normalized NV12 surface, one cropped RGBA frame, two index
    // buffers and headroom for GIF/LZW output, lookup and histogram.
    16 * 1024 * 1024
        + u128::from(cw) * u128::from(ch) * 4
        + u128::from(w) * u128::from(h) * 6
        + 4 * 1024 * 1024
}

pub fn export(
    source: &Path,
    output: &Path,
    info: &ArtifactInfo,
    edit: Edit,
    cancel: &AtomicBool,
    progress: &impl Fn(ExportStage, u64, u64),
) -> Result<()> {
    let plan = info
        .gif_plan(edit)
        .map_err(|_| Error::new("Invalid GIF selection"))?;
    let crop = edit
        .crop
        .unwrap_or(FrameCrop::full(info.width, info.height));
    let bound = pixel_budget(crop.size(), (plan.width, plan.height));
    if bound > 64 * 1024 * 1024 {
        return Err(Error::new("GIF pixel buffer budget exceeded"));
    }
    let last = Cell::new(Instant::now());
    let emit = |stage, done, total| {
        if done == 0 || done == total || last.get().elapsed() >= Duration::from_millis(100) {
            progress(stage, done, total);
            last.set(Instant::now());
        }
        check(cancel)
    };
    let representatives = plan.palette_frames();
    let steps = representatives.len() as u64 + 1;
    emit(ExportStage::AnalyzingColors, 0, steps)?;
    let mut bins = vec![Bucket::default(); 32768];
    let mut reader = Reader::open(source, *info)?;
    for (step, &index) in representatives.iter().enumerate() {
        let target = plan.source_frame(index).ok_or(Error::Decode)?;
        let decoded = reader.read(target, crop, cancel)?;
        accumulate(&mut bins, &decoded.image);
        emit(ExportStage::AnalyzingColors, step as u64 + 1, steps)?;
    }
    let palette = palette(bins, cancel)?;
    let mapping = Mapping::new(&palette, || cancel.load(Ordering::Acquire)).map_err(|e| {
        if cancel.load(Ordering::Acquire) {
            Error::Cancelled
        } else {
            e
        }
    })?;
    emit(ExportStage::AnalyzingColors, steps, steps)?;
    let (width, height) = (plan.width as u16, plan.height as u16);
    let sink = BufWriter::new(File::create(output)?);
    let mut encoder =
        Encoder::new(sink, width, height, palette.as_flattened()).map_err(|_| Error::Encode)?;
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|_| Error::Encode)?;
    let mut indices = vec![0; width as usize * height as usize];
    let mut previous = indices.clone();
    emit(ExportStage::EncodingGif, 0, plan.frames)?;
    for i in 0..plan.frames {
        let target = plan.source_frame(i).ok_or(Error::Decode)?;
        let frame = reader.read(target, crop, cancel)?;
        mapped(&frame.image, &plan, &mapping, &mut indices, cancel)?;
        let transparent = if i == 0 {
            None
        } else {
            sparse_update(&mut previous, &indices, palette.len())
        };
        check(cancel)?;
        let indexed = Frame {
            width,
            height,
            delay: plan.delay_cs(i).ok_or(Error::Encode)?,
            dispose: DisposalMethod::Keep,
            transparent,
            buffer: Cow::Borrowed(if transparent.is_some() {
                &previous
            } else {
                &indices
            }),
            ..Default::default()
        };
        encoder.write_frame(&indexed).map_err(|_| Error::Encode)?;
        std::mem::swap(&mut indices, &mut previous);
        emit(ExportStage::EncodingGif, i + 1, plan.frames)?;
    }
    emit(ExportStage::Finalizing, 0, 1)?;
    encoder.into_inner().map_err(|_| Error::Finalize)?.flush()?;
    emit(ExportStage::Finalizing, 1, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_updates_keep_every_pixel_including_unchanged_and_reused_colors() {
        let mut canvas = [0, 1, 2, 2, 1, 2, 1, 0];
        for current in [canvas, [0, 0, 2, 1, 1, 2, 1, 0], [2, 0, 2, 1, 1, 2, 1, 2]] {
            let mut delta = canvas;
            let clear = sparse_update(&mut delta, &current, 3).unwrap();
            for (pixel, change) in canvas.iter_mut().zip(delta) {
                if change != clear {
                    *pixel = change;
                }
            }
            assert_eq!(canvas, current);
        }
        assert_eq!(sparse_update(&mut [0; 8], &[1; 8], 2), None);
        let previous = [1, 0, 0, 0, 0, 0, 0, 0];
        let mut backup = previous;
        assert_eq!(
            sparse_update(&mut backup, &[0, 1, 0, 0, 0, 0, 0, 0], 2),
            None
        );
        assert_eq!(backup, previous);
    }

    #[test]
    fn gif_budget_is_bounded_even_for_forged_dimensions() {
        let limit = 64 * 1024 * 1024;
        assert_eq!(pixel_budget((2560, 1440), (960, 540)), 38_827_520);
        assert!(pixel_budget((3840, 2160), (960, 540)) < limit);
        assert!(pixel_budget((4096, 4096), (960, 960)) > limit);
        assert!(pixel_budget((u32::MAX, u32::MAX), (u32::MAX, u32::MAX)) > limit);
    }
}

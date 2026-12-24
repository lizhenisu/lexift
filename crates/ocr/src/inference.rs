//! CPU-only PaddleOCR inference. We keep model sessions, never the frame,
//! candidate text, or a populated input tensor between requests.
use crate::{Error, Pack, Result, Strategy, cancelled, files, runtime, tiles};
#[cfg(test)]
use image::RgbImage;
use ort::session::Session;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use zeroize::Zeroize;
mod detector;
mod reader;
mod resize;
use reader::{Reader, normalized_width};

pub(crate) struct Engine {
    root: PathBuf,
    detector: Session,
    primary: Option<Reader>,
    korean: Option<Reader>,
    input_scratch: Vec<f32>,
    batch_limit: usize,
}

// On small or constrained machines keep the two-thread profile. On larger
// CPUs allow up to one quarter of the advertised parallelism, capped at four.
// This is per operator, including the calling thread. Runs stay serialized.
fn worker_count(available: usize) -> usize {
    (available / 4).clamp(2, 4)
}

fn inference_workers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| worker_count(n.get()))
}

pub(crate) const INTRA_SPIN: bool = true;

#[cfg(test)]
thread_local! {
    pub(crate) static TRIAL_THREADS: std::cell::Cell<Option<usize>> = const{std::cell::Cell::new(None)};
    pub(crate) static TRIAL_SPIN:std::cell::Cell<bool> = const{std::cell::Cell::new(INTRA_SPIN)};
}

fn session(root: &Path, pack: Pack, name: &str, cancel: &AtomicBool) -> Result<Session> {
    let body = files::model(root, pack, name, cancel)?;
    cancelled(cancel)?;
    #[cfg(test)]
    let allow_spin = TRIAL_SPIN.get();
    #[cfg(not(test))]
    let allow_spin = INTRA_SPIN;
    #[cfg(test)]
    let workers = TRIAL_THREADS.get().unwrap_or_else(inference_workers);
    #[cfg(not(test))]
    let workers = inference_workers();
    // The pool's constructor controls whether threads may spin at all.
    // The session switch alone cannot undo a zero spin count. Keep the
    // stop-between-runs request independent of that construction choice.
    Session::builder()
        .and_then(|b| b.with_intra_threads(workers))
        .and_then(|b| b.with_intra_op_spinning(allow_spin))
        .and_then(|b| b.with_config_entry("session.force_spinning_stop", "1"))
        .and_then(|b| b.with_inter_op_spinning(false))
        .and_then(|b| b.commit_from_memory(&body))
        .map_err(|_| Error::Runtime)
}

impl Engine {
    #[cfg(test)]
    pub fn readers(&self) -> (bool, bool) {
        (self.primary.is_some(), self.korean.is_some())
    }
    #[cfg(test)]
    pub(crate) fn diagnostic_bounds(
        &mut self,
        image: &RgbImage,
    ) -> Result<(usize, Vec<tiles::Bounds>)> {
        let regions = self.detect(image, 0, &crate::NEVER)?;
        Ok((regions.len(), join_overlapping_words(regions)))
    }

    #[cfg(test)]
    pub fn candidates(
        &mut self,
        image: &RgbImage,
        pack: Pack,
        count: usize,
    ) -> Result<Vec<crate::recognition::Recognition>> {
        self.read_batch(&vec![image; count], pack, &crate::NEVER)
    }
    pub fn new(root: &Path, cancel: &AtomicBool) -> Result<Self> {
        runtime::initialize(root, cancel)?;
        Ok(Self {
            root: root.to_owned(),
            detector: session(root, Pack::Base, "det.onnx", cancel)?,
            primary: None,
            korean: None,
            input_scratch: Vec::new(),
            batch_limit: Pack::Base.manifest().recognition_batch as usize,
        })
    }
    pub fn release_korean(&mut self) {
        self.korean.take();
    }

    pub fn recognize(
        &mut self,
        image: crate::frame::Frame<'_>,
        strategy: Strategy,
        cancel: &AtomicBool,
    ) -> Result<String> {
        let result = self.process(image, strategy, cancel);
        self.input_scratch.zeroize();
        result
    }

    pub(crate) fn mixed_line(
        &mut self,
        crop: &image::RgbImage,
        primary: &crate::recognition::Recognition,
        korean: &crate::recognition::Recognition,
        rescans: &mut usize,
        cancel: &AtomicBool,
    ) -> Result<String> {
        crate::recognition::row(primary, korean, crop, rescans, |stop| {
            cancelled(cancel)?;
            let inset = image::imageops::crop_imm(crop, 0, 0, stop, crop.height()).to_image();
            self.read_batch(&[&inset], Pack::Base, cancel)?
                .pop()
                .ok_or(Error::Model)
        })
    }

    fn process(
        &mut self,
        image: crate::frame::Frame<'_>,
        strategy: Strategy,
        cancel: &AtomicBool,
    ) -> Result<String> {
        cancelled(cancel)?;
        if !strategy.requires_korean() {
            self.release_korean();
        }
        let (w, h) = image.dimensions();
        let mut detect = |top, bottom| {
            let rgb = image.read((0, top, w, bottom), cancel)?;
            #[cfg(feature = "native-tests")]
            crate::observer::record(top, bottom, rgb.as_raw());
            if crate::frame::featureless(&rgb, cancel)? {
                return Ok(Vec::new());
            }
            self.detect(&rgb, top, cancel)
        };
        let regions = if h > w && h > 960 {
            tiles::detect(h, cancel, detect)?
        } else {
            detect(0, h)?
        };
        let regions = join_overlapping_words(regions);
        let mut order: Vec<usize> = (0..regions.len()).collect();
        let width = |i: usize| {
            let (x, y, r, b) = regions[i];
            normalized_width(r - x, b - y) as usize
        };
        order.sort_by_key(|&i| width(i));
        let mut texts = vec![String::new(); regions.len()];
        let mut left = order.as_slice();
        let dual = strategy == Strategy::AutomaticKorean;
        let preferred = if !dual && strategy.requires_korean() {
            Pack::Korean
        } else {
            Pack::Base
        };
        let mut rescans = crate::recognition::MAX_PREFIX_READS;
        while let Some(&index) = left.first() {
            cancelled(cancel)?;
            let n = group(
                width(index),
                left.iter()
                    .take(self.batch_limit)
                    .take_while(|&&i| width(i) == width(index))
                    .count(),
            );
            let (batch, tail) = left.split_at(n);
            let crops: Vec<_> = batch
                .iter()
                .map(|&i| image.read(regions[i], cancel))
                .collect::<Result<_>>()?;
            let refs: Vec<_> = crops.iter().collect();
            let primary = self.read_batch(&refs, preferred, cancel)?;
            let alternate = dual
                .then(|| self.read_batch(&refs, Pack::Korean, cancel))
                .transpose()?;
            for (i, &row) in batch.iter().enumerate() {
                texts[row] = match &alternate {
                    Some(korean) => {
                        self.mixed_line(refs[i], &primary[i], &korean[i], &mut rescans, cancel)?
                    }
                    None => primary[i].text(),
                };
            }
            left = tail;
        }
        cancelled(cancel)?;
        let lines: Vec<_> = regions
            .into_iter()
            .zip(texts)
            .filter_map(|((l, t, r, b), text)| {
                (!text.trim().is_empty()).then_some((l, t, r, b, text))
            })
            .collect();
        if lines.is_empty() {
            return Err(Error::NoText);
        }
        Ok(compose_lines(&lines))
    }
}

/// DB expansion can place the next crop's left edge *inside* the preceding
/// word. Decode these touching runs together so a cropped glyph cannot be
/// repeated and the recognizer can infer the actual inter-word whitespace.
/// Never bridge a gap, a distinct baseline, a nested box or an oversized row.
fn join_overlapping_words(regions: Vec<tiles::Bounds>) -> Vec<tiles::Bounds> {
    let mut output: Vec<tiles::Bounds> = Vec::with_capacity(regions.len());
    for (x, y, r, b) in regions {
        if let Some((l, t, right, bottom)) = output.last_mut()
            && *l < x
            && x < *right
            && *right < r
            && (*right - x) * 2 <= (*right - *l).min(r - x)
            && (*bottom).min(b).saturating_sub((*t).max(y)) * 5 >= (*bottom - *t).max(b - y) * 4
            && u64::from(r - *l) * 48 <= u64::from((*bottom).max(b) - (*t).min(y)) * 3200
        {
            *t = (*t).min(y);
            *bottom = (*bottom).max(b);
            *right = r;
        } else {
            output.push((x, y, r, b))
        }
    }
    output
}

/// The largest dictionary is bounded by the authenticated base pack.
/// Keep multi-row logits under 8 MiB. A long row runs on its own.
fn group(width: usize, equal: usize) -> usize {
    let bytes = (width / 4 + 4) * 18_710 * size_of::<f32>();
    [4, 2]
        .into_iter()
        .find(|n| *n <= equal && bytes * (*n) <= 8 * 1024 * 1024)
        .unwrap_or(1)
}
#[cfg(test)]
pub(crate) fn diagnostic_composition(regions: &[(u32, u32, u32, u32, String)]) -> String {
    compose_lines(regions)
}

/// Detection may split one visual line into separate script/word regions. Preserve
/// physical line breaks, rather than inventing a newline at every detected region.
fn compose_lines(regions: &[(u32, u32, u32, u32, String)]) -> String {
    let mut output = String::new();
    let mut baseline: Option<(u32, u32)> = None;
    let mut previous_right = 0;
    for (left, top, right, bottom, text) in regions {
        if let Some((line_top, line_bottom)) = baseline {
            let overlap = line_bottom.min(*bottom).saturating_sub(line_top.max(*top));
            let height = (line_bottom - line_top).min(bottom - top);
            if overlap * 2 >= height {
                if left.saturating_sub(previous_right) > height / 5 {
                    output.push(' ');
                }
            } else {
                output.push('\n');
                baseline = Some((*top, *bottom));
            }
        } else {
            baseline = Some((*top, *bottom));
        }
        output.push_str(text);
        previous_right = *right;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thread_budget_is_bounded_by_the_host_and_the_model_limit() {
        for (available, expected) in [
            (1, 2),
            (4, 2),
            (8, 2),
            (11, 2),
            (12, 3),
            (15, 3),
            (16, 4),
            (32, 4),
            (usize::MAX, 4),
        ] {
            assert_eq!(worker_count(available), expected);
        }
    }

    #[test]
    fn intersecting_crop_margins_share_glyph_context_without_combining_rows_or_columns() {
        let a = (2, 10, 90, 44);
        assert_eq!(
            join_overlapping_words(vec![a, (82, 12, 135, 46)]),
            [(2, 10, 135, 46)]
        );
        for next in [
            (94, 10, 130, 44),
            (82, 43, 135, 70),
            (40, 12, 85, 42),
            (3, 10, 99, 44),
            (86, 10, 8000, 44),
        ] {
            assert_eq!(join_overlapping_words(vec![a, next]), [a, next]);
        }
    }
    #[test]
    fn batches_are_validated_sizes_only() {
        assert_eq!(group(32, 4), 4);
        assert_eq!(group(32, 3), 2);
        assert_eq!(group(160, 4), 2);
        assert_eq!(group(3200, 4), 1);
        assert_eq!(group(48, 1), 1);
    }
    #[test]
    fn reading_order_keeps_spaces_and_separate_rows() {
        let lines = [
            (0, 0, 24, 20, "文字".into()),
            (35, 1, 100, 21, "한글".into()),
            (0, 30, 50, 52, "test".into()),
        ];
        assert_eq!(compose_lines(&lines), "文字 한글\ntest");
    }
}

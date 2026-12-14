//! DB on the scaled RGB image. All crops use original pixel coordinates.
use super::Engine;
use crate::{Error, Result, cancelled};
use image::RgbImage;
use ort::value::Tensor;
use std::{collections::VecDeque, sync::atomic::AtomicBool};
impl Engine {
    pub(super) fn detect(
        &mut self,
        image: &RgbImage,
        offset: u32,
        cancel: &AtomicBool,
    ) -> Result<Vec<crate::tiles::Bounds>> {
        cancelled(cancel)?;
        let (w, h) = image.dimensions();
        let ratio = (960. / w.max(h) as f32).min(1.);
        let dw = ((w as f32 * ratio / 32.).round() as u32 * 32).max(32);
        let dh = ((h as f32 * ratio / 32.).round() as u32 * 32).max(32);
        let resized = super::resize::bounded(image, dw, dh);
        cancelled(cancel)?;
        let tensor =
            Tensor::from_array(([1usize, 3, dh as usize, dw as usize], normalize(&resized)))
                .map_err(|_| Error::Model)?;
        drop(resized);
        let outputs = self
            .detector
            .run(ort::inputs![tensor])
            .map_err(|_| Error::Model)?;
        if outputs.len() != 1 {
            return Err(Error::Model);
        }
        let (shape, map) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|_| Error::Model)?;
        if shape.len() != 4
            || shape[0] != 1
            || shape[1] != 1
            || shape[2] <= 0
            || shape[3] <= 0
            || shape[2].checked_mul(shape[3]) != Some(map.len() as i64)
        {
            return Err(Error::Model);
        }
        let mh = shape[shape.len() - 2] as usize;
        let mw = shape[shape.len() - 1] as usize;
        if map.len() > 960 * 960 || !map.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
            return Err(Error::Model);
        }
        let boxes = regions(map, mw, mh);
        drop(outputs);
        let mut result = Vec::new();
        for b in boxes {
            let left = (b.0 as f32 / mw as f32 * w as f32).floor().max(0.) as u32;
            let top = (b.1 as f32 / mh as f32 * h as f32).floor().max(0.) as u32;
            let right = (b.2 as f32 / mw as f32 * w as f32).ceil().min(w as f32) as u32;
            let bottom = (b.3 as f32 / mh as f32 * h as f32).ceil().min(h as f32) as u32;
            if right > left && bottom > top {
                result.push((left, top + offset, right, bottom + offset));
            }
        }
        cancelled(cancel)?;
        Ok(result)
    }
}
fn normalize(image: &RgbImage) -> Vec<f32> {
    let n = image.width() as usize * image.height() as usize;
    let mut output = vec![0.; n * 3];
    for (i, p) in image.pixels().enumerate() {
        for c in 0..3 {
            output[c * n + i] =
                (p[c] as f32 / 255. - [0.485, 0.456, 0.406][c]) / [0.229, 0.224, 0.225][c];
        }
    }
    output
}
/// Connected DB regions are expanded before mapping back to original image pixels.
fn regions(map: &[f32], width: usize, height: usize) -> Vec<(usize, usize, usize, usize)> {
    let mut seen = vec![false; width * height];
    let mut output = Vec::new();
    for origin in 0..seen.len() {
        if seen[origin] || map[origin] < 0.3 {
            continue;
        }
        let mut queue = VecDeque::from([origin]);
        seen[origin] = true;
        let (mut x0, mut y0, mut x1, mut y1) = (width, height, 0, 0);
        let mut sum = 0.;
        let mut count = 0;
        while let Some(i) = queue.pop_front() {
            let (x, y) = (i % width, i / width);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            sum += map[i];
            count += 1;
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx < width && ny < height {
                    let next = ny * width + nx;
                    if !seen[next] && map[next] >= 0.3 {
                        seen[next] = true;
                        queue.push_back(next);
                    }
                }
            }
        }
        if count < 6 || sum / (count as f32) < 0.6 || x1 - x0 < 2 || y1 - y0 < 2 {
            continue;
        }
        let pad = (((x1 - x0 + 1) * (y1 - y0 + 1)) as f32 * 1.5
            / (2 * (x1 - x0 + y1 - y0 + 2)) as f32)
            .ceil() as usize;
        output.push((
            x0.saturating_sub(pad),
            y0.saturating_sub(pad),
            (x1 + pad + 1).min(width),
            (y1 + pad + 1).min(height),
        ));
    }
    output.sort_by_key(|b| (b.1, b.0));
    // Group a line against a fixed baseline so sorting remains transitive.
    let mut start = 0;
    while start < output.len() {
        let baseline = output[start].1;
        let tolerance = (output[start].3 - baseline) / 2;
        let mut end = start + 1;
        while end < output.len() && output[end].1.abs_diff(baseline) <= tolerance {
            end += 1;
        }
        output[start..end].sort_by_key(|b| b.0);
        start = end;
    }
    output
}

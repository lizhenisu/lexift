//! Combine only crops with the same normalized width. Unlike mixed-width
//! padding, this keeps each reader's inputs identical to single-row decoding.
use super::{Engine, session};
use crate::{Error, Pack, Result, cancelled, files, recognition::Recognition};
use image::RgbImage;
use ort::{session::Session, value::TensorRef};
use std::sync::atomic::AtomicBool;
pub(super) struct Reader {
    session: Session,
    dict: Vec<String>,
}
impl Engine {
    pub(super) fn read_batch(
        &mut self,
        crops: &[&RgbImage],
        pack: Pack,
        cancel: &AtomicBool,
    ) -> Result<Vec<Recognition>> {
        cancelled(cancel)?;
        let (slot, key) = match pack {
            Pack::Base => (&mut self.primary, "universal"),
            Pack::Korean => (&mut self.korean, "korean"),
        };
        if slot.is_none() {
            let bytes = files::model(&self.root, pack, &format!("{key}.txt"), cancel)?;
            let labels = std::str::from_utf8(&bytes).map_err(|_| Error::Model)?;
            let mut dict = vec![String::new()];
            dict.extend(labels.lines().map(str::to_owned));
            if dict.last().is_none_or(|s| s != " ") {
                dict.push(" ".into());
            }
            let model = session(&self.root, pack, &format!("{key}.onnx"), cancel)?;
            *slot = Some(Reader {
                session: model,
                dict,
            });
        }
        let reader = slot.as_mut().ok_or(Error::Model)?;
        let dict = &reader.dict;
        let width = crops
            .first()
            .map(|p| normalized_width(p.width(), p.height()))
            .ok_or(Error::Model)?;
        if crops.len() > 4
            || crops
                .iter()
                .any(|p| normalized_width(p.width(), p.height()) != width)
        {
            return Err(Error::Model);
        }
        let plane = 48 * width as usize;
        self.input_scratch.resize(crops.len() * plane * 3, 0.);
        let input = &mut self.input_scratch;
        for (batch, crop) in crops.iter().enumerate() {
            let valid = width;
            cancelled(cancel)?;
            let resized = super::resize::bounded(crop, valid, 48);
            for (i, pixel) in resized.pixels().enumerate() {
                let y = i / valid as usize;
                let x = i % valid as usize;
                for c in 0..3 {
                    input[batch * plane * 3 + c * plane + y * width as usize + x] =
                        (pixel[2 - c] as f32 / 255. - 0.5) / 0.5;
                }
            }
        }
        cancelled(cancel)?;
        let tensor = TensorRef::from_array_view(([crops.len(), 3, 48, width as usize], &input[..]))
            .map_err(|_| Error::Model)?;
        let outputs = reader
            .session
            .run(ort::inputs![tensor])
            .map_err(|_| Error::Model)?;
        if outputs.len() != 1 {
            return Err(Error::Model);
        }
        let (shape, values) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|_| Error::Model)?;
        if shape.len() != 3
            || shape[0] != crops.len() as i64
            || shape[1] <= 0
            || shape[2] != dict.len() as i64
            || shape[0]
                .checked_mul(shape[1])
                .and_then(|n| n.checked_mul(shape[2]))
                != Some(values.len() as i64)
        {
            return Err(Error::Model);
        }
        cancelled(cancel)?;
        let steps = shape[1] as usize;
        let classes = dict.len();
        values
            .chunks_exact(steps * classes)
            .map(|line| {
                cancelled(cancel)?;
                crate::recognition::decode(line, dict, key).map_err(|_| Error::Model)
            })
            .collect()
    }
}

pub(super) fn normalized_width(width: u32, height: u32) -> u32 {
    ((width as f32 / height as f32 * 48.).ceil() as u32).clamp(8, 3200)
}

use super::*;
use lexift_capture::{Raster, save::acceptable};
use lexift_picture::image_resize::resize_to;

fn check(stop: &AtomicBool) -> Result<(), Error> {
    if stop.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

/// Equal dimensions preserve the original straight pixels, including RGB
/// hidden under zero alpha. Resampling uses coverage-aware premultiplication.
pub(super) fn resize(
    image: Arc<Image>,
    size: [u32; 2],
    stop: &AtomicBool,
) -> Result<Arc<Image>, Error> {
    check(stop)?;
    if !acceptable(size) {
        return Err(Error::InvalidSize);
    }
    image.validate().map_err(|_| Error::InvalidSource)?;
    let original = [image.width(), image.height()];
    if original == size {
        return Ok(image);
    }
    let mut premultiplied = Vec::new();
    premultiplied
        .try_reserve_exact(image.pixels.len())
        .map_err(|_| Error::OutOfMemory)?;
    for block in image.pixels.chunks(65536) {
        check(stop)?;
        for [r, g, b, a] in block.as_chunks::<4>().0.iter().copied() {
            let map = |v: u8| ((u16::from(v) * u16::from(a) + 127) / 255) as u8;
            premultiplied.extend_from_slice(&[map(r), map(g), map(b), a]);
        }
    }
    let source = Raster {
        bounds: Region::new(0, 0, original[0] as i32, original[1] as i32),
        pixels: premultiplied,
    };
    let resized = resize_to(&source, size, stop);
    drop(source);
    check(stop)?;
    let value = resized
        .map_err(|_| Error::Render)?
        .into_image()
        .map_err(|_| Error::Render)?;
    check(stop)?;
    Ok(Arc::new(value))
}

pub(super) fn save(
    target: SaveTarget,
    scope: Scope,
    image: Arc<Image>,
    size: [u32; 2],
    stop: &AtomicBool,
) -> Saved {
    scope.verify(target.path())?;
    let frame = resize(image, size, stop)?;
    let prepared = target.prepare(&frame, stop)?;
    #[cfg(feature = "native-tests")]
    scope.staged_fault()?;
    scope.verify(target.path())?;
    let saved = prepared.publish(stop)?;
    Ok((saved, frame))
}

#[cfg(test)]
mod tests {
    use super::{Arc, AtomicBool, Error, Image, Ordering, Region, resize};
    #[test]
    fn changing_export_size_does_not_change_the_document_or_mix_hidden_colour() {
        let frame = Arc::new(
            Image::new(
                Region::new(-30, -20, -28, -19),
                vec![221, 37, 180, 0, 14, 94, 124, 255],
            )
            .unwrap(),
        );
        let stop = AtomicBool::new(false);
        let full = resize(frame.clone(), [2, 1], &stop).unwrap();
        assert!(Arc::ptr_eq(&full, &frame));
        let small = resize(frame.clone(), [1, 1], &stop).unwrap();
        assert_eq!(small.pixels, [14, 94, 124, 128]);
        assert_eq!(&frame.pixels[0..4], [221, 37, 180, 0]);
        assert_eq!(
            resize(frame.clone(), [8001, 5000], &stop).err(),
            Some(Error::InvalidSize)
        );
        stop.store(true, Ordering::Release);
        assert_eq!(resize(frame, [2, 1], &stop).err(), Some(Error::Cancelled));
    }
}

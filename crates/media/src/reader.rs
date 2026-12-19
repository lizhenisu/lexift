//! One MTA, one sealed artifact, one bounded packed NV12 decode buffer.
//! Crop before colour conversion so 4:2:0 chroma never samples a neighbour
//! outside the selected rectangle. No presentation, audio or file dialogs.
use crate::{
    ArtifactInfo, Error, FrameCrop, Range, Result, codec::Runtime, encoder, export::check,
};
use std::{os::windows::ffi::OsStrExt, path::Path, sync::atomic::AtomicBool};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::StructuredStorage::PROPVARIANT},
    core::{GUID, Interface, PCWSTR},
};
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

fn limit_workers(width: u32, height: u32, processors: usize) -> bool {
    processors > 4 && u64::from(width) * u64::from(height) >= 1920 * 1080
}

/// A software decoder can retain several full surfaces per worker. Only
/// sequential exports use this hint. Interactive seeks benefit from the
/// decoder's default parallelism, especially across long keyframe gaps.
pub(crate) fn prepare_export_decoder(reader: &IMFSourceReader, info: &ArtifactInfo) {
    if !limit_workers(
        info.width,
        info.height,
        std::thread::available_parallelism().map_or(1, usize::from),
    ) {
        return;
    }
    let Ok(source) = reader.cast::<IMFSourceReaderEx>() else {
        return;
    };
    let mut category = GUID::zeroed();
    let mut transform = None;
    // SAFETY: Query the configured video stream on this reader's MTA,
    // before reading any samples. Unsupported decoders retain their
    // defaults. This setting changes neither media type nor quality.
    unsafe {
        if source
            .GetTransformForStream(VIDEO, 0, Some(&mut category), &mut transform)
            .is_ok()
            && category == MFT_CATEGORY_VIDEO_DECODER
            && let Some(transform) = transform
            && let Ok(attributes) = transform.GetAttributes()
        {
            let _ = attributes.SetUINT32(&CODECAPI_AVDecNumWorkerThreads, 4);
        }
    }
}

pub(crate) fn decode_error(_: windows::core::Error) -> Error {
    Error::Decode
}

pub(crate) fn dimensions(kind: &IMFMediaType, info: &ArtifactInfo) -> Result<(usize, usize)> {
    // SAFETY: All returned type attributes are scalar and validated before use.
    let (format, size) = unsafe {
        (
            kind.GetGUID(&MF_MT_SUBTYPE).map_err(decode_error)?,
            kind.GetUINT64(&MF_MT_FRAME_SIZE).map_err(decode_error)?,
        )
    };
    let (w, h) = ((size >> 32) as u32, size as u32);
    // A tiny visible frame may be inside the MFT's smallest 48-pixel
    // coding surface. Keep the normal alignment bound for every other size.
    let (coded_width, coded_height) = crate::aperture::encode_size((info.width, info.height));
    if format != MFVideoFormat_NV12
        || w < info.width
        || h < info.height
        || (w - info.width >= 32 && w != coded_width)
        || (h - info.height >= 32 && h != coded_height)
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
        || u64::from(w) * u64::from(h) > 16 * 1024 * 1024 / 3 * 2
    {
        return Err(Error::Decode);
    }
    Ok((w as usize, h as usize))
}

pub(crate) fn unpack(sample: &IMFSample, (w, h): (usize, usize), out: &mut Vec<u8>) -> Result<()> {
    let bytes = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(3))
        .map(|n| n / 2)
        .filter(|n| *n > 0 && *n <= 16 * 1024 * 1024)
        .ok_or(Error::Decode)?;
    if out.len() != bytes {
        *out = Vec::new();
        out.try_reserve_exact(bytes).map_err(|_| Error::Decode)?;
        out.resize(bytes, 0);
    }
    // SAFETY: IMF2DBuffer performs signed-stride normalization. For a plain
    // buffer require the exact packed byte count; never infer or guess pitch.
    unsafe {
        let buffer = sample.GetBufferByIndex(0).map_err(decode_error)?;
        if let Ok(two) = buffer.cast::<IMF2DBuffer>() {
            if two.GetContiguousLength().map_err(decode_error)? as usize != bytes {
                return Err(Error::Decode);
            }
            two.ContiguousCopyTo(out).map_err(decode_error)?;
        } else {
            let buffer = sample.ConvertToContiguousBuffer().map_err(decode_error)?;
            let mut data = std::ptr::null_mut();
            let mut len = 0;
            buffer
                .Lock(&mut data, None, Some(&mut len))
                .map_err(decode_error)?;
            if data.is_null() || len as usize != bytes {
                let _ = buffer.Unlock();
                return Err(Error::Decode);
            }
            std::ptr::copy_nonoverlapping(data, out.as_mut_ptr(), bytes);
            buffer.Unlock().map_err(decode_error)?;
        }
    }
    Ok(())
}

pub(crate) struct Reader {
    reader: IMFSourceReader,
    info: ArtifactInfo,
    coded: (usize, usize),
    raw: Vec<u8>,
    last: Option<u64>,
    _runtime: Runtime,
}
impl Reader {
    pub fn for_export(path: &Path, info: ArtifactInfo) -> Result<Self> {
        let source = Self::open(path, info)?;
        prepare_export_decoder(&source.reader, &info);
        Ok(source)
    }

    pub fn open(path: &Path, info: ArtifactInfo) -> Result<Self> {
        let runtime = Runtime::start()?;
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: A null-terminated private path. Select video only and
        // request the encoder's exact limited-range NV12 output type.
        let (reader, coded) = unsafe {
            let reader =
                crate::codec::foundation::reader(PCWSTR(wide.as_ptr())).map_err(decode_error)?;
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(decode_error)?;
            reader
                .SetStreamSelection(VIDEO, true)
                .map_err(decode_error)?;
            let kind =
                encoder::video_type(&MFVideoFormat_NV12, info.width, info.height, info.video)
                    .map_err(decode_error)?;
            reader
                .SetCurrentMediaType(VIDEO, None, &kind)
                .map_err(decode_error)?;
            let coded = dimensions(
                &reader.GetCurrentMediaType(VIDEO).map_err(decode_error)?,
                &info,
            )?;
            (reader, coded)
        };
        Ok(Self {
            reader,
            info,
            coded,
            raw: vec![],
            last: None,
            _runtime: runtime,
        })
    }
    pub fn read(
        &mut self,
        index: u64,
        crop: FrameCrop,
        cancel: &AtomicBool,
    ) -> Result<crate::DecodedFrame> {
        check(cancel)?;
        let video = self.info;
        let fps = video.video.frame_rate.get();
        if index >= video.frames
            || (crop != FrameCrop::full(video.width, video.height)
                && !crop.valid(video.width, video.height))
        {
            return Err(Error::new("Invalid requested frame"));
        }
        // SAFETY: All native objects belong to this MTA. Each iteration
        // replaces one sample. No queue or retention of intervening frames.
        unsafe {
            if self
                .last
                .is_some_and(|last| last >= index || index - last > u64::from(fps) * 2)
                || self.last.is_none() && index != 0
            {
                let ticks = Range::ticks(index, fps).ok_or(Error::Decode)?;
                self.reader
                    .SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(ticks))
                    .map_err(decode_error)?;
                self.last = None;
            }
            let mut gaps = 0;
            loop {
                check(cancel)?;
                let (mut flags, mut stamp, mut sample) = (0, 0, None);
                self.reader
                    .ReadSample(
                        VIDEO,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut stamp),
                        Some(&mut sample),
                    )
                    .map_err(decode_error)?;
                if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                    return Err(Error::Decode);
                }
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    let kind = self
                        .reader
                        .GetCurrentMediaType(VIDEO)
                        .map_err(decode_error)?;
                    self.coded = dimensions(&kind, &video)?;
                }
                let Some(sample) = sample else {
                    gaps += 1;
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 || gaps > 64 {
                        return Err(Error::Decode);
                    }
                    continue;
                };
                gaps = 0;
                let stamp = sample.GetSampleTime().unwrap_or(stamp);
                let actual =
                    ((i128::from(stamp) * i128::from(fps) + 5_000_000) / 10_000_000).max(0) as u64;
                if actual > index || self.last.is_some_and(|last| actual != last + 1) {
                    return Err(Error::Decode);
                }
                self.last = Some(actual);
                if actual < index {
                    continue;
                }
                unpack(&sample, self.coded, &mut self.raw)?;
                let image = crate::color::rgba(&self.raw, self.coded, crop, cancel)?;
                return Ok(crate::DecodedFrame {
                    index,
                    pts_100ns: stamp,
                    image,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_exports_on_larger_machines_need_a_worker_limit() {
        assert!(!limit_workers(2560, 1440, 4));
        assert!(!limit_workers(1920, 1078, 16));
        assert!(limit_workers(1080, 1920, 8));
        assert!(limit_workers(2560, 1440, 32));
    }

    #[test]
    fn native_two_dimensional_samples_preserve_distinct_luma_and_chroma_rows() {
        let _runtime = Runtime::start().unwrap();
        let (width, height) = (34usize, 20usize);
        let mut packed = vec![0; width * height * 3 / 2];
        for (row, line) in packed.as_chunks_mut::<34>().0.iter_mut().enumerate() {
            for (column, value) in line.iter_mut().enumerate() {
                *value = (row * 7 + column) as u8;
            }
        }
        for bottom_up in [false, true] {
            // SAFETY: The runtime owns the apartment. Inspect the returned
            // pitch only, never dereference the native row pointer. The
            // framework receives the exact size of a packed NV12 surface.
            unsafe {
                let buffer = crate::codec::foundation::image_buffer(
                    width as u32,
                    height as u32,
                    MFVideoFormat_NV12.data1,
                    bottom_up,
                );
                if bottom_up
                    && buffer
                        .as_ref()
                        .is_err_and(|e| e.code() == MF_E_INVALIDMEDIATYPE)
                {
                    // Windows documents NV12/YUV as top-down. Exercise a
                    // genuine negative RGB pitch separately below.
                    println!("NV12 bottom_up=true rejected MF_E_INVALIDMEDIATYPE");
                    continue;
                }
                let buffer = buffer.unwrap();
                let surface = buffer.cast::<IMF2DBuffer>().unwrap();
                assert_eq!(
                    surface.GetContiguousLength().unwrap() as usize,
                    packed.len()
                );
                surface.ContiguousCopyFrom(&packed).unwrap();
                let mut base = std::ptr::null_mut();
                let mut pitch = 0;
                surface.Lock2D(&mut base, &mut pitch).unwrap();
                surface.Unlock2D().unwrap();
                assert!(!base.is_null() && pitch.unsigned_abs() >= width as u32);
                println!("NV12 bottom_up={bottom_up} pitch={pitch} width={width}");
                let sample = crate::codec::foundation::sample().unwrap();
                sample.AddBuffer(&buffer).unwrap();
                let mut actual = Vec::new();
                unpack(&sample, (width, height), &mut actual).unwrap();
                assert_eq!(actual, packed);
            }
        }
    }

    #[test]
    fn native_bottom_up_rgb_is_not_mistaken_for_a_packed_nv12_surface() {
        let _runtime = Runtime::start().unwrap();
        let (w, h) = (34, 20);
        let image: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
        // SAFETY: A private, initialized RGB32 buffer. Check only the
        // signed pitch, then release the lock before copying any bytes.
        unsafe {
            let buffer =
                crate::codec::foundation::image_buffer(w, h, MFVideoFormat_RGB32.data1, true)
                    .unwrap();
            let surface = buffer.cast::<IMF2DBuffer>().unwrap();
            surface.ContiguousCopyFrom(&image).unwrap();
            let mut base = std::ptr::null_mut();
            let mut pitch = 0;
            surface.Lock2D(&mut base, &mut pitch).unwrap();
            surface.Unlock2D().unwrap();
            println!("RGB32 bottom_up=true pitch={pitch} width={w}");
            assert!(!base.is_null() && pitch < 0 && pitch.unsigned_abs() >= 4 * w);
            let mut copied = vec![0; image.len()];
            surface.ContiguousCopyTo(&mut copied).unwrap();
            assert_eq!(copied, image);
            let sample = crate::codec::foundation::sample().unwrap();
            sample.AddBuffer(&buffer).unwrap();
            assert_eq!(
                unpack(&sample, (w as usize, h as usize), &mut Vec::new()),
                Err(Error::Decode)
            );
        }
    }
}

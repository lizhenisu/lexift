//! Software-only Media Foundation encoder. COM references never leave this MTA.
use crate::Video;
use std::path::Path;
use windows::{Win32::Media::MediaFoundation::*, core::*};

fn checked_bytes(w: u32, h: u32) -> Result<usize> {
    let count = u64::from(w) * u64::from(h);
    if w == 0
        || h == 0
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
        || count > 64 * 1024 * 1024 / 15
    {
        return Err(Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }
    Ok(count as usize * 3 / 2)
}
pub struct Media;
impl Media {
    pub fn new() -> Result<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        }
        Ok(Self)
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        let _ = unsafe { MFShutdown() };
    }
}

pub struct Encoder {
    writer: IMFSinkWriter,
    stream: u32,
    bytes: usize,
    coded_bytes: usize,
    padded: Option<(u32, u32)>,
    audio: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    Recording,
    Transcode,
}

/// Recompressing a decoded picture at the live recording rate can erase
/// moving detail twice. Give the second generation half a bit per pixel
/// per frame as its VBR target. Static pictures use only what they need.
fn transcode_rate(w: u32, h: u32, fps: u32) -> Result<u32> {
    checked_bytes(w, h)?;
    u64::from(w)
        .checked_mul(u64::from(h))
        .and_then(|pixels| pixels.checked_mul(u64::from(fps)))
        .and_then(|total| u32::try_from((total / 2).max(u64::from(fps) * 3_200)).ok())
        .filter(|&rate| rate > 0)
        .ok_or_else(|| Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG))
}
pub(crate) fn video_type(subtype: &GUID, w: u32, h: u32, video: Video) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(w) << 32) | u64::from(h))?;
        t.SetUINT64(
            &MF_MT_FRAME_RATE,
            (u64::from(video.frame_rate.get()) << 32) | 1,
        )?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        Ok(t)
    }
}
fn output_type(w: u32, h: u32, video: Video) -> Result<IMFMediaType> {
    let t = video_type(&MFVideoFormat_H264, w, h, video)?;
    let bitrate = video
        .bitrate(w, h)
        .map_err(|_| Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG))?;
    unsafe {
        t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        t.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
    }
    Ok(t)
}
/// Negotiate a software MFT without capture, BeginWriting or any output file.
pub fn validate(w: u32, h: u32, video: Video) -> Result<()> {
    checked_bytes(w, h)?;
    let (w, h) = crate::aperture::encode_size((w, h));
    checked_bytes(w, h)?;
    unsafe {
        let output = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };
        let input = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_NV12,
        };
        let mut list = std::ptr::null_mut();
        let mut count = 0;
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&input),
            Some(&output),
            &mut list,
            &mut count,
        )?;
        let activations: Vec<IMFActivate> = if count == 0 {
            vec![]
        } else {
            std::slice::from_raw_parts_mut(list, count as usize)
                .iter_mut()
                .filter_map(Option::take)
                .collect()
        };
        windows::Win32::System::Com::CoTaskMemFree(Some(list.cast()));
        let mut result = Err(Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
        for activation in activations {
            result = (|| {
                let transform: IMFTransform = activation.ActivateObject()?;
                transform.SetOutputType(0, &output_type(w, h, video)?, 0)?;
                transform.SetInputType(0, &video_type(&MFVideoFormat_NV12, w, h, video)?, 0)?;
                Ok(())
            })();
            let _ = activation.ShutdownObject();
            if result.is_ok() {
                break;
            }
        }
        result
    }
}
impl Encoder {
    pub fn new_av(
        path: &Path,
        w: u32,
        h: u32,
        audio: bool,
        video: Video,
        purpose: Purpose,
    ) -> Result<Self> {
        let bytes = checked_bytes(w, h)?;
        let visible = (w, h);
        let (w, h) = crate::aperture::encode_size(visible);
        let coded_bytes = checked_bytes(w, h)?;
        let padded = (visible != (w, h)).then_some(visible);
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 3)?;
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 0)?;
            attrs.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
            attrs.SetUINT32(&MF_LOW_LATENCY, 1)?;
            use std::os::windows::ffi::OsStrExt;
            let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            if path[..path.len() - 1].contains(&0) {
                return Err(Error::from_hresult(
                    windows::Win32::Foundation::E_INVALIDARG,
                ));
            }
            let writer = MFCreateSinkWriterFromURL(PCWSTR(path.as_ptr()), None, &attrs)?;
            let output = output_type(w, h, video)?;
            let options = if purpose == Purpose::Transcode {
                output.SetUINT32(
                    &MF_MT_AVG_BITRATE,
                    transcode_rate(w, h, video.frame_rate.get())?,
                )?;
                let mut encoder = None;
                MFCreateAttributes(&mut encoder, 1)?;
                let encoder = encoder
                    .ok_or_else(|| Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
                // The software H.264 encoder reads this before negotiating
                // input. Changing it on an already configured MFT is too late.
                encoder.SetUINT32(&CODECAPI_AVEncCommonQualityVsSpeed, 95)?;
                Some(encoder)
            } else {
                None
            };
            let stream = writer.AddStream(&output)?;
            writer.SetInputMediaType(
                stream,
                &video_type(&MFVideoFormat_NV12, w, h, video)?,
                options.as_ref(),
            )?;
            let audio = if audio {
                let output = MFCreateMediaType()?;
                output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                output.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                output.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                output.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                output.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
                output.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
                let index = writer.AddStream(&output)?;
                let input = MFCreateMediaType()?;
                input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                input.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                input.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                input.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                input.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)?;
                input.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
                writer.SetInputMediaType(index, &input, None)?;
                Some(index)
            } else {
                None
            };
            writer.BeginWriting()?;
            Ok(Self {
                writer,
                stream,
                bytes,
                coded_bytes,
                padded,
                audio,
            })
        }
    }
    pub fn write(&self, pixels: &[u8], pts: i64, duration: i64) -> Result<()> {
        unsafe {
            if pixels.len() != self.bytes
                || pts < 0
                || duration <= 0
                || pts.checked_add(duration).is_none()
            {
                return Err(Error::from_hresult(
                    windows::Win32::Foundation::E_INVALIDARG,
                ));
            }
            let buffer = MFCreateMemoryBuffer(self.coded_bytes as u32)?;
            let mut destination = std::ptr::null_mut();
            buffer.Lock(&mut destination, None, None)?;
            if destination.is_null() {
                let _ = buffer.Unlock();
                return Err(Error::from_hresult(windows::Win32::Foundation::E_POINTER));
            }
            if let Some(visible) = self.padded {
                // SAFETY: The fresh, locked buffer has exactly coded_bytes.
                // Initialize before making a mutable slice. Normal recordings
                // stay on the single-copy path.
                std::ptr::write_bytes(destination, 0, self.coded_bytes);
                let output = std::slice::from_raw_parts_mut(destination, self.coded_bytes);
                crate::aperture::pad_nv12(pixels, visible, output);
            } else {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), destination, pixels.len());
            }
            buffer.Unlock()?;
            buffer.SetCurrentLength(self.coded_bytes as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(pts)?;
            sample.SetSampleDuration(duration)?;
            self.writer.WriteSample(self.stream, &sample)
        }
    }
    pub fn encoded_samples(&self) -> Result<u64> {
        let mut statistics = MF_SINK_WRITER_STATISTICS {
            cb: std::mem::size_of::<MF_SINK_WRITER_STATISTICS>() as u32,
            ..Default::default()
        };
        unsafe {
            self.writer.GetStatistics(self.stream, &mut statistics)?;
        }
        Ok(statistics.qwNumSamplesEncoded)
    }
    pub fn write_audio(&self, samples: &[[f32; 2]], first_frame: u64) -> Result<()> {
        self.write_audio_with_gain(samples, first_frame, 1.0)
    }

    pub(crate) fn write_audio_with_gain(
        &self,
        samples: &[[f32; 2]],
        first_frame: u64,
        gain: f32,
    ) -> Result<()> {
        use crate::audio::{MAX_QUEUE_FRAMES, sample_time};
        let stream = self
            .audio
            .ok_or_else(|| Error::new(windows::Win32::Foundation::E_FAIL, "No audio stream"))?;
        if samples.is_empty() || samples.len() > MAX_QUEUE_FRAMES {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        let end = first_frame
            .checked_add(samples.len() as u64)
            .and_then(sample_time)
            .ok_or_else(|| Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG))?;
        let start = sample_time(first_frame)
            .ok_or_else(|| Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG))?;
        unsafe {
            let bytes = (samples.len() * 4) as u32;
            let buffer = MFCreateMemoryBuffer(bytes)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            for (i, value) in samples.iter().flatten().enumerate() {
                let value = if value.is_finite() {
                    (*value * gain * 32768.).round().clamp(-32768., 32767.) as i16
                } else {
                    0
                };
                std::ptr::copy_nonoverlapping(value.to_le_bytes().as_ptr(), data.add(i * 2), 2);
            }
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(start)?;
            sample.SetSampleDuration(end - start)?;
            self.writer.WriteSample(stream, &sample)
        }
    }
    pub fn finish(&self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FrameRate, Quality};

    #[test]
    fn live_recording_and_reencoding_have_separate_rate_budgets() {
        for (frame_rate, factor) in [(FrameRate::Fps30, 1), (FrameRate::Fps60, 2)] {
            for (quality, base) in [(Quality::Standard, 8_000_000), (Quality::High, 12_000_000)] {
                let live = Video {
                    frame_rate,
                    quality,
                };
                assert_eq!(live.bitrate(1920, 1080).unwrap(), base * factor);
                assert_eq!(live.bitrate(16, 16).unwrap(), base / 125 * factor);
                assert_eq!(live.bitrate(34, 34).unwrap(), base / 125 * factor);
                assert!(live.bitrate(0, 16).is_err());
            }
            assert_eq!(
                transcode_rate(1920, 1080, frame_rate.get()).unwrap(),
                31_104_000 * factor
            );
            assert_eq!(
                transcode_rate(34, 34, frame_rate.get()).unwrap(),
                96_000 * factor
            );
        }
        assert!(transcode_rate(16, 16, 0).is_err());
        assert!(transcode_rate(u32::MAX, u32::MAX, 60).is_err());
    }
}

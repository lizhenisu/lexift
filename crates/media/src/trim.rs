//! Exact, bounded transcoding of a sealed recording. All COM stays on this MTA.
mod tempo;

use crate::{
    ArtifactInfo, Edit, Error, ExportStage, FrameCrop, Range, Result,
    clock::Clock,
    codec::Runtime,
    encoder::{Encoder, Purpose},
    export::check as cancelled,
    reader::{decode_error as err, dimensions, prepare_export_decoder, unpack},
};
use std::{
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use windows::{Win32::Media::MediaFoundation::*, core::*};
/// Decode pre-roll, select original frame indices and emit one new CFR timeline.
pub(super) fn export(
    source: &Path,
    output: &mut crate::export::output::Output,
    info: &ArtifactInfo,
    selection: Edit,
    cancel: &AtomicBool,
    progress: &impl Fn(ExportStage, u64, u64),
) -> Result<()> {
    let range = selection.range;
    let output_frames = selection.speed.output_frames(range.len());
    if selection
        .crop
        .is_some_and(|crop| !crop.valid(info.width, info.height))
    {
        return Err(Error::new("Invalid recording frame crop"));
    }
    let crop = selection
        .crop
        .unwrap_or(FrameCrop::full(info.width, info.height));
    let (out_width, out_height) = crop.size();
    if !range.valid(info.frames) {
        return Err(Error::new("Invalid recording trim range"));
    }
    cancelled(cancel)?;
    let _runtime = Runtime::start()?;
    unsafe {
        use std::os::windows::ffi::OsStrExt;
        let path: Vec<_> = source.as_os_str().encode_wide().chain([0]).collect();
        let reader = crate::codec::foundation::reader(PCWSTR(path.as_ptr())).map_err(err)?;
        reader
            .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
            .map_err(err)?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        reader.SetStreamSelection(video, true).map_err(err)?;
        reader
            .SetCurrentMediaType(
                video,
                None,
                &super::encoder::video_type(
                    &MFVideoFormat_NV12,
                    info.width,
                    info.height,
                    info.video,
                )
                .map_err(err)?,
            )
            .map_err(err)?;
        prepare_export_decoder(&reader, info);
        let has_audio = selection.audio != crate::ExportAudio::RemoveTrack
            && reader.GetNativeMediaType(audio, 0).is_ok();
        if selection.audio != crate::ExportAudio::RemoveTrack
            && has_audio != (info.audio != crate::AudioMode::Silent)
        {
            return Err(Error::Decode);
        }
        let gain = selection.audio.gain();
        if has_audio {
            let kind = crate::codec::foundation::media_type().map_err(err)?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .map_err(err)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)
                .map_err(err)?;
            kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000)
                .map_err(err)?;
            kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(err)?;
            kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)
                .map_err(err)?;
            reader.SetStreamSelection(audio, true).map_err(err)?;
            reader
                .SetCurrentMediaType(audio, None, &kind)
                .map_err(err)?;
        }
        let fps = info.video.frame_rate.get();
        let begin =
            Range::ticks(range.start, fps).ok_or_else(|| Error::new("Recording time overflow"))?;
        // Source Reader seeks to preceding keyframes. Read and reject pre-roll.
        let position = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(begin);
        reader
            .SetCurrentPosition(&GUID::zeroed(), &position)
            .map_err(err)?;
        let encoder = Encoder::new_av(
            output.begin_encoder(),
            out_width,
            out_height,
            has_audio,
            info.video,
            Purpose::Transcode,
        )
        .map_err(|_| Error::Encode)?;
        let clock = Clock::new(fps, Duration::ZERO)
            .ok_or_else(|| Error::new("Invalid recording frame rate"))?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(out_width as usize * out_height as usize * 3 / 2)
            .map_err(|_| Error::new("Recording export buffer unavailable"))?;
        pixels.resize(out_width as usize * out_height as usize * 3 / 2, 0u8);
        let mut coded = dimensions(&reader.GetCurrentMediaType(video).map_err(err)?, info)?;
        let mut decoded = Vec::new();
        let start_sample = ((u128::from(range.start) * 48000) / u128::from(fps)) as u64;
        let audio_length = ((u128::from(range.len()) * 48000) / u128::from(fps)) as u64;
        let mut audio_consumed = 0u64;
        let mut audio_written = 0u64;
        let video_samples = ((u128::from(output_frames) * 48000) / u128::from(fps)) as u64;
        let (num, den) = selection.speed.ratio();
        let tempo_samples =
            ((u128::from(audio_length) * den).div_ceil(num) as u64).min(video_samples);
        let mut tempo =
            (selection.speed != Default::default()).then(|| tempo::Tempo::new(selection.speed));
        let mut tempo_block = [[0.; 2]; tempo::BLOCK];
        let mut emit_audio =
            |block: &[[f32; 2]], finishing: bool, written: &mut u64| -> Result<()> {
                if let Some(tempo) = &mut tempo {
                    tempo.push(block)?;
                    loop {
                        cancelled(cancel)?;
                        let count = tempo.next(tempo_samples, finishing, &mut tempo_block);
                        if count == 0 {
                            break;
                        }
                        encoder
                            .write_audio_with_gain(&tempo_block[..count], *written, gain)
                            .map_err(err)?;
                        *written += count as u64;
                    }
                } else if !block.is_empty() {
                    cancelled(cancel)?;
                    encoder
                        .write_audio_with_gain(block, *written, gain)
                        .map_err(err)?;
                    *written += block.len() as u64;
                }
                Ok(())
            };
        let mut video_written = 0u64;
        let mut source_index = range.start;
        let mut video_done = false;
        let mut audio_done = !has_audio;
        let mut notify = Instant::now();
        let zeros = vec![[0f32; 2]; 480];
        progress(ExportStage::Transcoding, 0, output_frames);
        let (mut video_time, mut audio_time) = (i64::MIN, i64::MIN);
        let mut empty = 0usize;
        while !video_done || !audio_done {
            cancelled(cancel)?;
            let mut stream = 0;
            let mut flags = 0;
            let mut timestamp = 0;
            let mut sample = None;
            let selected = if !video_done && (audio_done || video_time <= audio_time) {
                video
            } else {
                audio
            };
            reader
                .ReadSample(
                    selected,
                    0,
                    Some(&mut stream),
                    Some(&mut flags),
                    Some(&mut timestamp),
                    Some(&mut sample),
                )
                .map_err(|_| Error::Decode)?;
            let kind = reader
                .GetCurrentMediaType(stream)
                .and_then(|t| t.GetGUID(&MF_MT_MAJOR_TYPE))
                .map_err(err)?;
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                let t = reader.GetCurrentMediaType(stream).map_err(err)?;

                let valid = if kind == MFMediaType_Video {
                    coded = dimensions(&t, info)?;
                    true
                } else {
                    t.GetGUID(&MF_MT_SUBTYPE).map_err(err)? == MFAudioFormat_Float
                        && t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).map_err(err)? == 2
                        && t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).map_err(err)? == 48000
                };
                if !valid {
                    return Err(Error::new("Recording export media type changed"));
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if kind == MFMediaType_Video {
                    video_done = true;
                } else {
                    audio_done = true;
                }
                continue;
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(Error::Decode);
            }
            let Some(sample) = sample else {
                empty += 1;
                if empty > 64 {
                    return Err(Error::Decode);
                }
                continue;
            };
            empty = 0;
            let timestamp = sample.GetSampleTime().unwrap_or(timestamp);
            if kind == MFMediaType_Video {
                video_time = timestamp;
            } else {
                audio_time = timestamp;
            }
            if kind == MFMediaType_Video && !video_done {
                let index = ((i128::from(timestamp) * i128::from(fps) + 5_000_000) / 10_000_000)
                    .max(0) as u64;
                if index < range.start {
                    continue;
                }
                if index >= range.end {
                    video_done = true;
                    continue;
                }
                if index != source_index {
                    return Err(Error::new(
                        "Recording export has a missing or duplicate video frame",
                    ));
                }
                source_index += 1;
                if selection.speed.source_frame(range, video_written) != Some(index) {
                    continue;
                }
                unpack(&sample, coded, &mut decoded)?;
                let (coded_width, coded_height) = coded;
                let w = out_width as usize;
                let h = out_height as usize;
                let left = crop.left as usize;
                let top = crop.top as usize;
                for row in 0..h {
                    let at = (row + top) * coded_width + left;
                    pixels[row * w..(row + 1) * w].copy_from_slice(&decoded[at..at + w]);
                }
                for row in 0..h / 2 {
                    let at = coded_width * coded_height + (row + top / 2) * coded_width + left;
                    pixels[w * h + row * w..w * h + (row + 1) * w]
                        .copy_from_slice(&decoded[at..at + w]);
                }
                let (pts, duration) = clock
                    .sample(video_written)
                    .ok_or_else(|| Error::new("Recording time overflow"))?;
                encoder
                    .write(&pixels, pts, duration)
                    .map_err(|_| Error::Encode)?;
                video_written += 1;
                if video_written == output_frames {
                    video_done = true;
                }
                if notify.elapsed() >= Duration::from_millis(100) {
                    progress(ExportStage::Transcoding, video_written, output_frames);
                    notify = Instant::now();
                }
            } else if kind == MFMediaType_Audio && !audio_done {
                let buffer = sample.ConvertToContiguousBuffer().map_err(err)?;
                let mut data = std::ptr::null_mut();
                let mut length = 0;
                buffer
                    .Lock(&mut data, None, Some(&mut length))
                    .map_err(err)?;
                if data.is_null() || length as usize > 192_000 || !length.is_multiple_of(8) {
                    let _ = buffer.Unlock();
                    return Err(Error::new("Recording export audio budget exceeded"));
                }
                let values = std::slice::from_raw_parts(data, length as usize);
                let count = values.len() / 8;
                let first =
                    ((i128::from(timestamp) * 48000 + 5_000_000) / 10_000_000).max(0) as u64;
                let from = first.max(start_sample + audio_consumed);
                let end = (first + count as u64).min(start_sample + audio_length);
                let mut pcm = Vec::new();
                if pcm.try_reserve_exact(count).is_err() {
                    let _ = buffer.Unlock();
                    return Err(Error::new("Recording export buffer unavailable"));
                }
                if end > from {
                    for index in from..end {
                        let offset = (index - first) as usize * 8;
                        let l = f32::from_le_bytes(values[offset..offset + 4].try_into().unwrap());
                        let r =
                            f32::from_le_bytes(values[offset + 4..offset + 8].try_into().unwrap());
                        pcm.push([l, r]);
                    }
                }
                buffer.Unlock().map_err(err)?;
                if end > from {
                    let gap = from.saturating_sub(start_sample + audio_consumed);
                    if gap > 4800 {
                        return Err(Error::new("Recording export audio discontinuity"));
                    }
                    while audio_consumed < from - start_sample {
                        let n = ((from - start_sample - audio_consumed) as usize).min(zeros.len());
                        emit_audio(&zeros[..n], false, &mut audio_written)?;
                        audio_consumed += n as u64;
                    }
                    emit_audio(&pcm, false, &mut audio_written)?;
                    audio_consumed += pcm.len() as u64;
                }
                if audio_consumed >= audio_length || first >= start_sample + audio_length {
                    audio_done = true;
                }
            }
        }
        if video_written != output_frames {
            return Err(Error::new(
                "Recording export ended before the last selected frame",
            ));
        }
        if has_audio {
            if audio_length.saturating_sub(audio_consumed) > 4800 {
                return Err(Error::new("Recording export audio ended early"));
            }
            while audio_consumed < audio_length {
                let n = ((audio_length - audio_consumed) as usize).min(zeros.len());
                emit_audio(&zeros[..n], false, &mut audio_written)?;
                audio_consumed += n as u64;
            }
            emit_audio(&[], true, &mut audio_written)?;
            while audio_written < video_samples {
                cancelled(cancel)?;
                let n = ((video_samples - audio_written) as usize).min(zeros.len());
                encoder
                    .write_audio(&zeros[..n], audio_written)
                    .map_err(err)?;
                audio_written += n as u64;
            }
        }
        cancelled(cancel)?;
        progress(ExportStage::Finalizing, 0, output_frames);
        cancelled(cancel)?;
        output.finalize(|| encoder.finish().map_err(|_| Error::Finalize))?;
        output.finish_aperture((out_width, out_height), cancel)?;
        cancelled(cancel)?;

        progress(ExportStage::Finalizing, output_frames, output_frames);
        Ok(())
    }
}

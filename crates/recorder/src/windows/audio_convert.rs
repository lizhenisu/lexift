//! Apartment-local Media Foundation format conversion. Native device positions
//! remain in the device rate; converted output has its own 48 kHz sample count.
use lexift_media::codec::foundation;
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::*,
        Media::{Audio::WAVEFORMATEX, MediaFoundation::*},
        System::Com::*,
    },
    core::*,
};
#[cfg(test)]
mod tests;

pub(super) const MAX_NATIVE_PACKET_BYTES: u64 = 1024 * 1024;

// The resampler can return through the last sample's instant instead of
// the end of its period. At 8 kHz that can omit five of six 48 kHz samples.
// Never extrapolate across an entire input sample or an actual lost block.
fn last_period(rate: u32, received: u64, converted: u64) -> usize {
    let expected = (u128::from(received) * 48_000).div_ceil(u128::from(rate));
    let gap = expected.saturating_sub(u128::from(converted));
    if gap < u128::from(48_000u32.div_ceil(rate)) {
        gap as usize
    } else {
        0
    }
}

pub(super) struct Converter {
    transform: IMFTransform,
    rate: u32,
    alignment: u16,
    received: u64,
    converted: u64,
}
impl Converter {
    /// # Safety
    /// The supplied format and its declared extension are readable for the
    /// duration of this call. The converter does not retain the pointer.
    pub unsafe fn new(format: *const WAVEFORMATEX) -> Result<Self> {
        unsafe {
            if format.is_null()
                || (*format).nSamplesPerSec == 0
                || (*format).nBlockAlign == 0
                || (*format).cbSize > 256
            {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_AudioResamplerMediaObject, None, CLSCTX_INPROC_SERVER)?;
            let input = foundation::media_type()?;
            foundation::initialize_wave(
                &input,
                format,
                std::mem::size_of::<WAVEFORMATEX>() as u32 + u32::from((*format).cbSize),
            )?;
            transform.SetInputType(0, &input, 0)?;
            let output = foundation::media_type()?;
            output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            output.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            output.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            output.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000)?;
            output.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)?;
            output.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 8)?;
            output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 384000)?;
            output.SetUINT32(&MF_MT_AUDIO_CHANNEL_MASK, 3)?;
            transform.SetOutputType(0, &output, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self {
                transform,
                rate: (*format).nSamplesPerSec,
                alignment: (*format).nBlockAlign,
                received: 0,
                converted: 0,
            })
        }
    }
    pub fn reset(&mut self) -> Result<()> {
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)?;
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        self.received = 0;
        self.converted = 0;
        Ok(())
    }
    pub fn input(
        &mut self,
        bytes: &[u8],
        frames: u32,
        qpc: u64,
    ) -> Result<Vec<(u64, Vec<[f32; 2]>)>> {
        let size = u64::from(frames) * u64::from(self.alignment);
        if frames == 0
            || frames > self.rate / 2
            || size > MAX_NATIVE_PACKET_BYTES
            || size != bytes.len() as u64
        {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let start = i64::try_from(qpc).map_err(|_| Error::from_hresult(E_INVALIDARG))?;
        let duration = (u64::from(frames) * 10_000_000 / u64::from(self.rate)) as i64;
        if duration <= 0 || start.checked_add(duration).is_none() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        unsafe {
            let buffer = foundation::memory_buffer(size as u32)?;
            let mut pointer = std::ptr::null_mut();
            buffer.Lock(&mut pointer, None, None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes.len() as u32)?;
            let sample = foundation::sample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(start)?;
            sample.SetSampleDuration(duration)?;
            self.transform.ProcessInput(0, &sample, 0)?;
        }
        self.received = self
            .received
            .checked_add(u64::from(frames))
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        self.output()
    }
    pub fn finish(&mut self) -> Result<Vec<(u64, Vec<[f32; 2]>)>> {
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.transform
                .ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        let before = self.converted;
        let mut packets = self.output()?;
        let gap = last_period(self.rate, self.received, self.converted);
        if gap > 0
            && let Some((_, frames)) = packets.last_mut()
            && let Some(&last) = frames.last()
        {
            if self.converted - before + gap as u64 > lexift_media::audio::MAX_QUEUE_FRAMES as u64 {
                return Err(Error::new(
                    E_FAIL,
                    "Recording audio conversion exceeded 500ms",
                ));
            }
            frames
                .try_reserve_exact(gap)
                .map_err(|_| Error::from_hresult(E_OUTOFMEMORY))?;
            frames.resize(frames.len() + gap, last);
            self.converted += gap as u64;
        }
        Ok(packets)
    }
    fn output(&mut self) -> Result<Vec<(u64, Vec<[f32; 2]>)>> {
        unsafe {
            let mut packets = Vec::new();
            let mut output_frames = 0usize;
            loop {
                let buffer = foundation::memory_buffer(48000 * 8 / 2)?;
                let sample = foundation::sample()?;
                sample.AddBuffer(&buffer)?;
                let mut output = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(Some(sample.clone())),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let result = self.transform.ProcessOutput(0, &mut output, &mut 0);
                ManuallyDrop::drop(&mut output[0].pEvents);
                ManuallyDrop::drop(&mut output[0].pSample);
                if result
                    .as_ref()
                    .is_err_and(|e| e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT)
                {
                    break;
                }
                result?;
                let length = buffer.GetCurrentLength()? as usize;
                if length == 0 {
                    break;
                }
                if !length.is_multiple_of(8) {
                    return Err(Error::new(E_FAIL, "Invalid converted audio block"));
                }
                output_frames += length / 8;
                if output_frames > lexift_media::audio::MAX_QUEUE_FRAMES {
                    return Err(Error::new(
                        E_FAIL,
                        "Recording audio conversion exceeded 500ms",
                    ));
                }
                let time = sample.GetSampleTime()?;
                if time < 0 {
                    return Err(Error::new(E_FAIL, "Invalid converted audio timestamp"));
                }
                let mut pointer = std::ptr::null_mut();
                buffer.Lock(&mut pointer, None, None)?;
                let pcm = (0..length / 8)
                    .map(|i| {
                        std::array::from_fn(|c| {
                            pointer.add(i * 8 + c * 4).cast::<f32>().read_unaligned()
                        })
                    })
                    .collect();
                buffer.Unlock()?;
                packets.push((time as u64, pcm));
            }
            self.converted = self
                .converted
                .checked_add(output_frames as u64)
                .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
            Ok(packets)
        }
    }
}

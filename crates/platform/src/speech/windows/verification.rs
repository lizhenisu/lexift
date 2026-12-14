//! Native test builds never route speech to an audio device.
use super::{Failure, Outcome};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::{
    Win32::{
        Media::Speech::{ISpVoice, ISpeechMemoryStream, SAFT22kHz16BitMono, SpMemoryStream},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Ole::{
                SafeArrayAccessData, SafeArrayGetDim, SafeArrayGetElemsize, SafeArrayGetLBound,
                SafeArrayGetUBound, SafeArrayUnaccessData,
            },
            Variant::{VT_ARRAY, VT_UI1},
        },
    },
    core::{IUnknown, Interface},
};

pub(super) struct Verified {
    pub desktop: bool,
    winrt: AtomicU64,
    sapi: AtomicU64,
}
impl Verified {
    pub fn new(desktop: bool) -> Self {
        Self {
            desktop,
            winrt: AtomicU64::new(0),
            sapi: AtomicU64::new(0),
        }
    }
    pub fn counts(&self) -> (u64, u64) {
        (
            self.winrt.load(Ordering::Relaxed),
            self.sapi.load(Ordering::Relaxed),
        )
    }
    pub fn runtime(&self, bytes: &[u8]) -> Outcome<()> {
        self.winrt.fetch_add(wave(bytes)?, Ordering::Relaxed);
        Ok(())
    }
    pub fn desktop_stream(&self, sink: &ISpeechMemoryStream) -> Outcome<()> {
        self.sapi.fetch_add(check_memory(sink)?, Ordering::Relaxed);
        Ok(())
    }
}

pub(super) fn memory_output(voice: &ISpVoice) -> Outcome<ISpeechMemoryStream> {
    // SAFETY: This call is on the worker's apartment. No Speak is permitted
    // unless the in-memory stream and known format are both active.
    unsafe {
        let sink: ISpeechMemoryStream =
            CoCreateInstance(&SpMemoryStream, None::<&IUnknown>, CLSCTX_INPROC_SERVER)
                .map_err(|_| Failure::Unavailable)?;
        let format = sink.Format().map_err(|_| Failure::Unavailable)?;
        format
            .SetType(SAFT22kHz16BitMono)
            .map_err(|_| Failure::Unavailable)?;
        sink.putref_Format(&format)
            .map_err(|_| Failure::Unavailable)?;
        voice
            .SetOutput(&sink, false)
            .map_err(|_| Failure::Unavailable)?;
        let output = voice
            .GetOutputStream()
            .and_then(|v| v.cast::<IUnknown>())
            .map_err(|_| Failure::Unavailable)?;
        if output != sink.cast::<IUnknown>().map_err(|_| Failure::Unavailable)? {
            return Err(Failure::Unavailable);
        }
        Ok(sink)
    }
}

fn check_memory(sink: &ISpeechMemoryStream) -> Outcome<u64> {
    // SAFETY: Match the exact owned byte-array variant, check length and
    // dimensionality, and relinquish the borrow before dropping the VARIANT.
    unsafe {
        let variant = sink.GetData().map_err(|_| Failure::Synthesis)?;
        if variant.vt() != VT_ARRAY | VT_UI1 {
            return Err(Failure::Synthesis);
        }
        let arr = variant.Anonymous.Anonymous.Anonymous.parray;
        if arr.is_null() || SafeArrayGetDim(arr) != 1 || SafeArrayGetElemsize(arr) != 1 {
            return Err(Failure::Synthesis);
        }
        let lo = SafeArrayGetLBound(arr, 1).map_err(|_| Failure::Synthesis)?;
        let hi = SafeArrayGetUBound(arr, 1).map_err(|_| Failure::Synthesis)?;
        let bytes = i64::from(hi) - i64::from(lo) + 1;
        if !(64..=64 * 1024 * 1024).contains(&bytes) {
            return Err(Failure::Synthesis);
        }
        let mut ptr = std::ptr::null_mut();
        SafeArrayAccessData(arr, &mut ptr).map_err(|_| Failure::Synthesis)?;
        let result = if ptr.is_null() {
            Err(Failure::Synthesis)
        } else {
            signal(std::slice::from_raw_parts(ptr.cast(), bytes as usize))
        };
        let _ = SafeArrayUnaccessData(arr);
        result
    }
}

fn signal(samples: &[u8]) -> Outcome<u64> {
    let (pcm, tail) = samples.as_chunks::<2>();
    if !tail.is_empty() || pcm.len() < 32 {
        return Err(Failure::Synthesis);
    }
    let mut min = i16::MAX;
    let mut max = i16::MIN;
    for bytes in pcm {
        let s = i16::from_le_bytes(*bytes);
        min = min.min(s);
        max = max.max(s);
    }
    if i32::from(max) - i32::from(min) < 32 {
        return Err(Failure::Synthesis);
    }
    Ok(pcm.len() as u64)
}

fn wave(bytes: &[u8]) -> Outcome<u64> {
    if bytes.len() < 44 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(Failure::Synthesis);
    }
    let mut pcm = false;
    let mut rest = &bytes[12..];
    while rest.len() >= 8 {
        let n = u32::from_le_bytes(rest[4..8].try_into().unwrap()) as usize;
        if n > rest.len() - 8 {
            return Err(Failure::Synthesis);
        }
        let data = &rest[8..8 + n];
        if &rest[..4] == b"fmt " && n >= 16 {
            pcm =
                data[..2] == [1, 0] && data[14..16] == [16, 0] && matches!(data[2..4], [1 | 2, 0]);
        } else if &rest[..4] == b"data" && pcm {
            return signal(data);
        }
        rest = rest.get(8 + n + (n % 2)..).ok_or(Failure::Synthesis)?;
    }
    Err(Failure::Synthesis)
}

#[test]
fn fixture_decoder_rejects_silence_and_truncation() {
    let mut wav = vec![0; 172];
    wav[0..4].copy_from_slice(b"RIFF");
    wav[8..16].copy_from_slice(b"WAVEfmt ");
    wav[16] = 16;
    wav[20] = 1;
    wav[22] = 1;
    wav[34] = 16;
    wav[36..40].copy_from_slice(b"data");
    wav[40] = 128;
    assert!(wave(&wav).is_err());
    wav[55] = 7;
    assert!(wave(&wav).is_ok());
    assert!(wave(&wav[..126]).is_err());
}

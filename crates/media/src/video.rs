//! Shared media and command identities.
use crate::{Error, Result};
/// Restricted recording rates keep timeline and codec negotiation in agreement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameRate {
    #[default]
    Fps30,
    Fps60,
}
impl FrameRate {
    pub const fn get(self) -> u32 {
        match self {
            Self::Fps30 => 30,
            Self::Fps60 => 60,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    Standard,
    #[default]
    High,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Video {
    pub frame_rate: FrameRate,
    pub quality: Quality,
}
impl Video {
    /// Derive the target without intermediate rounding or overflowing codec fields.
    pub fn bitrate(self, width: u32, height: u32) -> Result<u32> {
        let base = match self.quality {
            Quality::Standard => 8_000_000u64,
            Quality::High => 12_000_000,
        };
        // A tiny region still carries headers and changing fine detail.
        // The minimum rate is 64/96 kbit/s at 30 Hz, doubled at 60 Hz.
        let minimum = (base / 125) * u64::from(self.frame_rate.get()) / 30;
        base.checked_mul(u64::from(width))
            .and_then(|v| v.checked_mul(u64::from(height)))
            .and_then(|v| v.checked_mul(u64::from(self.frame_rate.get())))
            .map(|v| v / (1920 * 1080 * 30))
            .filter(|v| *v > 0)
            .map(|v| v.max(minimum))
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| Error::new("Recording bitrate is unsupported"))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub session: u64,
    pub operation: u64,
    pub request: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtifactId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interruption {
    Audio(crate::AudioFailure),
    LayoutChanged,
    CaptureClosed,
    CaptureUnavailable,
}

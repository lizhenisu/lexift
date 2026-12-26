//! Host-facing, generation-safe commands. Commands hold no document data
//! and never contain system endpoint identifiers or path strings.
use crate::{AudioMode, Devices, Error, Identity, Interruption, Result, Video, capture_bytes};
use lexift_capture::{Rect, WindowToken};
use lexift_media::Artifact;
use std::{sync::Arc, time::Duration};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepare {
    pub identity: Identity,
    pub bounds: Rect,
    pub monitor_bounds: Rect,
    pub video: Video,
    pub excluded_windows: Vec<WindowToken>,
}
impl Prepare {
    pub fn validate(&self) -> Result<()> {
        capture_bytes(self.bounds)?;
        if !self.monitor_bounds.contains_rect(self.bounds) {
            return Err(Error::new("Recording region outside its display"));
        }
        self.video
            .bitrate(self.bounds.width(), self.bounds.height())?;
        if self.excluded_windows.len() > 256
            || self
                .excluded_windows
                .iter()
                .enumerate()
                .any(|(index, t)| t.0 == 0 || self.excluded_windows[..index].contains(t))
        {
            return Err(Error::new("Invalid window exclusion list"));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    ConfigureVideo(Video),
    ConfigureAudio(AudioMode),
    Start,
    Pause,
    Resume,
    Finish,
    /// Finalize only previously admitted samples. A failed presentation
    /// fence or a changed display cannot authorize another capture.
    Interrupt(Interruption),
    Cancel,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub session: u64,
    pub operation: u64,
    pub sequence: u64,
    pub active_time: Duration,
    pub submitted_frames: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub source_frames: u64,
    pub content_updates: u64,
    pub audio_samples: u64,
    pub first_submitted: Option<Duration>,
    pub first_encoded: Option<Duration>,
    pub stop_to_sealed: Option<Duration>,
    /// Cumulative from the same stop instant through grant, fresh tail,
    /// final sample submission, writer finalization and producer exit.
    #[cfg(feature = "native-tests")]
    pub stop_checkpoints_us: Option<[u32; 5]>,
    pub finalize: Duration,
    pub read_p95_ms: f64,
    pub delivery_p95_ms: f64,
    pub conversion_p95_ms: f64,
    pub submit_p95_ms: f64,
    pub estimated_texture_bytes: u64,
}
#[derive(Clone, Debug)]
pub enum Notice {
    /// The media format and display have been checked. A Start request
    /// can bind its target. Frame access still requires a successful
    /// graphics device handshake and a separate, fresh authorization.
    Prepared(Identity),
    VideoConfigured {
        identity: Identity,
        result: Result<Video>,
    },
    AudioConfigured {
        identity: Identity,
        result: Result<AudioMode>,
        devices: Devices,
    },
    StartRejected {
        identity: Identity,
        error: Error,
    },
    Started(Identity),
    Paused(Identity),
    Resumed(Identity),
    Progress(Progress),
    Interrupted {
        identity: Identity,
        reason: Interruption,
    },
    Finished {
        identity: Identity,
        artifact: Artifact,
        metrics: Metrics,
    },
    Failed {
        identity: Identity,
        error: Error,
    },
    Retired(Identity),
}
pub type Listener = Arc<dyn Fn(Notice) + Send + Sync>;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation_precedes_all_system_access() {
        let mut req = Prepare {
            identity: Identity {
                session: 1,
                operation: 21,
                request: 3,
            },
            bounds: Rect::new(-150, -200, 30, 80),
            monitor_bounds: Rect::new(-500, -200, 1400, 980),
            video: Video::default(),
            excluded_windows: vec![WindowToken(4), WindowToken(5)],
        };
        assert!(req.validate().is_ok());
        req.excluded_windows[1] = WindowToken(4);
        assert!(req.validate().is_err());
        req.excluded_windows.clear();
        req.bounds.right += 1;
        assert!(req.validate().is_err());
        req.bounds.right = 1404;
        assert!(req.validate().is_err());
    }
}

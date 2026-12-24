//! The only source of a playable artifact is a finalized private writer.
//! UI retaining a preview or an export retains the same immutable file.
#[cfg(windows)]
use crate::codec::SealedFile;
use crate::{ArtifactId, AudioMode, Edit, Error, GifPlan, Interruption, Range, Result, Video};
use std::{sync::Arc, time::Duration};
#[cfg(not(windows))]
type SealedFile = tempfile::TempPath;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtifactInfo {
    pub id: ArtifactId,
    pub width: u32,
    pub height: u32,
    pub video: Video,
    pub audio: AudioMode,
    pub frames: u64,
    pub duration: Duration,
    pub interrupted: Option<Interruption>,
}

#[derive(Clone)]
pub struct Artifact {
    pub(crate) info: ArtifactInfo,
    pub(crate) file: Arc<SealedFile>,
    #[cfg(all(windows, feature = "native-tests"))]
    pub(crate) preview_fixture: Option<Arc<crate::preview::delay::Source>>,
}
impl std::fmt::Debug for Artifact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Artifact")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}
impl Artifact {
    pub fn info(&self) -> ArtifactInfo {
        self.info
    }
    pub fn edit(&self) -> Edit {
        Range::full(self.info.frames).into()
    }
    pub fn len_bytes(&self) -> Result<u64> {
        Ok(std::fs::metadata(self.path()?)?.len())
    }
    pub(crate) fn path(&self) -> Result<&std::path::Path> {
        #[cfg(windows)]
        return self.file.checked_path();
        #[cfg(not(windows))]
        Ok(&self.file)
    }
}
impl ArtifactInfo {
    pub fn validate(self, edit: Edit) -> Result<()> {
        if !edit.range.valid(self.frames)
            || edit
                .crop
                .is_some_and(|crop| !crop.valid(self.width, self.height))
            || (self.audio == AudioMode::Silent && edit.audio != crate::ExportAudio::Original)
        {
            return Err(Error::new("Invalid media edit"));
        }
        Ok(())
    }
    pub fn gif_plan(self, edit: Edit) -> std::result::Result<GifPlan, crate::GifRejection> {
        self.validate(edit)
            .map_err(|_| crate::GifRejection::InvalidSource)?;
        let (w, h) = edit
            .crop
            .map(|r| r.size())
            .unwrap_or((self.width, self.height));
        GifPlan::with_speed(
            edit.range,
            self.frames,
            self.video.frame_rate.get(),
            w,
            h,
            edit.speed,
        )
    }
}

//! Private recording streams shared by the recording and video-editing
//! surfaces. No caller-selected source URL, no implicit hardware fallback.
use crate::{
    Artifact, ArtifactId, ArtifactInfo, AudioMode, Error, Interruption, Result, Video,
    clock::Clock,
    encoder::{Encoder, Purpose},
};
use std::{
    cell::Cell,
    marker::PhantomData,
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

pub mod foundation;
mod lease;
pub(crate) use lease::SealedFile;
use lease::WritingFile;

/// Keeps COM and Media Foundation initialized, in that order, on one thread.
pub struct Runtime {
    _startup: foundation::Startup,
    _apartment: Apartment,
}
struct Apartment(PhantomData<Rc<()>>);
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Created on this same worker, balanced after all COM users.
        unsafe { CoUninitialize() }
    }
}
impl Runtime {
    pub fn start() -> Result<Self> {
        Self::initialize(foundation::Startup::new)
    }
    #[cfg(feature = "native-tests")]
    pub fn missing_for_test() -> Result<Self> {
        Self::initialize(foundation::Startup::missing_for_test)
    }
    fn initialize(start: fn() -> Result<foundation::Startup>) -> Result<Self> {
        // SAFETY: A dedicated MTA worker, never a GPUI event thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|_| Error::Unavailable)?;
        let apartment = Apartment(PhantomData);
        let startup = start()?;
        Ok(Self {
            _startup: startup,
            _apartment: apartment,
        })
    }
    /// Probe exact formats. No BeginWriting, no file and no audio device.
    pub fn validate(&self, w: u32, h: u32, video: Video) -> Result<()> {
        crate::encoder::validate(w, h, video).map_err(|_| Error::Unsupported)
    }
}

pub struct Writer {
    encoder: Encoder,
    file: WritingFile,
    video: Video,
    audio: AudioMode,
    size: (u32, u32),
    clock: Clock,
    frames: Cell<u64>,
    samples: Cell<u64>,
    _runtime: Runtime,
}
impl Writer {
    /// Start one new private stream. Must be called only after a real start
    /// request. The writable path never leaves the media crate.
    pub fn new(scratch: &Path, w: u32, h: u32, audio: AudioMode, video: Video) -> Result<Self> {
        let runtime = Runtime::start()?;
        let clock = Clock::new(video.frame_rate.get(), Duration::ZERO).ok_or(Error::Unsupported)?;
        std::fs::create_dir_all(scratch)?;
        let file = WritingFile::create(scratch)?;
        let encoder = Encoder::new_av(
            file.path(),
            w,
            h,
            audio != AudioMode::Silent,
            video,
            Purpose::Recording,
        )
        .map_err(|_| Error::Encode)?;
        Ok(Self {
            encoder,
            file,
            video,
            audio,
            size: (w, h),
            clock,
            frames: Cell::new(0),
            samples: Cell::new(0),
            _runtime: runtime,
        })
    }
    pub fn write(&self, pixels: &[u8], pts: i64, duration: i64) -> Result<()> {
        let index = self.frames.get();
        if self.clock.sample(index) != Some((pts, duration)) {
            return Err(Error::new("Noncontiguous video timestamp"));
        }
        self.encoder
            .write(pixels, pts, duration)
            .map_err(|_| Error::Encode)?;
        self.frames.set(index + 1);
        Ok(())
    }
    pub fn encoded_samples(&self) -> Result<u64> {
        self.encoder
            .encoded_samples()
            .map_err(|_| Error::Unavailable)
    }
    pub fn write_audio(&self, samples: &[[f32; 2]], first: u64) -> Result<()> {
        if first != self.samples.get() {
            return Err(Error::new("Noncontiguous PCM timestamp"));
        }
        self.encoder
            .write_audio(samples, first)
            .map_err(|_| Error::Audio)?;
        self.samples.set(first + samples.len() as u64);
        Ok(())
    }
    /// Consume the only writer. Finalize must succeed before a token exists.
    pub fn finish(self, interrupted: Option<Interruption>) -> Result<Artifact> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let frames = self.frames.get();
        if frames == 0 || (self.audio != AudioMode::Silent && self.samples.get() == 0) {
            return Err(Error::Finalize);
        }
        let (pts, duration) = self.clock.sample(frames - 1).ok_or(Error::Finalize)?;
        let ticks = u64::try_from(pts + duration).map_err(|_| Error::Finalize)?;
        let duration = Duration::from_nanos(ticks.checked_mul(100).ok_or(Error::Finalize)?);
        let original = self.file.protect()?;
        self.encoder.finish().map_err(|_| Error::Finalize)?;
        if crate::aperture::encode_size(self.size) != self.size {
            self.file.correct_aperture(self.size, &original)?;
        }
        let file = self.file.seal(original)?;
        drop(self.encoder);
        let info = ArtifactInfo {
            id: ArtifactId(NEXT.fetch_add(1, Ordering::Relaxed)),
            width: self.size.0,
            height: self.size.1,
            video: self.video,
            audio: self.audio,
            frames,
            duration,
            interrupted,
        };
        Ok(Artifact {
            info,
            file: Arc::new(file),
            #[cfg(feature = "native-tests")]
            preview_fixture: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Destination, Export, Format, FrameRate, Quality};
    use std::{fs, sync::atomic::AtomicBool};

    #[test]
    fn tiny_sources_are_already_complete_before_the_first_save() {
        let dir = tempfile::tempdir().unwrap();
        let scratch = dir.path().join("scratch");
        for rate in [FrameRate::Fps30, FrameRate::Fps60] {
            let clock = Clock::new(rate.get(), Duration::ZERO).unwrap();
            for (w, h) in [(2u32, 2u32), (16, 16), (64, 16), (16, 64), (32, 32)] {
                let video = Video {
                    frame_rate: rate,
                    quality: Quality::High,
                };
                let writer = Writer::new(&scratch, w, h, AudioMode::Silent, video).unwrap();
                let mut pixels = vec![128; (w * h * 3 / 2) as usize];
                for index in 0u64..6 {
                    let (pts, duration) = clock.sample(index).unwrap();
                    pixels[..(w * h) as usize].fill(if index.is_multiple_of(2) { 16 } else { 235 });
                    writer.write(&pixels, pts, duration).unwrap();
                }
                let source = writer.finish(None).unwrap();
                let private = source.path().unwrap().to_owned();
                let original = fs::read(&private).unwrap();
                assert!(!original.is_empty());
                let path = dir.path().join(format!("{}-{w}x{h}.mp4", rate.get()));
                let destination = Destination::new(path.clone(), Format::Mp4, false).unwrap();
                Export::new(source.clone(), source.edit(), destination)
                    .unwrap()
                    .run(&AtomicBool::new(false), |_| {})
                    .unwrap();
                assert_eq!(fs::read(&path).unwrap(), original);
                assert_eq!(fs::read(&private).unwrap(), original);
                drop(source);
                assert!(!private.exists());
            }
        }
        assert!(fs::read_dir(scratch).unwrap().next().is_none());
    }
}

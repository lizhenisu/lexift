//! On-device OCR and independently installed, integrity-checked resources.
//! Blocking entry points belong on the host's bounded background worker.

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod acceptance;
mod files;
#[cfg(all(windows, target_arch = "x86_64"))]
mod inference;
mod install;
mod manifest;
mod policy;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod recognition;
#[cfg(all(windows, target_arch = "x86_64"))]
mod runtime;
mod slot;
#[cfg(test)]
mod tests;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod tiles;
pub use policy::{LANGUAGES, Language, Strategy};

/// Name and exact contents of our deferred resource-removal marker.
pub const REMOVAL_MARKER: (&str, &[u8]) = (files::MARKER, files::INTENT);

pub const MAX_PIXELS: u64 = 40_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Pack {
    Base,
    Korean,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Missing,
    Ready,
    Damaged,
    PendingRemoval,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resource {
    pub version: &'static str,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub status: Status,
}
impl Resource {
    pub fn ready(self) -> bool {
        self.status == Status::Ready
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resources {
    pub base: Resource,
    pub korean: Resource,
}
impl Resources {
    pub fn get(self, pack: Pack) -> Resource {
        match pack {
            Pack::Base => self.base,
            Pack::Korean => self.korean,
        }
    }
    pub fn required(self, strategy: Strategy) -> Option<Pack> {
        if !self.base.ready() {
            Some(Pack::Base)
        } else if strategy.requires_korean() && !self.korean.ready() {
            Some(Pack::Korean)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Stage {
    Transfer,
    Verifying,
    Installing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Progress {
    pub pack: Pack,
    pub stage: Stage,
    pub received: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    Busy,
    Cancelled,
    Unsupported,
    Language,
    Required(Pack),
    PendingRemoval,
    UnsafePath,
    Storage,
    Network,
    Timeout,
    Integrity,
    Incompatible,
    MissingRuntime,
    Runtime,
    Model,
    InvalidImage,
    TooLarge,
    Incomplete,
    NoText,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "OCR is busy",
            Self::Cancelled => "OCR cancelled",
            Self::Unsupported => "unsupported OCR runtime",
            Self::Language => "invalid OCR language",
            Self::Required(Pack::Base) => "base OCR resources required",
            Self::Required(Pack::Korean) => "Korean OCR resources required",
            Self::PendingRemoval => "OCR removal pending restart",
            Self::UnsafePath => "invalid resource location",
            Self::Storage => "OCR storage unavailable",
            Self::Network => "OCR download failed",
            Self::Timeout => "OCR download timed out",
            Self::Integrity => "invalid OCR resources",
            Self::Incompatible => "incompatible OCR resources",
            Self::MissingRuntime => "a system dependency of ONNX Runtime is missing",
            Self::Runtime => "local OCR runtime unavailable",
            Self::Model => "invalid OCR model output",
            Self::InvalidImage => "invalid image",
            Self::TooLarge => "OCR input exceeds limit",
            Self::Incomplete => "incomplete text at tile boundary",
            Self::NoText => "no text found",
        })
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

static NEVER: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct State {
    cache: Option<files::Inspection>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    engine: Option<inference::Engine>,
}
impl State {
    fn clear(&mut self) {
        self.cache.take();
        #[cfg(all(windows, target_arch = "x86_64"))]
        self.engine.take();
    }
    fn inspect(&mut self, root: &Path, cancel: &AtomicBool) -> Result<Resources> {
        let result = files::inspect(root, &mut self.cache, cancel);
        if !matches!(result, Ok((_, false))) {
            #[cfg(all(windows, target_arch = "x86_64"))]
            self.engine.take();
        }
        result.map(|(resources, _)| resources)
    }
}

/// One instance per application root. Clones share one serial execution slot.
/// Resource mutation and recognition never wait in a queue. Run these calls
/// on a background thread, including the host's idle release callback.
#[derive(Clone)]
pub struct LocalOcr {
    root: Arc<PathBuf>,
    state: Arc<slot::Slot>,
}
impl LocalOcr {
    /// Does not create folders, probe the network or load native code.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root: Arc::new(root),
            state: Arc::default(),
        }
    }
    fn lock(&self) -> Result<slot::Lease<'_>> {
        self.state.borrow()
    }
    pub fn resources(&self) -> Result<Resources> {
        self.lock()?.inspect(&self.root, &NEVER)
    }
    pub fn refresh(&self) -> Result<Resources> {
        let mut state = self.lock()?;
        state.clear();
        state.inspect(&self.root, &NEVER)
    }
    /// Startup only checks a prior removal intent. Never hash or load the
    /// full model set until the user requests OCR or its resource page.
    pub fn resume_removal(&self) -> Result<()> {
        if !files::root_ok(&self.root)? || !files::pending(&self.root)? {
            return Ok(());
        }
        let mut state = self.lock()?;
        if self.loaded() {
            return Err(Error::PendingRemoval);
        }
        state.clear();
        files::cleanup(&self.root)
    }

    pub fn cleanup_pending(&self) -> Result<Resources> {
        let mut state = self.lock()?;
        files::root_ok(&self.root)?;
        if files::pending(&self.root)? && !self.loaded() {
            state.clear();
            files::cleanup(&self.root)?;
        }
        state.inspect(&self.root, &NEVER)
    }
    fn loaded(&self) -> bool {
        #[cfg(all(windows, target_arch = "x86_64"))]
        return runtime::loaded(&self.root);
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        false
    }
    pub fn download(
        &self,
        pack: Pack,
        cancel: &AtomicBool,
        progress: impl Fn(Progress),
    ) -> Result<Resources> {
        self.acquire(pack, None, cancel, progress)
    }
    pub fn install(
        &self,
        pack: Pack,
        archive: &Path,
        cancel: &AtomicBool,
        progress: impl Fn(Progress),
    ) -> Result<Resources> {
        self.acquire(pack, Some(archive), cancel, progress)
    }
    fn acquire(
        &self,
        pack: Pack,
        source: Option<&Path>,
        cancel: &AtomicBool,
        progress: impl Fn(Progress),
    ) -> Result<Resources> {
        cancelled(cancel)?;
        let mut state = self.lock()?;
        let resources = state.inspect(&self.root, cancel)?;
        if resources.base.status == Status::PendingRemoval {
            return Err(Error::PendingRemoval);
        }
        if pack == Pack::Korean && !resources.base.ready() {
            return Err(Error::Required(Pack::Base));
        }
        install::run(&self.root, pack, source, cancel, progress)?;
        state.clear();
        let result = state.inspect(&self.root, &NEVER)?;
        result
            .get(pack)
            .ready()
            .then_some(result)
            .ok_or(Error::Integrity)
    }

    /// Call only after explicit confirmation. A loaded base DLL requires
    /// next-process cleanup. The optional reader has no runtime of its own.
    pub fn remove(&self, pack: Pack) -> Result<Resources> {
        let mut state = self.lock()?;
        if !files::root_ok(&self.root)? {
            return state.inspect(&self.root, &NEVER);
        }
        if files::pending(&self.root)? && pack == Pack::Korean {
            return Err(Error::PendingRemoval);
        }
        for p in [Pack::Korean, Pack::Base] {
            if pack == Pack::Base || p == pack {
                files::owned(&self.root.join(p.version()), p.manifest())?;
            }
        }
        state.clear();
        match pack {
            Pack::Korean => files::erase(&self.root.join(pack.version()), pack.manifest())?,
            Pack::Base => {
                files::mark(&self.root)?;
                if !self.loaded() {
                    files::cleanup(&self.root)?;
                }
            }
        }
        state.inspect(&self.root, &NEVER)
    }

    /// If a request is active, its worker retires both readers, the detector
    /// and the in-memory verification cache on return.
    pub fn release(&self) {
        self.state.retire(Pack::Base)
    }

    /// Straight RGBA. Transparent pixels are composited over white before
    /// either model sees the image. Never translates or copies the result.
    pub fn recognize(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
        strategy: Strategy,
        cancel: &AtomicBool,
    ) -> Result<String> {
        cancelled(cancel)?;
        validate(width, height, rgba)?;
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            let mut state = self.lock()?;
            let info = state.inspect(&self.root, cancel)?;
            if info.base.status == Status::PendingRemoval {
                return Err(Error::PendingRemoval);
            }
            if let Some(missing) = info.required(strategy) {
                return Err(Error::Required(missing));
            }
            let image = white_background(width, height, rgba, cancel)?;
            if state.engine.is_none() {
                state.engine = Some(inference::Engine::new(&self.root, cancel)?);
            }
            let result = state
                .engine
                .as_mut()
                .ok_or(Error::Runtime)?
                .recognize(image, strategy, cancel);
            cancelled(cancel)?;
            result
        }
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        {
            let _ = strategy;
            Err(Error::Unsupported)
        }
    }

    /// May be requested during a progress callback. The current operation
    /// keeps its frozen strategy until it completes.
    pub fn release_korean(&self) {
        self.state.retire(Pack::Korean)
    }
}

fn validate(width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    if pixels == 0 || pixels * 4 != rgba.len() as u64 {
        return Err(Error::InvalidImage);
    }
    Ok(())
}
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn white_background(
    width: u32,
    height: u32,
    rgba: &[u8],
    cancel: &AtomicBool,
) -> Result<image::RgbImage> {
    let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
    for part in rgba.chunks(65536) {
        cancelled(cancel)?;
        for &[r, g, b, a] in part.as_chunks::<4>().0 {
            if a == 255 {
                rgb.extend_from_slice(&[r, g, b]);
                continue;
            }
            let blend = |v: u8| 255 - (((255 - u16::from(v)) * u16::from(a) + 127) / 255) as u8;
            rgb.extend_from_slice(&[blend(r), blend(g), blend(b)]);
        }
    }
    image::RgbImage::from_raw(width, height, rgb).ok_or(Error::InvalidImage)
}

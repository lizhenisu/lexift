//! Capture the clipboard version on the originating input turn. Publication
//! runs off the UI thread and checks the owning session again at commit time.
use super::Profile;
use lexift_capture::{Image, preferences::Preferences};
use lexift_picture::{ImageFormat, SaveTarget};
use std::sync::atomic::{AtomicBool, Ordering};

mod automatic;
pub(super) use automatic::Automatic;
#[cfg(feature = "native-tests")]
pub(super) mod scroll_proof;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum Error {
    Stale,
    Clipboard,
    File,
    Directory,
    #[cfg(not(feature = "native-tests"))]
    Pixels,
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub(super) struct Target {
    pub(super) prefs: Preferences,
    automatic: automatic::Access,
    #[cfg(not(feature = "native-tests"))]
    version: Option<u32>,
    #[cfg(feature = "native-tests")]
    evidence: Option<std::path::PathBuf>,
    #[cfg(feature = "native-tests")]
    kind: &'static str,
}

fn file_name(settings: &Preferences) -> String {
    let t = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    settings.prefix.filename(&format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    ))
}

impl Target {
    pub(super) fn scroll(profile: &Profile, automatic: &Automatic, version: Option<u32>) -> Self {
        Self {
            #[cfg(feature = "native-tests")]
            kind: "scroll",
            ..Self::with_version(profile, automatic, version)
        }
    }
    pub(super) fn still(profile: &Profile, automatic: &Automatic) -> Self {
        #[cfg(not(feature = "native-tests"))]
        let version = lexift_platform::clipboard::version();
        #[cfg(feature = "native-tests")]
        let version = None;
        Self::with_version(profile, automatic, version)
    }
    /// The original input callback owns this stamp. In particular, an
    /// unavailable version must remain unavailable across a dispatcher wait.
    pub(super) fn with_version(
        profile: &Profile,
        automatic: &Automatic,
        version: Option<u32>,
    ) -> Self {
        #[cfg(feature = "native-tests")]
        let _ = version;
        Self {
            prefs: profile.capture.clone(),
            automatic: automatic.access(),
            #[cfg(not(feature = "native-tests"))]
            version: version.filter(|&n| n != 0),
            #[cfg(feature = "native-tests")]
            evidence: profile.evidence.clone(),
            #[cfg(feature = "native-tests")]
            kind: "capture",
        }
    }
    #[cfg(feature = "native-tests")]
    fn proof(&self) -> Result<&std::path::Path> {
        let path = self.evidence.as_deref().ok_or(Error::Stale)?;
        let meta = path.symlink_metadata().map_err(|_| Error::Stale)?;
        if !meta.is_dir() || meta.is_symlink() {
            return Err(Error::Stale);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(Error::Stale);
            }
        }
        Ok(path)
    }
    pub(super) fn copy_text(&self, text: &str, live: impl Fn() -> bool) -> Result<()> {
        if !live() {
            return Err(Error::Stale);
        }
        #[cfg(not(feature = "native-tests"))]
        {
            lexift_platform::clipboard::write_text_if_checked(
                self.version.ok_or(Error::Clipboard)?,
                text,
                live,
            )
            .map(|_| ())
            .map_err(|_| Error::Clipboard)
        }
        #[cfg(feature = "native-tests")]
        {
            use sha2::{Digest, Sha256};
            let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
            let root = self.proof()?;
            let temp = root.join(format!("{}-text.tmp", self.kind));
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .and_then(|mut file| {
                    use std::io::Write;
                    file.write_all(digest.as_bytes())
                })
                .map_err(|_| Error::Clipboard)?;
            if !live() {
                let _ = std::fs::remove_file(&temp);
                return Err(Error::Stale);
            }
            std::fs::rename(temp, root.join(format!("{}-text.sha256", self.kind)))
                .map_err(|_| Error::Clipboard)
        }
    }
    pub(super) fn copy_image(
        &self,
        image: &Image,
        cancel: &AtomicBool,
        live: impl Fn() -> bool,
    ) -> Result<()> {
        if !live() || cancel.load(Ordering::Acquire) {
            return Err(Error::Stale);
        }
        #[cfg(not(feature = "native-tests"))]
        {
            let png = image.png().map_err(|_| Error::Pixels)?;
            lexift_platform::clipboard::write_image_if_checked(
                self.version.ok_or(Error::Clipboard)?,
                image.width(),
                image.height(),
                &image.pixels,
                &png,
                || live() && !cancel.load(Ordering::Acquire),
            )
            .map(|_| ())
            .map_err(|_| Error::Clipboard)
        }
        #[cfg(feature = "native-tests")]
        {
            let root = self.proof()?;
            let path = root.join(format!("{}-copy.png", self.kind));
            let commit = SaveTarget::confirmed(path, ImageFormat::Png, cancel)
                .map_err(|_| Error::File)?
                .prepare(image, cancel)
                .map_err(|_| Error::File)?;
            if self.kind == "scroll" {
                scroll_proof::hold(root, scroll_proof::Stage::Copy, cancel, &live)?;
            }
            if !live() {
                return Err(Error::Stale);
            }
            commit.publish(cancel).map(|_| ()).map_err(|_| Error::File)
        }
    }
    pub(super) fn quick(
        &self,
        image: &Image,
        cancel: &AtomicBool,
        live: impl Fn() -> bool,
    ) -> Result<()> {
        self.quick_named(file_name(&self.prefs), image, cancel, live)
    }
    fn quick_named(
        &self,
        name: String,
        image: &Image,
        cancel: &AtomicBool,
        live: impl Fn() -> bool,
    ) -> Result<()> {
        if !live() || cancel.load(Ordering::Acquire) {
            return Err(Error::Stale);
        }
        let folder = self.prefs.directory.as_deref().ok_or(Error::Directory)?;
        #[cfg(feature = "native-tests")]
        {
            let root = self.proof()?;
            let child = ["exports", "exports 2"]
                .into_iter()
                .find(|name| folder == root.join(name))
                .ok_or(Error::Directory)?;
            let meta = folder.symlink_metadata().map_err(|_| Error::Directory)?;
            if !meta.is_dir()
                || meta.is_symlink()
                || folder.canonicalize().map_err(|_| Error::Directory)?
                    != root
                        .canonicalize()
                        .map_err(|_| Error::Directory)?
                        .join(child)
            {
                return Err(Error::Directory);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(Error::Directory);
                }
            }
        }
        Self::publish_unique(folder, name, image, cancel, live)
    }
    pub(super) fn batch_stem() -> String {
        let filename = file_name(&Preferences::default());
        filename.strip_suffix(".png").unwrap_or("Lexift").to_owned()
    }
    /// Only pass a validated destination and a generated local file name.
    pub(super) fn publish_unique(
        folder: &std::path::Path,
        filename: String,
        image: &Image,
        cancel: &AtomicBool,
        live: impl Fn() -> bool,
    ) -> Result<()> {
        if std::path::Path::new(&filename).file_name() != Some(std::ffi::OsStr::new(&filename)) {
            return Err(Error::File);
        }
        let stem = filename.strip_suffix(".png").ok_or(Error::File)?;
        for i in 1..=100 {
            let name = if i == 1 {
                filename.clone()
            } else {
                format!("{stem}-{i}.png")
            };
            if !live() || cancel.load(Ordering::Acquire) {
                return Err(Error::Stale);
            }
            let target = match SaveTarget::new_file(folder.join(name), ImageFormat::Png) {
                Ok(target) => target,
                Err(lexift_picture::Error::Conflict) => continue,
                Err(_) => return Err(Error::File),
            };
            let staged = target.prepare(image, cancel).map_err(|_| Error::File)?;
            if !live() {
                return Err(Error::Stale);
            }
            match staged.publish(cancel) {
                Ok(_) => return Ok(()),
                Err(lexift_picture::Error::Conflict) => continue,
                Err(_) => return Err(Error::File),
            }
        }
        Err(Error::File)
    }
}

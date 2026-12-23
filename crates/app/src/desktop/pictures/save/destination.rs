//! Resolve only local explicit save destinations. The proof build uses
//! independent, profile-bound metadata and never queries the OS clipboard.
use super::*;
use lexift_capture::paths;
use lexift_platform::clipboard::{self, Paste};
use std::{fs, path::Path};

#[derive(Clone, Default)]
pub(in crate::desktop) struct Scope {
    #[cfg(feature = "native-tests")]
    pub root: Option<PathBuf>,
}

pub(super) fn display(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    let drive = path.strip_prefix(r"\\?\").unwrap_or(path);
    paths::local_directory(drive).then(|| drive.into())
}
impl Scope {
    pub fn new(_profile: &Profile) -> Self {
        Self {
            #[cfg(feature = "native-tests")]
            root: _profile.evidence.clone(),
        }
    }

    pub fn validate(&self, path: &Path) -> Result<String, Error> {
        let value = display(path).ok_or(Error::InvalidSource)?;
        let local = Path::new(&value);
        #[cfg(feature = "native-tests")]
        {
            let root = self
                .root
                .as_ref()
                .and_then(|r| display(r))
                .ok_or(Error::InvalidSource)?;
            let root = Path::new(&root);
            if local != root && local != root.join("exports") && local != root.join("exports 2") {
                return Err(Error::InvalidSource);
            }
        }
        if clipboard::local_output_directory(local) {
            Ok(value)
        } else {
            Err(Error::InvalidSource)
        }
    }
    pub fn verify(&self, path: &Path) -> Result<(), Error> {
        self.validate(path.parent().ok_or(Error::InvalidName)?)?;
        let info = fs::symlink_metadata(path);
        match info {
            Ok(meta) if meta.file_type().is_file() && !link(&meta) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(Error::Write),
        }
    }
    #[cfg(feature = "native-tests")]
    pub(in crate::desktop::pictures) fn marker(&self, name: &str) -> Result<String, Error> {
        let root = self.root.as_ref().ok_or(Error::InvalidSource)?;
        self.validate(root)?;
        let path = root.join(name);
        let meta = fs::symlink_metadata(&path).map_err(|_| Error::Read)?;
        if !meta.is_file() || link(&meta) || meta.len() > 96 {
            return Err(Error::Read);
        }
        fs::read_to_string(path)
            .map(|s| s.trim().to_owned())
            .map_err(|_| Error::Read)
    }

    #[cfg(feature = "native-tests")]
    pub(super) fn before_save_preview(&self, stop: &AtomicBool) -> Result<(), Error> {
        // The native harness pauses one rendered image to change focus or
        // cancel. Never leave a worker waiting if the controller disappears.
        if self.marker("save-focus-delay").ok().as_deref() != Some("hold")
            || self.marker("save-focus-release").ok().as_deref() == Some("resume")
        {
            return Ok(());
        }
        let root = self.root.as_ref().ok_or(Error::InvalidSource)?;
        let signal = |name: &str| {
            let file = root.join(name);
            self.verify(&file)?;
            fs::File::create_new(file)
                .map(drop)
                .map_err(|_| Error::Write)
        };
        signal("save-focus-ready")?;
        for _ in 0..400 {
            if stop.load(Ordering::Acquire) {
                signal("save-focus-cancelled")?;
                return Err(Error::Cancelled);
            }
            if self.marker("save-focus-release").ok().as_deref() == Some("resume") {
                signal("save-focus-released")?;
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        signal("save-focus-timeout")?;
        Err(Error::Busy)
    }

    #[cfg(feature = "native-tests")]
    pub(super) fn staged_fault(&self) -> Result<(), Error> {
        // Only the proof profile can request these paths. Exercise a failed
        // publication and a user cancellation after encoding and syncing the
        // staging file. The worker still uses the real publication guard.
        match self.marker("save-fault").ok().as_deref() {
            Some("publish") => return Err(Error::Write),
            Some("hold") => std::thread::sleep(std::time::Duration::from_millis(1500)),
            _ => {}
        }
        Ok(())
    }

    pub async fn select(&self, cx: &mut AsyncApp) -> Result<Option<String>, Error> {
        let scope = self.clone();
        #[cfg(feature = "native-tests")]
        return cx
            .background_spawn(async move {
                let root = scope.root.as_ref().ok_or(Error::InvalidSource)?;
                let path = match scope.marker("save-picker")?.as_str() {
                    "cancel" => return Ok(None),
                    "first" => root.join("exports"),
                    "second" => root.join("exports 2"),
                    _ => return Err(Error::InvalidSource),
                };
                scope.validate(&path).map(Some)
            })
            .await;
        #[cfg(not(feature = "native-tests"))]
        {
            let paths = cx
                .update(|cx| {
                    cx.prompt_for_paths(PathPromptOptions {
                        directories: true,
                        files: false,
                        multiple: false,
                        prompt: Some(
                            cx.global::<Appearance>()
                                .language()
                                .text("选择保存位置", "Choose save location")
                                .into(),
                        ),
                    })
                })
                .await
                .map_err(|_| Error::Cancelled)?
                .map_err(|_| Error::Write)?;
            let Some(paths) = paths else { return Ok(None) };
            let [dir]: [PathBuf; 1] = paths.try_into().map_err(|_| Error::InvalidSource)?;
            cx.background_spawn(async move { scope.validate(&dir).map(Some) })
                .await
        }
    }
    #[cfg(feature = "native-tests")]
    fn payload(&self, _stamp: Option<u32>) -> Option<Paste> {
        let root = self.root.as_ref()?;
        let path = |name: &str| root.join("exports").join(name).to_str().map(str::to_owned);
        match self.marker("save-paste").ok()?.as_str() {
            "file" => Some(Paste::File(path("文件 A.JPEG")?)),
            "quoted" => Some(Paste::Text(format!("\"{}\"", path("引号 图.png")?))),
            "url" => Some(Paste::Text(format!(
                "file:///{}",
                path("网页 图.jpg")?.replace('\\', "/").replace(' ', "%20")
            ))),
            "plain" => Some(Paste::Text("光".into())),
            "missing" => Some(Paste::File(
                root.join("no-such-folder")
                    .join("absent.jpg")
                    .to_str()?
                    .to_owned(),
            )),
            "multiple" => Some(Paste::Text(format!("{0}\r\n{0}", path("two.png")?))),
            "network" => Some(Paste::File(r"\\host\share\unreachable.png".into())),
            "slash" => Some(Paste::Text("file:///C:/folder%2Ffile.png".into())),
            "invalid" => Some(Paste::Text("1:/wrong.jpg".into())),
            _ => None,
        }
    }
    #[cfg(not(feature = "native-tests"))]
    fn payload(&self, stamp: Option<u32>) -> Option<Paste> {
        let expected = stamp?;
        let data = clipboard::destination_paste(expected).ok().flatten()?;
        clipboard::version_matches(expected, clipboard::version()).then_some(data)
    }
    pub fn paste(&self, stamp: Option<u32>, png_only: bool) -> ui::SaveReply {
        let Some(value) = self.payload(stamp) else {
            return ui::SaveReply::Unreadable;
        };
        let file = match value {
            Paste::Text(text) if !paths::looks_like_destination(&text) => {
                return ui::SaveReply::Text(text);
            }
            Paste::Text(path) | Paste::File(path) => path,
        };
        let Some(candidate) = paths::pasted_destination(&file) else {
            return ui::SaveReply::Unreadable;
        };
        let mut formats = lexift_picture::ImageSaveOptions::png_and_jpeg(String::new());
        if png_only {
            formats.formats.retain(|f| *f == ImageFormat::Png)
        }
        let Some((name, format)) = formats.pasted_file_name(&candidate.file_name) else {
            return ui::SaveReply::Failed(Error::InvalidName);
        };
        let dir = Path::new(&candidate.directory);
        if self.validate(dir).is_err() || self.verify(&dir.join(&candidate.file_name)).is_err() {
            return ui::SaveReply::UnknownDirectory;
        }
        ui::SaveReply::Destination {
            directory: candidate.directory,
            name,
            format,
        }
    }
}

fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

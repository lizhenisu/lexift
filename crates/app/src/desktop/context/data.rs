//! Content never crosses the command bus. All text counting and decoding
//! happen off the UI thread. Keep straight alpha until making a GPUI sprite.
use super::*;
use lexift_platform::{
    clipboard::{self, Snapshot},
    selection::{self, SelectionTarget},
};
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "native-tests")]
mod fixtures;

#[derive(Clone)]
pub(in crate::desktop) enum Backend {
    Native {
        target: Option<SelectionTarget>,
        version: Option<u32>,
    },
    #[cfg(feature = "native-tests")]
    Test {
        directory: std::path::PathBuf,
        target: Option<SelectionTarget>,
        live: bool,
        attempted: Arc<std::sync::atomic::AtomicBool>,
    },
}

#[derive(Clone, Copy)]
pub(super) enum Read {
    Selection,
    Clipboard,
}

#[derive(Clone)]
pub(super) enum Content {
    Text(Arc<str>),
    Image(clipboard::Image),
    Request,
}

#[derive(Clone)]
pub(super) struct Item {
    pub meta: SourceInfo,
    pub content: Content,
}

impl Item {
    pub(super) fn selection(text: String, revision: u64) -> Self {
        Self {
            meta: SourceInfo::Selection {
                revision,
                characters: lexift_tools::characters(&text),
            },
            content: Content::Text(text.into()),
        }
    }

    pub(super) fn request(revision: u64) -> Self {
        Self {
            meta: SourceInfo::Request(revision),
            content: Content::Request,
        }
    }

    fn from_clipboard(snapshot: Snapshot, version: u32) -> Self {
        match snapshot {
            Snapshot::Image(image) => Self {
                meta: SourceInfo::ClipboardImage {
                    version,
                    width: image.width,
                    height: image.height,
                },
                content: Content::Image(image),
            },
            Snapshot::Text(text) => Self {
                meta: SourceInfo::ClipboardText {
                    version,
                    characters: lexift_tools::characters(&text),
                },
                content: Content::Text(text.into()),
            },
        }
    }

    pub(super) fn source(&self) -> Source {
        self.meta.source()
    }

    pub(super) fn preview(self) -> Result<Preview, Msg> {
        match self.content {
            Content::Text(text) => {
                let mut iter = text.chars();
                let excerpt = iter.by_ref().take(1024).collect::<String>();
                Ok(Preview::Text {
                    text: excerpt.into(),
                    clipped: iter.next().is_some(),
                })
            }
            Content::Image(image) => {
                let raw = image.rgba().map_err(clipboard_error)?;
                let mut bitmap = image::RgbaImage::from_raw(image.width, image.height, raw)
                    .ok_or(Msg::PreviewFailed)?;
                if bitmap.width() > 980 || bitmap.height() > 300 {
                    let adjusted = image::DynamicImage::ImageRgba8(bitmap).thumbnail(980, 300);
                    bitmap = adjusted.into_rgba8();
                }
                for pixel in bitmap.pixels_mut() {
                    pixel.0.swap(0, 2);
                }
                Ok(Preview::Image(Arc::new(RenderImage::new([
                    image::Frame::new(bitmap),
                ]))))
            }
            Content::Request => Err(Msg::SelectAgain),
        }
    }
}

pub(super) fn clipboard_error(error: clipboard::Error) -> Msg {
    match error {
        clipboard::Error::Busy => Msg::ClipboardBusy,
        clipboard::Error::Changed => Msg::SourceChanged,
        clipboard::Error::TooLarge => Msg::ImageTooLarge,
        clipboard::Error::RestoreFailed => Msg::ClipboardRestoreFailed,
        _ => Msg::PreviewFailed,
    }
}

fn selection_item(target: SelectionTarget, revision: u64) -> Option<Item> {
    match target.read() {
        Ok(Some(text)) if !text.trim().is_empty() => Some(Item::selection(text, revision)),
        Ok(_)
        | Err(
            selection::Error::Unavailable
            | selection::Error::Timeout
            | selection::Error::Unsupported,
        ) => Some(Item::request(revision)),
        Err(_) => None,
    }
}

impl Backend {
    pub(super) fn new(invocation: Invocation, profile: &Profile, standalone: bool) -> Option<Self> {
        if standalone {
            return None;
        }
        let target = invocation.selection();
        #[cfg(feature = "native-tests")]
        if let Some(path) = &profile.evidence {
            return Some(Self::Test {
                directory: path.clone(),
                target,
                live: profile.live_clipboard,
                attempted: Default::default(),
            });
        }
        let _ = profile;
        Some(Self::Native {
            target,
            version: clipboard::version(),
        })
    }

    pub(super) fn read(self, lane: Read, revision: u64) -> Result<Option<Item>, Msg> {
        match self {
            Self::Native { target, version } => match lane {
                Read::Selection => Ok(target.and_then(|target| selection_item(target, revision))),
                Read::Clipboard => {
                    let Some(v) = version else {
                        return Ok(None);
                    };
                    let snapshot = match clipboard::snapshot(v) {
                        Ok(Some(snapshot)) => snapshot,
                        Ok(None)
                        | Err(clipboard::Error::Sensitive | clipboard::Error::Unsupported) => {
                            return Ok(None);
                        }
                        Err(clipboard::Error::Busy) => return Err(Msg::ClipboardBusy),
                        Err(clipboard::Error::TooLarge) => return Err(Msg::ClipboardTooLarge),
                        Err(clipboard::Error::Changed) => return Err(Msg::SourceChanged),
                        Err(_) => return Err(Msg::ClipboardUnavailable),
                    };
                    if clipboard::version() != Some(v) {
                        return Err(Msg::SourceChanged);
                    }
                    Ok(Some(Item::from_clipboard(snapshot, v)))
                }
            },
            #[cfg(feature = "native-tests")]
            Self::Test {
                directory,
                target,
                live: false,
                ..
            } => Ok(fixtures::read(&directory, target, lane, revision)),
            #[cfg(feature = "native-tests")]
            Self::Test { live: true, .. } => Ok(None),
        }
    }

    pub(super) fn preview(&self, item: Item) -> Result<Preview, Msg> {
        let source = item.source();
        self.check_version(source)?;
        let result = item.preview()?;
        #[cfg(feature = "native-tests")]
        if let Self::Test {
            directory,
            live: false,
            ..
        } = self
        {
            fixtures::finish_preview(directory, &result)?;
        }
        self.check_version(source)?;
        Ok(result)
    }

    pub(super) fn check_version(&self, source: Source) -> Result<(), Msg> {
        if let Source::ClipboardText(v) | Source::ClipboardImage(v) = source {
            let current = match self {
                Self::Native { .. } => clipboard::version(),
                #[cfg(feature = "native-tests")]
                Self::Test { .. } => Some(if v == fixtures::OLD_VERSION {
                    fixtures::NEW_VERSION
                } else {
                    v
                }),
            };
            if current != Some(v) {
                return Err(Msg::SourceChanged);
            }
        }
        Ok(())
    }

    pub(super) fn copy(&self, id: CommandId, item: Item, front: Foreground) -> Result<(), Msg> {
        let source = item.source();
        let Content::Text(raw) = &item.content else {
            return Err(Msg::CopyFailed);
        };
        let output = lexift_tools::transform(id, source, raw).map_err(|error| match error {
            lexift_tools::TextError::EmptyResult => Msg::TrimEmpty,
            _ => Msg::CopyFailed,
        })?;
        self.check_version(source)?;
        if Foreground::capture() != Some(front) {
            return Err(Msg::SelectAgain);
        }
        match self {
            Self::Native { version, .. } => {
                let expected = version.ok_or(Msg::CopyFailed)?;
                clipboard::write_text_if_active(expected, output, front)
                    .map(|_| ())
                    .map_err(|error| match error {
                        clipboard::Error::Changed => Msg::SourceChanged,
                        clipboard::Error::Busy => Msg::ClipboardBusy,
                        clipboard::Error::RestoreFailed => Msg::ClipboardRestoreFailed,
                        _ => Msg::CopyFailed,
                    })
            }
            #[cfg(feature = "native-tests")]
            Self::Test {
                directory,
                attempted,
                live: false,
                ..
            } => fixtures::write(directory, attempted, id, source, raw, output),
            #[cfg(feature = "native-tests")]
            Self::Test { live: true, .. } => Err(Msg::CopyFailed),
        }
    }

    pub(super) fn refresh(&mut self) -> Option<Item> {
        match self {
            Self::Native { version, .. } => {
                *version = clipboard::version();
                let v = (*version)?;
                Some(Item::from_clipboard(clipboard::snapshot(v).ok()??, v))
            }
            #[cfg(feature = "native-tests")]
            Self::Test { .. } => Some(Item::from_clipboard(
                Snapshot::Text("CLIP-NEW-123456".into()),
                fixtures::NEW_VERSION,
            )),
        }
    }
}

// Calls into other processes can outlive cancellation. Count those jobs
// until the OS operation actually returns, including across rapid reopen.
pub(in crate::desktop) struct Permit(&'static AtomicUsize);

impl Permit {
    pub(in crate::desktop) fn acquire(slot: &'static AtomicUsize, capacity: usize) -> Option<Self> {
        slot.try_update(Ordering::AcqRel, Ordering::Relaxed, |n| {
            (n < capacity).then_some(n + 1)
        })
        .ok()?;
        Some(Self(slot))
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::{AtomicUsize, Content, Item, Msg, Ordering, Permit, Preview, Source, SourceInfo};

    #[test]
    fn outstanding_system_reads_remain_bounded_when_the_window_reopens() {
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        let a = Permit::acquire(&ACTIVE, 2).unwrap();
        let b = Permit::acquire(&ACTIVE, 2).unwrap();
        assert!(Permit::acquire(&ACTIVE, 2).is_none());
        drop(a);
        assert!(Permit::acquire(&ACTIVE, 2).is_some());
        drop(b);
        assert_eq!(ACTIVE.load(Ordering::Acquire), 0);
    }

    #[test]
    fn previews_are_limited_by_characters_without_altering_the_complete_input() {
        let raw = "文𠀀".repeat(1000);
        let item = Item::selection(raw.clone(), 31);
        let SourceInfo::Selection { characters, .. } = item.meta else {
            panic!()
        };
        assert_eq!(characters, 2000);
        let Preview::Text { text, clipped } = item.clone().preview().unwrap() else {
            panic!()
        };
        assert_eq!(text.chars().count(), 1024);
        assert!(clipped);
        let Content::Text(full) = item.content else {
            panic!()
        };
        assert_eq!(&*full, raw);
    }

    #[test]
    fn an_explicit_request_has_no_payload_and_cannot_be_previewed() {
        let request = Item::request(9);
        assert_eq!(request.source(), Source::SelectionRequest(9));
        assert!(matches!(request.preview(), Err(Msg::SelectAgain)));
    }
}

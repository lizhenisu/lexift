//! First successful display of an imported clipboard image is a published
//! pin. Merely choosing a file or attempting to mount a window is not.
use super::*;
use lexift_platform::clipboard;

/// Only active operations conflict. Browsing history, a passive pin and
/// ordinary desktop drawing can all coexist with a newly imported image.
struct ImportActivity {
    capture: bool,
    editor: bool,
    picture_output: bool,
    history_output: bool,
    desktop_output: bool,
    recognition: bool,
}

impl ImportActivity {
    fn permit(self) -> Result<(), Error> {
        if self.capture
            || self.editor
            || self.picture_output
            || self.history_output
            || self.desktop_output
            || self.recognition
        {
            Err(Error::Busy)
        } else {
            Ok(())
        }
    }
}

pub(super) fn imported_window(clipboard_pin: bool, origin: Origin) -> bool {
    clipboard_pin || origin == Origin::File
}

#[derive(Debug)]
struct NoClipboardImage;

impl std::fmt::Display for NoClipboardImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("No image in the clipboard")
    }
}
impl std::error::Error for NoClipboardImage {}

pub(in crate::desktop) fn import_failure(error: &anyhow::Error) -> Msg {
    if error.is::<NoClipboardImage>() {
        return Msg::ClipboardNoImage;
    }
    if let Some(cause) = error.downcast_ref::<clipboard::Error>() {
        return match cause {
            clipboard::Error::Busy => Msg::ClipboardBusy,
            clipboard::Error::Changed => Msg::SourceChanged,
            clipboard::Error::TooLarge => Msg::ClipboardTooLarge,
            clipboard::Error::Invalid | clipboard::Error::Unsupported => Msg::ImageOpenFailed,
            _ => Msg::ClipboardUnavailable,
        };
    }
    match error.downcast_ref::<Error>() {
        Some(Error::Busy) => Msg::ImageBusy,
        Some(Error::TooLarge | Error::OutOfMemory) => Msg::ImageTooLarge,
        Some(Error::Unsupported | Error::Corrupt | Error::Read | Error::InvalidSize) => {
            Msg::ImageOpenFailed
        }
        _ => Msg::ActionFailed,
    }
}

#[cfg(not(feature = "native-tests"))]
fn read_clipboard(version: u32) -> anyhow::Result<Document> {
    let source = clipboard::image_for_pin(version)?;
    clipboard_document(source, version, clipboard::version())
}

#[cfg(any(test, not(feature = "native-tests")))]
fn clipboard_document(
    source: Option<clipboard::PinImage>,
    version: u32,
    observed: Option<u32>,
) -> anyhow::Result<Document> {
    if !clipboard::version_matches(version, observed) {
        return Err(clipboard::Error::Changed.into());
    }
    let image = source.ok_or(NoClipboardImage)?;
    let bounds = Region::new(0, 0, image.width as i32, image.height as i32);
    let frame = Image::new(bounds, image.rgba).map_err(|_| Error::Corrupt)?;
    Ok(Document::from_image(frame, Origin::Clipboard)?)
}

#[cfg(feature = "native-tests")]
fn read_clipboard(scope: save::destination::Scope) -> anyhow::Result<Document> {
    if scope.marker("picture-fault").ok().as_deref() == Some("empty-clipboard") {
        return Err(NoClipboardImage.into());
    }
    let path = scope
        .root
        .as_ref()
        .ok_or(Error::InvalidSource)?
        .join("fixture.png");
    scope.verify(&path)?;
    let document = Document::open(&path, &AtomicBool::new(false))?;
    Ok(document.fork(Origin::Clipboard))
}

// An import has no transforms or marks. Preserve straight RGBA exactly,
// including the color channels of fully transparent pixels.
fn initial_asset(
    snapshot: Snapshot,
    cancel: &AtomicBool,
) -> Result<images::Prepared, images::Error> {
    let image = snapshot
        .frozen()
        .crop_cancellable(snapshot.visible(), cancel)
        .map_err(|_| {
            if cancel.load(Ordering::Acquire) {
                images::Error::Cancelled
            } else {
                images::Error::Invalid
            }
        })?;
    images::Prepared::new(Kind::Imported, snapshot, Arc::new(image), false, cancel)
}

impl Desktop {
    pub(super) fn permit_image_import(&self) -> Result<(), Error> {
        ImportActivity {
            capture: self.recording_busy() || self.scrolling.active() || self.studio.active(),
            editor: self.pictures.editing(),
            picture_output: self.pictures.publishing(),
            history_output: self.history.publishing_image(),
            desktop_output: self.annotation_publishing(),
            recognition: self.screen_ocr_active() || self.pictures.reading.latest.active(),
        }
        .permit()
    }

    pub(in crate::desktop) async fn launch_picture(
        &mut self,
        pin: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let result = if pin {
            self.pin_clipboard_image(cx).await
        } else {
            self.open_image(cx).await
        };
        if let Err(error) = result {
            return self.receipt(import_failure(&error), cx).await;
        }
        Ok(())
    }

    pub(in crate::desktop) async fn pin_clipboard_image(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.permit_image_import()?;
        #[cfg(not(feature = "native-tests"))]
        let source = clipboard::version().ok_or(clipboard::Error::Unavailable)?;
        #[cfg(feature = "native-tests")]
        let source = save::destination::Scope::new(&self.profile);
        let owner = self.import_owner(cx);
        let document = cx
            .background_spawn(async move { read_clipboard(source) })
            .await;
        if owner != self.import_owner(cx) {
            return Ok(());
        }
        self.permit_image_import()?;
        let document = document?;
        let origin = self.studio.images.origin().ok_or(Error::Limit)?;
        let snapshot = document.snapshot();
        if let Err(error) = self.show_picture(document, true, Some(origin), cx).await {
            if error.downcast_ref::<Error>() == Some(&Error::Cancelled) {
                return Ok(());
            }
            return Err(error);
        }
        let warning = if let Some(ticket) = self.studio.images.begin(origin) {
            let prepared = cx
                .background_spawn(async move { initial_asset(snapshot, &AtomicBool::new(false)) })
                .await;
            self.finish_image_history(ticket, prepared, cx)
        } else {
            Some(Msg::ImageHistoryFailed)
        };
        if let Some(message) = warning {
            let _ = self.receipt(message, cx).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, AtomicBool, Document, Error, Image, ImportActivity, Kind, Msg, NoClipboardImage,
        Origin, Region, clipboard, clipboard_document, images, import_failure, imported_window,
        initial_asset,
    };

    #[test]
    fn importing_requires_idle_publication_and_recognition_at_each_handoff() {
        for mask in 0..64 {
            let state = ImportActivity {
                capture: mask & 1 != 0,
                editor: mask & 2 != 0,
                picture_output: mask & 4 != 0,
                history_output: mask & 8 != 0,
                desktop_output: mask & 16 != 0,
                recognition: mask & 32 != 0,
            };
            let check = state.permit();
            if mask == 0 {
                assert_eq!(check, Ok(()));
            } else {
                assert_eq!(check, Err(Error::Busy));
                assert_eq!(import_failure(&check.unwrap_err().into()), Msg::ImageBusy);
            }
        }
    }

    #[test]
    fn first_frame_revalidation_is_limited_to_new_file_and_clipboard_imports() {
        assert!(imported_window(false, Origin::File));
        // The clipboard source is rebound to a pin before its first frame.
        assert!(imported_window(true, Origin::Pin));
        for origin in [
            Origin::History,
            Origin::Screenshot,
            Origin::LongCapture,
            Origin::Pin,
            Origin::LiveFrame,
        ] {
            assert!(!imported_window(false, origin));
        }
    }

    #[test]
    fn empty_clipboard_is_distinct_from_a_failed_or_stale_read() {
        assert_eq!(
            import_failure(&NoClipboardImage.into()),
            Msg::ClipboardNoImage
        );
        for (cause, expected) in [
            (clipboard::Error::Busy, Msg::ClipboardBusy),
            (clipboard::Error::Changed, Msg::SourceChanged),
            (clipboard::Error::TooLarge, Msg::ClipboardTooLarge),
            (clipboard::Error::Invalid, Msg::ImageOpenFailed),
            (clipboard::Error::Unsupported, Msg::ImageOpenFailed),
            (clipboard::Error::Unavailable, Msg::ClipboardUnavailable),
            (clipboard::Error::Sensitive, Msg::ClipboardUnavailable),
        ] {
            assert_eq!(
                import_failure(&anyhow::Error::new(cause).context("read")),
                expected
            );
        }
        for (cause, expected) in [
            (Error::Busy, Msg::ImageBusy),
            (Error::TooLarge, Msg::ImageTooLarge),
            (Error::Corrupt, Msg::ImageOpenFailed),
            (Error::Read, Msg::ImageOpenFailed),
            (Error::Unsupported, Msg::ImageOpenFailed),
            (Error::Stale, Msg::ActionFailed),
        ] {
            assert_eq!(import_failure(&cause.into()), expected);
        }
    }

    #[test]
    fn clipboard_import_rechecks_identity_before_reporting_empty_or_showing_pixels() {
        let sample = || clipboard::PinImage {
            width: 1,
            height: 1,
            rgba: vec![11, 8, 14, 128],
        };
        for observed in [None, Some(0), Some(71), Some(73)] {
            for input in [None, Some(sample())] {
                let Err(error) = clipboard_document(input, 72, observed) else {
                    panic!("stale clipboard was accepted")
                };
                assert_eq!(import_failure(&error), Msg::SourceChanged);
            }
        }
        let Err(error) = clipboard_document(None, 72, Some(72)) else {
            panic!("empty clipboard was accepted")
        };
        assert_eq!(import_failure(&error), Msg::ClipboardNoImage);
        let mut bad = sample();
        bad.rgba.clear();
        let Err(error) = clipboard_document(Some(bad), 72, Some(72)) else {
            panic!("malformed pixels were accepted")
        };
        assert_eq!(import_failure(&error), Msg::ImageOpenFailed);
        let accepted = clipboard_document(Some(sample()), 72, Some(72)).unwrap();
        assert_eq!(accepted.origin(), Origin::Clipboard);
        assert_eq!(accepted.size(), [1, 1]);
    }

    #[test]
    fn displayed_clipboard_pin_preserves_unassociated_alpha_and_updates_its_own_row() {
        let pixels = vec![77, 140, 87, 0, 13, 15, 92, 7, 24, 31, 71, 255];
        let image = Image::new(Region::new(0, 0, 3, 1), pixels.clone()).unwrap();
        let mut document = Document::from_image(image, Origin::Clipboard).unwrap();
        let mut history = images::History::new();
        let origin = history.origin().unwrap();
        assert!(history.entries().is_empty());
        let snapshot = document.snapshot();
        assert!(matches!(
            initial_asset(snapshot.clone(), &AtomicBool::new(true)),
            Err(images::Error::Cancelled)
        ));
        let cancel = AtomicBool::new(false);
        let first = history.begin(origin).unwrap();
        let published = initial_asset(snapshot, &cancel).unwrap();
        assert_eq!(published.kind(), Kind::Imported);
        assert_eq!(published.output().pixels, pixels);
        assert_eq!(published.document().origin(), Origin::Clipboard);
        assert_eq!(published.reopen().unwrap().size(), [3, 1]);
        assert_eq!(
            history.complete(first, published),
            images::Admission::Accepted
        );
        let second = history.begin(origin).unwrap();
        assert!(document.rotate(lexift_picture::image_transform::Action::Right));
        let snapshot = document.snapshot();
        let edited = snapshot.render(&cancel).unwrap();
        let next =
            images::Prepared::new(Kind::Imported, snapshot, Arc::new(edited), false, &cancel)
                .unwrap();
        assert_eq!(history.complete(second, next), images::Admission::Accepted);
        assert_eq!(history.entries().len(), 1);
        assert!(history.get(first).is_none());
        assert_eq!(history.get(second).unwrap().asset().output().width(), 1);
    }
}

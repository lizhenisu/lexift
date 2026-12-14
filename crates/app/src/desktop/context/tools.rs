//! A save dialog owns its exact panel, never a global foreground HWND.
//! The panel drops this cancellation handle on every dismissal path.
use super::*;
use data::Content;
use lexift_platform::export::{self, SaveOwner};
use lexift_ui::Language;

pub(super) struct Save {
    owner: SaveOwner,
    chinese: bool,
}

pub(super) struct CancelOnDrop(pub export::Cancellation);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(super) fn count(item: Item) -> Result<Outcome, Msg> {
    let Content::Text(text) = item.content else {
        return Err(Msg::ActionFailed);
    };
    Ok(Outcome::Preview(Preview::Statistics(
        lexift_tools::statistics(&text),
    )))
}

fn failure(error: export::Error) -> Msg {
    match error {
        export::Error::InvalidExtension => Msg::PngOnly,
        export::Error::Conflict => Msg::SaveChanged,
        export::Error::Locked => Msg::SaveLocked,
        _ => Msg::SaveFailed,
    }
}

impl Save {
    pub(super) fn prepare(
        window: &Window,
        language: Language,
        #[cfg(feature = "native-tests")] test_id: Option<&str>,
    ) -> Result<Self, Msg> {
        let native = NativeWindow::from_window(window).map_err(|_| Msg::SaveFailed)?;
        let owner = SaveOwner::capture(&native).map_err(failure)?;
        #[cfg(feature = "native-tests")]
        let owner = if let Some(id) = test_id {
            owner.with_test_directory(id).map_err(failure)?
        } else {
            owner
        };
        Ok(Self {
            owner,
            chinese: language == Language::SimplifiedChinese,
        })
    }

    pub(super) fn cancellation(&self) -> CancelOnDrop {
        CancelOnDrop(self.owner.cancellation())
    }

    pub(super) fn run(self, backend: &Backend, item: Item) -> Result<Outcome, Msg> {
        let source = item.source();
        let Content::Image(image) = item.content else {
            return Err(Msg::SaveFailed);
        };
        backend.check_version(source)?;
        let cancel = self.owner.cancellation();
        let destination = match self.owner.choose_png(self.chinese) {
            Ok(Some(destination)) => destination,
            Ok(None) | Err(export::Error::Cancelled | export::Error::Stale) => {
                return Ok(Outcome::Cancelled);
            }
            Err(problem) => return Err(failure(problem)),
        };
        // Once a destination is chosen, finish exporting the original frozen
        // image. A new clipboard version must neither replace it nor be erased.
        if cancel.is_cancelled() {
            return Ok(Outcome::Cancelled);
        }
        let rgba = image.rgba().map_err(data::clipboard_error)?;
        if cancel.is_cancelled() {
            return Ok(Outcome::Cancelled);
        }
        let png = lexift_tools::png_rgba(image.width, image.height, &rgba)
            .map_err(|_| Msg::SaveFailed)?;
        drop(rgba);
        if cancel.is_cancelled() {
            return Ok(Outcome::Cancelled);
        }
        match destination.write(&png) {
            Ok(()) => Ok(Outcome::Committed),
            Err(export::Error::Cancelled | export::Error::Stale) => Ok(Outcome::Cancelled),
            Err(problem) => Err(failure(problem)),
        }
    }
}

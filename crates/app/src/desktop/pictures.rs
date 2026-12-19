//! Orchestrates image windows, pins and publication on the desktop thread.
//! Queued messages carry IDs and input guards. Pixel buffers stay with their owners.
mod dimensions;
mod display;
mod live;
mod manager;
mod output;
mod pins;
mod recognition;
pub(in crate::desktop) mod save;
mod text;
#[cfg(feature = "native-tests")]
mod timing;
use super::*;
use gpui_kit::component::TitleBar;
use lexift_capture::{Image, Rect as Region};
use lexift_history::images::{self, Kind};
use lexift_picture::{
    Document, Error, Origin, PinAction, PinId, PinState, Pins, Placement, SaveTarget, Screen,
    Snapshot,
};
use lexift_picture_ui::{
    self as ui, Outcome, Output, OutputKind, PictureEditor, PictureEvent, PinMenuEvent,
};
use lexift_platform::{Monitor, NativeWindow, Rect, WindowRole};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
};
type Handle = WindowHandle<Root>;

/// Only the isolated test profile can inject a failure. An absent or
/// unverifiable marker always leaves the real operation untouched.
#[cfg(feature = "native-tests")]
pub(super) async fn inject_fault(
    scope: save::destination::Scope,
    stage: &'static str,
    cx: &mut AsyncApp,
) -> bool {
    cx.background_spawn(async move { scope.marker("picture-fault").ok().as_deref() == Some(stage) })
        .await
}

#[derive(Clone, Copy)]
struct Identity {
    origin: images::Origin,
    kind: Kind,
}
impl Identity {
    fn new(origin: images::Origin, source: Origin) -> Self {
        let kind = match source {
            Origin::Screenshot => Kind::Screenshot,
            Origin::LongCapture => Kind::LongImage,
            _ => Kind::Imported,
        };
        Self { origin, kind }
    }
}
#[derive(Clone, Copy)]
struct Entry {
    handle: Handle,
    source: Identity,
    pin: Option<PinId>,
}
struct Popup {
    id: u64,
    owner: u64,
    handle: Handle,
    foreground: Option<Foreground>,
}
#[derive(Default)]
pub(super) struct Hub {
    serial: u64,
    entries: BTreeMap<u64, Entry>,
    pins: Pins,
    live: Option<live::Active>,
    text: BTreeMap<u64, text::Entry>,
    last: Option<Identity>,
    menu: Option<Popup>,
    manager: Option<(u64, Handle)>,
    locator: Option<(Handle, Task<()>)>,
    saving: Option<save::Pending>,
    copying: output::Copies,
    reading: recognition::Reading,
    output: bool,
}
impl Hub {
    pub(super) fn window_count(&self) -> usize {
        self.entries.len()
    }
    pub(super) fn publishing(&self) -> bool {
        self.output
    }
    fn next(&mut self) -> anyhow::Result<u64> {
        self.serial = self.serial.checked_add(1).ok_or(Error::Limit)?;
        Ok(self.serial)
    }
    fn owner(&self, id: PinId) -> Option<Entry> {
        self.entries
            .values()
            .find(|item| item.pin == Some(id))
            .copied()
    }
    pub(super) fn has_pins(&self) -> bool {
        !self.pins.is_empty() || !self.text.is_empty()
    }
    pub(super) fn can_restore(&self) -> bool {
        self.pins.can_restore() && self.last.is_some()
    }
    pub(super) fn has_passthrough(&self) -> bool {
        self.pins
            .iter()
            .any(|(_, pin)| pin.state().policy.passthrough)
    }
    pub(super) fn passthrough_count(&self) -> usize {
        self.pins
            .iter()
            .filter(|(_, pin)| pin.state().policy.passthrough)
            .count()
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct CopyGuard {
    #[cfg(not(feature = "native-tests"))]
    foreground: Option<Foreground>,
    #[cfg(not(feature = "native-tests"))]
    version: Option<u32>,
}

#[derive(Clone, Copy)]
pub(super) enum Input {
    Menu(u64, lexift_capture::Point),
    Popup(u64, PinMenuEvent, CopyGuard),
    Output(u64, u64, CopyGuard),
    Copied(u64, u64),
    CancelOutput(u64, u64),
    Saved(u64, u64),
    Recognized(u64, u64),
    Changed(u64),
    Edit(u64, bool),
    Window(u64, PinAction),
    Close(u64),
    Freeze(u64),
    LiveSize(u64, [u32; 2]),
    Text(u64, text::Request),
    Manage(u64, ui::Manage),
}
impl Input {
    /// These callbacks can outlive the triggering menu or owner. An accepted
    /// result replaces the hint explicitly. A stale result must leave it alone.
    pub(super) fn preserves_tip(self) -> bool {
        matches!(
            self,
            Self::Popup(_, PinMenuEvent::Dismiss, _)
                | Self::Copied(..)
                | Self::Saved(..)
                | Self::Recognized(..)
                | Self::LiveSize(..)
        )
    }
}
impl Desktop {
    pub(super) fn pictures_busy(&self) -> bool {
        self.pictures.output
            || self.pictures.pins.editing().is_some()
            || self
                .pictures
                .entries
                .values()
                .any(|entry| entry.pin.is_none())
    }
    pub(super) fn pictures_closed(&mut self, cx: &mut AsyncApp) {
        self.pictures
            .text
            .retain(|_, entry| entry.handle.update(cx, |_, _, _| ()).is_ok());
        let gone: Vec<_> = self
            .pictures
            .entries
            .iter()
            .filter_map(|(&id, entry)| entry.handle.update(cx, |_, _, _| ()).is_err().then_some(id))
            .collect();
        for id in gone {
            self.remove_picture(id, cx);
        }
        if self
            .pictures
            .menu
            .as_ref()
            .is_some_and(|m| m.handle.update(cx, |_, _, _| ()).is_err())
        {
            self.pictures.menu = None;
        }
        self.refresh_manager(cx);
        if self
            .pictures
            .locator
            .as_ref()
            .is_some_and(|(handle, _)| handle.update(cx, |_, _, _| ()).is_err())
        {
            self.pictures.locator = None;
        }
    }
    fn remove_picture(&mut self, id: u64, cx: &mut AsyncApp) {
        if self
            .pictures
            .live
            .as_ref()
            .is_some_and(|live| live.id == id)
        {
            self.pictures.live = None;
        }
        self.pictures.reading.cancel(id, None);
        self.cancel_picture_copy(id, None, cx);
        self.cancel_picture_save(id, None, cx);
        if self.pictures.menu.as_ref().is_some_and(|m| m.owner == id) {
            self.dismiss_picture_menu(true, cx);
        }
        if let Some(entry) = self.pictures.entries.remove(&id) {
            if let Some(pin) = entry.pin
                && self.pictures.pins.close(pin)
            {
                self.pictures.last = Some(entry.source);
            }
            remove(entry.handle, cx);
            self.history_images_changed(cx);
        }
    }
    pub(super) async fn pictures_input(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        match input {
            Input::Close(id) => self.remove_picture(id, cx),
            Input::Freeze(id) => self.freeze_live_pin(id, cx).await?,
            Input::LiveSize(id, size) => self.live_size(id, size, cx)?,
            Input::Manage(token, command) => self.manage_action(token, command, cx).await?,
            Input::Text(id, command) => self.text_action(id, command, cx).await?,
            Input::Changed(id) => self.sync_pin(id, cx)?,
            Input::Edit(id, active) => self.edit_pin(id, active, cx)?,
            Input::Window(id, action) => {
                let notify = matches!(action, PinAction::Passthrough(true))
                    && self
                        .pictures
                        .entries
                        .get(&id)
                        .and_then(|entry| self.pictures.pins.get(entry.pin?))
                        .is_some_and(|pin| pin.state().interactive());
                self.pin_action(id, action, cx)?;
                if notify {
                    self.receipt(Msg::PinThroughEnabled, cx).await?;
                }
            }
            Input::Menu(id, anchor) => self.picture_menu(id, anchor, cx).await?,
            Input::Popup(id, event, guard) => {
                if let Some((owner, request)) = self.picture_choice(id, event, cx)? {
                    self.picture_output(owner, request, guard, cx).await?;
                }
            }
            Input::Output(id, request, guard) => {
                self.picture_output(id, request, guard, cx).await?
            }
            Input::Copied(id, request) => self.picture_copied(id, request, cx).await?,
            Input::CancelOutput(id, request) => {
                self.pictures.reading.cancel(id, Some(request));
                self.cancel_picture_copy(id, Some(request), cx);
                self.cancel_picture_save(id, Some(request), cx);
            }
            Input::Recognized(id, request) => self.recognition_ready(id, request, cx).await?,
            Input::Saved(id, request) => self.picture_saved(id, request, cx).await,
        }
        if !matches!(input, Input::Window(_, PinAction::Move { .. })) {
            self.refresh_manager(cx);
        }
        Ok(())
    }
    pub(super) async fn open_image(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if self.pictures_busy()
            || self.recording_busy()
            || self.scrolling.active()
            || self.studio.active()
        {
            return Err(Error::Busy.into());
        }
        #[cfg(feature = "native-tests")]
        let path = self
            .profile
            .evidence
            .as_ref()
            .ok_or(Error::InvalidSource)?
            .join("fixture.png");
        #[cfg(not(feature = "native-tests"))]
        let path = {
            surface::set_rendering(cx, true).await?;
            let paths = cx
                .update(|cx| {
                    cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: None,
                    })
                })
                .await??;
            let Some(path) = paths.and_then(|mut list| list.pop()) else {
                return Ok(());
            };
            path
        };
        let original = Foreground::capture();
        let doc = cx
            .background_spawn(async move { Document::open(&path, &AtomicBool::new(false)) })
            .await?;
        if original != Foreground::capture() {
            return Ok(());
        }
        match self.show_picture(doc, false, None, cx).await {
            Err(error) if error.downcast_ref::<Error>() == Some(&Error::Cancelled) => Ok(()),
            result => result,
        }
    }
    pub(super) async fn pin_clipboard_image(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if self.pictures_busy()
            || self.recording_busy()
            || self.scrolling.active()
            || self.studio.active()
        {
            return Err(Error::Busy.into());
        }
        #[cfg(not(feature = "native-tests"))]
        let version = lexift_platform::clipboard::version().ok_or(Error::InvalidSource)?;
        #[cfg(feature = "native-tests")]
        let path = self
            .profile
            .evidence
            .as_ref()
            .ok_or(Error::InvalidSource)?
            .join("fixture.png");
        let doc = cx
            .background_spawn(async move {
                #[cfg(feature = "native-tests")]
                {
                    Document::open(&path, &AtomicBool::new(false))
                        .map(|d| d.fork(Origin::Clipboard))
                }
                #[cfg(not(feature = "native-tests"))]
                {
                    use lexift_platform::clipboard;
                    let Some(image) =
                        clipboard::image_for_pin(version).map_err(|error| match error {
                            clipboard::Error::Changed => Error::Conflict,
                            clipboard::Error::Invalid => Error::Corrupt,
                            clipboard::Error::TooLarge => Error::TooLarge,
                            clipboard::Error::Busy => Error::Busy,
                            _ => Error::Read,
                        })?
                    else {
                        return Err(Error::Unsupported);
                    };
                    let bounds = Region::new(0, 0, image.width as i32, image.height as i32);
                    if clipboard::version() != Some(version) {
                        return Err(Error::Conflict);
                    }
                    Document::from_image(
                        Image::new(bounds, image.rgba).map_err(|_| Error::Corrupt)?,
                        Origin::Clipboard,
                    )
                }
            })
            .await?;
        self.show_picture(doc, true, None, cx).await
    }
    pub(super) async fn edit_history(
        &mut self,
        ticket: images::Ticket,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.open_picture_history(ticket, false, cx).await
    }
    pub(super) async fn pin_history(
        &mut self,
        ticket: images::Ticket,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.open_picture_history(ticket, true, cx).await
    }
    async fn open_picture_history(
        &mut self,
        ticket: images::Ticket,
        pin: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(entry) = self.studio.images.get(ticket) else {
            return Ok(());
        };
        let asset = entry.asset().clone();
        let source = Identity {
            origin: ticket.origin(),
            kind: asset.kind(),
        };
        let hidden = asset.hidden();
        let mut doc = asset.reopen()?;
        if pin {
            doc = doc.with_published_image(asset.output().clone(), hidden)?;
        }
        self.mount_picture(doc, pin, hidden, source, cx).await?;
        if pin
            && self.studio.images.get(ticket).is_some()
            && let Some(next) = self.studio.images.begin(ticket.origin())
        {
            self.studio.images.complete(next, asset);
            self.history_images_changed(cx);
        }
        Ok(())
    }
    pub(super) async fn show_picture(
        &mut self,
        document: Document,
        as_pin: bool,
        origin: Option<images::Origin>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let source = Identity::new(
            origin
                .or_else(|| self.studio.images.origin())
                .ok_or(Error::Limit)?,
            document.origin(),
        );
        self.mount_picture(document, as_pin, false, source, cx)
            .await
    }
}
fn remove(handle: Handle, cx: &mut AsyncApp) {
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}
fn view(handle: Handle, cx: &mut AsyncApp) -> Option<Entity<PictureEditor>> {
    handle
        .update(cx, |root, _, _| {
            root.view().clone().downcast::<PictureEditor>().ok()
        })
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::{CopyGuard, Input, OutputKind, PinMenuEvent, ui::PinCommand};

    #[test]
    fn background_picture_callbacks_never_dismiss_a_new_owners_receipt() {
        for callback in [
            Input::Popup(1, PinMenuEvent::Dismiss, CopyGuard::default()),
            Input::Copied(11, 7),
            Input::Saved(11, 8),
            Input::Recognized(11, 9),
            Input::LiveSize(11, [410, 230]),
        ] {
            assert!(callback.preserves_tip());
        }
        for action in [
            Input::Close(11),
            Input::CancelOutput(11, 7),
            Input::Edit(11, true),
            Input::Output(11, 8, CopyGuard::default()),
            Input::Popup(
                2,
                PinMenuEvent::Choose(PinCommand::Close),
                CopyGuard::default(),
            ),
            Input::Popup(
                3,
                PinMenuEvent::Choose(PinCommand::Output(OutputKind::Copy)),
                CopyGuard::default(),
            ),
        ] {
            assert!(!action.preserves_tip());
        }
    }
}

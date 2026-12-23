//! The desktop owns one clipboard service, one passive text window, and a
//! separate process-only image browser. Never route text or pixels as commands.
use super::*;
use lexift_history::{EventOrder, clipboard::EntryId, images::Ticket};
use lexift_history_native::{self as native, Service};
use lexift_history_ui::{
    self as ui, ClipboardEvent, ClipboardHistory, ClipboardStatus, Failure, ImageEvent,
    ImageHistory, ImageStatus, PreferenceEvent as HistoryPreference,
};
use lexift_platform::{Monitor, NativeWindow, WindowRole};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[cfg(feature = "native-tests")]
mod fixture;
mod image;
mod text;
mod worker;

type Handle = WindowHandle<Root>;

#[derive(Clone, Copy)]
pub(super) enum Input {
    Enable(AnyWindowHandle),
    Settings(AnyWindowHandle),
    Delete(AnyWindowHandle, EntryId, EventOrder),
    DiscardAtExit(AnyWindowHandle, u64),
    Images(AnyWindowHandle, image::Request),
    ImageFocus(AnyWindowHandle),
    Finished(Ticket, Result<bool, Failure>),
}

pub(super) struct Hub {
    dispatch: Dispatch,
    service: Option<Arc<Service>>,
    listener: Option<Task<()>>,
    shutdown: Option<Subscription>,
    discard_at_exit: Option<u64>,
    clipboard: Option<Handle>,
    images: Option<Handle>,
    images_previous: Option<Foreground>,
    images_raised: bool,
    return_to_ink: Option<(u64, Foreground)>,
    output: Option<image::Output>,
    #[cfg(feature = "native-tests")]
    seeded: bool,
    #[cfg(feature = "native-tests")]
    image_limit: Option<usize>,
}

impl Hub {
    pub(super) fn publishing_image(&self) -> bool {
        self.output.is_some()
    }

    pub(super) fn capture_window(&self) -> Option<studio::CaptureWindow> {
        Some((self.images?, self.images_previous))
    }

    pub(super) fn new(profile: &Profile, dispatch: Dispatch, cx: &mut App) -> Self {
        cx.set_global(ClipboardStatus {
            preferences: profile.clipboard,
            ..Default::default()
        });
        cx.set_global(ImageStatus::default());
        Self {
            dispatch,
            service: None,
            listener: None,
            shutdown: None,
            discard_at_exit: None,
            clipboard: None,
            images: None,
            images_previous: None,
            images_raised: false,
            return_to_ink: None,
            output: None,
            #[cfg(feature = "native-tests")]
            seeded: false,
            #[cfg(feature = "native-tests")]
            image_limit: None,
        }
    }
}

struct HistoryService(std::sync::Weak<Service>);
impl Global for HistoryService {}

pub(super) fn temporary_provider(cx: &App) -> std::sync::Weak<Service> {
    cx.try_global::<HistoryService>()
        .map(|s| s.0.clone())
        .unwrap_or_default()
}

fn options() -> WindowOptions {
    WindowOptions {
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}
fn owns(handle: Option<Handle>, candidate: AnyWindowHandle, cx: &AsyncApp) -> bool {
    handle.map(Into::into) == Some(candidate) && cx.update(|cx| cx.windows().contains(&candidate))
}
fn failure(error: native::Error) -> Failure {
    use native::Error::*;
    match error {
        Busy => Failure::Busy,
        Corrupt => Failure::Corrupt,
        Changed => Failure::Changed,
        Monitoring => Failure::Monitoring,
        ReadFailed(id) => Failure::ReadFailed(id),
        Storage => Failure::Storage,
        ClearFailed => Failure::ClearFailed,
        DeleteFailed => Failure::DeleteFailed,
        TooLarge => Failure::TooLarge,
        UnsupportedTarget => Failure::UnsupportedTarget,
        Clipboard => Failure::Clipboard,
        Paste => Failure::Paste,
        Invalid | Unavailable | Cancelled => Failure::Unavailable,
    }
}
fn queue(dispatch: &Dispatch, input: Input, window: &mut Window, cx: &mut App) {
    if dispatch.try_send(ActionRequest::History(input)).is_err() {
        let message = cx.global::<Appearance>().language().label(Msg::QueueFull);
        window.push_notification(feedback(NotificationType::Error, message), cx);
    }
}

impl Desktop {
    pub(super) fn history_closed(&mut self, cx: &mut AsyncApp) {
        if self
            .history
            .clipboard
            .is_some_and(|window| !owns(Some(window), window.into(), cx))
        {
            self.history.clipboard = None;
        }
        if self
            .history
            .images
            .is_some_and(|window| !owns(Some(window), window.into(), cx))
        {
            self.history.images = None;
            self.history.images_previous = None;
            self.history.return_to_ink = None;
            if std::mem::take(&mut self.history.images_raised) {
                self.restore_ink_order(cx);
            }
            self.cancel_history_output(cx);
            cx.update(|cx| cx.set_global(ImageStatus::default()));
        }
    }

    pub(super) async fn history_input(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        match input {
            Input::Enable(owner) if owns(self.history.clipboard, owner, cx) => {
                let mut next = self.profile.clipboard;
                if !next.enabled {
                    next.enabled = true;
                    self.update_clipboard(HistoryPreference::Save(next), cx)
                        .await;
                }
            }
            Input::Settings(owner) if owns(self.history.clipboard, owner, cx) => {
                self.open_settings(Some(Page::History), cx).await?;
            }
            Input::Delete(owner, key, confirmed) if owns(self.history.clipboard, owner, cx) => {
                self.history_delete(key, confirmed, cx).await;
            }
            Input::DiscardAtExit(owner, revision)
                if owns(self.settings, owner, cx)
                    && cx.update(|cx| {
                        cx.global::<ClipboardStatus>().snapshot.revision() == revision
                    }) =>
            {
                self.history.discard_at_exit = Some(revision);
                let result = self.command(None, QUIT, cx).await;
                self.history.discard_at_exit = None;
                result?;
            }
            Input::ImageFocus(owner) if owns(self.history.images, owner, cx) => {
                self.sync_image_layer(cx)?;
                self.recheck_capture_focus(cx);
            }
            Input::Images(owner, event) if owns(self.history.images, owner, cx) => {
                self.history_photo_action(event, cx).await?;
            }
            Input::Finished(ticket, result) => self.finish_history_output(ticket, result, cx),
            _ => {}
        }
        Ok(())
    }
}

//! Capture control keeps native media on the recorder thread. Only small
//! identities pass through Desktop. Both the event mailbox and decoder have
//! a fixed bound independent of the source frame rate.
mod controls;
mod live;
#[cfg(all(windows, feature = "pointer-proof"))]
pub(crate) use live::run_pointer_proof;
mod notices;
mod overlay;
mod pins;
mod placement;
mod preview;
#[cfg(all(windows, feature = "recording-images"))]
mod proof;
mod transition;
use super::*;
use lexift_annotation_ui::{
    AnnotationView, Canvas, Host, RecordingLayer, Toolbar as Tools, ToolbarEvent as ToolEvent,
    ViewEvent,
};
use lexift_capture::{Rect as Region, WindowToken};
use lexift_media::{Artifact, Edit, Error, Export, SaveDialog};
use lexift_media_ui as video;
use lexift_platform::{Monitor, NativeWindow, Rect, WindowRole};
use lexift_recorder::{Action, Control, Event, Identity, Notice, Phase, Prepare, Recorder, State};
use lexift_recorder_ui as bar;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

type Handle = WindowHandle<Root>;
type SendEvent = async_channel::Sender<Message>;

#[derive(Clone, Copy)]
pub(super) enum Input {
    Next(u64),
    Hotkey { session: u64, finish: bool },
    Lost(u64),
}
enum Message {
    Native(Notice),
    Toolbar(bar::ToolbarEvent),
    Preview(video::Event),
    PreviewTimeout(Handle),
    Tick(Identity),
    CancelDelay(u64),
    DelayRetired(Identity),
    FenceTimeout(Identity),
    Content(u64, bool),
    PlaneActivated,
    Saved(Identity, Result<(), Error>),
    Lost,
    Abort,
}
pub(super) struct Hub {
    scratch: PathBuf,
    serial: u64,
    current: Option<Session>,
}
impl Hub {
    pub(super) fn new(profile: &Profile, _: Dispatch, cx: &mut App) -> Self {
        bar::init(cx);
        video::init(cx);
        let scratch = profile
            .history_root
            .parent()
            .map(|p| p.join("Recording"))
            .unwrap_or_default();
        Self {
            scratch,
            serial: 0,
            current: None,
        }
    }
}
struct Session {
    state: State,
    monitor: Monitor,
    recorder: Arc<Recorder>,
    active: Duration,
    shortcuts: (Option<SharedString>, Option<SharedString>),
    send: SendEvent,
    receive: async_channel::Receiver<Message>,
    toolbar: Option<Handle>,
    overlay: Option<overlay::Overlay>,
    pins: pins::Group,
    countdown: Option<Handle>,
    timer: Option<Task<()>>,
    view: Option<Handle>,
    preview_wait: Option<gpui_kit::EntityId>,
    shown: bool,
    preview_failed: bool,
    missing_media: bool,
    foreground: Option<Foreground>,
    artifact: Option<Artifact>,
    saving: Option<preview::Saving>,
    owns_backend: bool,
    latest: Option<Identity>,
    fence: Option<(Identity, Action)>,
    keys_armed: bool,
    restore_tools: bool,
    edit_to_save: Option<Edit>,
    _events: Task<()>,
    _shutdown: Subscription,
    #[cfg(all(windows, feature = "recording-images"))]
    proof: proof::Scenes,
}

fn remove(handle: Option<Handle>, cx: &mut AsyncApp) {
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, w, _| w.remove_window());
    }
}

impl Session {
    fn new(
        scratch: PathBuf,
        id: u64,
        bounds: Region,
        monitor: Monitor,
        dispatch: Dispatch,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Self> {
        let state = State::new(id, id, bounds, placement::region(monitor.bounds()))?;
        let recorder = Arc::new(Recorder::new(scratch)?);
        let (send, incoming) = async_channel::bounded(16);
        let stop_events = send.clone();
        let stop = recorder.clone();
        let shutdown = cx.update(|cx| {
            cx.on_app_quit(move |_| {
                stop_events.close();
                let (send, receive) = async_channel::bounded(1);
                let _ = stop.shutdown(Box::new(move || {
                    let _ = send.try_send(());
                }));
                async move {
                    let _ = receive.recv().await;
                }
            })
        });
        let (offer, receive) = async_channel::bounded(1);
        let events = cx.spawn(async move |_| {
            while let Ok(event) = incoming.recv().await {
                if offer.send(event).await.is_err()
                    || dispatch
                        .send(ActionRequest::Recording(Input::Next(id)))
                        .await
                        .is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            state,
            monitor,
            recorder,
            active: Duration::ZERO,
            shortcuts: (None, None),
            send,
            receive,
            toolbar: None,
            overlay: None,
            pins: pins::Group::default(),
            countdown: None,
            timer: None,
            view: None,
            preview_wait: None,
            artifact: None,
            shown: false,
            preview_failed: false,
            missing_media: false,
            foreground: None,
            saving: None,
            owns_backend: false,
            latest: None,
            fence: None,
            keys_armed: false,
            restore_tools: false,
            edit_to_save: None,
            _events: events,
            _shutdown: shutdown,
            #[cfg(all(windows, feature = "recording-images"))]
            proof: proof::Scenes::default(),
        })
    }
    fn id(&self) -> u64 {
        self.state.identity.session
    }
    fn presentation(&self) -> bar::Presentation {
        bar::Presentation::new(&self.state)
            .with_time(self.active)
            .preview_failed(self.preview_failed)
            .drawing(self.overlay.as_ref().is_some_and(|o| o.drawing))
            .with_shortcuts(self.shortcuts.0.clone(), self.shortcuts.1.clone())
    }
    fn retire_tools(&mut self, cx: &mut AsyncApp) {
        self.pins.retire(cx);
        self.timer = None;
        remove(self.countdown.take(), cx);
        remove(self.toolbar.take(), cx);
        if let Some(group) = self.overlay.take() {
            group.close(cx);
        }
    }
    fn close(&mut self, cx: &mut AsyncApp) {
        self.retire_tools(cx);
        self.preview_wait = None;
        self.saving = None;
        remove(self.view.take(), cx);
    }
}

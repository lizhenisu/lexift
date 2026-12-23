//! One independent editor per finalized recording. A generation identifies
//! the whole desired snapshot. A decoded frame is *not* a presented frame.
use gpui_kit::{component::WindowExt, *};
use lexift_media::{
    Artifact, ArtifactInfo, AudioMode, Edit, Error, ExportAudio, ExportProgress, FrameCrop,
    Preview, Range, View,
};
use lexift_ui::{Appearance, Confirmation};
use std::{cell::Cell, rc::Rc, sync::Arc};
mod interaction;
mod interruption;
pub use interruption::audio_failure;
mod playback;
mod pointer;
mod presentation;
mod render;
use interaction::{Drag, Handle};
use playback::{Frame, Thumbnails};
use presentation::{Presentation, Receipt};

pub const WIDTH: i32 = 960;
pub const HEIGHT: i32 = 760;
pub const MIN_WIDTH: i32 = 640;
pub const MIN_HEIGHT: i32 = 360;

actions!(
    lexift_media_ui,
    [Close, Save, Toggle, Previous, Next, Mute, Apply]
);
pub fn init(cx: &mut App) {
    let context = Some("RecordingEditor");
    cx.bind_keys([
        KeyBinding::new("escape", Close, context),
        KeyBinding::new("ctrl-s", Save, context),
        KeyBinding::new("space", Toggle, context),
        KeyBinding::new("left", Previous, context),
        KeyBinding::new("right", Next, context),
        KeyBinding::new("m", Mute, context),
        KeyBinding::new("enter", Apply, context),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A real frame is ready to be drawn into the hidden host window.
    Primed,
    /// The first frame reached the GPUI presentation callback.
    Ready,
    /// The user can still export without opening the decoder.
    PreviewFailed,
    Drag,
    Save(Edit),
    Discard,
    CancelExport,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SaveState {
    #[default]
    Idle,
    Choosing,
    Writing(ExportProgress),
    Cancelling,
}
pub struct Editor {
    focus: FocusHandle,
    artifact: Artifact,
    info: ArtifactInfo,
    player: Option<Preview>,
    current: View,
    waiting: bool,
    ready: bool,
    ended: bool,
    presentation: Presentation,
    picture: Option<Frame>,
    thumbs: Option<Thumbnails>,
    preview_error: Option<Error>,
    save_error: Option<Error>,
    saving: SaveState,
    handle: Handle,
    draft: Option<FrameCrop>,
    drag: Option<Drag>,
    drag_cancelled: fn(&Window) -> bool,
    stage: Rc<Cell<Bounds<Pixels>>>,
    track: Rc<Cell<Bounds<Pixels>>>,
    receiver: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<Event> for Editor {}
impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Editor {
    pub fn new(
        artifact: Artifact,
        drag_cancelled: fn(&Window) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let current = View::initial(&artifact);
        let info = artifact.info();
        let released = cx.on_release(|this, cx| {
            this.stop();
            this.retire_frame(cx);
            if let Some(thumbs) = this.thumbs.take() {
                thumbs.retire(cx)
            }
        });
        let lost = cx.observe_window_activation(window, |this, w, cx| {
            if !w.is_window_active() {
                this.cancel_drag(cx);
            }
        });
        let changed = cx.observe_window_bounds(window, |this, _, cx| this.cancel_drag(cx));
        let mut editor = Self {
            focus,
            artifact,
            info,
            player: None,
            current,
            waiting: false,
            ready: false,
            ended: false,
            presentation: Presentation::new(current),
            picture: None,
            thumbs: None,
            preview_error: None,
            save_error: None,
            saving: SaveState::Idle,
            handle: Handle::Position,
            draft: None,
            drag: None,
            drag_cancelled,
            stage: Rc::default(),
            track: Rc::default(),
            receiver: None,
            _subscriptions: vec![released, lost, changed],
        };
        editor.connect(cx);
        editor
    }
    pub fn edit(&self) -> Edit {
        self.current.edit
    }
    pub fn displayed(&self) -> Option<(u64, i64)> {
        self.presentation.displayed
    }
    pub fn playing(&self) -> bool {
        self.current.playing
    }
    pub fn progress(&mut self, p: ExportProgress, cx: &mut Context<Self>) {
        if matches!(self.saving, SaveState::Choosing | SaveState::Writing(_)) {
            self.saving = SaveState::Writing(p);
            cx.notify()
        }
    }
    pub fn save_cancelled(&mut self, cx: &mut Context<Self>) {
        self.saving = SaveState::Idle;
        self.save_error = None;
        cx.notify();
    }
    pub fn save_failed(&mut self, error: Error, cx: &mut Context<Self>) {
        self.saving = SaveState::Idle;
        self.save_error = Some(error);
        cx.notify();
    }
    fn available(&self) -> bool {
        self.saving == SaveState::Idle && self.drag.is_none() && self.draft.is_none()
    }
    fn can_save(&self) -> bool {
        self.available() && self.presentation.can_save(self.current)
    }
    fn editable(&self) -> bool {
        self.available() && self.preview_error.is_none()
    }
    fn has_audio(&self) -> bool {
        self.info.audio != AudioMode::Silent
    }
    fn sound(&self) -> bool {
        self.has_audio() && self.presentation.confirmed.edit.audio != ExportAudio::RemoveTrack
    }
    fn commit_edit(&mut self, next: Edit, cx: &mut Context<Self>) {
        if !self.editable() || self.info.validate(next).is_err() {
            return;
        }
        self.current.edit = next;
        self.current.index = self
            .current
            .index
            .clamp(next.range.start, next.range.end - 1);
        self.current.playing = false;
        self.request(cx);
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if !self.current.playing
            && (self.ended || self.current.index + 1 == self.current.edit.range.end)
        {
            self.current.index = self.current.edit.range.start;
        }
        self.current.playing = !self.current.playing;
        self.request(cx);
    }
    fn mute(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || !self.sound() {
            return;
        }
        self.current.muted = !self.current.muted;
        self.request(cx)
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.can_save() {
            return;
        }
        self.pause(cx);
        self.save_error = None;
        self.saving = SaveState::Choosing;
        cx.emit(Event::Save(self.edit()));
        cx.notify();
    }
    fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if matches!(self.saving, SaveState::Choosing | SaveState::Writing(_)) {
            self.saving = SaveState::Cancelling;
            cx.emit(Event::CancelExport);
            cx.notify();
        }
    }
    fn pause(&mut self, cx: &mut Context<Self>) {
        if self.current.playing {
            self.current.playing = false;
            self.request(cx)
        }
    }
    fn start_crop(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let full = FrameCrop::full(self.info.width, self.info.height);
        if !full.valid(self.info.width, self.info.height) {
            return;
        }
        self.current.playing = false;
        self.draft = Some(self.current.edit.crop.unwrap_or(full));
        self.request(cx)
    }
    fn finish_crop(&mut self, apply: bool, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            return;
        }
        if let Some(draft) = self.draft.take() {
            if apply {
                self.current.edit.crop =
                    (draft != FrameCrop::full(self.info.width, self.info.height)).then_some(draft);
            }
            self.request(cx);
        }
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            self.cancel_drag(cx);
        } else if self.draft.is_some() {
            self.finish_crop(false, cx);
        } else {
            self.request_close(w, cx);
        }
    }
    /// Both the title close button and the native close request use this path.
    pub fn request_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving != SaveState::Idle {
            self.cancel_export(cx);
            return;
        }
        if w.has_active_dialog(cx) {
            return;
        }
        self.cancel_drag(cx);
        self.pause(cx);
        let owner = cx.weak_entity();
        Confirmation::open(
            w,
            cx,
            |cx| {
                let lang = cx.global::<Appearance>().language();
                Confirmation {
                    title: lang
                        .text("丢弃这段录制？", "Discard this recording?")
                        .into(),
                    description: Some(
                        lang.text(
                            "录制尚未保存，丢弃后无法恢复。",
                            "This recording hasn’t been saved. Discarding it can’t be undone.",
                        )
                        .into(),
                    ),
                    cancel: lang.text("继续编辑", "Keep editing").into(),
                    accept: lang.text("丢弃", "Discard").into(),
                    cancel_id: "video-keep",
                    accept_id: "video-discard",
                    destructive: true,
                }
            },
            move |_, cx| {
                let _ = owner.update(cx, |this, cx| {
                    if this.saving == SaveState::Idle {
                        this.stop();
                        cx.emit(Event::Discard)
                    }
                });
            },
        );
    }
}

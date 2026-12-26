//! A compact in-place control strip. The host owns the actual recording
//! state and acknowledgement; no button changes the confirmed configuration.
use gpui_kit::*;
use lexift_recorder::{AudioMode, Event, FrameRate, Phase, Quality, State, Video};
use std::time::Duration;
#[cfg(test)]
mod tests;
mod view;

pub const WIDTH: i32 = 620;
pub const HEIGHT: i32 = 60;
pub const COUNTDOWN_WIDTH: i32 = 144;
pub const COUNTDOWN_HEIGHT: i32 = 112;

actions!(lexift_recorder_ui, [Back, Commit]);
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Back, Some("RecordingToolbar")),
        KeyBinding::new("enter", Commit, Some("RecordingToolbar")),
    ])
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation {
    width: u32,
    height: u32,
    phase: Phase,
    audio: AudioMode,
    video: Video,
    elapsed: u64,
    drawing: bool,
    audio_ready: bool,
    pause: Option<SharedString>,
    finish: Option<SharedString>,
    preview_failed: bool,
}
impl Presentation {
    pub fn new(state: &State) -> Self {
        Self {
            width: state.source.width(),
            height: state.source.height(),
            phase: state.phase,
            audio: state.audio,
            video: state.video,
            elapsed: 0,
            drawing: false,
            audio_ready: state.audio_ready,
            pause: None,
            finish: None,
            preview_failed: false,
        }
    }
    pub fn with_time(mut self, time: Duration) -> Self {
        self.elapsed = time.as_secs();
        self
    }
    pub fn preview_failed(mut self, value: bool) -> Self {
        self.preview_failed = value;
        self
    }
    pub fn drawing(mut self, value: bool) -> Self {
        self.drawing = value;
        self
    }
    pub fn with_shortcuts(
        mut self,
        pause: Option<SharedString>,
        finish: Option<SharedString>,
    ) -> Self {
        self.pause = pause;
        self.finish = finish;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarEvent {
    Request(Event),
    Drawing(bool),
    Drag,
    ControlsOpen(bool),
    RetryPreview,
    SaveOriginal,
    DiscardOriginal,
    CancelSave,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Audio,
    Video,
    Delay,
}

/// Keep the two short messages for the lifetime of this alert. This also
/// lets the host render it in the preview without retaining a session.
pub struct Feedback {
    zh: SharedString,
    en: SharedString,
}

impl Feedback {
    pub fn new(zh: impl Into<SharedString>, en: impl Into<SharedString>) -> Self {
        Self {
            zh: zh.into(),
            en: en.into(),
        }
    }
    pub fn text(&self, language: lexift_ui::Language) -> SharedString {
        match language {
            lexift_ui::Language::SimplifiedChinese => self.zh.clone(),
            lexift_ui::Language::English => self.en.clone(),
        }
    }
}

pub struct Toolbar {
    focus: FocusHandle,
    presentation: Presentation,
    section: Option<Section>,
    pending: bool,
    confirm_discard: bool,
    feedback: Option<(Feedback, Task<()>)>,
}
impl EventEmitter<ToolbarEvent> for Toolbar {}
impl Focusable for Toolbar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Toolbar {
    pub fn new(presentation: Presentation, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            presentation,
            section: None,
            pending: false,
            confirm_discard: false,
            feedback: None,
        }
    }
    pub fn set_presentation(&mut self, presentation: Presentation, cx: &mut Context<Self>) {
        self.pending = false;
        if self.presentation != presentation {
            if presentation.phase != Phase::Ready && self.section.take().is_some() {
                cx.emit(ToolbarEvent::ControlsOpen(false));
            }
            if !presentation.preview_failed || presentation.phase != Phase::PendingSave {
                self.confirm_discard = false;
            }
            self.presentation = presentation;
            cx.notify()
        }
    }
    pub fn is_choosing(&self) -> bool {
        self.section.is_some()
    }
    pub fn report(&mut self, message: Feedback, cx: &mut Context<Self>) {
        let timer = cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = owner.update(cx, |bar, cx| {
                bar.feedback = None;
                cx.notify();
            });
        });
        self.feedback = Some((message, timer));
        cx.notify();
    }
    pub fn ask_discard(&mut self, cx: &mut Context<Self>) {
        if self.presentation.preview_failed && self.presentation.phase == Phase::PendingSave {
            self.confirm_discard = true;
            cx.notify()
        }
    }
    fn section(&mut self, section: Option<Section>, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.section == section || self.presentation.phase != Phase::Ready {
            return;
        }
        self.section = section;
        self.feedback = None;
        self.focus.focus(window, cx);
        cx.emit(ToolbarEvent::ControlsOpen(section.is_some()));
        cx.notify()
    }
    fn select(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        self.section(None, window, cx);
        self.request(event, cx)
    }
    fn request(&mut self, event: Event, cx: &mut Context<Self>) {
        if self.pending || self.section.is_some() {
            return;
        }
        if event == Event::Start && self.feedback.take().is_some() {
            cx.notify();
        }
        self.pending = true;
        cx.emit(ToolbarEvent::Request(event));
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        match self.presentation.phase {
            Phase::Recording => self.request(Event::Pause, cx),
            Phase::Paused => self.request(Event::Resume, cx),
            _ => {}
        }
    }
    fn commit(&mut self, cx: &mut Context<Self>) {
        match self.presentation.phase {
            Phase::Ready if self.presentation.audio_ready => self.request(Event::Start, cx),
            Phase::Recording | Phase::Paused => self.request(Event::Finish, cx),
            _ => {}
        }
    }
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_discard {
            self.confirm_discard = false;
            cx.notify();
        } else if self.presentation.preview_failed {
            if self.presentation.phase == Phase::Saving {
                cx.emit(ToolbarEvent::CancelSave);
            } else {
                self.ask_discard(cx);
            }
        } else if self.section.is_some() {
            self.section(None, window, cx)
        } else if !matches!(
            self.presentation.phase,
            Phase::Closed | Phase::PendingSave | Phase::Retiring
        ) {
            self.request(Event::Cancel, cx)
        }
    }
}

pub struct Countdown {
    seconds: u8,
}
impl EventEmitter<Event> for Countdown {}
impl Countdown {
    pub fn new(seconds: u8) -> Self {
        Self { seconds }
    }
    pub fn set_seconds(&mut self, seconds: u8, cx: &mut Context<Self>) {
        if seconds != self.seconds {
            self.seconds = seconds;
            cx.notify()
        }
    }
}

fn time(t: u64) -> String {
    if t < 3600 {
        format!("{:02}:{:02}", t / 60, t % 60)
    } else {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    }
}

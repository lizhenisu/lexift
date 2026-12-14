//! Translation is a short-lived document. Only its controller can run a
//! request. A document never transfers text via commands, logs or settings.
mod layout;
#[cfg(test)]
mod tests;
mod toolbar;
mod view;
mod words;
use gpui_kit::{component::input::TextareaState, *};
use lexift_commands::{Catalog, Command, CommandId, Intent, RegistrationError, Source};
use lexift_translation::{Error, Provider, Request, SourceLanguage, TargetLanguage, Translation};
use lexift_ui::{Appearance, Language};
use std::time::Duration;
pub use toolbar::{SelectionAction, SelectionBar};
use words::Label;

pub const TRANSLATE: CommandId = CommandId::new("translate.text");
pub const MANUAL: CommandId = CommandId::new("translate.open");
pub const MIN_WIDTH: u32 = 448;
pub const MIN_HEIGHT: u32 = 346;
pub const WIDTH: i32 = 508;
pub const HEIGHT: i32 = 376;

pub fn register(catalog: &mut Catalog) -> Result<(), RegistrationError> {
    catalog.register(
        Command::new(
            TRANSLATE,
            "翻译",
            "Translate",
            "languages",
            Intent::OpenWindow,
        )
        .when(|s| matches!(s, Source::Selection(_) | Source::ClipboardText(_)))
        .with_aliases(&["翻译文字", "fanyi", "fy", "translate text", "translation"]),
    )?;
    catalog.register(
        Command::new(
            MANUAL,
            "打开翻译窗口",
            "Open translator",
            "languages",
            Intent::OpenWindow,
        )
        .with_aliases(&[
            "翻译",
            "fanyi",
            "fy",
            "translate",
            "translator",
            "manual translation",
            "输入翻译",
            "srfy",
        ]),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Source,
    Output,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    entity: EntityId,
    serial: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Start(Ticket),
    Invalidate,
    Copy(Side),
    Speak(Side),
    Pin(bool),
    Drag,
    Resize(i32),
    Settings,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    ReadFailed,
    Protected,
    FailedCopy,
    ClipboardChanged,
    NoVoice,
    SpeechFailed,
    WindowLimit,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Status {
    #[default]
    Idle,
    Working(Ticket),
    Done,
    Failed(Error),
}

pub struct Document {
    pub text: String,
    pub source: SourceLanguage,
    pub target: TargetLanguage,
    pub provider: Provider,
    pub notice: Option<Notice>,
}

pub struct Translator {
    input: Entity<TextareaState>,
    result: Entity<TextareaState>,
    text: SharedString,
    source: SourceLanguage,
    target: TargetLanguage,
    provider: Provider,
    detected: Option<SourceLanguage>,
    serial: u64,
    status: Status,
    notice: Option<Notice>,
    speaking: Option<Side>,
    copied: Option<Side>,
    receipt: Option<Task<()>>,
    pinned: bool,
    menu: bool,
    controller: Option<AnyEntity>,
    view_language: Language,
    measure: layout::Measure,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Event> for Translator {}
impl Focusable for Translator {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Translator {
    pub fn new(initial: Document, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = cx.global::<Appearance>().language();
        let text: SharedString = initial.text.into();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .soft_wrap(true)
                .placeholder(Label::TypeText.get(language))
                .default_value(text.clone())
        });
        let result = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .soft_wrap(true)
                .placeholder(Label::Output.get(language))
        });
        // TextareaState::set_value suppresses InputEvent::Change. Observe
        // the state itself so replacement by an OCR or history action also
        // invalidates in-flight work. Caret-only changes allocate no text.
        let changed = cx.observe_in(&input, window, |this, _, window, cx| {
            this.changed(window, cx);
        });
        let appearance = cx.observe_global_in::<Appearance>(window, |this, window, cx| {
            let language = cx.global::<Appearance>().language();
            if language != this.view_language {
                this.view_language = language;
                this.input.update(cx, |field, cx| {
                    field.set_placeholder(Label::TypeText.get(language), window, cx)
                });
                this.result.update(cx, |field, cx| {
                    field.set_placeholder(Label::Output.get(language), window, cx)
                });
            }
            cx.notify();
        });
        let id = window.window_handle();
        let owner = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |stroke, window, cx| {
            if window.window_handle() != id {
                return;
            }
            let key = &stroke.keystroke;
            let submit = key.key == "enter"
                && key.modifiers.control
                && !key.modifiers.alt
                && !key.modifiers.platform
                && !key.modifiers.shift;
            let close = key.key == "escape" && key.modifiers == Default::default();
            if !submit && !close {
                return;
            }
            let _ = owner.update(cx, |this, cx| {
                if this.menu || this.input.read(cx).is_composing() {
                    return;
                }
                cx.stop_propagation();
                if submit {
                    this.submit(window, cx);
                } else if this.working() {
                    this.abort(window, cx);
                } else {
                    cx.emit(Event::Close);
                }
            });
        });
        Self {
            input,
            result,
            text,
            source: initial.source,
            target: initial.target,
            provider: initial.provider,
            detected: None,
            serial: 0,
            status: Status::Idle,
            notice: initial.notice,
            speaking: None,
            copied: None,
            receipt: None,
            pinned: false,
            menu: false,
            controller: None,
            view_language: language,
            measure: Default::default(),
            _subscriptions: vec![changed, appearance, keys],
        }
    }

    pub fn attach(&mut self, controller: AnyEntity) {
        self.controller = Some(controller);
    }
    pub fn controller<T: 'static>(&self) -> Option<Entity<T>> {
        self.controller.clone()?.downcast::<T>().ok()
    }
    pub fn pinned(&self) -> bool {
        self.pinned
    }
    pub fn set_pinned(&mut self, value: bool, cx: &mut Context<Self>) {
        self.pinned = value;
        cx.notify();
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.input.read(cx);
        if field.text() != self.text.as_ref() {
            self.text = field.value();
            self.abort(window, cx);
        }
    }

    fn working(&self) -> bool {
        matches!(self.status, Status::Working(_))
    }

    fn abort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.serial = self.serial.wrapping_add(1);
        self.copied = None;
        self.receipt = None;
        self.notice = None;
        self.speaking = None;
        self.detected = None;
        if !matches!(self.status, Status::Idle) {
            self.result
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.status = Status::Idle;
        self.measure.dirty = true;
        cx.emit(Event::Invalidate);
        cx.notify();
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            return;
        }
        self.changed(window, cx);
        if self.working() || self.text.trim().is_empty() {
            return;
        }
        self.abort(window, cx);
        let ticket = Ticket {
            entity: cx.entity_id(),
            serial: self.serial,
        };
        self.status = Status::Working(ticket);
        cx.emit(Event::Start(ticket));
        cx.notify();
    }

    pub fn request(&self, ticket: Ticket) -> Option<Request> {
        (self.status == Status::Working(ticket)).then(|| Request {
            source: self.source,
            target: self.target,
            text: self.text.to_string(),
        })
    }

    pub fn provider(&self) -> Provider {
        self.provider
    }

    pub fn revision(&self) -> u64 {
        self.serial
    }

    pub fn partial(
        &mut self,
        ticket: Ticket,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.status != Status::Working(ticket)
            || self.input.read(cx).text() != self.text.as_ref()
        {
            return;
        }
        self.write_result(text, window, cx);
    }

    fn write_result(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.result.read(cx);
        let follow = before.content_height_f64() + before.scroll_y_f64()
            <= f64::from(self.measure.output_viewport) + 3.;
        self.result.update(cx, |field, cx| {
            let y = field.scroll_y_f64();
            let selection = field.selected_range();
            let restore = !selection.is_empty() && text.get(selection.clone()).is_some();
            field.set_value(text, window, cx);
            if restore {
                field.set_selected_range(selection, cx);
            }
            if y < 0. || follow {
                field.set_scroll_y_f64(if follow && !restore { -1.0e8 } else { y }, cx);
            }
        });
        self.measure.dirty = true;
        cx.notify();
    }

    /// Returns true only for a complete translation of the current document.
    pub fn complete(
        &mut self,
        ticket: Ticket,
        provider: Provider,
        outcome: Result<Translation, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.status != Status::Working(ticket)
            || self.input.read(cx).text() != self.text.as_ref()
        {
            return false;
        }
        self.provider = provider;
        match outcome {
            Ok(translated) if !translated.text.trim().is_empty() => {
                self.detected = translated.detected;
                if self.result.read(cx).text() != translated.text.as_str() {
                    if self.result.read(cx).text().len() == 0 {
                        self.result
                            .update(cx, |s, cx| s.set_value(translated.text, window, cx));
                    } else {
                        self.write_result(translated.text, window, cx);
                    }
                }
                self.status = Status::Done;
            }
            Ok(_) => self.status = Status::Failed(Error::EmptyResult),
            Err(Error::Cancelled) => self.status = Status::Idle,
            Err(problem) => self.status = Status::Failed(problem),
        }
        if self.status != Status::Done {
            self.result.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.measure.dirty = true;
        cx.notify();
        self.status == Status::Done
    }

    pub fn content(&self, side: Side, cx: &App) -> Option<SharedString> {
        let value = match side {
            Side::Source => self.input.read(cx).value(),
            Side::Output
                if self.status == Status::Done
                    && self.input.read(cx).text() == self.text.as_ref() =>
            {
                self.result.read(cx).value()
            }
            _ => return None,
        };
        (!value.trim().is_empty()).then_some(value)
    }

    pub fn speech_language(&self, side: Side) -> Option<&'static str> {
        match side {
            Side::Source if self.source == SourceLanguage::Auto => self.detected.map(|l| l.code()),
            Side::Source => Some(self.source.code()),
            Side::Output => Some(self.target.code()),
        }
    }

    pub fn speaking(&self) -> Option<Side> {
        self.speaking
    }
    pub fn set_speaking(&mut self, side: Option<Side>, cx: &mut Context<Self>) {
        self.speaking = side;
        self.notice = None;
        cx.notify();
    }

    pub fn report(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.notice = Some(notice);
        cx.notify();
    }

    pub fn copied(&mut self, side: Side, cx: &mut Context<Self>) {
        self.copied = Some(side);
        self.notice = None;
        cx.notify();
        self.receipt = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = owner.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
    }
}

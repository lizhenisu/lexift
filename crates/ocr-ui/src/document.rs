use super::*;
use gpui_kit::component::input::TextareaState;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Selection {
    Empty,
    Whitespace,
    Text,
}
impl Selection {
    pub(super) fn read(field: &TextareaState) -> Self {
        let mut result = Self::Empty;
        for (range, _) in field.selections() {
            if range.is_empty() {
                continue;
            }
            if field
                .text()
                .slice(range)
                .chars()
                .any(|c| !c.is_whitespace())
            {
                return Self::Text;
            }
            result = Self::Whitespace;
        }
        result
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Phase {
    Working,
    Ready,
    Failed(Error),
}
impl View {
    fn unpack(self) -> (Phase, SharedString) {
        match self {
            View::Working => (Phase::Working, SharedString::default()),
            View::Ready(body) if !body.trim().is_empty() => (Phase::Ready, body.into()),
            View::Ready(_) => (Phase::Failed(Error::NoText), SharedString::default()),
            View::Failed(issue) => (Phase::Failed(issue), SharedString::default()),
        }
    }
}

pub struct OcrResult {
    pub(super) input: Entity<TextareaState>,
    pub(super) phase: Phase,
    pub(super) retryable: bool,
    pub(super) focus: FocusHandle,
    pub(super) feedback: Option<CopyFeedback>,
    pub(super) last_width: f32,
    pub(super) last_height: i32,
    body: SharedString,
    pub(super) selected: Selection,
    revision: u64,
    serial: u64,
    copy: Option<(CopyTicket, SharedString)>,
    receipt: Option<Task<()>>,
    receipt_until: Option<Instant>,
    controller: Option<AnyEntity>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<Event> for OcrResult {}

impl Focusable for OcrResult {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.phase == Phase::Ready {
            self.input.focus_handle(cx)
        } else {
            self.focus.clone()
        }
    }
}

impl OcrResult {
    pub fn new(view: View, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (phase, body) = view.unpack();
        let focus = cx.focus_handle();
        let input = cx.new(|cx| {
            let mut field = TextareaState::new(window, cx)
                .rows(3)
                .soft_wrap(true)
                .default_value(body.clone());
            field.set_selection_focus(Some(focus.clone()), cx);
            field
        });
        // The toolbar acts on the same range after Tab, a title drag or
        // native resize. Keep the range visible without moving keyboard focus
        // back to the text. Kit menus temporarily own this weak association.
        let selection_focus = cx.on_focus_in(&focus, window, |this, _, cx| {
            let focus = this.focus.clone();
            this.input.update(cx, |field, cx| {
                field.set_selection_focus(Some(focus), cx);
            });
        });
        let selection = cx.observe(&input, |this, input, cx| {
            let selected = Selection::read(input.read(cx));
            if this.selected != selected {
                this.selected = selected;
                cx.notify();
            }
        });
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        let window_id = window.window_handle();
        let owner = cx.weak_entity();
        let keyboard = cx.intercept_keystrokes(move |stroke, window, cx| {
            if window.window_handle() != window_id {
                return;
            }
            let key = &stroke.keystroke;
            let close = key.key == "escape" && key.modifiers == Default::default();
            let copy = key.modifiers.control
                && !key.modifiers.alt
                && !key.modifiers.shift
                && !key.modifiers.platform
                && matches!(key.key.as_str(), "c" | "insert");
            if close || copy {
                let _ = owner.update(cx, |this, cx| {
                    cx.stop_propagation();
                    if close {
                        cx.emit(Event::Close);
                    } else {
                        this.copy_selection(cx);
                    }
                });
            }
        });
        Self {
            input,
            phase,
            body,
            focus,
            selected: Selection::Empty,
            revision: 0,
            serial: 0,
            copy: None,
            receipt: None,
            receipt_until: None,
            feedback: None,
            controller: None,
            retryable: true,
            last_width: 0.,
            last_height: HEIGHT,
            _subscriptions: [selection, selection_focus, appearance, keyboard],
        }
    }
    pub fn attach(&mut self, controller: AnyEntity) {
        self.controller = Some(controller)
    }
    pub fn controller<T: 'static>(&self) -> Option<Entity<T>> {
        self.controller.clone()?.downcast().ok()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Called once when the native host has applied the monitor's scale and
    /// initial bounds. A provisional, hidden frame cannot consume this resize.
    pub fn remeasure(&mut self, cx: &mut Context<Self>) {
        self.last_width = 0.;
        self.last_height = HEIGHT;
        cx.notify();
    }

    pub fn set_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let (phase, body) = view.unpack();
        self.phase = phase;
        self.body = body;
        self.revision = self.revision.wrapping_add(1);
        self.selected = Selection::Empty;
        self.copy = None;
        self.feedback = None;
        self.receipt_until = None;
        self.last_width = 0.;
        self.input.update(cx, |field, cx| {
            field.set_value(self.body.clone(), window, cx)
        });
        // Internal keyboard focus only. The host decides when this passive
        // window can be activated at the OS level.
        self.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub fn set_retryable(&mut self, yes: bool, cx: &mut Context<Self>) {
        self.retryable = yes;
        cx.notify();
    }

    pub fn copy_text(&self, ticket: CopyTicket) -> Option<SharedString> {
        self.copy
            .as_ref()
            .filter(|(active, _)| *active == ticket)
            .map(|(_, text)| text.clone())
    }

    fn selection(&self, cx: &App) -> Option<SharedString> {
        if self.phase != Phase::Ready {
            return None;
        }
        let field = self.input.read(cx);
        let mut ranges = field.selections();
        ranges.retain(|(range, _)| !range.is_empty());
        ranges.sort_by_key(|(range, _)| range.start);
        if ranges.is_empty() {
            return None;
        }
        let mut text = String::new();
        for (range, _) in ranges {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&field.text().slice(range).to_string());
        }
        Some(text.into())
    }

    /// Called only when the user explicitly activates the Translate command.
    pub fn translation_text(&self, cx: &App) -> Option<SharedString> {
        if self.phase != Phase::Ready {
            return None;
        }
        let text = self.selection(cx).unwrap_or_else(|| self.body.clone());
        (!text.trim().is_empty()).then_some(text)
    }

    pub(super) fn copying(&self) -> bool {
        self.copy.is_some()
    }

    pub(super) fn copy_all(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Ready {
            self.request_copy(self.body.clone(), cx);
        }
    }

    pub(super) fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if !self.copying()
            && let Some(selection) = self.selection(cx)
        {
            self.request_copy(selection, cx);
        }
    }

    fn request_copy(&mut self, text: SharedString, cx: &mut Context<Self>) {
        if self.copying() || text.is_empty() {
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        let ticket = CopyTicket {
            entity: cx.entity_id(),
            revision: self.revision,
            serial: self.serial,
        };
        self.receipt_until = None;
        self.feedback = None;
        self.copy = Some((ticket, text));
        cx.emit(Event::Copy(ticket));
        cx.notify();
    }

    pub fn finish_copy(
        &mut self,
        ticket: CopyTicket,
        feedback: CopyFeedback,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.copy, Some((active, _)) if active == ticket) {
            return;
        }
        self.copy = None;
        self.feedback = Some(feedback);
        if feedback == CopyFeedback::Copied {
            let mut deadline = cx.background_executor().now() + Duration::from_millis(1500);
            self.receipt_until = Some(deadline);
            // Repeated copy commands extend one timer. No abandoned timer
            // queue, and an old timer cannot clear a later error or result.
            if self.receipt.is_none() {
                self.receipt = Some(cx.spawn(async move |view, cx| {
                    loop {
                        let delay =
                            deadline.saturating_duration_since(cx.background_executor().now());
                        cx.background_executor().timer(delay).await;
                        let Ok(Some(next)) = view.update(cx, |this, cx| {
                            if let Some(end) = this.receipt_until
                                && end > cx.background_executor().now()
                            {
                                return Some(end);
                            }
                            this.receipt = None;
                            this.receipt_until = None;
                            if this.feedback == Some(CopyFeedback::Copied) {
                                this.feedback = None;
                                cx.notify();
                            }
                            None
                        }) else {
                            break;
                        };
                        deadline = next;
                    }
                }));
            }
        }
        cx.notify();
    }
}

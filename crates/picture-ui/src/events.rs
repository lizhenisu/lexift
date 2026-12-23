use crate::*;
use lexift_picture::{PinAction, SaveTarget};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutputKind {
    Save,
    SaveAs,
    Quick,
    Folder,
    Copy,
    Pin,
    Ocr,
    ViewText,
}
impl OutputKind {
    pub const ALL: [Self; 8] = [
        Self::Save,
        Self::SaveAs,
        Self::Quick,
        Self::Folder,
        Self::Copy,
        Self::Pin,
        Self::Ocr,
        Self::ViewText,
    ];
    pub fn saves(self) -> bool {
        matches!(self, Self::Save | Self::SaveAs)
    }
    pub fn recognizes(self) -> bool {
        matches!(self, Self::Ocr | Self::ViewText)
    }
}

#[derive(Clone)]
pub struct Output {
    pub id: u64,
    pub kind: OutputKind,
    pub snapshot: Snapshot,
    pub target: Option<SaveTarget>,
    pub cancel: Arc<AtomicBool>,
    pub include_annotations: bool,
    published: Option<Arc<lexift_picture::Image>>,
}
impl Output {
    /// Always resolves the complete confirmed image, not the transient viewport.
    pub fn render(&self) -> lexift_picture::Result<lexift_picture::Image> {
        if self.cancelled() {
            return Err(Error::Cancelled);
        }
        if self.kind.recognizes() {
            return self.snapshot.ocr(&self.cancel);
        }
        if let Some(frame) = &self.published {
            return Ok((**frame).clone());
        }
        self.snapshot
            .render_visible(self.include_annotations, &self.cancel)
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    pub fn save_to(&self, target: &SaveTarget) -> Outcome {
        if !self.kind.saves() {
            return Outcome::Failed(Error::InvalidAction);
        }
        match self
            .render()
            .and_then(|image| target.save(&image, &self.cancel))
        {
            Ok(updated) => Outcome::Saved(updated),
            Err(Error::Cancelled) => Outcome::Cancelled,
            Err(error) => Outcome::Failed(error),
        }
    }
}
pub enum Outcome {
    Saved(SaveTarget),
    Done,
    Cancelled,
    Failed(Error),
}
#[derive(Clone)]
pub enum PictureEvent {
    /// Physical client coordinates. The window can be larger than the
    /// retained passive placement during editing.
    Menu {
        client: lexift_capture::Point,
    },
    Ready {
        revision: u64,
        size: [u32; 2],
    },
    Output(Output),
    CancelOutput(u64),
    Close,
    PinAction(PinAction),
    BeginEdit,
    EndEdit,
    Freeze,
    Changed {
        revision: u64,
    },
    Failed(Error),
}
impl EventEmitter<PictureEvent> for PictureEditor {}

impl PictureEditor {
    /// Resolve an opaque dispatch token while its owner still awaits the same output.
    pub fn pending_output(&self, id: u64) -> Option<Output> {
        self.pending
            .as_ref()
            .filter(|o| o.id == id && !o.cancelled() && self.document.current(&o.snapshot))
            .cloned()
    }
    pub fn output_enabled(&self, kind: OutputKind) -> bool {
        self.enabled.contains(&kind)
            && (kind != OutputKind::ViewText || self.enabled.contains(&OutputKind::Ocr))
            && (self.pin.is_none() || !matches!(kind, OutputKind::Quick | OutputKind::Folder))
    }
    pub fn set_output_enabled(&mut self, kind: OutputKind, enabled: bool, cx: &mut Context<Self>) {
        if enabled {
            self.enabled.insert(kind);
        } else {
            self.enabled.remove(&kind);
        }
        self.sync_actions(cx);
        cx.notify();
    }
    pub fn output(&mut self, kind: OutputKind, cx: &mut Context<Self>) -> bool {
        let Some(request) = self.prepare_output(kind, cx) else {
            return false;
        };
        cx.emit(PictureEvent::Output(request));
        true
    }
    /// Keep the foreground and optional clipboard revision from the menu
    /// click. A second output event would sample the foreground after dismissal.
    pub fn begin_menu_output(
        &mut self,
        kind: OutputKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Output> {
        self.pin?;
        if kind != OutputKind::Copy
            && !kind.saves()
            && !self.settle_recognition_input(kind, window, cx)
        {
            return None;
        }
        self.prepare_output(kind, cx)
    }
    fn prepare_output(&mut self, kind: OutputKind, cx: &mut Context<Self>) -> Option<Output> {
        if self.live.is_some()
            || !self.output_enabled(kind)
            || self.blocked()
            || self.confirm_close
            || self.draft.is_some()
            || self.edit_input.is_some()
            || self.gesture.is_some()
        {
            return None;
        }
        if self.canvas.read(cx).editor().has_draft() {
            return None;
        }
        self.sync_document(cx);
        self.next_output = self.next_output.wrapping_add(1);
        let request = Output {
            id: self.next_output,
            kind,
            snapshot: self.document.snapshot(),
            target: if kind == OutputKind::Save {
                self.document.target().cloned()
            } else {
                None
            },
            cancel: Arc::new(AtomicBool::new(false)),
            include_annotations: !self.hide_marks && !kind.recognizes(),
            published: self
                .passive_state()
                .filter(|_| !kind.recognizes())
                .and_then(|_| self.document.published_image(self.hide_marks).cloned()),
        };
        self.pending = Some(request.clone());
        // Most copies finish immediately. Only display activity when the
        // same request is still running after a brief delay.
        let id = request.id;
        self.copy_delay = (kind == OutputKind::Copy).then(|| {
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(180))
                    .await;
                let _ = view.update(cx, |this, cx| {
                    if this.pending.as_ref().is_some_and(|op| op.id == id) {
                        this.copy_delay = None;
                        cx.notify();
                    }
                });
            })
        });
        self.retry = None;
        self.error = None;
        cx.notify();
        Some(request)
    }
    pub fn finish_output(
        &mut self,
        id: u64,
        outcome: Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pending.as_ref().is_none_or(|pending| pending.id != id) {
            return false;
        }
        let request = self.pending.take().expect("verified output");
        self.copy_delay = None;
        let close = std::mem::take(&mut self.after_save);
        let current = self.document.current(&request.snapshot);
        if !current || request.cancelled() {
            cx.notify();
            return false;
        }
        match outcome {
            Outcome::Saved(saved) if request.kind.saves() => {
                let _ = self.document.accept_save(&request.snapshot, saved);
                if request.include_annotations {
                    self.saved = request.snapshot;
                    self.dirty = false;
                }
                if close && !self.dirty {
                    cx.emit(PictureEvent::Close)
                } else if close {
                    self.confirm_close = true;
                }
            }
            Outcome::Failed(error) => {
                self.retry = Some(request.kind);
                self.fail(error, cx)
            }
            Outcome::Cancelled => {}
            Outcome::Done if !request.kind.saves() => {}
            _ => self.fail(Error::InvalidAction, cx),
        }
        if !request.kind.recognizes()
            && (self.pin.is_none() || self.editing)
            && (!request.kind.saves() || window.is_window_active())
        {
            self.focus.focus(window, cx);
        }
        cx.notify();
        true
    }
    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_close {
            return;
        }
        self.stop_output(cx);
        self.dismiss_draft(cx);
        self.close_text(true, cx);
        if self.edit_input.is_some() {
            return;
        }
        self.cancel_gesture(cx);
        self.sync_document(cx);
        if self.pin.is_none() && self.dirty {
            self.confirm_close = true;
            self.focus.focus(window, cx);
            cx.notify();
        } else {
            cx.emit(PictureEvent::Close);
        }
    }
    pub(crate) fn cancel_output(&mut self) {
        self.after_save = false;
        self.copy_delay = None;
        if let Some(request) = self.pending.take() {
            request.cancel.store(true, Ordering::Release)
        }
    }
    pub(crate) fn stop_output(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.pending.as_ref().map(|job| job.id) {
            self.cancel_output();
            cx.emit(PictureEvent::CancelOutput(id));
        }
    }
    pub(crate) fn fail(&mut self, error: Error, cx: &mut Context<Self>) {
        if error == Error::Cancelled {
            return;
        }
        self.error = Some(error);
        cx.emit(PictureEvent::Failed(error));
        cx.notify();
    }
}

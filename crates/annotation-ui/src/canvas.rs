//! One document per annotation session, shared by all participating windows.
use gpui_kit::{AppContext as _, Context, EventEmitter, Task};
use lexift_annotation::{
    Editor, Extra, Hit, Key, ObjectId, Session, TextAnnotation, TextRequest, Tool,
};
use lexift_capture::{Frozen, Rect};
use std::time::Instant;
pub(crate) mod fonts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Screenshot,
    Desktop,
    Image,
    Pin,
    Recording,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasEvent {
    Changed { revision: u64 },
    ToolChanged(Tool),
    TextEditing(bool),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FontState {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed,
}

pub struct Canvas {
    pub(crate) editor: Editor,
    pub(crate) host: Host,
    pub(crate) monitors: Vec<(Rect, f32)>,
    pub(crate) source: Option<Frozen>,
    pub(crate) source_epoch: u64,
    pub(crate) hovered: Option<ObjectId>,
    revision: u64,
    fonts: FontState,
    font_task: Option<Task<()>>,
    _font_subscriptions: [gpui_kit::Subscription; 2],
    _layout_cache: std::rc::Rc<fonts::LayoutCache>,
    text: Option<TextRequest>,
    pub(crate) parameter_drag: Option<lexift_annotation::ObjectId>,
}
impl EventEmitter<CanvasEvent> for Canvas {}
pub(crate) struct CommitInline(pub(crate) u64);
impl EventEmitter<CommitInline> for Canvas {}
impl Canvas {
    pub fn new(monitors: Vec<(Rect, f32)>, host: Host, cx: &mut Context<Self>) -> Self {
        let mut editor = Editor::new();
        editor.set_monitors(&monitors);
        Self {
            editor,
            host,
            monitors,
            source: None,
            source_epoch: 0,
            hovered: None,
            revision: 0,
            fonts: FontState::Idle,
            font_task: None,
            _font_subscriptions: fonts::observe(cx),
            _layout_cache: fonts::LayoutCache::acquire(),
            text: None,
            parameter_drag: None,
        }
    }
    pub fn host(&self) -> Host {
        self.host
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn tool(&self) -> Tool {
        self.editor.tool()
    }
    pub fn editor(&self) -> &Editor {
        &self.editor
    }
    pub fn source(&self) -> Option<&Frozen> {
        self.source.as_ref()
    }
    pub fn has_content(&self) -> bool {
        self.editor.session().has_content() || self.editor.has_draft()
    }
    pub fn dragging(&self) -> bool {
        self.editor.dragging()
    }
    pub fn text_editing(&self) -> bool {
        self.text.is_some()
    }
    pub fn snapshot(&self) -> Session {
        self.editor.snapshot()
    }
    pub fn preview(&self) -> Session {
        self.editor.preview()
    }
    pub fn font_state(&self) -> FontState {
        self.fonts
    }
    pub fn text_request(&self) -> Option<TextRequest> {
        self.text.clone()
    }
    /// A click can land on a different monitor. The view that owns the
    /// input handles the request and checks for an ongoing IME composition.
    pub fn accept_inline(&self, cx: &mut Context<Self>) {
        if self.text.is_some() {
            cx.emit(CommitInline(self.revision));
        }
    }
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        self.revision = self.revision.wrapping_add(1);
        cx.emit(CanvasEvent::Changed {
            revision: self.revision,
        });
        cx.notify();
    }
    pub fn replace_source(&mut self, source: Option<Frozen>, cx: &mut Context<Self>) {
        self.source = source;
        self.source_epoch = self.source_epoch.wrapping_add(1);
        self.changed(cx);
    }
    pub fn restore(&mut self, session: Session, cx: &mut Context<Self>) {
        self.restore_session(session, false, cx);
    }
    /// A committed edit within the current image may keep the user's tool
    /// presets. Loading a different file or history entry always uses restore.
    pub fn replay_picture(&mut self, session: Session, cx: &mut Context<Self>) {
        self.restore_session(session, matches!(self.host, Host::Image | Host::Pin), cx);
    }
    fn restore_session(&mut self, session: Session, keep_presets: bool, cx: &mut Context<Self>) {
        self.finish_parameter_drag(false);
        if keep_presets {
            self.editor.replay_picture(session);
        } else {
            self.editor = Editor::from_session(session);
        }
        self.editor.set_monitors(&self.monitors);
        self.hovered = None;
        self.sync_text(cx);
        cx.emit(CanvasEvent::ToolChanged(self.tool()));
        self.changed(cx);
    }
    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) -> bool {
        self.finish_parameter_drag(true);
        if !self.editor.set_tool(tool) {
            return false;
        }
        self.hovered = None;
        self.sync_text(cx);
        if self.fonts == FontState::Idle
            && matches!(tool, Tool::Text | Tool::Sequence | Tool::Watermark)
        {
            self.prepare_fonts(cx);
        }
        self.update_family(false, cx);
        cx.emit(CanvasEvent::ToolChanged(tool));
        self.changed(cx);
        true
    }
    pub fn prepare_fonts(&mut self, cx: &mut Context<Self>) {
        self.prepare_fonts_with(|| !lexift_annotation::font_families().is_empty(), cx);
    }
    pub(crate) fn prepare_fonts_with(
        &mut self,
        scan: impl FnOnce() -> bool + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.fonts, FontState::Ready | FontState::Loading) {
            return;
        }
        self.fonts = FontState::Loading;
        self.font_task = Some(cx.spawn(async move |weak, cx| {
            let available = cx.background_spawn(async move { scan() }).await;
            let _ = weak.update(cx, |this, cx| {
                this.fonts = if available {
                    FontState::Ready
                } else {
                    FontState::Failed
                };
                this.font_task = None;
                if available {
                    this.update_family(true, cx);
                } else {
                    cx.emit(fonts::FontsChanged { loaded: false });
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub fn begin(&mut self, at: (f32, f32), scale: f32, cx: &mut Context<Self>) -> bool {
        if matches!(self.tool(), Tool::Text | Tool::Sequence | Tool::Watermark)
            && self.fonts != FontState::Ready
        {
            return false;
        }
        self.update_family(false, cx);
        self.finish_parameter_drag(true);
        if !self.editor.begin(at, scale) {
            return false;
        }
        self.hovered = None;
        self.changed(cx);
        true
    }
    pub fn update(&mut self, at: (f32, f32), constrain: bool, cx: &mut Context<Self>) -> bool {
        if self.editor.update(at, constrain) {
            self.changed(cx);
            return true;
        }
        let hit = if self.editor.has_draft() || self.tool() == Tool::Select {
            None
        } else {
            let session = self.editor.session();
            let point = lexift_capture::Point {
                x: at.0.floor() as i32,
                y: at.1.floor() as i32,
            };
            let scale = self
                .monitors
                .iter()
                .find_map(|(r, s)| r.contains(point).then_some(*s))
                .unwrap_or(1.);
            match session.hit(at, scale) {
                Some(Hit::Object(index)) => session.objects.get(index).map(|object| object.id),
                _ => None,
            }
        };
        if self.hovered == hit {
            return false;
        }
        self.hovered = hit;
        self.changed(cx);
        true
    }
    pub fn pointer_left(&mut self, cx: &mut Context<Self>) {
        if self.hovered.take().is_some() || self.editor.pointer_left() {
            self.changed(cx)
        }
    }
    pub fn finish(&mut self, at: (f32, f32), constrain: bool, cx: &mut Context<Self>) -> bool {
        let captured = self.editor.dragging();
        let result = self.editor.finish(at, constrain);
        if captured {
            self.sync_text(cx);
            self.changed(cx)
        }
        result
    }
    pub fn finish_polyline(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.editor.finish_polyline() {
            return false;
        }
        self.changed(cx);
        true
    }
    pub fn prepare_output(&mut self, pin: bool, cx: &mut Context<Self>) -> bool {
        if !self.editor.has_draft() {
            return true;
        }
        let ready = self.editor.prepare_output(pin);
        if !self.editor.has_draft() {
            self.changed(cx);
        }
        ready
    }
    pub fn finish_stroke(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.editor.finish_stroke() {
            return false;
        }
        self.changed(cx);
        true
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        let parameter = self.parameter_drag.is_some();
        self.finish_parameter_drag(false);
        if !self.editor.cancel() && !parameter {
            return false;
        }
        self.sync_text(cx);
        self.changed(cx);
        true
    }
    pub fn key(&mut self, key: Key, cx: &mut Context<Self>) -> bool {
        if let Key::Tool(ch) = key {
            if self.host != Host::Screenshot || self.editor.has_draft() {
                return false;
            }
            return Tool::shortcut(ch)
                .is_some_and(|tool| tool == self.tool() || self.set_tool(tool, cx));
        }
        if key == Key::Escape && self.parameter_drag.is_some() {
            self.finish_parameter_drag(false);
            self.changed(cx);
            return true;
        }
        self.finish_parameter_drag(true);
        if !self.editor.key(key, self.host == Host::Screenshot) {
            return false;
        }
        self.sync_text(cx);
        self.changed(cx);
        true
    }
    pub fn wheel(&mut self, steps: i32, cx: &mut Context<Self>) -> bool {
        if self.host != Host::Screenshot || !self.editor.arrow_wheel(steps, Instant::now()) {
            return false;
        }
        self.changed(cx);
        true
    }
    pub fn clear(&mut self, cx: &mut Context<Self>) -> bool {
        self.finish_parameter_drag(true);
        let before = self.editor.has_draft();
        let result = self.editor.clear();
        if before || result {
            self.sync_text(cx);
            self.changed(cx)
        }
        before || result
    }
    pub fn edit_text(&mut self, id: ObjectId, scale: f32, cx: &mut Context<Self>) -> bool {
        if self.fonts != FontState::Ready || !self.editor.edit_text(id, scale) {
            return false;
        }
        self.sync_text(cx);
        self.changed(cx);
        true
    }
    pub fn commit_text(
        &mut self,
        request: &TextRequest,
        text: TextAnnotation,
        cx: &mut Context<Self>,
    ) -> bool {
        let result = self.editor.commit_text(request, text);
        self.sync_text(cx);
        self.changed(cx);
        result
    }
    fn sync_text(&mut self, cx: &mut Context<Self>) {
        let before = self.text.is_some();
        self.text = self.editor.text_request();
        if before != self.text.is_some() {
            cx.emit(CanvasEvent::TextEditing(self.text.is_some()))
        }
    }
    pub fn requires_frame(&self) -> bool {
        let needs = |item: &lexift_annotation::Object| {
            matches!(item.extra, Extra::Magnifier { .. })
                || matches!(&item.extra,Extra::Mosaic(settings) if settings.strength>0)
        };
        self.editor.session().objects.iter().any(needs) || self.editor.draft().is_some_and(needs)
    }
    pub(crate) fn finish_parameter_drag(&mut self, commit: bool) {
        if self.parameter_drag.take().is_some() {
            let session = self.editor.session_mut();
            if commit {
                session.finish_drag()
            } else {
                session.cancel_drag()
            }
        }
    }
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn projected_presets_survive_only_picture_revisions(cx: &mut TestAppContext) {
        let bounds = Rect::new(-400, 10, 0, 250);
        for host in [
            Host::Image,
            Host::Pin,
            Host::Desktop,
            Host::Screenshot,
            Host::Recording,
        ] {
            let canvas = cx.new(|cx| Canvas::new(vec![(bounds, 1.25)], host, cx));
            canvas.update(cx, |canvas, cx| {
                let mut session = Session::new();
                session.image_source = Some(bounds);
                session.image_pixel_parameters = true;
                canvas.restore(session.clone(), cx);
                canvas.set_tool(Tool::Pencil, cx);
                canvas.editor.settings_mut().style.width = 17.;
                assert!(canvas.begin((-350., 55.), 1., cx));
                assert!(canvas.dragging());
                canvas.replay_picture(session.clone(), cx);
                assert!(!canvas.dragging());
                canvas.set_tool(Tool::Pencil, cx);
                let expected = if matches!(host, Host::Image | Host::Pin) {
                    17.
                } else {
                    12.
                };
                assert_eq!(canvas.editor.settings().style.width, expected);
                assert!(!canvas.editor.session().can_undo());
                canvas.restore(session, cx);
                canvas.set_tool(Tool::Pencil, cx);
                assert_eq!(canvas.editor.settings().style.width, 12.);
            });
        }
    }
}

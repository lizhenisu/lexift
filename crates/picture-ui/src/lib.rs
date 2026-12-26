//! Window-local image editing. The app owns native window roles, desktop
//! capture, file dialogs, clipboard publication and pin movement.
mod events;
mod geometry;
mod interaction;
mod labels;
mod live;
pub use live::{LiveFrame, LivePause};
mod manager;
mod menu;
pub use manager::{Locator, Manage, PinManager, PinRow};
mod text;
pub use menu::{PinCommand, PinMenu, PinMenuEvent, menu_placement, pin_menu_bounds};
pub use text::{TextCommand, TextPin};
mod rendering;
mod save;
#[cfg(feature = "native-tests")]
pub mod timing;
pub use save::{SaveEvent, SaveOptions, SavePreview, SaveReply, Thumbnail};
#[cfg(test)]
mod tests;
mod view;

pub use events::{Outcome, Output, OutputKind, PictureEvent};
pub use geometry::editor_size;
pub use lexift_picture::{Document, Snapshot};
pub type PinView = PictureEditor;

use geometry::Layout;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription,
    Window,
};
pub use interaction::DimensionClipboard;
use interaction::{Draft, Gesture};
use lexift_annotation::{Key, Session, Tool};
use lexift_annotation_ui::{Action, Canvas, CanvasEvent, EditInput, Host, Toolbar, ToolbarEvent};
use lexift_picture::{Change, Error, PinAction, PinId, PinState, Screen};
use lexift_ui::Appearance;
use rendering::{Installed, Job, Running};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// The document is authoritative for committed outputs. Canvas owns only
/// drawing gestures, reversible style changes and transient selection.
pub struct PictureEditor {
    document: Document,
    saved: Snapshot,
    dirty: bool,
    canvas: Entity<Canvas>,
    toolbar: Entity<Toolbar>,
    toolbar_position: Option<[f32; 2]>,
    tools: bool,
    selected_tool: Tool,
    hide_marks: bool,
    focus: FocusHandle,
    pin: Option<PinId>,
    pin_state: Option<PinState>,
    screen: Option<Screen>,
    editing: bool,
    layout: Layout,
    gesture: Option<Gesture>,
    stage_cursor: gpui_kit::CursorStyle,
    draft: Option<Draft>,
    dimensions: Option<Arc<dyn DimensionClipboard>>,
    edit_input: Option<EditInput>,
    confirm_close: bool,
    after_save: bool,
    next_output: u64,
    pending: Option<Output>,
    copy_delay: Option<gpui_kit::Task<()>>,
    retry: Option<OutputKind>,
    enabled: HashSet<OutputKind>,
    skip_canvas: u64,
    running: Option<Running>,
    queued: Option<Job>,
    installed: Option<Installed>,
    live: Option<live::Channel>,
    proposed: bool,
    render_epoch: u64,
    #[cfg(feature = "native-tests")]
    probe: timing::Probe,
    #[cfg(feature = "native-tests")]
    pending_paint: Option<u64>,
    error: Option<Error>,
    postponed: Option<PinCommand>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for PictureEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl PictureEditor {
    pub fn new(document: Document, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(
            document,
            None,
            #[cfg(feature = "native-tests")]
            timing::Probe::default(),
            window,
            cx,
        )
    }
    #[cfg(feature = "native-tests")]
    pub fn measured(
        document: Document,
        probe: timing::Probe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(document, None, probe, window, cx)
    }
    pub fn pin(
        id: PinId,
        document: Document,
        state: PinState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(
            document,
            Some((id, state)),
            #[cfg(feature = "native-tests")]
            timing::Probe::default(),
            window,
            cx,
        )
    }
    fn build(
        document: Document,
        pin: Option<(PinId, PinState)>,
        #[cfg(feature = "native-tests")] probe: timing::Probe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let layout = Layout::new(&document, window, pin.map(|(_, s)| s), false);
        let host = if pin.is_some() {
            Host::Pin
        } else {
            Host::Image
        };
        let canvas = cx.new(|cx| {
            let mut canvas = Canvas::new(document.frozen().monitors(), host, cx);
            canvas.restore(document.session().clone(), cx);
            canvas
        });
        let toolbar = cx.new(|cx| Toolbar::new(canvas.clone(), window, cx));
        let drawing = cx.subscribe_in(
            &canvas,
            window,
            |this, _, event: &CanvasEvent, window, cx| {
                this.on_drawing(*event, window, cx);
            },
        );
        let tools = cx.subscribe_in(
            &toolbar,
            window,
            |this, _, event: &ToolbarEvent, window, cx| {
                this.on_toolbar(*event, window, cx);
            },
        );
        let bounds = cx.observe_window_bounds(window, |this, window, cx| {
            this.resize(window, cx);
        });
        let focus = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.resize(window, cx);
                this.layout.end_placement();
            } else {
                this.release_gesture(cx);
                if let Some(Draft::Resize(form)) = &mut this.draft {
                    form.deactivate();
                    cx.notify();
                }
            }
        });
        let theme = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        let keys = Self::shortcuts(window, cx);
        let release = cx.on_release(|this, cx| {
            #[cfg(feature = "native-tests")]
            this.probe.mark(0, "closing");
            this.release_live(cx);
            this.cancel_output();
            this.stop_rendering();
            this.drop_pixels(cx);
        });
        let skip_canvas = canvas.read(cx).revision();
        let saved = document.snapshot();
        let mut this = Self {
            document,
            saved,
            dirty: false,
            canvas,
            toolbar,
            toolbar_position: None,
            tools: false,
            selected_tool: Tool::Pencil,
            hide_marks: pin.is_some_and(|(_, s)| s.marks_hidden),
            focus: cx.focus_handle(),
            pin: pin.map(|(id, _)| id),
            pin_state: pin.map(|(_, s)| s),
            screen: pin.map(|(_, s)| s.placement.screen()),
            editing: false,
            layout,
            gesture: None,
            stage_cursor: gpui_kit::CursorStyle::Arrow,
            draft: None,
            dimensions: None,
            edit_input: None,
            confirm_close: false,
            after_save: false,
            next_output: 0,
            pending: None,
            copy_delay: None,
            retry: None,
            enabled: OutputKind::ALL.into_iter().collect(),
            skip_canvas,
            running: None,
            queued: None,
            installed: None,
            live: None,
            proposed: false,
            render_epoch: 0,
            #[cfg(feature = "native-tests")]
            probe,
            #[cfg(feature = "native-tests")]
            pending_paint: None,
            error: None,
            postponed: None,
            _subscriptions: vec![drawing, tools, bounds, focus, theme, release, keys],
        };
        this.sync_actions(cx);
        this.adjust_toolbar(cx);
        this.request_frame(cx);
        this
    }
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
    }
    pub fn pin_id(&self) -> Option<PinId> {
        self.pin
    }
    pub fn editing(&self) -> bool {
        self.editing
    }
    pub fn dirty(&self) -> bool {
        self.dirty
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.proposed || self.reading_pan()
    }
    /// A passive pin owns drag gestures and output jobs in this view.
    /// Hidden and click-through pins must remain eligible for group restore.
    pub fn can_change_pin_visibility(&self) -> bool {
        self.pin.is_some() && !self.editing && !self.busy() && self.gesture.is_none()
    }
    fn recognition_request(&self) -> Option<u64> {
        self.pending
            .as_ref()
            .filter(|job| job.kind.recognizes())
            .map(|job| job.id)
    }
    pub fn recognizing(&self) -> bool {
        self.recognition_request().is_some()
    }
    fn reading_pan(&self) -> bool {
        matches!(self.gesture, Some(Gesture::Pan { reading: true, .. }))
    }
    fn browsing_during_ocr(&self) -> bool {
        self.recognizing() || self.reading_pan()
    }
    fn navigation_blocked(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|op| !op.kind.recognizes())
            || self.proposed
            || self.pin_state.is_some_and(|p| !p.interactive())
    }
    fn recognition_blocked(&self, cx: &App) -> bool {
        self.blocked()
            || self.confirm_close
            || self.draft.is_some()
            || self.gesture.is_some()
            || self.live.is_some()
            || self.toolbar.read(cx).busy(cx)
            || self
                .edit_input
                .as_ref()
                .is_some_and(|t| t.field.read(cx).is_composing() || t.too_long(cx))
    }
    fn request_recognition(
        &mut self,
        kind: OutputKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.settle_recognition_input(kind, window, cx) && self.output(kind, cx)
    }
    fn settle_recognition_input(
        &mut self,
        kind: OutputKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !kind.recognizes() || !self.output_enabled(kind) || self.recognition_blocked(cx) {
            return false;
        }
        if self.edit_input.is_some() {
            self.close_text(true, cx);
            if self.edit_input.is_some() {
                return false;
            }
            self.focus.focus(window, cx);
        }
        self.toolbar
            .update(cx, |bar, cx| bar.commit_for_recording(window, cx))
    }
    pub fn ready(&self) -> bool {
        self.installed.is_some() || self.live.is_some()
    }
    pub fn scale(&self) -> f64 {
        self.layout.view.scale
    }
    pub fn pending_close(&self) -> bool {
        self.confirm_close
    }
    pub fn set_screen(&mut self, screen: Screen, _cx: &mut Context<Self>) {
        self.screen = Some(screen);
    }
    pub fn set_marks_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.hide_marks != hidden {
            self.hide_marks = hidden;
            self.request_frame(cx);
        }
    }
    pub fn rollback_pin(&mut self, last: &Snapshot, error: Error, cx: &mut Context<Self>) {
        if self.pin.is_none() {
            return;
        }
        self.stop_output(cx);
        self.stop_rendering();
        if self
            .document
            .accept_annotations(&self.document.snapshot(), last.session().clone())
            .is_ok()
        {
            self.restore_canvas(cx);
            if let Ok(projection) = last.projection() {
                self.layout.reset_projection(projection);
            }
            self.request_frame(cx);
        }
        self.fail(error, cx);
    }
    pub fn set_pin_state(&mut self, state: PinState, cx: &mut Context<Self>) {
        if self.pin.is_none() {
            return;
        }
        let active = self.hide_marks != state.marks_hidden;
        self.pin_state = Some(state);
        self.hide_marks = state.marks_hidden;
        self.screen = Some(state.placement.screen());
        if !state.interactive() {
            self.release_gesture(cx);
        }
        if active {
            if self.passive_state().is_some()
                && let Ok(projection) = self.document.pin_projection(self.hide_marks)
            {
                self.layout.reset_projection(projection);
            }
            self.request_frame(cx);
        }
        cx.notify();
    }
    /// A delayed end-edit request cannot displace a newer modal draft.
    pub fn editing_text(&self) -> bool {
        self.edit_input.is_some()
    }
    pub fn set_editing(&mut self, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.pin.is_none() || self.editing == editing {
            return;
        }
        if !editing {
            self.close_text(true, cx);
            if self.edit_input.is_some() {
                return;
            }
            self.cancel_gesture(cx);
            self.dismiss_draft(cx);
            self.sync_document(cx);
        }
        self.editing = editing;
        self.tools = editing;
        self.set_tool(
            if editing {
                self.selected_tool
            } else {
                Tool::Select
            },
            cx,
        );
        if editing {
            if self.hide_marks {
                cx.emit(PictureEvent::PinAction(PinAction::HideMarks(false)));
            }
            self.focus.focus(window, cx);
        }
        self.layout = Layout::new(&self.document, window, self.pin_state, self.editing);
        if editing {
            self.layout.end_placement();
        }
        if editing && let Some(command) = self.postponed.take() {
            self.menu_action(command, window, cx);
        }
        self.adjust_toolbar(cx);
        self.request_frame(cx);
        cx.notify();
    }
    fn blocked(&self) -> bool {
        self.busy() || self.pin_state.is_some_and(|state| !state.interactive())
    }
    fn passive_state(&self) -> Option<PinState> {
        self.pin_state.filter(|_| !self.editing)
    }
    fn passive_copy(&self) -> Option<u64> {
        self.passive_state().filter(|state| state.interactive())?;
        self.pending
            .as_ref()
            .filter(|job| job.kind == OutputKind::Copy && !job.cancelled())
            .map(|job| job.id)
    }
    fn locked(&self) -> bool {
        self.pin_state.is_some_and(|p| p.policy.locked)
    }
    fn sync_actions(&self, cx: &mut Context<Self>) {
        self.toolbar.update(cx, |bar, cx| bar.set_actions(&[], cx));
    }
    fn show_tool_surface(&self) -> bool {
        self.tools
            && self.draft.is_none()
            && self.edit_input.is_none()
            && !self.browsing_during_ocr()
    }
    fn adjust_toolbar(&mut self, cx: &mut Context<Self>) {
        let width = (self.layout.width() - 24.).max(264.);
        self.toolbar
            .update(cx, |bar, cx| bar.set_max_width(width, cx));
    }
    fn toolbar_bounds(&self, cx: &App) -> [f32; 4] {
        let size = self.toolbar.read(cx).preferred_size();
        let w = size.width.as_f32();
        let h = size.height.as_f32();
        let [x, y] = self.toolbar_position.unwrap_or_else(|| {
            [
                (self.layout.width() - w) / 2.,
                geometry::toolbar_top(
                    self.layout.view.size[1],
                    self.layout.projection.size[1],
                    self.layout.dpi,
                    h,
                ),
            ]
        });
        [
            x.clamp(0., (self.layout.width() - w).max(0.)),
            y.clamp(0., (self.layout.height() - h).max(0.)),
            w,
            h,
        ]
    }
    fn on_toolbar(&mut self, event: ToolbarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ToolbarEvent::Resized(_) => cx.notify(),
            ToolbarEvent::MoveBy(delta) => {
                let [x, y, _, _] = self.toolbar_bounds(cx);
                self.toolbar_position = Some([x + delta.x.as_f32(), y + delta.y.as_f32()]);
                cx.notify();
            }
            ToolbarEvent::Action(action) => match action {
                Action::Save => {
                    self.output(OutputKind::Save, cx);
                }
                Action::Ocr => {
                    self.request_recognition(OutputKind::Ocr, window, cx);
                }
                Action::Copy => {
                    self.output(OutputKind::Copy, cx);
                }
                Action::Pin => {
                    self.output(OutputKind::Pin, cx);
                }
                Action::Close => self.request_close(window, cx),
                _ => {}
            },
        }
    }

    fn on_drawing(&mut self, event: CanvasEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            CanvasEvent::Changed { revision } => {
                if revision <= self.skip_canvas || revision != self.canvas.read(cx).revision() {
                    return;
                }
                if self.canvas.read(cx).editor().has_draft() {
                    if !self.canvas.read(cx).text_editing() {
                        self.request_drawing(cx);
                    }
                } else {
                    let changed = self.sync_document(cx);
                    if changed
                        || self
                            .installed
                            .as_ref()
                            .is_some_and(|frame| frame.provisional)
                        || self.queued.is_some()
                        || self.running.is_some()
                    {
                        self.request_frame(cx);
                    }
                }
                cx.notify();
            }
            CanvasEvent::ToolChanged(tool) => {
                if tool != Tool::Select {
                    self.selected_tool = tool;
                }
                if self.hide_marks && tool != Tool::Select {
                    if self.pin.is_some() {
                        cx.emit(PictureEvent::PinAction(PinAction::HideMarks(false)))
                    } else {
                        self.hide_marks = false;
                        self.request_frame(cx);
                    }
                }
                cx.notify();
            }
            CanvasEvent::TextEditing(open) => {
                if open {
                    self.mount_text(window, cx);
                } else {
                    self.edit_input = None;
                }
                cx.notify();
            }
        }
    }
    fn sync_document(&mut self, cx: &mut Context<Self>) -> bool {
        let canvas = self.canvas.read(cx);
        let document = canvas.editor().session();
        if canvas.editor().has_draft() || content_equal(self.document.session(), document) {
            return false;
        }
        let baseline = self.document.snapshot();
        let old = baseline.session();
        if self.locked()
            && (old.image_crop != document.image_crop
                || old.image_scale != document.image_scale
                || old.image_orientation != document.image_orientation)
        {
            self.restore_canvas(cx);
            self.fail(Error::Locked, cx);
            return false;
        }
        match self
            .document
            .accept_annotations(&baseline, document.clone())
        {
            Ok(()) => {
                self.committed(cx);
                true
            }
            Err(error) => {
                self.fail(error, cx);
                false
            }
        }
    }
    fn committed(&mut self, cx: &mut Context<Self>) {
        if self
            .pending
            .as_ref()
            .is_some_and(|job| !self.document.current(&job.snapshot))
        {
            self.stop_output(cx);
        }
        self.retry = None;
        self.dirty = !content_equal(self.saved.session(), self.document.session());
        cx.emit(PictureEvent::Changed {
            revision: self.document.revision(),
        });
    }
    fn restore_canvas(&mut self, cx: &mut Context<Self>) {
        let session = self.document.session().clone();
        self.skip_canvas = self.canvas.update(cx, |canvas, cx| {
            let current = canvas.tool();
            canvas.replay_picture(session, cx);
            canvas.set_tool(current, cx);
            canvas.revision()
        });
    }
    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if self.edit_input.is_some() {
            return;
        }
        self.canvas.update(cx, |canvas, cx| {
            canvas.set_tool(tool, cx);
        });
    }
}
fn content_equal(a: &Session, b: &Session) -> bool {
    a.objects == b.objects
        && a.image_source == b.image_source
        && a.image_crop == b.image_crop
        && a.image_scale == b.image_scale
        && a.image_orientation == b.image_orientation
        && a.image_color == b.image_color
        && a.watermark == b.watermark
        && a.watermark_erased == b.watermark_erased
        && a.spotlight_opacity == b.spotlight_opacity
        && a.spotlight_erased == b.spotlight_erased
        && a.image_mask == b.image_mask
        && a.image_corner_radius == b.image_corner_radius
        && a.screenshot_decoration == b.screenshot_decoration
        && a.next_sequence == b.next_sequence
}

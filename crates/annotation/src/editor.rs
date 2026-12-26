//! UI-independent pointer capture, pending multi-click tools and keyboard editing.
mod pixels;
mod pointer;
use crate::{
    Bounds, Extra, Hit, Kind, Object, ObjectId, Rect, Session, Settings, Style, TextAnnotation,
    Tool, Watermark, annotation_sequence, annotation_text,
    drawing::{self, PendingState, Press, Progress, Release},
    eraser, magnifier_output_for_source,
};
pub use pointer::PointerRole;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

type Position = (f32, f32);
#[derive(Clone)]
pub struct TextRequest {
    pub at: Position,
    pub scale: f32,
    pub text: TextAnnotation,
    pub target: Option<ObjectId>,
    identity: Arc<()>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Escape,
    Backspace,
    Delete,
    Undo,
    Redo,
    ShiftUndo,
    Nudge(i32, i32),
    Tool(char),
}

enum Capture {
    Drawing(Box<Press>),
    Geometry {
        baseline: Box<Object>,
        handle: Option<usize>,
        caption_click: bool,
    },
    Erase(eraser::Press),
    PlaceSequence,
    Pending,
    Click(usize),
    Text,
}

struct Pointer {
    start: Position,
    scale: f32,
    capture: Capture,
}

const WIDTH_UNDO_GAP: Duration = Duration::from_secs(1);

struct ArrowWidth {
    id: ObjectId,
    last: Instant,
    merge_creation: bool,
}

pub struct Editor {
    session: Session,
    tool: Tool,
    tools: Vec<Settings>,
    views: Vec<(Rect, f32)>,
    pointer: Option<Pointer>,
    pending: PendingState,
    text: Option<TextRequest>,
    arrow_created: Option<(ObjectId, Instant)>,
    arrow_width: Option<ArrowWidth>,
}
impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}
impl Editor {
    pub fn new() -> Self {
        Self::from_session(Session::new())
    }
    pub fn from_session(mut session: Session) -> Self {
        session.set_edit_scope(Tool::Select.scope());
        let views = session.displays.iter().map(|&r| (r, 1.)).collect();
        Self {
            session,
            tool: Tool::Select,
            tools: Tool::ALL.iter().copied().map(Settings::for_tool).collect(),
            views,
            pointer: None,
            pending: PendingState::default(),
            text: None,
            arrow_created: None,
            arrow_width: None,
        }
    }
    pub fn set_monitors(&mut self, monitors: &[(Rect, f32)]) -> bool {
        if self.pointer.is_some()
            || monitors.is_empty()
            || monitors.len() > 64
            || monitors
                .iter()
                .any(|(r, s)| r.pixel_bytes().is_err() || !(0.25..=16.).contains(s))
        {
            return false;
        }
        self.session.displays = monitors.iter().map(|(r, _)| *r).collect();
        self.views = monitors.to_vec();
        true
    }
    pub fn tool(&self) -> Tool {
        self.tool
    }
    pub fn settings(&self) -> &Settings {
        &self.tools[self.tool as usize]
    }
    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.tools[self.tool as usize]
    }
    /// Restore just the drawing presets for a new revision of the same
    /// picture. Selection, pending gestures, text IDs and undo stay local.
    pub fn replay_picture(&mut self, session: Session) {
        let keep = self.session.image_pixel_parameters
            && session.image_pixel_parameters
            && session.image_source.is_some()
            && self.session.image_source == session.image_source;
        let mut next = Self::from_session(session);
        if keep {
            std::mem::swap(&mut next.tools, &mut self.tools);
            next.set_monitors(&self.views);
        }
        *self = next;
    }
    pub fn session(&self) -> &Session {
        &self.session
    }
    /// External edits invalidate in-flight handles and text callbacks.
    pub fn session_mut(&mut self) -> &mut Session {
        self.cancel();
        &mut self.session
    }
    pub fn set_tool(&mut self, tool: Tool) -> bool {
        if self.tool == tool {
            return false;
        }
        self.cancel();
        self.session.finish_rectangle_erase();
        self.session.selected = None;
        self.session.set_edit_scope(tool.scope());
        self.tool = tool;
        true
    }
    pub fn toggle_tool(&mut self, tool: Tool) {
        self.set_tool(if self.tool == tool {
            Tool::Select
        } else {
            tool
        });
    }
    pub fn selected(&self) -> Option<&Object> {
        self.session
            .selected
            .and_then(|i| self.session.objects.get(i))
            .filter(|o| self.session.can_edit(o))
    }
    pub fn dragging(&self) -> bool {
        self.pointer.is_some()
    }
    pub fn has_draft(&self) -> bool {
        self.dragging() || !self.pending.is_none() || self.text.is_some()
    }
    pub fn draft(&self) -> Option<&Object> {
        let press = match self.pointer.as_ref().map(|p| &p.capture) {
            Some(Capture::Drawing(press)) => Some(press.as_ref()),
            _ => None,
        };
        drawing::display_draft(press, &self.pending)
    }
    /// Current display, including the tentative last segment while hovering.
    pub fn preview(&self) -> Session {
        let mut visible = self.session.restored_image();
        if let Some(draft) = self.draft() {
            visible.add(draft.clone());
        }
        visible.selected = self.session.selected;
        visible.rectangle_erase = self.session.rectangle_erase.clone();
        visible
    }
    /// A best-effort display preview. For camera admission use the checked
    /// variant so a rejected privacy mask can never expose the source.
    pub fn recording_preview(&self) -> Session {
        self.try_recording_preview()
            .unwrap_or_else(|_| self.session.restored_image())
    }
    /// Include in-progress ink, while unconfirmed text and all interaction
    /// feedback remain on the excluded input surface.
    pub fn try_recording_preview(&self) -> crate::Result<Session> {
        let mut visible = self.session.restored_image();
        if let Some(draft) = self.draft().filter(|draft| draft.kind != Kind::Text)
            && !visible.add_recording_draft(draft.clone())
            && (draft.kind == Kind::MosaicBrush
                || (draft.bounds.width() >= 2. && draft.bounds.height() >= 2.))
        {
            return Err(crate::Error::new("Recording draft cannot be admitted"));
        }
        visible.selected = None;
        Ok(visible)
    }
    /// Export uses the committed polyline nodes only. Handles, hover and other
    /// transient controls never enter the export document.
    pub fn snapshot(&self) -> Session {
        self.export_snapshot(true)
    }
    /// Copy/save use committed marks only. Pinning also preserves the visible
    /// stroke while the pointer is held. Both use committed polyline nodes.
    pub fn export_snapshot(&self, include_stroke: bool) -> Session {
        let mut snapshot = self.session.restored_image();
        if let Some(line) = self.pending.polyline() {
            let confirmed = line.confirmed();
            if confirmed.points.len() >= 2 {
                snapshot.add(confirmed);
            }
        } else if include_stroke
            && let Some(Capture::Drawing(press)) = self.pointer.as_ref().map(|p| &p.capture)
            && press.info().kind != Kind::Magnifier
            && let Some(draft) = press.preview()
        {
            snapshot.add(draft.clone());
        }
        snapshot.selected = None;
        snapshot.screenshot_decoration = self.session.screenshot_decoration;
        snapshot
    }
    pub fn begin(&mut self, at: Position, scale: f32) -> bool {
        if self.pointer.is_some()
            || self.text.is_some()
            || !valid(at)
            || !(0.25..=16.).contains(&scale)
            || !self.settings().valid()
        {
            return false;
        }
        self.flush_width();
        self.arrow_created = None;
        let capture = if !self.pending.is_none() {
            Capture::Pending
        } else if matches!(self.tool, Tool::EraserRectangle | Tool::EraserBrush) {
            if self.views.is_empty() {
                let Some(bounds) = self.session.image_source else {
                    return false;
                };
                self.views.push((bounds, scale));
            }
            let diameter = self.settings().diameter
                * self.image_units(at).map_or(scale, |u| u.creation_scale());
            Capture::Erase(eraser::Press::begin(
                &mut self.session,
                at,
                self.tool == Tool::EraserBrush,
                diameter,
                scale,
                &self.views,
            ))
        } else if let Some(hit) = self.session.hit(at, scale) {
            let handle = match hit {
                Hit::Object(index) => {
                    self.session.selected = Some(index);
                    None
                }
                Hit::Handle(index) => Some(index),
            };
            let Some(object) = self.selected().cloned() else {
                return false;
            };
            if let Some(index) = handle.filter(|&i| is_action(object.kind, i)) {
                Capture::Click(index)
            } else {
                self.session.begin_drag();
                Capture::Geometry {
                    caption_click: handle.is_none() && object.on_sequence_caption(at),
                    baseline: Box::new(object),
                    handle,
                }
            }
        } else {
            let Some(kind) = self.tool.kind() else {
                return false;
            };
            self.session.selected = None;
            let mut settings = self.settings().clone();
            settings.style = self.source_style(at);
            let creation_scale = self.image_units(at).map_or(scale, |u| u.creation_scale());
            match kind {
                Kind::Text => Capture::Text,
                Kind::Sequence => {
                    let mut item = object(
                        at,
                        kind,
                        settings.style,
                        settings.sequence(self.session.next_sequence, creation_scale),
                    );
                    annotation_sequence::layout(&mut item);
                    self.session.begin_drag();
                    if !self.session.add(item) {
                        self.session.cancel_drag();
                        return false;
                    }
                    Capture::PlaceSequence
                }
                Kind::Polyline => {
                    self.pending.start_polyline(at, settings.style, &settings);
                    Capture::Pending
                }
                _ => Capture::Drawing(Box::new(Press::begin(
                    at,
                    kind,
                    settings.style,
                    if matches!(
                        kind,
                        Kind::MosaicArea
                            | Kind::MosaicBrush
                            | Kind::StickerArea
                            | Kind::StickerBrush
                    ) {
                        creation_scale
                    } else {
                        scale
                    },
                    &settings,
                ))),
            }
        };
        self.pointer = Some(Pointer {
            start: at,
            scale,
            capture,
        });
        true
    }
    pub fn update(&mut self, at: Position, constrain: bool) -> bool {
        if !valid(at) {
            return false;
        }
        let Some(pointer) = self.pointer.as_mut() else {
            let scale = self.scale_at(at);
            return self.pending.pointer_moved(at, scale, self.tool.kind());
        };
        let start = pointer.start;
        let scale = pointer.scale;
        let point = if constrain {
            constrained(start, at, self.tool)
        } else {
            at
        };
        match &mut pointer.capture {
            Capture::Drawing(press) => press.update(point, scale),
            Capture::Geometry {
                baseline,
                handle,
                caption_click,
            } => {
                if *caption_click {
                    // Do not move the object on incidental motion during a
                    // click. Crossing the threshold permanently selects drag
                    // semantics, even if the pointer returns to the origin.
                    if drawing::arrow_distance(start, at) <= 3. * scale {
                        return true;
                    }
                    *caption_click = false;
                }
                let mut next = baseline.as_ref().clone();
                if let Some(handle) = *handle {
                    next.edit_handle(handle, point, scale);
                } else {
                    next.move_from(start, point.0 - start.0, point.1 - start.1);
                }
                self.session.replace_selected_geometry(next);
            }
            Capture::Erase(press) => press.update(&mut self.session, point, &self.views),
            Capture::PlaceSequence => {
                if let Some(mut item) = self.selected().cloned() {
                    let center = item.bounds.center();
                    item.move_by(point.0 - center.0, point.1 - center.1);
                    self.session.replace_selected_geometry(item);
                }
            }
            Capture::Pending => {
                self.pending.pointer_moved(point, scale, self.tool.kind());
            }
            Capture::Click(_) | Capture::Text => {}
        }
        true
    }
    pub fn pointer_left(&mut self) -> bool {
        self.pending.pointer_left()
    }
    fn scale_at(&self, at: Position) -> f32 {
        let point = crate::Point {
            x: at.0.floor() as i32,
            y: at.1.floor() as i32,
        };
        self.views
            .iter()
            .find_map(|(r, s)| r.contains(point).then_some(*s))
            .unwrap_or(1.)
    }

    pub fn finish(&mut self, at: Position, constrain: bool) -> bool {
        if !valid(at) {
            self.cancel();
            return false;
        }
        if self.pointer.is_none() {
            return false;
        }
        self.update(at, constrain);
        let Pointer {
            start,
            scale,
            capture,
        } = self.pointer.take().expect("active pointer");
        let point = if constrain {
            constrained(start, at, self.tool)
        } else {
            at
        };
        match capture {
            Capture::Drawing(press) => match press.release(point, scale) {
                Some(Release::Add(object) | Release::StageMosaic(object)) => self.place(object),
                Some(Release::AwaitArrow(pending)) => {
                    self.pending.await_arrow(pending);
                    true
                }
                Some(Release::Magnifier {
                    source,
                    style,
                    values,
                }) => {
                    let extra = Extra::Magnifier {
                        output: magnifier_output_for_source(source, values.zoom),
                        zoom: values.zoom,
                        ellipse: values.lens_ellipse,
                        connector: values.connector,
                        erase_annotations: !values.include_annotations,
                        antialias: values.antialias,
                        shadow: values.shadow,
                    };
                    let mut lens = object(start, Kind::Magnifier, style, extra);
                    lens.bounds = source;
                    self.place(lens)
                }
                None => false,
            },
            Capture::Geometry {
                baseline,
                caption_click: true,
                ..
            } => {
                self.session.cancel_drag();
                self.edit_text(baseline.id, scale)
            }
            Capture::Geometry { .. } | Capture::PlaceSequence | Capture::Erase(_) => {
                self.session.finish_drag();
                true
            }
            Capture::Click(index) => {
                if drawing::arrow_distance(start, at) > 9. * scale {
                    return false;
                }
                self.action(index, scale)
            }
            Capture::Text => {
                self.request_text(start, scale, None);
                true
            }
            Capture::Pending => {
                if self.pending.arrow().is_some() {
                    return self
                        .pending
                        .release_arrow(point)
                        .is_some_and(|o| self.place(o));
                }
                let mut values = self.settings().clone();
                values.style = self.source_style(start);
                let progress = self.pending.place_polyline(
                    point,
                    scale,
                    Instant::now(),
                    values.style,
                    &values,
                );
                self.progress(progress)
            }
        }
    }
    fn place(&mut self, item: Object) -> bool {
        // Another hole must not reinstall a stale per-tool opacity after undo.
        let arrow = item.kind == Kind::Arrow;
        if !self.session.add(item) {
            return false;
        }
        self.arrow_created = self
            .selected()
            .filter(|_| arrow)
            .map(|item| (item.id, Instant::now()));
        true
    }
    fn progress(&mut self, event: Option<Progress>) -> bool {
        match event {
            Some(Progress::Retired(Some(item))) => self.place(*item),
            Some(_) => true,
            None => false,
        }
    }
    pub fn finish_polyline(&mut self) -> bool {
        if self.dragging() {
            return false;
        }
        let progress = self.pending.finish_polyline();
        self.progress(progress)
    }
    /// Resolve a screenshot command at key-down, before the host queues work.
    /// A late mouse-up must not change the document on retry or after Escape.
    pub fn prepare_output(&mut self, pin: bool) -> bool {
        if !self.has_draft() {
            return true;
        }
        if self.pending.polyline().is_some() && !self.dragging() {
            return self.finish_polyline();
        }
        let Some(Capture::Drawing(press)) = self.pointer.as_ref().map(|p| &p.capture) else {
            // Text, handle drags and two-click arrows own their input.
            return false;
        };
        if pin {
            if !matches!(
                press.info().kind,
                Kind::Arrow | Kind::Pencil | Kind::Rectangle | Kind::Ellipse
            ) {
                return false;
            }
            return self.finish_stroke();
        }
        self.pointer = None;
        true
    }
    /// Commit exactly the visible sample, even for a short arrow. Do not
    /// synthesize a new point or start the second half of a two-click tool.
    pub fn finish_stroke(&mut self) -> bool {
        let Some(Capture::Drawing(press)) = self.pointer.as_ref().map(|p| &p.capture) else {
            return false;
        };
        if press.info().kind == Kind::Magnifier {
            return false;
        }
        let item = press.preview().cloned();
        self.pointer = None;
        item.is_none_or(|object| self.place(object))
    }
    pub fn cancel(&mut self) -> bool {
        self.flush_width();
        self.arrow_created = None;
        let consumed = self.has_draft();
        if self.pointer.take().is_some() {
            self.session.cancel_drag();
        }
        self.text = None;
        self.pending.cancel();
        consumed
    }
    pub fn undo(&mut self) -> bool {
        if self.cancel() {
            return true;
        }
        self.session.undo()
    }
    pub fn redo(&mut self) -> bool {
        if self.cancel() {
            return true;
        }
        self.session.redo()
    }
    pub fn clear(&mut self) -> bool {
        self.cancel();
        self.session.clear_all()
    }
    pub fn delete(&mut self) -> bool {
        if self.has_draft() || self.selected().is_none() {
            return false;
        }
        self.flush_width();
        self.session.delete_selected();
        true
    }
    pub fn key(&mut self, key: Key, static_capture: bool) -> bool {
        if self.text.is_some() && key != Key::Escape {
            return false;
        }
        match key {
            Key::Escape => self.finish_polyline() || self.cancel(),
            Key::Backspace if !self.dragging() && self.pending.polyline().is_some() => {
                let progress = self.pending.backspace_polyline();
                self.progress(progress)
            }
            Key::Backspace | Key::Delete => self.delete(),
            Key::Undo => self.undo(),
            Key::Redo => self.redo(),
            Key::ShiftUndo if static_capture => {
                self.cancel();
                self.session.reset_annotations()
            }
            Key::ShiftUndo => self.redo(),
            Key::Nudge(dx, dy) => {
                self.flush_width();
                if self.has_draft() || (dx == 0 && dy == 0) || self.selected().is_none() {
                    return false;
                }
                let (x, y) = self.source_motion(dx, dy);
                self.session.update_selected(|item| item.move_by(x, y));
                true
            }
            Key::Tool(ch) if static_capture && !self.has_draft() => {
                Tool::shortcut(ch).is_some_and(|tool| self.tool == tool || self.set_tool(tool))
            }
            Key::Tool(_) => false,
        }
    }
    /// Consecutive wheel ticks on one selected arrow form a single undo step.
    pub fn arrow_wheel(&mut self, ticks: i32, at: Instant) -> bool {
        if ticks == 0 || self.tool != Tool::Arrow || self.has_draft() {
            return false;
        }
        let Some(item) = self.selected() else {
            let style = &mut self.settings_mut().style;
            style.width = (style.width + ticks as f32).clamp(1., 100.);
            return true;
        };
        if item.kind != Kind::Arrow {
            return false;
        }
        let id = item.id;
        let width = self.image_units(item.bounds.center()).map_or_else(
            || (item.style.width + ticks as f32).clamp(1., 100.),
            |u| u.width_after_ticks(item.style.width, ticks),
        );
        if self.arrow_width.as_ref().is_none_or(|active| {
            active.id != id || at.saturating_duration_since(active.last) >= WIDTH_UNDO_GAP
        }) {
            self.flush_width();
            let merge_creation = self
                .arrow_created
                .take()
                .is_some_and(|(created_id, created)| {
                    id == created_id && at.saturating_duration_since(created) < WIDTH_UNDO_GAP
                });
            self.session.begin_drag();
            self.arrow_width = Some(ArrowWidth {
                id,
                last: at,
                merge_creation,
            });
        } else if let Some(active) = &mut self.arrow_width {
            active.last = at;
        }
        self.session
            .update_selected(|item| item.style.width = width);
        true
    }
    pub fn flush_width(&mut self) {
        if let Some(active) = self.arrow_width.take() {
            if active.merge_creation {
                self.session.finish_arrow_width_drag(active.id);
            } else {
                self.session.finish_drag();
            }
        }
    }
    fn action(&mut self, index: usize, scale: f32) -> bool {
        let Some(item) = self.selected() else {
            return false;
        };
        match (item.kind, index) {
            (Kind::Sequence, 0 | 1) => {
                self.session.update_selected(|item| {
                    if let Extra::Sequence(s) = &mut item.extra {
                        s.value = if index == 0 {
                            s.value.saturating_add(1)
                        } else {
                            (s.value - 1).max(1)
                        };
                        annotation_sequence::layout(item);
                    }
                });
            }
            (Kind::Sequence, 2) | (Kind::Text, 1) => return self.delete(),
            (Kind::Sequence, 3) | (Kind::Text, 2) => self
                .session
                .update_selected(|item| item.toggle_text_arrow(scale)),
            (Kind::Sequence, 4) => return self.edit_text(item.id, scale),
            _ => return false,
        }
        true
    }
    pub fn owns_text(&self, request: &TextRequest) -> bool {
        self.text
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(&active.identity, &request.identity))
    }

    pub fn text_request(&self) -> Option<TextRequest> {
        self.text.clone()
    }
    fn request_text(&mut self, at: Position, scale: f32, item: Option<(ObjectId, TextAnnotation)>) {
        let (target, text) = item.map_or_else(
            || (None, self.settings().text.clone()),
            |(id, values)| (Some(id), values),
        );
        self.text = Some(TextRequest {
            at,
            scale,
            target,
            text,
            identity: Arc::new(()),
        });
    }
    pub fn edit_text(&mut self, id: ObjectId, scale: f32) -> bool {
        if self.has_draft() || !(0.25..=16.).contains(&scale) {
            return false;
        }
        let Some(index) = self.session.object_index(id) else {
            return false;
        };
        let item = &self.session.objects[index];
        if !self.session.can_edit(item) {
            return false;
        }
        let (b, mut text, intrinsic) = match &item.extra {
            Extra::Text(text) => (
                item.bounds,
                text.clone(),
                annotation_text::object_scale(item),
            ),
            Extra::Sequence(s) => (s.caption_bounds, s.caption.clone(), s.scale),
            _ => return false,
        };
        let origin = (b.left, b.top);
        let (at, scale) = if let Some(units) = self.image_units(item.bounds.center()) {
            units.text_to_panel(&mut text, intrinsic);
            (item.image_point(origin), intrinsic)
        } else {
            (origin, scale)
        };
        self.session.selected = Some(index);
        self.request_text(at, scale, Some((id, text)));
        true
    }
    /// Freeze the in-place text field into an isolated copy. Never commit,
    /// replace the active text request, or clear redo on the live document.
    pub fn snapshot_with_text(&self, request: &TextRequest, content: &str) -> Option<Session> {
        let current = self.text.as_ref()?;
        if !Arc::ptr_eq(&current.identity, &request.identity)
            || content.len() > crate::MAX_TEXT_BYTES
        {
            return None;
        }
        if current.target.is_none() && content.is_empty() {
            return Some(self.snapshot());
        }
        let mut scratch = Self::from_session(self.snapshot());
        scratch.tool = self.tool;
        scratch.tools.clone_from(&self.tools);
        scratch.views.clone_from(&self.views);
        scratch.session.set_edit_scope(self.tool.scope());
        scratch.session.selected = self.session.selected;
        scratch.text = Some(current.clone());
        let mut text = current.text.clone();
        text.content = content.to_owned();
        scratch
            .commit_text(request, text)
            .then(|| scratch.snapshot())
    }
    pub fn commit_text(&mut self, request: &TextRequest, mut text: TextAnnotation) -> bool {
        let Some(current) = self
            .text
            .as_ref()
            .filter(|r| Arc::ptr_eq(&r.identity, &request.identity))
        else {
            return false;
        };
        if !text.valid() {
            return false;
        }
        let at = current.at;
        let scale = current.scale;
        let target = current.target;
        self.text = None;
        if let Some(id) = target {
            let Some(item) = self.selected().filter(|item| item.id == id) else {
                return false;
            };
            if item.kind == Kind::Text && text.content.is_empty() {
                return self.delete();
            }
            if let Some(units) = self.image_units(item.bounds.center()) {
                let previous = match &item.extra {
                    Extra::Text(value) => value,
                    Extra::Sequence(seq) => &seq.caption,
                    _ => return false,
                };
                units.text_to_source(&mut text, Some(previous), scale);
            }
            self.session.update_selected(|item| match &mut item.extra {
                Extra::Text(_) => {
                    let bounds = annotation_text::text_bounds(at, &text, scale);
                    item.extra = Extra::Text(text);
                    item.set_text_layout(bounds);
                }
                Extra::Sequence(s) => {
                    s.caption = text;
                    annotation_sequence::layout(item);
                }
                _ => {}
            });
            true
        } else if !text.content.is_empty() {
            if let Some(units) = self.image_units(at) {
                units.text_to_source(&mut text, None, scale);
            }
            let mut item = object(
                at,
                Kind::Text,
                self.source_style(at),
                Extra::Text(text.clone()),
            );
            item.bounds = annotation_text::text_bounds(at, &text, scale);
            self.place(item)
        } else {
            false
        }
    }
    pub fn apply_watermark(&mut self, mut mark: Watermark) -> crate::Result<()> {
        let now = time::OffsetDateTime::now_local()
            .map_err(|_| crate::Error::new("Local time unavailable"))?;
        if mark.template.len() > crate::MAX_TEXT_BYTES {
            return Err(crate::Error::new("Watermark too long"));
        }
        mark.content = annotation_text::resolve_watermark_template(&mark.template, now);
        self.commit_watermark(mark)
    }
    /// A change to presentation is not another application of the template.
    /// Recover the exact text from the document, even across date changes.
    pub fn restyle_watermark(&mut self, mut mark: Watermark) -> crate::Result<()> {
        let current = self
            .session
            .watermark
            .as_ref()
            .filter(|w| w.template == mark.template)
            .ok_or_else(|| crate::Error::new("Watermark changed"))?;
        mark.content.clone_from(&current.content);
        self.commit_watermark(mark)
    }
    fn commit_watermark(&mut self, mut mark: Watermark) -> crate::Result<()> {
        if mark.template.len() > crate::MAX_TEXT_BYTES
            || mark.font_family.len() > 1024
            || !(5.0..=144.).contains(&mark.font_size)
            || mark.opacity > 100
        {
            return Err(crate::Error::new("Invalid watermark"));
        }
        mark.font_size = self.source_watermark_size(mark.font_size);
        if mark.content.len() > crate::MAX_TEXT_BYTES {
            return Err(crate::Error::new("Watermark too long"));
        }
        self.cancel();
        self.session
            .set_watermark((!mark.content.is_empty()).then_some(mark));
        Ok(())
    }
}
fn valid(at: Position) -> bool {
    at.0.abs() <= 16_777_216. && at.1.abs() <= 16_777_216.
}
fn object(at: Position, kind: Kind, style: Style, extra: Extra) -> Object {
    Object {
        image_basis: Default::default(),
        erased: vec![],
        id: ObjectId::DRAFT,
        bounds: Bounds::from_corners(at, at),
        kind,
        style,
        points: vec![],
        extra,
    }
}
fn is_action(kind: Kind, index: usize) -> bool {
    matches!((kind, index), (Kind::Sequence, 0..=4) | (Kind::Text, 1 | 2))
}
fn constrained((x, y): Position, (tx, ty): Position, tool: Tool) -> Position {
    let (dx, dy) = (tx - x, ty - y);
    if matches!(tool, Tool::Arrow | Tool::Polyline | Tool::HighlightLine) {
        let step = std::f32::consts::FRAC_PI_4;
        let angle = (dy.atan2(dx) / step).round() * step;
        let length = dx.hypot(dy);
        (x + angle.cos() * length, y + angle.sin() * length)
    } else if matches!(
        tool,
        Tool::Ellipse | Tool::Rectangle | Tool::SpotlightEllipse | Tool::SpotlightRectangle
    ) {
        let side = dx.abs().max(dy.abs());
        (x + dx.signum() * side, y + dy.signum() * side)
    } else {
        (tx, ty)
    }
}

//! Local resize draft. Never replace two pasted numbers with their concatenation.
use super::*;
use crate::labels::issue;
use gpui_kit::Task;

/// Supplied by the host. Read only after an explicit paste into a dimension
/// field. Only a matching, nonzero version can replace the original selection.
pub trait DimensionClipboard: Send + Sync {
    fn version(&self) -> Option<u32>;
    fn read(&self, version: u32) -> Option<String>;
}

pub(crate) struct Resize {
    pub model: ResizeDraft,
    pub width: Entity<InputState>,
    pub height: Entity<InputState>,
    pub problem: Option<Label>,
    offset: [f32; 2],
    moving: Option<([f32; 2], [f32; 2])>,
    paste: Option<(Arc<()>, Task<()>)>,
    _events: Vec<Subscription>,
}

impl Resize {
    pub fn reading(&self) -> bool {
        self.paste.is_some()
    }
    pub fn composing(&self, cx: &App) -> bool {
        self.width.read(cx).is_composing() || self.height.read(cx).is_composing()
    }
    pub fn can_apply(&self, cx: &App) -> bool {
        self.problem.is_none()
            && self.paste.is_none()
            && !self.composing(cx)
            && self.model.matches_fields(
                self.width.read(cx).value().as_ref(),
                self.height.read(cx).value().as_ref(),
            )
    }
    pub fn deactivate(&mut self) {
        self.paste = None;
        self.moving = None;
    }
    pub fn cycle(&self, window: &mut Window, cx: &mut App) {
        let next = if self.width.focus_handle(cx).is_focused(window) {
            &self.height
        } else {
            &self.width
        };
        next.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }
    pub fn reset(&mut self, window: &mut Window, cx: &mut App) {
        self.deactivate();
        self.model.reset();
        if let Ok([w, h]) = self.model.size() {
            self.width
                .update(cx, |f, cx| f.set_value(w.to_string(), window, cx));
            self.height
                .update(cx, |f, cx| f.set_value(h.to_string(), window, cx));
            self.problem = None;
        }
    }
    fn changed(&mut self, axis: Axis, window: &mut Window, cx: &mut App) {
        self.paste = None;
        if self.composing(cx) {
            return;
        }
        let (field, other) = match axis {
            Axis::Width => (&self.width, &self.height),
            Axis::Height => (&self.height, &self.width),
        };
        self.problem = match self.model.input(axis, field.read(cx).value().as_ref()) {
            Ok([w, h]) => {
                let n = if axis == Axis::Width { h } else { w };
                other.update(cx, |field, cx| field.set_value(n.to_string(), window, cx));
                None
            }
            Err(Error::InvalidSize) => Some(Label::PixelCount),
            Err(error) => Some(issue(error)),
        };
    }
    pub fn offset(&self, layout: &Layout) -> [f32; 2] {
        let mut position = self.offset;
        // Keep the card, including a wrapped validation message, in the
        // editor even after a cross-display move or a narrow resize.
        let width = (layout.width() - 410. - 24.).max(0.) * 0.5;
        let height = (layout.height() + geometry::HEADER + geometry::FOOTER - 276.).max(0.) * 0.5;
        position[0] = position[0].clamp(-width, width);
        position[1] = position[1].clamp(-height, height);
        position
    }
    pub fn start_drag(&mut self, at: [f32; 2], layout: &Layout) {
        self.moving = Some((at, self.offset(layout)));
    }
    pub fn drag(&mut self, at: [f32; 2], layout: &Layout) -> bool {
        let Some((anchor, original)) = self.moving else {
            return false;
        };
        self.offset = std::array::from_fn(|i| original[i] + at[i] - anchor[i]);
        self.offset = self.offset(layout);
        true
    }
    pub fn finish_drag(&mut self) {
        self.moving = None;
    }
    pub fn cancel_drag(&mut self) -> bool {
        if let Some((_, origin)) = self.moving.take() {
            self.offset = origin;
            return true;
        }
        false
    }
}

impl PictureEditor {
    pub fn set_dimension_clipboard(&mut self, reader: Arc<dyn DimensionClipboard>) {
        self.dimensions = Some(reader);
    }
    pub(crate) fn start_resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked() || self.locked() || self.draft.is_some() || self.edit_input.is_some() {
            return;
        }
        let [w, h] = self.document.size();
        let mut field = |n: u32| {
            let owner = cx.weak_entity();
            cx.new(|cx| {
                let id = cx.entity_id();
                InputState::new(window, cx)
                    .default_value(n.to_string())
                    .validate(move |text, cx| {
                        if text.len() <= 64 {
                            return true;
                        }
                        // Refuse oversized input without leaving Apply enabled
                        // for a previous, valid value behind the rejected edit.
                        let owner = owner.clone();
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |this, cx| {
                                if let Some(Draft::Resize(form)) = &mut this.draft
                                    && [form.width.entity_id(), form.height.entity_id()]
                                        .contains(&id)
                                {
                                    form.problem = Some(Label::PixelCount);
                                    form.paste = None;
                                    cx.notify();
                                }
                            });
                        });
                        false
                    })
            })
        };
        let width = field(w);
        let height = field(h);
        let mut events = Vec::new();
        for (entity, axis) in [(&width, Axis::Width), (&height, Axis::Height)] {
            events.push(
                cx.subscribe_in(entity, window, move |this, entity, event, window, cx| {
                    let Some(Draft::Resize(form)) = &mut this.draft else {
                        return;
                    };
                    if this.proposed || (&form.width != entity && &form.height != entity) {
                        return;
                    }
                    match event {
                        InputEvent::Change => {
                            form.changed(axis, window, cx);
                            this.error = None;
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } if form.can_apply(cx) => {
                            this.apply_draft(cx);
                            this.focus.focus(window, cx);
                        }
                        InputEvent::Blur if form.paste.is_some() => {
                            form.paste = None;
                            cx.notify();
                        }
                        _ => {}
                    }
                }),
            );
        }
        width.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        self.error = None;
        self.draft = Some(Draft::Resize(Box::new(Resize {
            width,
            height,
            model: self.document.resize_draft(),
            problem: None,
            offset: [0.; 2],
            moving: None,
            paste: None,
            _events: events,
        })));
        cx.notify();
    }

    pub(crate) fn paste_dimension(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(Draft::Resize(form)) = &mut self.draft else {
            return;
        };
        if self.proposed || form.composing(cx) || form.paste.is_some() {
            return;
        }
        let Some((input, axis)) = [(&form.width, Axis::Width), (&form.height, Axis::Height)]
            .into_iter()
            .find(|(f, _)| f.focus_handle(cx).is_focused(window))
        else {
            return;
        };
        let input = input.clone();
        let reader = self.dimensions.clone();
        let Some(stamp) = reader
            .as_deref()
            .and_then(|r| r.version())
            .filter(|v| *v != 0)
        else {
            form.problem = Some(Label::PasteSize);
            cx.notify();
            return;
        };
        let Some(reader) = reader else { return };
        let state = input.read(cx);
        let before = state.value();
        let selection = state.selected_range();
        let ticket = Arc::new(());
        let pending = ticket.clone();
        let task = cx.spawn_in(window, async move |owner, cx| {
            let source = reader.clone();
            let value = cx.background_spawn(async move { source.read(stamp) }).await;
            let _ = owner.update_in(cx, |this, w, cx| {
                let Some(Draft::Resize(form)) = &mut this.draft else {
                    return;
                };
                if !form
                    .paste
                    .as_ref()
                    .is_some_and(|(id, _)| Arc::ptr_eq(id, &ticket))
                {
                    return;
                }
                form.paste = None;
                cx.notify();
                let current = input.read(cx);
                if !w.is_window_active()
                    || !input.focus_handle(cx).is_focused(w)
                    || current.is_composing()
                    || current.value() != before
                    || current.selected_range() != selection
                {
                    return;
                }
                let Some(value) = value.filter(|v| {
                    reader.version() == Some(stamp)
                        && !v.is_empty()
                        && v.len() <= 64
                        && !v.chars().any(char::is_control)
                }) else {
                    form.problem = Some(Label::PasteSize);
                    return;
                };
                input.update(cx, |field, cx| field.replace(value, w, cx));
                form.changed(axis, w, cx);
                this.error = None;
            });
        });
        form.paste = Some((pending, task));
        cx.notify();
    }
}

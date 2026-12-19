use super::*;
use interaction::CropDrag;

impl Editor {
    pub(super) fn range(&self) -> Range {
        match self.drag {
            Some(Drag::Trim { draft, .. }) => draft,
            _ => self.current.edit.range,
        }
    }
    pub(super) fn step(&mut self, delta: i64, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let range = self.current.edit.range;
        let base = match self.handle {
            Handle::Start => range.start,
            Handle::End => range.end,
            Handle::Position => self.current.index,
        };
        let position = base.saturating_add_signed(delta).min(self.info.frames);
        let (next, index) = self.handle.at(range, position);
        self.current.edit.range = next;
        self.current.index = index;
        self.current.playing = false;
        self.request(cx)
    }
    fn crop_point(&self, p: Point<Pixels>) -> ((f32, f32), f32) {
        let stage = self.stage.get();
        let factor = self.info.width as f32 / stage.size.width.as_f32().max(1.);
        let d = p - stage.origin;
        ((d.x.as_f32() * factor, d.y.as_f32() * factor), factor)
    }
    pub(super) fn stage_down(
        &mut self,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A new physical press can follow a lost capture whose button-up
        // went to another application. Never attach it to an old draft.
        self.cancel_drag(cx);
        if self.waiting || self.saving != SaveState::Idle {
            return;
        }
        self.focus.focus(w, cx);
        self.handle = Handle::Position;
        if let Some(crop) = self.draft {
            if !self.stage.get().contains(&e.position) {
                return;
            }
            let (point, factor) = self.crop_point(e.position);
            self.drag = Some(Drag::Crop(CropDrag::new(
                crop,
                point,
                w.rem_size().as_f32() * factor * 0.45,
            )));
        } else {
            self.toggle(cx)
        }
    }
    fn frame_at(&self, x: Pixels) -> u64 {
        let b = self.track.get();
        let f = (x - b.origin.x).as_f32() / b.size.width.as_f32().max(1.);
        (f64::from(f.clamp(0., 1.)) * self.info.frames as f64).round() as u64
    }
    pub(super) fn track_down(
        &mut self,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_drag(cx);
        if !self.editable() {
            return;
        }
        self.focus.focus(w, cx);
        let area = self.track.get();
        let range = self.current.edit.range;
        let dx = (e.position.x - area.origin.x).as_f32();
        let to_x = |i: u64| area.size.width.as_f32() * (i as f64 / self.info.frames as f64) as f32;
        let (a, b) = (to_x(range.start), to_x(range.end));
        let reach = w.rem_size().as_f32();
        let handle = if e.position.y < area.origin.y || dx < a - reach || dx > b + reach {
            Handle::Position
        } else if dx <= a && a - dx <= reach {
            Handle::Start
        } else if dx >= b && dx - b <= reach {
            Handle::End
        } else {
            Handle::Position
        };
        let previous_handle = std::mem::replace(&mut self.handle, handle);
        self.drag = Some(Drag::Trim {
            handle,
            previous_handle,
            original: self.current,
            draft: range,
            offset: match handle {
                Handle::Start => px(dx - a),
                Handle::End => px(dx - b),
                Handle::Position => px(0.),
            },
        });
        self.current.playing = false;
        self.drag_to(e.position, cx);
    }
    pub(super) fn drag_to(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        match self.drag {
            Some(Drag::Crop(d)) => {
                self.draft = Some(d.at(self.crop_point(p).0, (self.info.width, self.info.height)));
                cx.notify();
            }
            Some(Drag::Trim {
                handle,
                previous_handle,
                original,
                offset,
                ..
            }) => {
                let (draft, index) = handle.at(original.edit.range, self.frame_at(p.x - offset));
                self.drag = Some(Drag::Trim {
                    handle,
                    previous_handle,
                    original,
                    draft,
                    offset,
                });
                if index != self.current.index
                    || original.playing && self.current.request == original.request
                {
                    self.current.index = index;
                    // Render the proposed range but do not commit it before mouse-up.
                    self.request(cx);
                } else {
                    cx.notify()
                }
            }
            None => {}
        }
    }
    /// The platform tracks each window's own press before GPUI handles a
    /// nested capture change. A late mouse-up alone is not a commit signal.
    pub(super) fn active_drag(&mut self, w: &Window, cx: &mut Context<Self>) -> bool {
        if self.drag.is_some() && (self.drag_cancelled)(w) {
            self.cancel_drag(cx);
        }
        self.drag.is_some()
    }
    pub(super) fn up(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.active_drag(w, cx) {
            return;
        }
        self.drag_to(e.position, cx);
        if let Some(Drag::Trim {
            handle,
            original,
            draft,
            ..
        }) = self.drag.take()
        {
            self.current.edit.range = draft;
            self.current.playing = handle == Handle::Position && original.playing;
            self.request(cx);
        }
        cx.notify();
    }
    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Crop(drag)) => {
                self.draft = Some(drag.origin());
                cx.notify();
            }
            Some(Drag::Trim {
                original,
                previous_handle,
                ..
            }) => {
                self.handle = previous_handle;
                self.current = View {
                    request: self.current.request,
                    ..original
                };
                self.request(cx);
            }
            None => {}
        }
    }
}

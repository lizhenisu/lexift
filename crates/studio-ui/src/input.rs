use super::*;

#[cfg(test)]
mod live_pin_tests;
#[cfg(test)]
mod output_tests;

// GPUI normalizes Shift + a digit to its printable character on Windows.
// Consult the active keyboard layout so the number row keeps the same order
// across locales. The live modifier check keeps unshifted keypad keys out.
fn drawing_key(event: &KeyDownEvent, shift_down: bool, cx: &App) -> Option<char> {
    let key = &event.keystroke;
    let m = key.modifiers;
    if m.control || m.platform || m.alt || !(m.shift || shift_down) || key.key.chars().count() != 1
    {
        return None;
    }
    "1234567890-=".chars().find(|c| {
        if m.shift && key.key.starts_with(*c) {
            return true;
        }
        let binding = cx.keyboard_mapper().map_key_equivalent(
            Keystroke {
                modifiers: Modifiers::shift(),
                key: c.to_string(),
                key_char: None,
            },
            true,
        );
        let raw = binding.inner();
        raw.key == key.key && raw.modifiers == m
    })
}

fn arrows(key: &str) -> Option<(i32, i32)> {
    Some(match key {
        "left" => (-1, 0),
        "right" => (1, 0),
        "up" => (0, -1),
        "down" => (0, 1),
        _ => return None,
    })
}

impl Board {
    fn hit_screen(&self, p: Physical) -> Option<usize> {
        self.selection
            .frozen()
            .frames()
            .iter()
            .position(|f| f.bounds().contains(p))
    }

    pub(super) fn follow(&mut self, p: Physical) {
        self.pointer = p;
        if let Some(host) = self.hit_screen(p)
            && host != self.host
        {
            self.host = host;
        }
    }

    pub(super) fn request(&mut self, action: Action, cx: &mut Context<Self>) {
        if !self.active() || self.selection.busy() || self.menu.is_some() || self.confirm_reset {
            return;
        }
        if self.multiple.is_some() {
            return;
        }
        let action = if self.picking {
            match action {
                Action::Copy | Action::Save | Action::SaveRegion => Action::SaveRegion,
                Action::Size | Action::Back => action,
                _ => return,
            }
        } else {
            action
        };
        if self.historical
            && matches!(
                action,
                Action::Refresh | Action::Record | Action::Scroll | Action::LivePin
            )
        {
            self.note(
                "请先按句号键回到本次画面",
                "Press . to return to the current screen",
                cx,
            );
            return;
        }
        if action == Action::LivePin {
            // Only rectangle and window modes can use a hover target. An
            // unfinished outline must never turn into an entire live window.
            if self.selection.confirmed().is_none()
                && matches!(self.selection.mode(), Mode::Freehand | Mode::Polygon)
            {
                self.cancel(cx);
                return;
            }
            if self.selection.dragging() {
                return;
            }
        }
        if matches!(action, Action::Frame { .. } | Action::Refresh) && !self.can_change_frame(cx) {
            return;
        }
        if matches!(
            action,
            Action::Copy | Action::Save | Action::QuickSave | Action::Pin
        ) && !self
            .canvas
            .update(cx, |c, cx| c.prepare_output(action == Action::Pin, cx))
        {
            return;
        }
        let discard = matches!(
            action,
            Action::Back | Action::Frame { .. } | Action::Scroll | Action::LivePin
        ) && (self.canvas.read(cx).has_content()
            || self.canvas.read(cx).editor().has_draft());
        let small = action == Action::Pin
            && self.confirm_pin
            && self
                .selection
                .bounds()
                .is_some_and(|r| r.width().min(r.height()) < 24);
        if discard || small {
            self.confirm_reset = true;
            self.deferred = Some(action);
            self.remember_pin = false;
        } else if action == Action::Back {
            self.reset_region(cx);
        } else {
            cx.emit(Event::Requested(action));
        }
        cx.notify();
    }

    pub fn remember_pin(&self) -> bool {
        self.remember_pin
    }
    pub(super) fn decide(&mut self, accept: bool, cx: &mut Context<Self>) {
        self.confirm_reset = false;
        if let Some(action) = self.deferred.take().filter(|_| accept) {
            if action == Action::Back {
                self.reset_region(cx)
            } else {
                cx.emit(Event::Requested(action))
            }
        } else {
            self.remember_pin = false
        }
        cx.notify()
    }
    pub(super) fn reset_region(&mut self, cx: &mut Context<Self>) {
        self.confirm_reset = false;
        self.selection.reset();
        self.canvas.update(cx, |v, cx| {
            v.restore(Default::default(), cx);
            v.set_tool(Tool::Select, cx);
        });
        self.bars = true;
        self.notice = None;
        self.inspect(cx);
        cx.notify();
    }

    pub(super) fn press(&mut self, p: Physical, scale: f32, double: bool, cx: &mut Context<Self>) {
        if !self.active() || self.selection.busy() || self.confirm_reset || self.menu.is_some() {
            return;
        }
        self.notice = None;
        self.alt_only = false;
        self.shift_only = false;
        self.follow(p);
        if self.multiple.is_some() {
            self.batch_press(p, scale, cx);
            return;
        }
        let drawing = self.selection.confirmed().is_some()
            && self.selection.adjustment().is_none()
            && self.canvas.read(cx).tool() != Tool::Select;
        if drawing {
            if self.selection.confirmed().is_some_and(|r| r.contains(p)) {
                self.canvas
                    .update(cx, |v, cx| v.begin((p.x as f32, p.y as f32), scale, cx));
            }
            return;
        }
        if double {
            let was_drawing = self.selection.mode() == Mode::Polygon
                && (self.selection.confirmed().is_none() || self.selection.adjustment().is_some());
            match self.selection.double_click(p) {
                Ok(true) if !was_drawing => self.request(Action::Copy, cx),
                Ok(true) => self.bars = true,
                Err(_) => self.note("无法闭合这个形状", "Could not close this shape", cx),
                _ => {}
            }
            cx.notify();
            return;
        }
        let candidate = self
            .drawn
            .filter(|(host, r)| *host == self.host && r.contains(p))
            .map(|(_, r)| r);
        let origin = self.anchor.take().filter(|_| {
            self.selection.confirmed().is_none() && self.selection.mode() == Mode::Rectangle
        });
        if self.selection.begin(
            origin.unwrap_or(p),
            candidate.filter(|_| origin.is_none()),
            scale,
        ) {
            if origin.is_some() {
                self.selection.update(p, Default::default());
            }
            self.targets.invalidate();
            self.drawn = None;
            cx.notify();
        }
    }

    pub(super) fn motion(&mut self, p: Physical, m: Modifiers, cx: &mut Context<Self>) {
        if !self.active() || self.selection.busy() || self.confirm_reset || self.menu.is_some() {
            return;
        }
        if self.pointer == p && !self.selection.dragging() {
            return;
        }
        if self.selection.confirmed().is_none() && !self.selection.dragging() {
            self.follow(p);
        } else {
            self.pointer = p;
        }
        let keys = RegionDragKeys {
            shift: m.shift,
            alt: m.alt,
            space: self.space,
        };
        if self.canvas.read(cx).dragging()
            || (self.selection.confirmed().is_some()
                && self.canvas.read(cx).tool() != Tool::Select
                && self.selection.adjustment().is_none())
        {
            self.canvas
                .update(cx, |v, cx| v.update((p.x as f32, p.y as f32), m.shift, cx));
        } else {
            self.selection.update(p, keys);
            self.inspect(cx);
        }
        cx.notify();
    }

    pub(super) fn release(&mut self, p: Physical, m: Modifiers, cx: &mut Context<Self>) {
        if self.held_refresh().is_some() {
            self.stop_refresh();
            cx.notify();
            return;
        }
        if self.canvas.read(cx).dragging() {
            self.canvas
                .update(cx, |v, cx| v.finish((p.x as f32, p.y as f32), m.shift, cx));
            return;
        }
        if !self.active() || !self.selection.dragging() || self.selection.busy() {
            return;
        }
        if self.multiple.is_some() {
            self.batch_release(p, cx);
            return;
        }
        let confirmed = self.selection.confirmed().is_some();
        self.pointer = p;
        match self.selection.finish(p) {
            Err(_) => self.note(
                "选区过大或形状过于复杂",
                "Selection too large or complex",
                cx,
            ),
            Ok(true) => {
                if !confirmed {
                    self.bars = true;
                }
                self.follow(p);
                // Foreground may still be the original mouse-capture client.
                cx.emit(Event::Activate(self.host));
            }
            Ok(false) => self.inspect(cx),
        }
        self.space = false;
        cx.notify();
    }
    pub(super) fn secondary(&mut self, p: Physical, cx: &mut Context<Self>) {
        if self.active() && self.multiple.is_some() {
            self.batch_back(cx);
            return;
        }
        if !self.active() || self.selection.busy() {
            return;
        }
        if self.confirm_reset || self.menu.is_some() {
            self.menu = None;
            self.decide(false, cx);
        } else if self
            .canvas
            .update(cx, |v, cx| v.finish_stroke(cx) || v.key(Key::Escape, cx))
            || self.selection.cancel_held_adjustment()
        {
            self.inspect(cx);
        } else if self.selection.mode() == Mode::Polygon && !self.selection.contour().is_empty() {
            if self.selection.contour().len() < 3 {
                self.selection.cancel();
            } else if self.selection.close_polygon().is_err() {
                self.note("无法闭合这个形状", "Could not close this shape", cx);
            }
        } else if self.selection.cancel() {
            self.inspect(cx);
        } else if let Some(r) = self.selection.confirmed() {
            if r.contains(p) || self.selection.mode() == Mode::Rectangle {
                self.request(Action::Back, cx)
            }
        } else {
            self.cancel(cx);
        }
        cx.notify();
    }

    pub(super) fn wheel(&mut self, delta: f32, cx: &mut Context<Self>) {
        if self.selection.busy()
            || self.selection.dragging()
            || self.confirm_reset
            || self.canvas.read(cx).dragging()
            || self.multiple.is_some()
            || !delta.is_finite()
        {
            return;
        }
        if self.selection.confirmed().is_none() {
            self.targets.scroll(delta);
        } else {
            if delta.signum() != self.scrolling.signum() {
                self.scrolling = 0.
            }
            self.scrolling = (self.scrolling + delta).clamp(-40., 40.);
            let steps = self.scrolling.trunc() as i32;
            self.scrolling -= steps as f32;
            if steps == 0 {
                return;
            }
            if self.canvas.read(cx).tool() != Tool::Select {
                self.canvas.update(cx, |v, cx| v.wheel(steps, cx));
            } else {
                self.selection.nudge(RegionNudge::Scroll { steps });
                self.selection.finish_keyboard();
            }
        }
        cx.notify();
    }
    pub(super) fn adjust(&mut self, mode: combine::Mode, cx: &mut Context<Self>) {
        if self.selection.adjust(mode) {
            self.canvas.update(cx, |v, cx| v.set_tool(Tool::Select, cx));
            cx.notify();
        }
    }
    pub(super) fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.picking || self.multiple.is_some() {
            return;
        }
        self.menu = None;
        if self.selection.set_mode(mode) {
            self.targets.invalidate();
            self.drawn = None;
            self.notice = None;
        }
        self.inspect(cx);
        cx.notify();
    }
    pub(super) fn modifiers(&mut self, m: Modifiers, cx: &mut Context<Self>) {
        if !self.active() {
            return;
        }
        if !m.control
            && let Some(mode) = self.menu.take()
        {
            self.set_mode(mode, cx);
        }
        if m.control
            || m.platform
            || (m.shift && m.alt)
            || self.selection.dragging()
            || self.canvas.read(cx).dragging()
        {
            self.alt_only = false;
            self.shift_only = false;
        } else if m.alt || m.shift {
            self.alt_only = m.alt;
            self.shift_only = m.shift;
        } else {
            if self.shift_only {
                self.sample.rgb = !self.sample.rgb
            }
            if self.alt_only {
                self.guides = !self.guides
            }
            self.alt_only = false;
            self.shift_only = false;
        }
        if self.selection.dragging() {
            self.motion(self.pointer, m, cx);
        }
        cx.notify();
    }

    pub(super) fn key_up(&mut self, key: &str, cx: &mut Context<Self>) {
        if arrows(key).is_some() {
            self.selection.finish_keyboard();
            cx.notify()
        }
        if key == "space" {
            self.space = false;
        }
    }
    pub(super) fn toggle_targets(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.active()
            || self.picking
            || self.multiple.is_some()
            || self.confirm_reset
            || self.menu.is_some()
            || self.selection.busy()
            || self.selection.mode() != Mode::Rectangle
            || self.selection.dragging()
            || self.selection.confirmed().is_some()
        {
            return false;
        }
        self.targets.windows_only = !self.targets.windows_only;
        self.inspect(cx);
        cx.notify();
        true
    }
    pub(super) fn key(&mut self, event: &KeyDownEvent, shift_down: bool, cx: &mut Context<Self>) {
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        self.shift_only = false;
        self.alt_only = false;
        if !self.active() {
            return;
        }
        if self.multiple.is_some() {
            self.batch_key(event, cx);
            return;
        }
        if self.confirm_reset {
            if key == "escape" {
                self.decide(false, cx)
            } else if key == "enter" && !event.is_held {
                self.decide(true, cx)
            }
            cx.notify();
            return;
        }
        if key == "escape" {
            if self.selection.busy() {
                self.selection.cancel_output();
                cx.emit(Event::Requested(Action::Back));
            } else if self.menu.take().is_some()
                || self.notice.take().is_some()
                || self.canvas.update(cx, |v, cx| v.key(Key::Escape, cx))
                || self.selection.cancel()
            {
                self.inspect(cx);
            } else {
                self.cancel(cx);
            }
            cx.notify();
            return;
        }
        if self.selection.busy() || m.platform || (self.picking && key == "tab") {
            return;
        }
        if let Some((dx, dy)) = arrows(key) {
            if !self
                .canvas
                .update(cx, |v, cx| v.key(Key::Nudge(dx, dy), cx))
            {
                self.selection.nudge(if m.control {
                    RegionNudge::Expand { dx, dy }
                } else if m.shift {
                    RegionNudge::Contract { dx, dy }
                } else {
                    RegionNudge::Move { dx, dy }
                });
            }
            cx.notify();
            return;
        }
        if !m.control && !m.shift && !m.alt {
            let delta = match key {
                "w" => Some((0, -1)),
                "a" => Some((-1, 0)),
                "s" => Some((0, 1)),
                "d" => Some((1, 0)),
                _ => None,
            };
            if let Some((dx, dy)) = delta {
                cx.emit(Event::MovePointer { dx, dy });
                return;
            }
        }
        if event.is_held {
            return;
        }
        if key == "tab"
            && m.control
            && !self.selection.dragging()
            && self.selection.confirmed().is_none()
        {
            let next = self
                .menu
                .unwrap_or_else(|| self.selection.mode())
                .next(m.shift, self.selection.windows_available());
            self.menu = Some(next);
            cx.notify();
            return;
        }
        if self.menu.is_some() {
            return;
        }
        let confirmed = self.selection.confirmed().is_some();
        if confirmed && let Some(c) = drawing_key(event, shift_down, cx) {
            self.canvas.update(cx, |v, cx| v.key(Key::Tool(c), cx));
            self.bars = true;
            cx.notify();
            return;
        }
        match (m.control, m.shift, m.alt, key) {
            (true, false, false, "a")
                if !self.selection.dragging() && !self.canvas.read(cx).dragging() =>
            {
                if let Some(bounds) = self
                    .displays
                    .next(&self.selection.frozen().layout(), self.pointer)
                {
                    self.selection.select(bounds);
                    self.targets.invalidate();
                    self.bars = true;
                }
            }
            (true, false, false, "w") => self.cancel(cx),
            (false, false, true, "w") => self.request(Action::LivePin, cx),
            (true, false, false, "i") if confirmed && self.selection.mode() == Mode::Rectangle => {
                self.request(Action::Size, cx)
            }
            (true, false, true, "l") if confirmed => self.change_lock(cx),
            (false, false, false, "p") => self.sample.local = !self.sample.local,
            (false, false, false, "space") if self.selection.dragging() => self.space = true,
            (false, false, false, "space") if confirmed => self.bars = !self.bars,
            (true, false, false, "c") if confirmed || self.selection.bounds().is_some() => {
                self.request(Action::Copy, cx)
            }
            (false, false, false, "enter")
                if self.selection.mode() == Mode::Polygon
                    && (!confirmed || self.selection.adjustment().is_some()) =>
            {
                if self.selection.close_polygon().is_err() {
                    self.note("请先添加至少三个顶点", "Add at least three points", cx)
                }
            }
            (false, false, false, "enter") if confirmed => self.request(Action::Copy, cx),
            (true, shift, false, "s") if confirmed => self.request(
                if shift {
                    Action::QuickSave
                } else {
                    Action::Save
                },
                cx,
            ),
            (true, false, false, "t") if confirmed => self.request(Action::Pin, cx),
            (false, true, false, "c") if confirmed => self.request(Action::CopyText, cx),
            (false, false, true, "c") => self.request(Action::CopyPosition, cx),
            (false, false, false, "c") => self.request(Action::CopyColor, cx),
            (false, false, false, "l") if confirmed => self.request(Action::Scroll, cx),
            (false, false, false, "g") if confirmed => self.request(Action::Record, cx),
            (false, false, false, "f5") => self.request(Action::Refresh, cx),
            (false, false, false, "`") => self.toggle_cursor(cx),
            (false, shift, false, "r") if !self.selection.dragging() => {
                self.request(Action::Region { newer: shift }, cx)
            }
            (false, false, false, "," | ".") if !self.selection.dragging() => {
                self.request(Action::Frame { newer: key == "." }, cx)
            }
            (true, shift, false, "z") => {
                self.canvas.update(cx, |v, cx| {
                    v.key(if shift { Key::ShiftUndo } else { Key::Undo }, cx)
                });
            }
            (true, false, false, "y") => {
                self.canvas.update(cx, |v, cx| v.key(Key::Redo, cx));
            }
            (false, false, false, "delete" | "backspace") => {
                self.canvas.update(cx, |v, cx| {
                    v.key(
                        if key == "delete" {
                            Key::Delete
                        } else {
                            Key::Backspace
                        },
                        cx,
                    )
                });
            }
            _ => return,
        }
        cx.notify();
    }
    pub(super) fn toggle_cursor(&mut self, cx: &mut Context<Self>) {
        if self.cursor.is_some() {
            self.cursor_visible = !self.cursor_visible;
        } else {
            self.note("此画面没有可用的指针", "No pointer in this frame", cx);
        }
        cx.notify();
    }
}

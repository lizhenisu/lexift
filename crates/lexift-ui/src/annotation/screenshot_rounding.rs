//! Inline corner-radius control on the owned frozen screenshot canvas.
use super::*;
use crate::screen_interaction::size_label;
use lexift_core::domain::screenshot_rounding::limit;

#[derive(Default)]
pub(super) struct State {
    open: bool,
    drag: Option<(u32, Rect, u32)>,
    swallow_release: bool,
    pending_side: Option<(Rect, i32)>,
    presented: Option<(u64, Bar)>,
    pub(super) style: style::State,
}

#[derive(Clone)]
pub(in crate::annotation) struct Bar {
    pub host: Rect,
    crop: Rect,
    button: Rect,
    aspect: Rect,
    refresh: Rect,
    locked: bool,
    slider: Option<Rect>,
    track: Option<Rect>,
    text: size_label::Feedback,
    max: u32,
    value: u32,
    style: Option<style::Layout>,
}

fn allowed(r: &Registry) -> bool {
    !long::busy()
        && !long::image_editing()
        && r.screenshot
            .as_ref()
            .is_some_and(|e| e.pin.is_none() && !e.toolbar_hidden_by_user && !e.region.dragging())
        && r.document.session.image_mask.is_none()
        && r.document.mode.is_mouse()
        && r.gesture.is_none()
        && !size_input::busy(r)
        && r.toolbar_state.menus.current.is_none()
}

pub(in crate::annotation) fn bar(
    r: &Registry,
    label: Option<&size_label::Feedback>,
) -> Option<Bar> {
    let e = r.screenshot.as_ref()?;
    if !allowed(r) {
        return None;
    }
    let open = FLOW.with(|s| {
        let s = s.borrow();
        (s.state.session == e.id
            && (s.state.phase == ScreenshotPhase::Editing
                || s.state.phase == ScreenshotPhase::Refreshing))
            .then_some(s.rounding.open && !s.rounding.style.open)
    })?;
    let label = label?;
    let crop = e.region.bounds()?;
    let max = limit(crop);
    if max == 0 {
        return None;
    }
    let area = (r.lifecycle.popup_work_area)(Point {
        x: label.bounds.left,
        y: label.bounds.top,
    })
    .and_then(|work| crate::annotation_path::intersect(work, label.host))
    .unwrap_or(label.host);
    let side = label.bounds.bottom - label.bounds.top;
    let gap = (side * 2 / 7).max(1);
    let slider_width = (6 * side).min(area.right - area.left);
    let right = crop.right + gap;
    let left = crop.left - gap - side;
    let on_right = right + side <= area.right;
    let add_x = if on_right { right } else { left.max(area.left) };
    let make = |x, y, width| Rect {
        left: x,
        top: y,
        right: x + width,
        bottom: y + side,
    };
    let place = |x: i32, y: i32, width: i32| {
        make(
            x.clamp(area.left, (area.right - width).max(area.left)),
            y.clamp(area.top, (area.bottom - side).max(area.top)),
            width,
        )
    };
    let label_is_clear = |r: &Rect| crate::annotation_path::intersect(*r, label.bounds).is_none();
    let stack_height = 4 * side + 3 * gap;
    let stack_top = crop
        .top
        .clamp(area.top, (area.bottom - stack_height).max(area.top));
    let fits = |button: &Rect| {
        (0..4).all(|index| {
            let y = button.top + index * (side + gap);
            y + side <= area.bottom && label_is_clear(&make(button.left, y, side))
        })
    };
    let button = [add_x, left, right]
        .into_iter()
        .flat_map(|x| [stack_top, label.bounds.bottom + gap].map(move |y| place(x, y, side)))
        .find(|button| {
            fits(button)
                && crate::annotation_path::intersect(
                    Rect {
                        bottom: button.top + stack_height,
                        ..*button
                    },
                    crop,
                )
                .is_none()
        })
        .or_else(|| {
            // Full-screen selections can leave no room outside the image.
            // Inset the stack so it does not cover the corner and edge handles.
            let inset = side / 2;
            let button = place(area.right - side - inset, area.top + inset, side);
            fits(&button).then_some(button)
        })?;
    let side_control = |index| make(button.left, button.top + index * (side + gap), side);
    let slider = if open && slider_width >= 3 * side {
        [
            (button.right + gap, button.top),
            (button.left - gap - slider_width, button.top),
            (button.left, button.top + stack_height + gap),
            (button.left, button.top - gap - side),
        ]
        .into_iter()
        .map(|(x, y)| place(x, y, slider_width))
        .find(|b| {
            let stack = Rect {
                bottom: button.top + stack_height,
                ..button
            };
            label_is_clear(b) && crate::annotation_path::intersect(*b, stack).is_none()
        })
    } else {
        None
    };
    let value = r.document.session.image_corner_radius.min(max);
    let mut text = label.clone();
    let track = slider.map(|panel| {
        text.bounds = make(panel.right - 2 * side, panel.top, 2 * side);
        text.text = format!("{value} px");
        Rect {
            left: panel.left + gap,
            top: panel.top + side / 2 - 2,
            right: text.bounds.left - gap,
            bottom: panel.top + side / 2 + 2,
        }
    });
    Some(Bar {
        host: label.host,
        crop,
        button,
        aspect: side_control(1),
        refresh: side_control(3),
        locked: e.region.aspect().is_some(),
        slider,
        track,
        text,
        max,
        value,
        style: FLOW.with(|s| {
            style::Layout::place(
                side_control(2),
                crop,
                area,
                label.bounds,
                &s.borrow().rounding.style,
            )
        }),
    })
}

impl Bar {
    pub(in crate::annotation) fn accessible(
        &self,
        scale: f32,
    ) -> Vec<crate::ScreenshotRoundControl> {
        std::iter::once((self.button, 0, false, 0, 0))
            .chain(
                self.slider
                    .map(|rect| (rect, 0, true, self.value as i32, self.max as i32)),
            )
            .chain([
                (self.aspect, 9, false, i32::from(self.locked), 0),
                (self.refresh, 10, false, 0, 0),
            ])
            .chain(self.style.iter().flat_map(style::Layout::controls))
            .map(
                |(b, action, slider, value, maximum)| crate::ScreenshotRoundControl {
                    left: (b.left - self.host.left) as f32 / scale,
                    top: (b.top - self.host.top) as f32 / scale,
                    width: (b.right - b.left) as f32 / scale,
                    height: (b.bottom - b.top) as f32 / scale,
                    slider,
                    action,
                    value,
                    maximum,
                },
            )
            .collect()
    }
    pub(in crate::annotation) fn paint(&self, frame: &mut tiny_skia::Pixmap) {
        let fill = |frame: &mut tiny_skia::Pixmap, bounds: Rect, radius, color| {
            size_label::paint_rounded(frame, self.host, bounds, radius, color);
        };
        let side = (self.button.bottom - self.button.top) as f32;
        fill(
            frame,
            self.button,
            side * 0.23,
            self.text.action_background(self.slider.is_some()),
        );
        self.text.paint_action(frame, self.button, 2, false);
        for (bounds, icon, selected) in [(self.aspect, 5, self.locked), (self.refresh, 6, false)] {
            fill(
                frame,
                bounds,
                side * 0.23,
                self.text.action_background(selected),
            );
            self.text.paint_action(frame, bounds, icon, false);
        }
        if let (Some(panel), Some(track)) = (self.slider, self.track) {
            fill(
                frame,
                panel,
                side * 0.23,
                self.text.action_background(false),
            );
            fill(frame, track, 2., self.text.action_background(true));
            let x = track.left + (track.right - track.left) * self.value as i32 / self.max as i32;
            fill(
                frame,
                Rect { right: x, ..track },
                2.,
                self.text.action_outline(false),
            );
            let knob = (side * 0.20).round() as i32;
            let center = (track.top + track.bottom) / 2;
            fill(
                frame,
                Rect {
                    left: x - knob,
                    right: x + knob,
                    top: center - knob,
                    bottom: center + knob,
                },
                knob as f32,
                self.text.action_outline(false),
            );
            self.text.paint_action_text(frame, self.host);
        }
        if let Some(style) = &self.style {
            style.paint(frame, &self.text);
        }
    }
}

pub(in crate::annotation) fn presented(frame: Option<(u64, Bar)>) {
    FLOW.with(|s| s.borrow_mut().rounding.presented = frame);
}

pub(in crate::annotation) fn sync_accessibility(
    window: &AnnotationCanvas,
    scale: f32,
    bar: Option<&Bar>,
) {
    use slint::Model;
    let controls = bar.map(|bar| bar.accessible(scale)).unwrap_or_default();
    if !window
        .get_round_controls()
        .iter()
        .eq(controls.iter().cloned())
    {
        window.set_round_controls(slint::ModelRc::new(slint::VecModel::from(controls)));
    }
}

pub(in crate::annotation) fn decoration()
-> Option<lexift_core::domain::screenshot_decoration::Decoration> {
    FLOW.with(|s| s.borrow().rounding.style.effect())
}

pub(in crate::annotation) fn style_open() -> bool {
    FLOW.with(|s| s.borrow().rounding.style.open)
}

pub(super) fn style_dragging() -> bool {
    FLOW.with(|s| {
        let s = s.borrow();
        s.rounding.style.dragging() || s.state.decoration_pending.is_some()
    }) || style::picker::busy()
}

pub(in crate::annotation) use style::picker::exclusion as color_exclusion;

fn reconcile_toolbar(r: &mut Registry, open: bool) {
    if open {
        r.hints.clear();
        if let Some(main) = r.toolbar_state.main.get() {
            let _ = main.hide();
        }
    } else {
        let generation = r.generation;
        let revision = r.toolbar_state.main.revision();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if !style_open() {
                toolbar_workflow::show_main(generation, revision, 0);
            }
        });
    }
}

pub(in crate::annotation) fn control(revision: u64, action: i32) -> bool {
    REGISTRY.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(r) = slot.as_mut() else {
            return false;
        };
        update_control(r, revision, action)
    })
}

fn other_action(r: &mut Registry, action: i32) {
    if action == 9 {
        keyboard::finish(r);
        if let Some(e) = r.screenshot.as_mut()
            && let Some(bounds) = e.region.bounds()
        {
            let width = (i64::from(bounds.right) - i64::from(bounds.left)) as u64;
            let height = (i64::from(bounds.bottom) - i64::from(bounds.top)) as u64;
            let aspect =
                e.region.aspect().is_none().then(|| {
                    lexift_core::domain::region_selection::AspectRatio::new(width, height)
                });
            e.region.apply_size(
                width,
                height,
                aspect,
                lexift_core::domain::region_selection::SizeAxis::Width,
                e.desktop_bounds(),
            );
        }
    } else if let Some(session) = r.screenshot.as_ref().map(|e| e.id) {
        slint::Timer::single_shot(Duration::ZERO, move || {
            if FLOW.with(|s| s.borrow().state.session == session) {
                super::refresh::request();
            }
        });
    }
}

fn update_control(r: &mut Registry, revision: u64, action: i32) -> bool {
    if !allowed(r) || style::picker::busy() {
        return false;
    }
    let was_styled = style_open();
    let mut request = None;
    let mut toggle_remember = false;
    let used = FLOW.with(|slot| {
        let mut flow = slot.borrow_mut();
        if flow.state.phase != ScreenshotPhase::Editing || flow.state.decoration_pending.is_some() {
            return false;
        }
        let state = &mut flow.rounding;
        let Some((_, bar)) = state
            .presented
            .as_ref()
            .filter(|(owner, _)| *owner == revision)
        else {
            return false;
        };
        if matches!(action, 9 | 10) {
            if state.style.open || state.drag.is_some() {
                return false;
            }
            state.open = false;
        } else if action == 2 && bar.style.is_some() {
            if state.drag.is_none() {
                state.open = false;
                state.style.toggle();
            } else {
                return false;
            }
        } else if matches!(action, 3 | 4) {
            return state.style.select((action - 3) as usize);
        } else if matches!(action, 6 | 7) {
            let target = (action - 6) as usize;
            request = bar
                .style
                .as_ref()
                .and_then(|layout| layout.swatch(target))
                .map(|rect| (target, rect));
            return request.is_some();
        } else if action == 8 {
            toggle_remember = bar
                .style
                .as_ref()
                .and_then(style::Layout::remember_button)
                .is_some();
            return toggle_remember;
        } else if state.style.open {
            return matches!(action, -1 | 1) && state.style.nudge(action);
        } else if action == 0 {
            state.open = !state.open;
        } else if state.open && state.drag.is_none() {
            let value = r.document.session.image_corner_radius.min(bar.max);
            r.document.session.image_corner_radius =
                value.saturating_add_signed(action).min(bar.max);
        } else {
            return false;
        }
        true
    });
    if used {
        if matches!(action, 9 | 10) {
            other_action(r, action);
        }
        style::remember(toggle_remember);
        if let Some((target, anchor)) = request {
            style::picker::open(r, revision, target, anchor);
        }
        if style_open() != was_styled {
            reconcile_toolbar(r, !was_styled);
        }
        r.queue_render();
    }
    used
}

pub(in crate::annotation) fn close(r: &mut Registry) -> bool {
    if style::picker::close(r) {
        return true;
    }
    let closed = close_radius(r);
    let styled = FLOW.with(|s| s.borrow_mut().rounding.style.close());
    if styled {
        reconcile_toolbar(r, false);
        r.queue_render();
    }
    closed || styled
}

pub(super) fn close_radius(r: &mut Registry) -> bool {
    let closed = FLOW.with(|s| {
        let mut s = s.borrow_mut();
        let state = &mut s.rounding;
        if let Some((before, _, _)) = state.drag.take() {
            r.document.session.image_corner_radius = before;
        }
        state.swallow_release = false;
        state.pending_side = None;
        std::mem::take(&mut state.open)
    });
    if closed {
        r.queue_render();
    }
    closed
}

pub(super) fn pointer(r: &mut Registry, index: usize, event: i32, x: f32, y: f32) -> bool {
    if style::picker::busy() {
        return true;
    }
    if !allowed(r) {
        return false;
    }
    let Some(layer) = r.canvas_state.canvases.get(index) else {
        return false;
    };
    let revision = layer.revision();
    let (x, y) = crate::screen_interaction::screen_point(layer.bounds, (x, y), layer.input_scale());
    let (x, y) = (x.round() as i32, y.round() as i32);
    let inside = |b: Rect| x >= b.left && x < b.right && y >= b.top && y < b.bottom;
    let set = |r: &mut Registry, track: Rect, max| {
        let width = (track.right - track.left) as u32;
        let position = (x - track.left).clamp(0, width as i32) as u32;
        r.document.session.image_corner_radius = (position * max + width / 2) / width.max(1);
    };
    let was_styled = style_open();
    let mut request = None;
    let mut toggle_remember = false;
    let mut repaint = !matches!(event, 1 | 4);
    let mut side_action = None;
    let mut hold_refresh = false;
    let consumed = FLOW.with(|s| {
        let mut s = s.borrow_mut();
        if s.state.phase != ScreenshotPhase::Editing {
            return false;
        }
        let saving = s.state.decoration_pending.is_some();
        let state = &mut s.rounding;
        if let Some((before, track, max)) = state.drag {
            repaint = true;
            if matches!(event, 1 | 2) {
                set(r, track, max);
            }
            if event == 3 {
                r.document.session.image_corner_radius = before;
            }
            if matches!(event, 2 | 3) {
                state.drag = None;
            }
            return true;
        }
        if state.swallow_release && matches!(event, 2 | 3) {
            state.swallow_release = false;
            let side = state.pending_side.take();
            let pending = state.style.pending_color.take();
            let remember = state.style.pending_remember.take();
            if event == 2 {
                side_action = side
                    .filter(|(rect, _)| inside(*rect))
                    .map(|(_, action)| action);
                request = pending.filter(|(_, rect)| inside(*rect));
                toggle_remember = remember.is_some_and(inside);
            }
            return true;
        }
        if saving && state.style.open {
            return true;
        }
        let bar = state.presented.as_ref().filter(|(owner, bar)| {
            *owner == revision
                && r.screenshot.as_ref().and_then(|e| e.region.bounds()) == Some(bar.crop)
        });
        let style_dragging = state.style.dragging();
        if let Some(layout) = bar.and_then(|(_, bar)| bar.style.as_ref())
            && layout.pointer(&mut state.style, event, x, y)
        {
            repaint |= style_dragging || state.style.open != was_styled;
            if event == 0 {
                if state.style.open {
                    state.open = false;
                }
                state.swallow_release = !state.style.dragging();
            }
            return true;
        }
        if state.style.open && (event != 0 || bar.is_none()) {
            return true;
        }
        if event != 0 {
            return false;
        }
        if let Some((_, bar)) = bar {
            if inside(bar.refresh) {
                state.open = false;
                hold_refresh = true;
                return true;
            }
            if inside(bar.aspect) {
                state.open = false;
                state.swallow_release = true;
                state.pending_side = Some((bar.aspect, 9));
                return true;
            }
            if inside(bar.button) {
                state.open = !state.open;
                state.swallow_release = true;
                return true;
            }
            if state.open
                && bar.slider.is_some_and(inside)
                && let Some(track) = bar.track
            {
                let max = bar.max;
                state.drag = Some((r.document.session.image_corner_radius, track, max));
                set(r, track, max);
                return true;
            }
        }
        if state.open {
            state.open = false;
            state.swallow_release = true;
            return true;
        }
        false
    });
    if consumed {
        if hold_refresh {
            super::refresh::begin_hold(r, revision);
        }
        if let Some(action) = side_action {
            other_action(r, action);
        }
        if matches!(event, 0 | 2) && !FLOW.with(|s| s.borrow().rounding.style.dragging()) {
            style::remember(toggle_remember);
        }
        if let Some((target, anchor)) = request {
            style::picker::open(r, revision, target, anchor);
        }
        if style_open() != was_styled {
            reconcile_toolbar(r, !was_styled);
        }
        if repaint {
            r.queue_render();
        }
    }
    consumed
}

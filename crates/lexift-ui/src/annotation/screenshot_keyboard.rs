//! Session-local crop keyboard input; geometry and rollback remain in Core.
use super::*;
use lexift_core::domain::region_selection::{RegionDragKeys, RegionNudge};
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::annotation) enum Owner {
    Canvas(usize, u64),
    Toolbar(u64),
}
#[derive(Default)]
pub(in crate::annotation) struct State {
    pressed: u8,
    suppressed: u8,
    owner: Option<(Owner, u64)>,
    wheel_delta: f32,
    pub(super) drag_keys: RegionDragKeys,
}
fn current(r: &Registry, generation: u64, owner: Owner) -> bool {
    r.generation == generation
        && match owner {
            Owner::Canvas(i, revision) => r
                .canvas_state
                .canvases
                .get(i)
                .is_some_and(|c| c.revision() == revision),
            Owner::Toolbar(revision) => {
                r.toolbar_state.main.get().is_some() && r.toolbar_state.main.revision() == revision
            }
        }
}
fn allowed(r: &Registry) -> bool {
    r.document.mode.is_mouse()
        && r.document.session.image_mask.is_none()
        && editing_input_available(r, false)
}
fn editing_input_available(r: &Registry, allow_crop_drag: bool) -> bool {
    if super::refresh::held_active()
        || super::mask_adjust::active()
        || super::long::busy()
        || super::long::image_editing()
    {
        return false;
    }
    r.screenshot.as_ref().is_some_and(|e| {
        e.pin.is_none()
            && (allow_crop_drag || !e.region.dragging())
            && FLOW.with(|s| {
                let s = s.borrow();
                s.state.session == e.id
                    && s.state.phase == ScreenshotPhase::Editing
                    && s.state.refresh.is_none()
            })
    }) && !super::size_input::busy(r)
        && r.editor.window().is_none()
        && r.toolbar_state.watermark.get().is_none()
        && r.toolbar_state.panel.get().is_none()
        && r.toolbar_state.menus.current.is_none()
        && r.toolbar_state.toolbar_drag.is_none()
}

pub(in crate::annotation) fn pin_at_pointer(index: usize, x: f32, y: f32) {
    if super::rounding::style_open()
        || super::mask_confirmation_open()
        || super::recording::active()
    {
        return;
    }
    let inside = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let Some(r) = slot.as_ref().filter(|r| {
            r.canvas_state.annotation_ready
                && r.gesture().is_none()
                && !r.parameter_edit.dragging()
                && editing_input_available(r, false)
        }) else {
            return false;
        };
        let Some(layer) = r.canvas_state.canvases.get(index) else {
            return false;
        };
        let Some(bounds) = r.screenshot.as_ref().and_then(|e| e.region.bounds()) else {
            return false;
        };
        let (x, y) =
            crate::screen_interaction::screen_point(layer.bounds, (x, y), layer.input_scale());
        let point = Point {
            x: x.round() as i32,
            y: y.round() as i32,
        };
        point.x >= bounds.left
            && point.x < bounds.right
            && point.y >= bounds.top
            && point.y < bounds.bottom
            && r.document.session.image_contains(point)
    });
    if inside {
        super::output(ScreenshotOutput::Pin);
    }
}
fn selection(r: &Registry) -> Option<(u64, Rect)> {
    let e = r.screenshot.as_ref().filter(|e| e.pin.is_none())?;
    Some((e.id, e.region.bounds()?))
}
pub(in crate::annotation) fn scroll(index: usize, x: f32, y: f32, delta: f32) -> bool {
    if !delta.is_finite() || delta == 0. {
        return false;
    }
    REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(r) = slot
            .as_mut()
            .filter(|r| r.canvas_state.annotation_ready && allowed(r))
        else {
            return false;
        };
        let Some(canvas) = r.canvas_state.canvases.get(index) else {
            return false;
        };
        let (x, y) =
            crate::screen_interaction::screen_point(canvas.bounds, (x, y), canvas.input_scale());
        let e = r.screenshot.as_mut().unwrap();
        let before = e.region.bounds().unwrap();
        if x < before.left as f32
            || x >= before.right as f32
            || y < before.top as f32
            || y >= before.bottom as f32
            || e.region.keyboard_adjusting()
        {
            e.keyboard.wheel_delta = 0.;
            return false;
        }
        e.keyboard.wheel_delta += delta.clamp(-7680., 7680.);
        let steps = (e.keyboard.wheel_delta / 60.).trunc() as i32;
        e.keyboard.wheel_delta -= steps as f32 * 60.;
        let desktop = e.desktop_bounds();
        if e.region.scroll(steps, desktop) {
            super::click::clear_candidate(e.id);
            changed_later(r, Some(before));
        }
        true
    })
}
fn publish(value: Option<(u64, Rect)>) {
    if let Some((session, bounds)) = value {
        emit(ScreenshotEvent::Selected { session, bounds });
    }
}
fn changed_later(r: &mut Registry, before: Option<Rect>) {
    let value = selection(r);
    if value.map(|v| v.1) == before {
        return;
    }
    r.queue_render();
    let generation = r.generation;
    slint::Timer::single_shot(Duration::ZERO, move || {
        let valid = REGISTRY.with(|s| {
            s.borrow()
                .as_ref()
                .is_some_and(|r| r.generation == generation && selection(r) == value)
        });
        if valid {
            publish(value);
        }
    });
}
pub(in crate::annotation) fn invalidate(r: &mut Registry) {
    let Some(e) = r.screenshot.as_mut().filter(|e| e.pin.is_none()) else {
        return;
    };
    let before = e.region.bounds();
    e.region.cancel_keyboard();
    e.keyboard = State::default();
    changed_later(r, before);
}
pub(in crate::annotation) fn finish(r: &mut Registry) {
    if let Some(e) = r.screenshot.as_mut().filter(|e| e.pin.is_none()) {
        e.region.finish_keyboard();
        e.keyboard = State {
            drag_keys: e.keyboard.drag_keys,
            ..State::default()
        };
    }
    position_region_toolbar(r, false);
}
pub(in crate::annotation) fn commit_current() {
    let value = REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        let r = slot.as_mut()?;
        finish(r);
        selection(r)
    });
    publish(value);
}
pub(in crate::annotation) fn escape(r: &mut Registry) -> bool {
    let Some(e) = r.screenshot.as_mut().filter(|e| e.pin.is_none()) else {
        return false;
    };
    if !e.region.keyboard_adjusting() {
        return e.keyboard.suppressed != 0;
    }
    let before = e.region.bounds();
    e.region.cancel_keyboard();
    e.keyboard.suppressed |= e.keyboard.pressed;
    changed_later(r, before);
    true
}
fn direction(text: &str) -> Option<usize> {
    use slint::platform::Key;
    [
        Key::LeftArrow,
        Key::RightArrow,
        Key::UpArrow,
        Key::DownArrow,
    ]
    .iter()
    .position(|k| text == char::from(*k).to_string())
}

fn screenshot_action(text: &str, control: bool, shift: bool) -> Option<(fn(), bool)> {
    use slint::platform::Key;
    let text = text.to_ascii_lowercase();
    match (text.as_str(), control, shift) {
        ("a", true, false) => Some((select_display, false)),
        ("c", true, false) => Some((|| super::output(ScreenshotOutput::Copy), true)),
        ("s", true, false) => Some((|| super::output(ScreenshotOutput::Save), true)),
        ("s", true, true) => Some((|| super::output(ScreenshotOutput::QuickSave), false)),
        ("t", true, false) => Some((|| super::output(ScreenshotOutput::Pin), true)),
        ("c", false, true) => Some((super::recognize_text, true)),
        (" ", false, false) => Some((toggle_toolbar, true)),
        ("`", false, false) => Some((super::toggle_cursor, true)),
        (_, false, false) if text == char::from(Key::Return).to_string() => {
            Some((|| super::output(ScreenshotOutput::Copy), true))
        }
        (_, false, false) if text == char::from(Key::F5).to_string() => {
            Some((super::refresh::request, false))
        }
        _ => None,
    }
}

fn select_display() {
    let updated = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        let editing = r.screenshot.as_ref()?;
        let displays: Vec<_> = editing.frames.iter().map(|frame| frame.bounds).collect();
        let point = (r.lifecycle.toolbar_cursor_position)().or_else(|| {
            editing.region.bounds().map(|bounds| Point {
                x: bounds.left,
                y: bounds.top,
            })
        })?;
        let bounds = super::next_display_selection(editing.id, &displays, point)?;
        finish(r);
        let editing = r.screenshot.as_mut()?;
        if !editing.region.select_display(bounds) {
            return None;
        }
        let session = editing.id;
        r.queue_render();
        Some((session, bounds))
    });
    publish(updated);
}

fn toggle_toolbar() {
    if super::rounding::style_open() {
        return;
    }
    let action = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        let bounds = r.screenshot.as_ref()?.region.bounds()?;
        let toolbar = r.toolbar_state.main.get()?.clone_strong();
        let toolbar_focused = r
            .lifecycle
            .annotation_foreground
            .as_ref()
            .is_some_and(|query| {
                query().is_some_and(|token| {
                    (r.lifecycle.annotation_window_token)(toolbar.window()) == Some(token)
                })
            });
        let canvas = toolbar_focused
            .then(|| {
                r.canvas_state
                    .canvases
                    .iter()
                    .find(|canvas| {
                        bounds.left >= canvas.bounds.left
                            && bounds.left < canvas.bounds.right
                            && bounds.top >= canvas.bounds.top
                            && bounds.top < canvas.bounds.bottom
                    })
                    .map(|canvas| canvas.window.clone_strong())
            })
            .flatten();
        let editing = r.screenshot.as_mut()?;
        editing.toolbar_hidden_by_user = !editing.toolbar_hidden_by_user;
        r.hints.clear();
        Some((
            r.generation,
            r.toolbar_state.main.revision(),
            editing.toolbar_hidden_by_user,
            toolbar,
            canvas,
            r.lifecycle.activate_user_requested_window,
        ))
    });
    let Some((generation, revision, hide, toolbar, canvas, activate)) = action else {
        return;
    };
    if hide {
        if let Some(canvas::Surface::Canvas(canvas)) = canvas {
            canvas.invoke_focus_input();
            activate(canvas.window());
        }
        if toolbar.hide().is_err() {
            REGISTRY.with(|slot| {
                if let Some(r) = slot.borrow_mut().as_mut().filter(|r| {
                    r.generation == generation && r.toolbar_state.main.revision() == revision
                }) && let Some(editing) = r.screenshot.as_mut()
                {
                    editing.toolbar_hidden_by_user = false;
                }
            });
        }
    } else {
        super::toolbar_workflow::show_main(generation, revision, 0);
    }
}

fn action_allowed(generation: u64, owner: Owner, supports_mask: bool) -> bool {
    REGISTRY.with(|slot| {
        let Ok(slot) = slot.try_borrow() else {
            return false;
        };
        slot.as_ref().is_some_and(|r| {
            (supports_mask || r.document.session.image_mask.is_none())
                && owned_input(r, generation, owner, false)
        })
    })
}

fn owned_input(r: &Registry, generation: u64, owner: Owner, allow_crop_drag: bool) -> bool {
    current(r, generation, owner)
        && editing_input_available(r, allow_crop_drag)
        && !r.export.pending()
        && !r.gesture.is_some()
        && r.pending_drawing.is_none()
        && r.lifecycle
            .annotation_foreground
            .as_ref()
            .is_none_or(|query| {
                let window = match owner {
                    Owner::Canvas(i, _) => {
                        r.canvas_state.canvases.get(i).map(|c| c.window.window())
                    }
                    Owner::Toolbar(_) => r.toolbar_state.main.get().map(|w| w.window()),
                };
                window
                    .and_then(|w| (r.lifecycle.annotation_window_token)(w))
                    .is_some_and(|token| query() == Some(token))
            })
}

fn dispatch_action(
    generation: u64,
    owner: Owner,
    (action, supports_mask): (fn(), bool),
    down: bool,
    repeat: bool,
) -> bool {
    let allowed = action_allowed(generation, owner, supports_mask);
    if down && !repeat {
        tracing::debug!(
            generation,
            ?owner,
            allowed,
            "Screenshot output key received"
        );
        if allowed {
            slint::Timer::single_shot(Duration::ZERO, move || {
                if action_allowed(generation, owner, supports_mask) {
                    action();
                }
            });
        }
    }
    allowed
}

fn move_screenshot_cursor(generation: u64, owner: Owner, step: [i32; 2]) -> bool {
    let scope = REGISTRY.with(|slot| {
        let slot = slot.try_borrow().ok()?;
        let r = slot
            .as_ref()
            .filter(|r| owned_input(r, generation, owner, true))?;
        let e = r.screenshot.as_ref()?;
        Some((r.lifecycle.clone(), e.frames.clone()))
    });
    scope.is_some_and(|(lifecycle, frames)| {
        crate::screen_interaction::move_cursor(
            &lifecycle,
            step,
            frames.iter().map(|frame| frame.bounds),
        )
    })
}
/// Called only by an unconsumed root key event from its owning canvas/toolbar.
fn handle(
    generation: u64,
    source: (Owner, u64),
    text: &str,
    down: bool,
    control: bool,
    shift: bool,
    repeat: bool,
) -> bool {
    let (owner, epoch) = source;
    if text == " "
        && !control
        && !shift
        && let Some((id, _)) = pin_editor::current()
    {
        let eligible = REGISTRY.with(|s| {
            s.borrow()
                .as_ref()
                .is_some_and(|r| current(r, generation, owner))
        });
        return eligible && pin_editor::navigation_key(id, down);
    }
    if super::long::image_editing() && (text == " " || (text == "0" && control)) {
        let eligible = REGISTRY.with(|s| {
            s.borrow().as_ref().is_some_and(|r| {
                current(r, generation, owner)
                    && r.lifecycle
                        .annotation_foreground
                        .as_ref()
                        .is_none_or(|query| {
                            query().is_some_and(|token| {
                                r.canvas_state.canvases.iter().any(|c| {
                                    (r.lifecycle.annotation_window_token)(c.window.window())
                                        == Some(token)
                                }) || r.toolbar_state.main.get().is_some_and(|w| {
                                    (r.lifecycle.annotation_window_token)(w.window()) == Some(token)
                                })
                            })
                        })
            })
        });
        return eligible && image_navigation::key(text, down, control, shift, repeat);
    }
    if let Some(action) = screenshot_action(text, control, shift)
        && dispatch_action(generation, owner, action, down, repeat)
    {
        return true;
    }
    if text.eq_ignore_ascii_case("c") && !control && !shift {
        let eligible = REGISTRY.with(|s| {
            let slot = s.borrow();
            slot.as_ref().is_some_and(|r| {
                let foreground = r
                    .lifecycle
                    .annotation_foreground
                    .as_ref()
                    .is_none_or(|query| {
                        query().is_some_and(|token| {
                            r.canvas_state.canvases.iter().any(|c| {
                                (r.lifecycle.annotation_window_token)(c.window.window())
                                    == Some(token)
                            }) || r.toolbar_state.main.get().is_some_and(|w| {
                                (r.lifecycle.annotation_window_token)(w.window()) == Some(token)
                            })
                        })
                    });
                let current = current(r, generation, owner);
                let has_sample = super::picker_available(r)
                    && crate::screen_interaction::pixel_picker::location().is_some();
                if down && !repeat {
                    tracing::debug!(
                        generation,
                        current,
                        foreground,
                        has_sample,
                        mouse = r.document.mode.is_mouse(),
                        panel = r.toolbar_state.panel.get().is_some(),
                        editor = r.editor.window().is_some(),
                        "Screenshot color input guards"
                    );
                }
                current && foreground && has_sample
            })
        });
        if down && !repeat {
            tracing::debug!(generation,eligible,point=?crate::screen_interaction::pixel_picker::location(),"Screenshot color key eligibility");
        }
        if eligible && down && !repeat {
            crate::screen_interaction::pixel_picker::copy();
        }
        return eligible;
    }
    let Some(direction) = direction(text) else {
        return false;
    };
    let bit = 1 << direction;
    let (accepted, value) = REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        let Some(r) = slot.as_mut().filter(|r| current(r, generation, owner)) else {
            return (false, None);
        };
        if !down {
            let Some(e) = r.screenshot.as_mut() else {
                return (false, None);
            };
            if e.keyboard.owner != Some((owner, epoch)) {
                return (false, None);
            }
            let held = e.keyboard.pressed & bit != 0 || e.keyboard.suppressed & bit != 0;
            e.keyboard.pressed &= !bit;
            e.keyboard.suppressed &= !bit;
            if e.keyboard.pressed == 0 {
                e.region.finish_keyboard();
                e.keyboard.owner = None;
            }
            position_region_toolbar(r, false);
            return (held, None);
        }
        if !allowed(r) {
            return (false, None);
        }
        if r.screenshot
            .as_ref()
            .unwrap()
            .keyboard
            .owner
            .is_some_and(|token| token != (owner, epoch))
        {
            invalidate(r);
        }
        let e = r.screenshot.as_mut().unwrap();
        if repeat && e.keyboard.pressed & bit == 0 {
            return (true, None);
        }
        e.keyboard.owner = Some((owner, epoch));
        e.keyboard.pressed |= bit;
        if e.keyboard.suppressed & bit != 0 {
            return (true, None);
        };
        if !e.region.begin_keyboard() {
            return (true, None);
        };
        let step = if shift { 10 } else { 1 };
        let (dx, dy) = match direction {
            0 => (-step, 0),
            1 => (step, 0),
            2 => (0, -step),
            _ => (0, step),
        };
        let desktop = e.desktop_bounds();
        let action = if control {
            RegionNudge::Expand { dx, dy }
        } else {
            RegionNudge::Move { dx, dy }
        };
        if !e.region.nudge(action, desktop) {
            return (true, None);
        }
        let value = selection(r);
        r.queue_render();
        (true, value)
    });
    publish(value);
    accepted
}
/// Observe native repeat and focus only; Slint controls retain first refusal on key input.
pub(in crate::annotation) fn bind(
    window: &slint::Window,
    generation: u64,
    owner: Owner,
) -> impl Fn(slint::SharedString, bool, bool, bool) -> bool + use<> {
    let repeat = Rc::new(Cell::new(false));
    let epoch = Rc::new(Cell::new(0u64));
    let native_repeat = repeat.clone();
    let native_epoch = epoch.clone();
    let mut modifiers = winit::keyboard::ModifiersState::empty();
    let mut guide_key = crate::screen_interaction::screenshot_guides::ModifierTap::default();
    let mut picker_key = crate::screen_interaction::screenshot_guides::ModifierTap::default();
    window.on_winit_window_event(move |_, event| {
        match event {
            winit::event::WindowEvent::KeyboardInput { event, .. } => {
                use winit::keyboard::{Key, NamedKey};
                native_repeat.set(event.repeat);
                if guide_key.update(event, NamedKey::Alt, || {
                    if modifiers.control_key() || modifiers.shift_key() || modifiers.super_key() {
                        return None;
                    }
                    guide_crop(generation, owner)
                }) && toggle_guides(generation, owner)
                {
                    return EventResult::PreventDefault;
                }
                if crate::screen_interaction::pixel_picker::handle_key(
                    &mut picker_key,
                    event,
                    modifiers,
                    || guide_crop(generation, owner),
                ) {
                    return EventResult::PreventDefault;
                }
                if modifiers.is_empty()
                    && event.state.is_pressed()
                    && let Key::Character(key) = &event.logical_key
                    && let Some(step) = crate::screen_interaction::cursor_direction(key.as_str())
                    && move_screenshot_cursor(generation, owner, step)
                {
                    return EventResult::PreventDefault;
                }
                if (event.logical_key == Key::Named(NamedKey::Space)
                    || matches!(&event.logical_key, Key::Character(value) if value.as_str() == " "))
                    && drag_space(generation, owner, event.state.is_pressed())
                {
                    return EventResult::PreventDefault;
                }
                use slint::platform::Key as SlintKey;
                if let Owner::Canvas(_, revision) = owner
                    && modifiers.is_empty()
                    && event.state.is_pressed()
                    && let Some(step) = match event.logical_key {
                        Key::Named(NamedKey::ArrowLeft) => Some(-1),
                        Key::Named(NamedKey::ArrowRight) => Some(1),
                        _ => None,
                    }
                    && super::rounding::control(revision, step)
                {
                    return EventResult::PreventDefault;
                }
                let arrow = match &event.logical_key {
                    Key::Named(NamedKey::ArrowLeft) => Some(SlintKey::LeftArrow),
                    Key::Named(NamedKey::ArrowRight) => Some(SlintKey::RightArrow),
                    Key::Named(NamedKey::ArrowUp) => Some(SlintKey::UpArrow),
                    Key::Named(NamedKey::ArrowDown) => Some(SlintKey::DownArrow),
                    _ => None,
                };
                // Slint can retain a modifier released after the previous canvas retired.
                // A new owned window must use its own native state for pixel nudges.
                if let Some(arrow) = arrow
                    && (!event.state.is_pressed()
                        || (!modifiers.alt_key() && !modifiers.super_key()))
                    && handle(
                        generation,
                        (owner, native_epoch.get()),
                        &char::from(arrow).to_string(),
                        event.state.is_pressed(),
                        modifiers.control_key(),
                        modifiers.shift_key(),
                        event.repeat,
                    )
                {
                    return EventResult::PreventDefault;
                }
                let name = match &event.logical_key {
                    Key::Named(NamedKey::Space) => Some(" ".to_string()),
                    Key::Named(NamedKey::Enter) => {
                        Some(char::from(slint::platform::Key::Return).to_string())
                    }
                    Key::Named(NamedKey::F5) => {
                        Some(char::from(slint::platform::Key::F5).to_string())
                    }
                    Key::Character(value)
                        if matches!(value.as_str(), " " | "`")
                            || modifiers.control_key()
                            || modifiers.shift_key() =>
                    {
                        Some(value.to_string())
                    }
                    _ => None,
                };
                if modifiers.is_empty()
                    && let Key::Character(key) = &event.logical_key
                    && key.eq_ignore_ascii_case("c")
                    && handle(
                        generation,
                        (owner, native_epoch.get()),
                        key,
                        event.state.is_pressed(),
                        false,
                        false,
                        event.repeat,
                    )
                {
                    return EventResult::PreventDefault;
                }
                if !modifiers.alt_key()
                    && !modifiers.super_key()
                    && let Some(action) = name.as_deref().and_then(|name| {
                        screenshot_action(name, modifiers.control_key(), modifiers.shift_key())
                    })
                    && dispatch_action(
                        generation,
                        owner,
                        action,
                        event.state.is_pressed(),
                        event.repeat,
                    )
                {
                    return EventResult::PreventDefault;
                }
            }
            winit::event::WindowEvent::Focused(false) => {
                guide_key = Default::default();
                picker_key = Default::default();
                let previous = native_epoch.get();
                native_epoch.set(previous.wrapping_add(1));
                native_repeat.set(false);
                modifiers = Default::default();
                drag_modifiers(generation, owner, modifiers);
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if REGISTRY.with(|s| {
                        s.borrow()
                            .as_ref()
                            .is_some_and(|r| current(r, generation, owner))
                    }) {
                        image_navigation::lost_focus();
                    }
                    lost_focus(generation, owner, previous)
                });
            }
            winit::event::WindowEvent::ModifiersChanged(value) => {
                let m = value.state();
                modifiers = m;
                drag_modifiers(generation, owner, m);
                if REGISTRY.with(|s| {
                    s.try_borrow()
                        .is_ok_and(|s| s.as_ref().is_some_and(|r| current(r, generation, owner)))
                }) {
                    image_navigation::modifiers(
                        m.control_key() || m.shift_key() || m.alt_key() || m.super_key(),
                    );
                }
            }
            winit::event::WindowEvent::ScaleFactorChanged { .. }
                if matches!(owner, Owner::Canvas(..)) =>
            {
                // The native paint bridge can run before Slint updates its scale factor.
                // Preserve physical zoom only after this event propagates through the backend.
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if REGISTRY.with(|s| {
                        s.try_borrow().is_ok_and(|s| {
                            s.as_ref().is_some_and(|r| current(r, generation, owner))
                        })
                    }) {
                        image_navigation::refresh_geometry();
                    }
                });
            }
            _ => {}
        }
        EventResult::Propagate
    });
    move |text, down, control, shift| {
        handle(
            generation,
            (owner, epoch.get()),
            text.as_str(),
            down,
            control,
            shift,
            repeat.get(),
        )
    }
}

fn toggle_guides(generation: u64, owner: Owner) -> bool {
    let session = REGISTRY.with(|s| {
        let slot = s.try_borrow().ok()?;
        let r = slot.as_ref()?;
        (current(r, generation, owner) && allowed(r)).then_some(r.screenshot.as_ref()?.id)
    });
    session.is_some_and(crate::screen_interaction::pixel_picker::toggle_guides)
}

fn guide_crop(generation: u64, owner: Owner) -> Option<Rect> {
    REGISTRY.with(|s| {
        let slot = s.try_borrow().ok()?;
        let r = slot.as_ref()?;
        if !current(r, generation, owner) || !allowed(r) || !super::picker_available(r) {
            return None;
        }
        let crop = r.screenshot.as_ref()?.region.bounds();
        crate::screen_interaction::pixel_picker::set_origin(crop);
        crop
    })
}

fn drag_space(generation: u64, owner: Owner, down: bool) -> bool {
    if !matches!(owner, Owner::Canvas(..)) {
        return false;
    }
    REGISTRY.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(e) = slot
            .as_mut()
            .filter(|r| current(r, generation, owner))
            .and_then(|r| r.screenshot.as_mut())
            .filter(|e| e.pin.is_none())
        else {
            return false;
        };
        let accepted = e.region.dragging() || e.keyboard.drag_keys.space;
        e.keyboard.drag_keys.space = down && e.region.dragging();
        accepted
    })
}

fn drag_modifiers(generation: u64, owner: Owner, modifiers: winit::keyboard::ModifiersState) {
    if !matches!(owner, Owner::Canvas(..)) {
        return;
    }
    REGISTRY.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(e) = slot
                .as_mut()
                .filter(|r| current(r, generation, owner))
                .and_then(|r| r.screenshot.as_mut())
                .filter(|e| e.pin.is_none())
        {
            e.keyboard.drag_keys.shift = modifiers.shift_key();
            e.keyboard.drag_keys.alt = modifiers.alt_key();
        }
    });
}
fn lost_focus(generation: u64, owner: Owner, epoch: u64) {
    REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        if let Some(r) = slot.as_mut().filter(|r| current(r, generation, owner))
            && r.screenshot
                .as_ref()
                .is_some_and(|e| e.keyboard.owner == Some((owner, epoch)))
        {
            invalidate(r);
        }
    })
}
#[cfg(test)]
mod tests {
    use super::super::tests::{TestPlatform, lifecycle};
    use super::*;
    use slint::platform::Key;

    const ORIGINAL: Rect = Rect {
        left: 40,
        top: 40,
        right: 200,
        bottom: 160,
    };
    struct Fixture {
        owner: Owner,
        events: Rc<RefCell<Vec<ScreenshotEvent>>>,
    }
    impl Fixture {
        fn new() -> Self {
            slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
            super::super::super::init(|_| PassiveWindowPreparation::Ready, lifecycle());
            let events = Rc::new(RefCell::new(vec![]));
            let recorded = events.clone();
            super::super::super::set_handler(Rc::new(move |event| {
                if let AppEvent::Screenshot(event) = event {
                    recorded.borrow_mut().push(event);
                }
            }));
            FLOW.with(|s| {
                s.borrow_mut().state = ScreenshotState {
                    session: 51,
                    phase: ScreenshotPhase::Editing,
                    ..Default::default()
                }
            });
            let owner = REGISTRY.with(|s| {
                let mut s = s.borrow_mut();
                let r = s.as_mut().unwrap();
                r.generation = 42;
                r.document.mode = InteractionMode::Mouse;
                r.document
                    .session
                    .add(super::super::tests::object(Bounds::from_corners(
                        (60., 60.),
                        (100., 100.),
                    )));
                r.toolbar_state.main.open(AnnotationToolbar::new().unwrap());
                let bounds = Rect {
                    left: 0,
                    top: 0,
                    right: 300,
                    bottom: 200,
                };
                let window = AnnotationCanvas::new().unwrap();
                window.window().set_size(slint::PhysicalSize::new(300, 200));
                r.canvas_state
                    .canvases
                    .push(CanvasLayer::new(window, bounds));
                let frames = Arc::new(vec![CapturedRegion {
                    bounds,
                    pixels: [120, 160, 180, 255].repeat(300 * 200),
                }]);
                r.screenshot = Some(Editing {
                    pin: None,
                    id: 51,
                    capture: Arc::new(ScreenCaptureFrame {
                        revision: 1,
                        serial: 1,
                        regions: frames.as_ref().clone(),
                    }),
                    frames,
                    region: RegionEditor::new(ORIGINAL),
                    preview: None,
                    revision: 0,
                    accepted_after: 0,
                    image_content: None,
                    presented: 0,
                    feedback_placement: None,
                    toolbar_adjustment: 0,
                    toolbar_hidden_by_user: false,
                    keyboard: Default::default(),
                    initial_focus: None,
                    help: Default::default(),
                    size_input: Default::default(),
                });
                Owner::Canvas(0, r.canvas_state.canvases[0].revision())
            });
            Self { owner, events }
        }
        fn key(&self, key: Key, down: bool, ctrl: bool, shift: bool, repeat: bool) -> bool {
            handle(
                42,
                (self.owner, 0),
                &char::from(key).to_string(),
                down,
                ctrl,
                shift,
                repeat,
            )
        }
        fn bounds(&self) -> Rect {
            REGISTRY.with(|s| selection(s.borrow().as_ref().unwrap()).unwrap().1)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            super::super::super::shutdown();
        }
    }
    #[test]
    fn output_shortcuts_accept_idle_canvas_and_reject_a_stale_or_dragging_canvas() {
        let f = Fixture::new();
        assert!(action_allowed(42, f.owner, false));
        assert!(!action_allowed(41, f.owner, false));
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.document.mode = InteractionMode::Tool(0);
        });
        assert!(action_allowed(42, f.owner, false));
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            s.as_mut().unwrap().document.session.image_mask = Some(Arc::new(vec![ORIGINAL]));
        });
        assert!(action_allowed(42, f.owner, true));
        assert!(!action_allowed(42, f.owner, false));
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let region = &mut s.as_mut().unwrap().screenshot.as_mut().unwrap().region;
            assert!(region.begin(Point { x: 100, y: 100 }, 1., true));
        });
        assert!(!action_allowed(42, f.owner, true));
    }

    #[test]
    fn hiding_toolbar_keeps_selection_and_blocks_queued_toolbar_show() {
        let fixture = Fixture::new();
        let (window, revision) = REGISTRY.with(|slot| {
            let slot = slot.borrow();
            let r = slot.as_ref().unwrap();
            (
                r.toolbar_state.main.get().unwrap().clone_strong(),
                r.toolbar_state.main.revision(),
            )
        });
        window.show().unwrap();
        toggle_toolbar();
        super::super::toolbar_workflow::show_main(42, revision, 0);
        assert!(!window.window().is_visible());
        assert_eq!(fixture.bounds(), ORIGINAL);
        assert!(fixture.key(Key::RightArrow, true, false, false, false));
        assert!(fixture.key(Key::RightArrow, false, false, false, false));
        assert_eq!(fixture.bounds().left, ORIGINAL.left + 1);
        assert!(action_allowed(42, fixture.owner, false));
        toggle_toolbar();
        assert!(window.window().is_visible());
        assert_eq!(fixture.bounds().left, ORIGINAL.left + 1);
    }
    #[test]
    fn color_key_uses_raw_pixels_during_crop_drag_and_rejects_repeat_tools_and_foreign_focus() {
        let f = Fixture::new();
        use crate::screen_interaction::pixel_picker as picker;
        let (frames, core) = REGISTRY.with(|s| {
            let mut slot = s.borrow_mut();
            let r = slot.as_mut().unwrap();
            let e = r.screenshot.as_mut().unwrap();
            assert!(e.region.begin(Point { x: 100, y: 100 }, 1., true));
            (e.frames.clone(), FLOW.with(|s| s.borrow().state.clone()))
        });
        picker::begin(51, frames, Rc::new(|| {}));
        picker::sync(&core);
        picker::prepare(1., &lifecycle()).unwrap();
        picker::point(51, Some(Point { x: 80, y: 80 }));
        let send = |repeat| handle(42, (f.owner, 0), "c", true, false, false, repeat);
        assert!(send(false));
        assert!(send(true));
        assert!(matches!(
            f.events.borrow().as_slice(),
            [ScreenshotEvent::CopyColor {
                value: lexift_core::domain::screenshot::PickerValue::Rgb(
                    lexift_core::domain::screen_snapshot::Rgb(120, 160, 180)
                ),
                point: Point { x: 80, y: 80 },
                ..
            }]
        ));
        assert_eq!(f.bounds(), ORIGINAL);
        REGISTRY
            .with(|s| s.borrow_mut().as_mut().unwrap().document.mode = InteractionMode::Tool(0));
        assert!(!send(false));
        REGISTRY.with(|s| {
            let mut slot = s.borrow_mut();
            let r = slot.as_mut().unwrap();
            r.document.mode = InteractionMode::Mouse;
            r.lifecycle.annotation_foreground = Some(Rc::new(|| None));
        });
        assert!(!send(false));
        assert_eq!(f.events.borrow().len(), 1);
        picker::clear();
    }
    #[test]
    fn locked_crop_keyboard_routes_keep_anchor_and_escape_restores_geometry_only() {
        use lexift_core::domain::region_selection::{AspectRatio, SizeAxis};
        let f = Fixture::new();
        REGISTRY.with(|s| {
            let mut slot = s.borrow_mut();
            let r = slot.as_mut().unwrap();
            r.screenshot.as_mut().unwrap().region.apply_size(
                160,
                120,
                Some(AspectRatio::new(4, 3)),
                SizeAxis::Width,
                Rect {
                    left: 0,
                    top: 0,
                    right: 300,
                    bottom: 200,
                },
            );
        });
        assert!(f.key(Key::RightArrow, true, true, false, false));
        assert_eq!(
            f.bounds(),
            Rect {
                right: 201,
                bottom: 161,
                ..ORIGINAL
            }
        );
        assert!(f.key(Key::RightArrow, false, true, false, false));
        assert!(f.key(Key::DownArrow, true, true, true, false));
        assert_eq!(
            f.bounds(),
            Rect {
                right: 215,
                bottom: 171,
                ..ORIGINAL
            }
        );
        REGISTRY.with(|s| assert!(escape(s.borrow_mut().as_mut().unwrap())));
        assert_eq!(
            f.bounds(),
            Rect {
                right: 201,
                bottom: 161,
                ..ORIGINAL
            }
        );
        assert!(f.key(Key::DownArrow, true, true, true, true));
        assert_eq!(
            f.bounds(),
            Rect {
                right: 201,
                bottom: 161,
                ..ORIGINAL
            }
        );
        f.key(Key::DownArrow, false, true, false, false);
        REGISTRY.with(|s| {
            let mut slot = s.borrow_mut();
            let r = slot.as_mut().unwrap();
            assert_eq!(
                r.screenshot.as_ref().unwrap().region.aspect(),
                Some(AspectRatio::new(4, 3))
            );
            assert_eq!(r.document.session.objects.len(), 1);
            assert!(r.document.session.undo());
            assert!(r.document.session.objects.is_empty());
        });
    }
    #[test]
    fn keyboard_repeats_modifiers_multiple_arrows_and_escape_share_one_snapshot() {
        let f = Fixture::new();
        assert!(f.key(Key::RightArrow, true, false, false, false));
        assert!(f.key(Key::RightArrow, true, false, true, true));
        assert!(f.key(Key::DownArrow, true, true, false, false));
        assert_eq!(
            f.bounds(),
            Rect {
                left: 51,
                right: 211,
                bottom: 161,
                ..ORIGINAL
            }
        );
        assert!(f.key(Key::RightArrow, false, false, false, false));
        REGISTRY.with(|s| {
            assert!(
                s.borrow()
                    .as_ref()
                    .unwrap()
                    .screenshot
                    .as_ref()
                    .unwrap()
                    .region
                    .keyboard_adjusting()
            )
        });
        REGISTRY.with(|s| assert!(escape(s.borrow_mut().as_mut().unwrap())));
        assert_eq!(f.bounds(), ORIGINAL);
        assert!(f.key(Key::DownArrow, true, true, true, true));
        assert_eq!(f.bounds(), ORIGINAL);
        assert!(f.key(Key::DownArrow, false, false, false, false));
        assert!(f.key(Key::DownArrow, true, true, true, false));
        assert_eq!(f.bounds().bottom, 170);
        f.key(Key::DownArrow, false, false, false, false);
        REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref().unwrap();
            assert!(!r.screenshot.as_ref().unwrap().region.keyboard_adjusting());
            assert_eq!(
                r.document.session.objects[0].bounds,
                Bounds::from_corners((60., 60.), (100., 100.))
            );
            assert!(r.document.session.can_undo());
            assert!(r.toolbar_state.main.get().is_some());
        });
        // Each changed down event emits once; release and suppressed repeats emit nothing.
        assert_eq!(f.events.borrow().len(), 4);
    }
    #[test]
    fn keyboard_rejects_wrong_scope_stale_input_and_noop_updates() {
        let f = Fixture::new();
        REGISTRY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .unwrap()
                .screenshot
                .as_mut()
                .unwrap()
                .region = RegionEditor::new(Rect {
                left: 0,
                top: 0,
                right: 300,
                bottom: 200,
            })
        });
        assert!(f.key(Key::LeftArrow, true, false, true, false));
        assert!(f.key(Key::LeftArrow, false, false, false, false));
        assert!(f.events.borrow().is_empty());
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            assert_eq!(r.screenshot.as_ref().unwrap().revision, 0);
            r.screenshot.as_mut().unwrap().region = RegionEditor::new(ORIGINAL);
            r.screenshot.as_mut().unwrap().pin = Some((7, 9));
        });
        assert!(!f.key(Key::LeftArrow, true, false, false, false));
        REGISTRY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .unwrap()
                .screenshot
                .as_mut()
                .unwrap()
                .pin = None
        });
        FLOW.with(|s| s.borrow_mut().state.phase = ScreenshotPhase::Output);
        assert!(!f.key(Key::LeftArrow, true, false, false, false));
        FLOW.with(|s| s.borrow_mut().state.phase = ScreenshotPhase::Editing);
        REGISTRY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .unwrap()
                .set_mode(InteractionMode::Tool(0));
        });
        assert!(!f.key(Key::LeftArrow, true, false, false, false));
        REGISTRY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .unwrap()
                .set_mode(InteractionMode::Mouse);
        });
        assert!(!handle(
            41,
            (f.owner, 0),
            &char::from(Key::LeftArrow).to_string(),
            true,
            false,
            false,
            false
        ));
        assert_eq!(f.bounds(), ORIGINAL);
        assert!(f.key(Key::RightArrow, true, false, false, false));
        lost_focus(42, f.owner, 0);
        assert_eq!(f.bounds(), ORIGINAL);
        // A native repeat after focus loss cannot start another gesture.
        assert!(f.key(Key::RightArrow, true, false, false, true));
        assert_eq!(f.bounds(), ORIGINAL);
        assert!(handle(
            42,
            (f.owner, 1),
            &char::from(Key::RightArrow).to_string(),
            true,
            false,
            false,
            false
        ));
        lost_focus(42, f.owner, 0); // old focus loss and late keyup cannot cancel a newer gesture
        assert!(!f.key(Key::RightArrow, false, false, false, false));
        assert_eq!(f.bounds().left, 41);
        commit_current();
        REGISTRY.with(|s| {
            assert!(
                !s.borrow()
                    .as_ref()
                    .unwrap()
                    .screenshot
                    .as_ref()
                    .unwrap()
                    .region
                    .keyboard_adjusting()
            )
        });
        assert_eq!(
            f.events.borrow().last(),
            Some(&ScreenshotEvent::Selected {
                session: 51,
                bounds: f.bounds()
            })
        );
    }

    #[test]
    fn keyboard_slint_canvas_toolbar_routes_and_owned_controls() {
        use slint::platform::WindowEvent;
        let f = Fixture::new();
        let (canvas, toolbar, toolbar_owner) = REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref().unwrap();
            let canvas = match &r.canvas_state.canvases[0].window {
                canvas::Surface::Canvas(c) => c.clone_strong(),
                _ => panic!("screen canvas expected"),
            };
            (
                canvas,
                r.toolbar_state.main.get().unwrap().clone_strong(),
                Owner::Toolbar(r.toolbar_state.main.revision()),
            )
        });
        canvas.on_region_key(bind(canvas.window(), 42, f.owner));
        toolbar.on_region_key(bind(toolbar.window(), 42, toolbar_owner));
        canvas.show().unwrap();
        toolbar.show().unwrap();
        for window in [canvas.window(), toolbar.window()] {
            window.dispatch_event(WindowEvent::WindowActiveChanged(true));
            window.dispatch_event(WindowEvent::KeyPressed {
                text: char::from(Key::RightArrow).to_string().into(),
            });
            window.dispatch_event(WindowEvent::KeyReleased {
                text: char::from(Key::RightArrow).to_string().into(),
            });
        }
        assert_eq!(f.bounds().left, 42);
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.toolbar_state.panel.open(AnnotationPanel::new().unwrap());
        });
        assert!(!f.key(Key::DownArrow, true, false, false, false));
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.toolbar_state.panel.clear();
            r.toolbar_state
                .watermark
                .open(AnnotationWatermarkInput::new().unwrap());
        });
        assert!(!f.key(Key::DownArrow, true, false, false, false));
        REGISTRY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .unwrap()
                .toolbar_state
                .watermark
                .clear()
        });
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            assert!(r.screenshot.as_mut().unwrap().region.begin(
                Point { x: 100, y: 100 },
                1.,
                true
            ));
        });
        assert!(!f.key(Key::DownArrow, true, false, false, false));
        REGISTRY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .unwrap()
                .screenshot
                .as_mut()
                .unwrap()
                .region
                .cancel();
        });
        // Changing tools during an uncommitted segment rolls back only that segment.
        assert!(f.key(Key::DownArrow, true, false, false, false));
        REGISTRY.with(|s| {
            s.borrow_mut()
                .as_mut()
                .unwrap()
                .set_mode(InteractionMode::Tool(0));
        });
        assert_eq!(
            f.bounds(),
            Rect {
                left: 42,
                right: 202,
                ..ORIGINAL
            }
        );
        assert!(!f.key(Key::DownArrow, false, false, false, false));
    }

    #[test]
    fn help_mode_and_parameter_focus_refresh_without_document_changes() {
        let _f = Fixture::new();
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            let monitor = r.canvas_state.canvases[0].bounds;
            crate::screen_interaction::screenshot_help::prepare(1., monitor, &r.lifecycle).unwrap();
            let mouse = super::super::help_feedback(r).unwrap();
            r.render_state.frame_tasks.cancel_render();
            r.set_mode(InteractionMode::Tool(0));
            assert!(
                r.render_state.frame_tasks.render_pending(),
                "tool change must refresh read-only feedback"
            );
            let drawing = super::super::help_feedback(r).unwrap();
            assert_ne!(
                mouse.bounds.bottom - mouse.bounds.top,
                drawing.bounds.bottom - drawing.bounds.top
            );
            let panel = AnnotationPanel::new().unwrap();
            panel.set_menu(false);
            r.toolbar_state.panel.open(panel);
            assert!(
                super::super::help_feedback(r).is_some(),
                "a normal options panel does not own text input"
            );
        });
        for active in [true, false] {
            let revision = REGISTRY.with(|s| {
                let mut s = s.borrow_mut();
                let r = s.as_mut().unwrap();
                r.render_state.frame_tasks.cancel_render();
                r.toolbar_state
                    .panel
                    .get()
                    .unwrap()
                    .set_parameter_input_active(active);
                r.toolbar_state.panel.revision()
            });
            super::super::super::apply_panel_input(
                42,
                revision.wrapping_add(1),
                0,
                panel::Input::FocusChanged,
            );
            REGISTRY.with(|s| {
                assert!(
                    !s.borrow()
                        .as_ref()
                        .unwrap()
                        .render_state
                        .frame_tasks
                        .render_pending()
                )
            });
            super::super::super::apply_panel_input(42, revision, 0, panel::Input::FocusChanged);
            REGISTRY.with(|s| {
                let s = s.borrow();
                let r = s.as_ref().unwrap();
                assert!(r.render_state.frame_tasks.render_pending());
                assert_eq!(super::super::help_feedback(r).is_none(), active);
                assert_eq!(r.document.session.objects.len(), 1);
            });
        }
    }
    #[test]
    fn keyboard_output_commits_latest_crop_before_snapshot_without_undo_steps() {
        let f = Fixture::new();
        f.key(Key::RightArrow, true, false, false, false);
        f.key(Key::DownArrow, true, true, true, false);
        let latest = f.bounds();
        super::super::output(ScreenshotOutput::Copy);
        let events = f.events.borrow();
        let [
            ..,
            ScreenshotEvent::Selected { bounds, .. },
            ScreenshotEvent::Output { request, .. },
        ] = events.as_slice()
        else {
            panic!("crop must be synchronized before output")
        };
        assert_eq!(*bounds, latest);
        assert_eq!(request.snapshot.monitor, latest);
        drop(events);
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            assert!(!r.screenshot.as_ref().unwrap().region.keyboard_adjusting());
            assert_eq!(r.document.session.objects.len(), 1);
            assert!(r.document.session.undo());
            assert!(r.document.session.objects.is_empty());
            assert!(
                !r.document.session.undo(),
                "crop changes must not create history steps"
            );
        });
        FLOW.with(|s| s.borrow_mut().state.phase = ScreenshotPhase::Output);
        assert!(!f.key(Key::RightArrow, true, false, false, false));
        assert_eq!(f.bounds(), latest);
    }
    #[test]
    fn ocr_commits_keyboard_crop_blocks_mutation_and_owns_post_capture_feedback() {
        use lexift_core::domain::screenshot::OcrOutcome;
        let f = Fixture::new();
        f.key(Key::RightArrow, true, false, false, false);
        let expected = REGISTRY.with(|s| {
            s.borrow()
                .as_ref()
                .unwrap()
                .screenshot
                .as_ref()
                .unwrap()
                .region
                .bounds()
                .unwrap()
        });
        super::super::recognize_text();
        assert!(f.events.borrow().iter().any(
            |e| matches!(e, ScreenshotEvent::Recognize {session:51,bounds} if *bounds == expected)
        ));
        REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref().unwrap();
            assert!(r.toolbar_state.panel.get().is_none());
            assert!(r.editor.window().is_none());
        });
        let recovery = REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref().unwrap();
            super::super::Recovery {
                document: r.document.clone(),
                toolbar: Some((slint::PhysicalPosition::new(10, 10), true)),
                lifecycle: r.lifecycle.clone(),
            }
        });
        FLOW.with(|s| s.borrow_mut().recovery = Some(recovery));
        let objects = REGISTRY.with(|s| {
            s.borrow()
                .as_ref()
                .unwrap()
                .document
                .session
                .objects
                .clone()
        });
        let mut busy = FLOW.with(|s| s.borrow().state.clone());
        busy.phase = ScreenshotPhase::Recognizing;
        super::super::sync(&busy);
        assert!(!f.key(Key::RightArrow, true, false, false, true));
        super::super::super::undo();
        super::super::super::delete_selected();
        super::super::recognize_text();
        super::super::request(); // Repeated screenshot request must preserve the feedback context.
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            assert!(!r.set_mode(InteractionMode::Tool(0)));
            assert!(super::super::pointer(r, 0, 0, 70., 70.));
            assert!(super::super::pointer(r, 0, 1, 100., 100.));
            assert!(super::super::pointer(r, 0, 2, 100., 100.));
            assert_eq!(r.document.session.objects, objects);
            assert_eq!(
                r.screenshot.as_ref().unwrap().region.bounds(),
                Some(expected)
            );
            assert!(r.toolbar_state.main.get().unwrap().get_output_busy());
        });
        super::super::super::escape_from(focus::Origin::Unobserved);
        assert!(matches!(
            f.events.borrow().last(),
            Some(ScreenshotEvent::Cancelled { session: 51 })
        ));
        let mut done = busy;
        done.phase = ScreenshotPhase::Idle;
        done.ocr_result = Some(OcrOutcome::Copied);
        super::super::sync(&done);
        super::super::restore(51);
        REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref().unwrap();
            assert!(r.screenshot.is_none());
            assert_eq!(r.document.session.objects, objects);
            assert!(r.document.mode.is_mouse());
        });
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(20));
            slint::platform::update_timers_and_animations();
            if FLOW.with(|s| {
                s.borrow()
                    .toast
                    .get()
                    .is_some_and(|t| t.window().is_visible())
            }) {
                break;
            }
        }
        FLOW.with(|s| {
            let s = s.borrow();
            let toast = s.toast.get().unwrap();
            assert_eq!(
                toast.get_message(),
                crate::i18n::tr(OcrOutcome::Copied.message())
            );
            assert!(!toast.get_error());
            assert!(toast.window().is_visible());
            assert!(
                toast.window().size().width >= 320,
                "toast must not use Winit's 10px initial width"
            );
        });
        // New session retires the independent toast and all delayed show work.
        super::super::sync(&ScreenshotState {
            session: 52,
            phase: ScreenshotPhase::Preparing,
            ..Default::default()
        });
        assert!(FLOW.with(|s| s.borrow().toast.get().is_none()));
        super::super::super::shutdown();
    }
}

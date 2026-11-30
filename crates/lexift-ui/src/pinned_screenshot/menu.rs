//! Owned pin menus close before their command runs, so no OS selection fade enters later captures.
use super::*;
use crate::{PinContextMenu, PinMenuEntry};
use lexift_core::domain::geometry::{Point, Rect};
use slint::Model;

thread_local! {
    static ACTIVE: RefCell<Option<Menu>> = const { RefCell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

struct Menu {
    token: u64,
    pin: u64,
    group: i32,
    anchor: Point,
    origin: Option<lexift_core::ports::magnifier::WindowToken>,
    window: PinContextMenu,
    lifecycle: WindowLifecycleCallbacks,
    input: Rc<crate::screen_interaction::window::InputWork>,
    preparation: slint::Timer,
}

impl Drop for Menu {
    fn drop(&mut self) {
        self.preparation.stop();
        self.input.retire();
        (self.lifecycle.set_popup_dismissal)(self.window.window(), false);
        (self.lifecycle.cancel_window_interaction)(self.window.window());
        let _ = self.window.hide();
    }
}

pub(super) fn close(pin: Option<u64>) {
    let old = ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|m| pin.is_none_or(|id| m.pin == id))
        {
            slot.take()
        } else {
            None
        }
    });
    drop(old);
}

fn close_current(token: u64) {
    let pin = ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|m| m.token == token)
            .map(|m| m.pin)
    });
    if let Some(pin) = pin {
        close(Some(pin));
    }
}

fn owned_pin(id: u64) -> Option<PinnedScreenshotWindow> {
    STATE.with(|slot| {
        let slot = slot.borrow();
        let pin = slot.as_ref().filter(|r| !r.frozen)?.windows.get(&id)?;
        let window = pin.window.get()?;
        (pin.phase == Phase::Visible
            && window.get_context_available()
            && window.window().is_visible())
        .then(|| window.clone_strong())
    })
}

pub(super) fn open(id: u64, x: f32, y: f32) {
    let Some(owner) = owned_pin(id) else { return };
    let position = owner.window().position();
    let Some((prepare, lifecycle)) = STATE.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref()?;
        Some((r.prepare, r.lifecycle.clone()))
    }) else {
        return;
    };
    close(None);
    let Ok(window) = crate::screen_interaction::create(&lifecycle, PinContextMenu::new) else {
        return;
    };
    crate::theme::apply(&window);
    let scale = native_scale(owner.window());
    let anchor = Point {
        x: position.x + (x * scale).round() as i32,
        y: position.y + (y * scale).round() as i32,
    };
    let token = NEXT
        .get()
        .checked_add(1)
        .expect("pin menu identity exhausted");
    NEXT.set(token);
    set_rows(&window, rows(&owner, 0));
    window.on_hover_entry({
        let weak = window.as_weak();
        move |index| {
            if let Some(window) = weak.upgrade() {
                window.set_selected(index);
            }
        }
    });
    window.on_activate_entry(move |index| {
        if let Some((_, group, _)) = view(token) {
            queue(token, move || activate(token, group, index, false));
        }
    });
    window.on_key_action(move |event| queue(token, move || keyboard(token, event)));
    window.window().on_close_requested(move || {
        queue(token, move || close_current(token));
        slint::CloseRequestResponse::KeepWindowShown
    });
    let mut had_focus = false;
    window.window().on_winit_window_event(move |_, event| {
        if let winit::event::WindowEvent::Focused(focused) = event {
            if had_focus && !focused {
                queue(token, move || close_current(token));
            }
            had_focus |= focused;
        }
        EventResult::Propagate
    });
    window
        .window()
        .set_position(slint::PhysicalPosition::new(anchor.x, anchor.y));
    ACTIVE.with(|slot| {
        *slot.borrow_mut() = Some(Menu {
            token,
            pin: id,
            group: 0,
            anchor,
            origin: lifecycle.annotation_foreground.as_ref().and_then(|q| q()),
            window,
            lifecycle,
            input: crate::screen_interaction::window::InputWork::new(),
            preparation: slint::Timer::default(),
        });
    });
    schedule(token, prepare, 0);
}

fn queue(token: u64, work: impl FnOnce() + 'static) {
    let input = ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|m| m.token == token)
            .map(|m| Rc::clone(&m.input))
    });
    if let Some(input) = input {
        input.post(work);
    }
}

fn schedule(token: u64, prepare: fn(&slint::Window) -> PassiveWindowPreparation, attempt: u8) {
    ACTIVE.with(|slot| {
        let slot = slot.borrow();
        let Some(menu) = slot.as_ref().filter(|m| m.token == token) else {
            return;
        };
        menu.preparation.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(if attempt == 0 { 0 } else { 16 }),
            move || present(token, prepare, attempt),
        );
    });
}

fn present(token: u64, prepare: fn(&slint::Window) -> PassiveWindowPreparation, attempt: u8) {
    let target = ACTIVE.with(|slot| {
        let slot = slot.borrow();
        let menu = slot.as_ref().filter(|m| m.token == token)?;
        Some((
            menu.pin,
            menu.window.clone_strong(),
            menu.lifecycle.clone(),
            menu.anchor,
            menu.origin,
        ))
    });
    let Some((pin, window, lifecycle, anchor, origin)) = target else {
        return;
    };
    let Some(owner) = owned_pin(pin) else {
        close_current(token);
        return;
    };
    if lifecycle.annotation_foreground.as_ref().is_some_and(|q| {
        let current = q();
        current != origin && current != (lifecycle.annotation_window_token)(owner.window())
    }) {
        close_current(token);
        return;
    }
    match prepare(window.window()) {
        PassiveWindowPreparation::Pending if attempt < 8 => schedule(token, prepare, attempt + 1),
        PassiveWindowPreparation::Ready => {
            place(&window, &lifecycle, anchor);
            let weak = window.as_weak();
            let sink = Rc::new(move |input| {
                if matches!(input, crate::PopupPointerInput::DismissRequested { .. }) {
                    queue(token, move || close_current(token));
                } else if let Some(window) = weak.upgrade() {
                    crate::bridge::dispatch_pointer_input(window.window(), input);
                }
            });
            let raw = window.window();
            if !(lifecycle.configure_menu_window)(raw)
                || !(lifecycle.set_view_capture_exclusion)(raw, true)
                || window.show().is_err()
                || !(lifecycle.configure_menu_window)(raw)
                || !(lifecycle.complete_passive_window_show)(raw, sink)
                || !(lifecycle.set_popup_dismissal)(raw, true)
                || !(lifecycle.activate_user_requested_window)(raw)
            {
                close_current(token);
            } else {
                place(&window, &lifecycle, anchor);
            }
        }
        _ => close_current(token),
    }
}

fn place(window: &PinContextMenu, lifecycle: &WindowLifecycleCallbacks, anchor: Point) {
    let scale = native_scale(window.window()).max(0.1);
    let area = (lifecycle.popup_work_area)(anchor).unwrap_or(Rect {
        left: anchor.x - 920,
        top: anchor.y - 640,
        right: anchor.x + 920,
        bottom: anchor.y + 640,
    });
    window.set_view_limit((area.bottom - area.top) as f32 / scale);
    window.set_width_limit((area.right - area.left) as f32 / scale);
    let width = (window.get_content_width() * scale).round() as i32;
    let height = (window.get_content_height() * scale).round() as i32;
    window.window().set_size(slint::PhysicalSize::new(
        width.max(1) as u32,
        height.max(1) as u32,
    ));
    window.window().set_position(slint::PhysicalPosition::new(
        anchor
            .x
            .clamp(area.left, (area.right - width).max(area.left)),
        anchor
            .y
            .clamp(area.top, (area.bottom - height).max(area.top)),
    ));
}

fn rows(pin: &PinnedScreenshotWindow, group: i32) -> slint::ModelRc<PinMenuEntry> {
    let entries = pin.invoke_menu_entries(group);
    if group != 0 {
        let parent = pin
            .invoke_menu_entries(0)
            .iter()
            .find(|item| item.id == group);
        let mut items = entries.iter().collect::<Vec<_>>();
        if let Some(mut parent) = parent {
            parent.id = -1;
            parent.enabled = true;
            parent.child = false;
            items.insert(0, parent);
        }
        return slint::ModelRc::new(slint::VecModel::from(items));
    }
    if !pin.get_live() {
        let items = entries
            .iter()
            .filter(|item| item.id != 0 || item.separator)
            .collect::<Vec<_>>();
        return slint::ModelRc::new(slint::VecModel::from(items));
    }
    entries
}

fn view(token: u64) -> Option<(u64, i32, PinContextMenu)> {
    ACTIVE.with(|slot| {
        let slot = slot.borrow();
        let m = slot.as_ref().filter(|m| m.token == token)?;
        Some((m.pin, m.group, m.window.clone_strong()))
    })
}

fn set_rows(window: &PinContextMenu, entries: slint::ModelRc<PinMenuEntry>) {
    window.set_separator_count(entries.iter().filter(|entry| entry.separator).count() as i32);
    window.set_entries(entries);
}

fn reveal_selection(window: &PinContextMenu) {
    let Ok(selected) = usize::try_from(window.get_selected()) else {
        return;
    };
    let height = |row: PinMenuEntry| {
        if row.separator {
            window.get_separator_height()
        } else {
            window.get_row_height()
        }
    };
    let y = window.get_entries().iter().take(selected).map(height).sum();
    window.invoke_reveal_selection(y, window.get_row_height());
}

fn set_group(token: u64, group: i32, pin: &PinnedScreenshotWindow, selected: i32) {
    let view = ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let m = slot.as_mut().filter(|m| m.token == token)?;
        m.group = group;
        Some((m.window.clone_strong(), m.lifecycle.clone(), m.anchor))
    });
    if let Some((window, lifecycle, anchor)) = view {
        set_rows(&window, rows(pin, group));
        window.set_selected(selected);
        place(&window, &lifecycle, anchor);
        reveal_selection(&window);
    }
}

fn keyboard(token: u64, event: i32) {
    let Some((pin, group, window)) = view(token) else {
        return;
    };
    match event {
        0 | 6 if group != 0 => {
            if let Some(pin) = owned_pin(pin) {
                let parent = rows(&pin, 0).iter().position(|entry| entry.id == group);
                set_group(token, 0, &pin, parent.map_or(-1, |i| i as i32));
            }
        }
        0 => close_current(token),
        1..=4 => {
            let entries = window.get_entries();
            let selectable = entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| entry.enabled.then_some(i as i32))
                .collect::<Vec<_>>();
            let current = window.get_selected();
            let next = match event {
                1 => selectable
                    .iter()
                    .find(|&&i| i > current)
                    .or_else(|| selectable.first()),
                2 => selectable
                    .iter()
                    .rfind(|&&i| i < current)
                    .or_else(|| selectable.last()),
                3 => selectable.first(),
                _ => selectable.last(),
            };
            if let Some(&next) = next {
                window.set_selected(next);
                reveal_selection(&window);
            }
        }
        5 | 7 => activate(token, group, window.get_selected(), event == 5),
        _ => {}
    }
}

fn activate(token: u64, expected_group: i32, index: i32, expand_only: bool) {
    let Some((id, group, window)) = view(token) else {
        return;
    };
    if group != expected_group {
        return;
    }
    let Some(pin) = owned_pin(id) else {
        close_current(token);
        return;
    };
    let live = rows(&pin, group);
    let index = usize::try_from(index).ok();
    let entry = index
        .and_then(|i| window.get_entries().row_data(i))
        .and_then(|row| live.iter().find(|e| e.id == row.id && e.enabled));
    let Some(entry) = entry else { return };
    if entry.child {
        set_group(token, entry.id, &pin, 1);
        return;
    }
    if expand_only {
        return;
    }
    if entry.id == -1 {
        keyboard(token, 6);
        return;
    }
    drop(window);
    close_current(token);
    match entry.id {
        0 => pin.invoke_freeze_live(),
        1..=2 => pin.invoke_output_requested(entry.id - 1),
        3 => pin.invoke_recognize_requested(),
        4 => pin.invoke_view_recognition_requested(),
        5 => pin.invoke_annotate_requested(),
        6 => pin.invoke_visibility_requested(!pin.get_annotations_hidden()),
        7 => {
            let value = !pin.get_shadow_enabled();
            pin.set_shadow_enabled(value);
            pin.invoke_option_requested(0, value);
        }
        8 => {
            let value = !pin.get_topmost();
            pin.set_topmost(value);
            pin.invoke_option_requested(1, value);
        }
        9 => pin.invoke_policy_requested(!pin.get_locked(), pin.get_mouse_passthrough()),
        10 => pin.invoke_policy_requested(pin.get_locked(), !pin.get_mouse_passthrough()),
        11..=12 => pin.invoke_color_requested(entry.id - 11),
        13 => pin.invoke_close_requested(),
        200..=204 => pin.invoke_opacity_requested(100 - (entry.id - 200) * 20),
        210..=216 => pin.invoke_zoom_preset_requested(
            [25, 50, 75, 100, 150, 200, 0][(entry.id - 210) as usize],
        ),
        220..=223 => pin.invoke_transform_requested(entry.id - 220),
        230..=238 => pin.invoke_brightness_requested((entry.id - 230) * 25 - 100),
        240..=248 => pin.invoke_contrast_requested((entry.id - 240) * 25 - 100),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    };

    struct SoftwarePlatform;
    impl Platform for SoftwarePlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }

    #[test]
    fn menu_rows_follow_the_current_pin_and_keep_the_saved_operations_reachable() {
        slint::platform::set_platform(Box::new(SoftwarePlatform)).unwrap();
        let pin = PinnedScreenshotWindow::new().unwrap();
        let menu = PinContextMenu::new().unwrap();
        assert_eq!(rows(&pin, 0).row_data(0).unwrap().id, 1);
        pin.set_live(true);
        assert_eq!(rows(&pin, 0).row_data(0).unwrap().id, 0);
        assert!(!rows(&pin, 0).row_data(1).unwrap().enabled);
        pin.set_live(false);
        pin.set_content_opacity_percent(60);
        let opacity = rows(&pin, 101);
        assert_eq!(opacity.row_data(0).unwrap().id, -1);
        assert!(
            opacity
                .iter()
                .any(|entry| entry.id == 202 && entry.mark == 2)
        );
        pin.set_locked(true);
        pin.set_transform_enabled(true);
        assert!(
            !rows(&pin, 0)
                .iter()
                .find(|entry| entry.id == 103)
                .unwrap()
                .enabled
        );
        assert_eq!(rows(&pin, 104).row_count(), 10);
        assert_eq!(rows(&pin, 105).row_count(), 10);

        menu.set_entries(rows(&pin, 0));
        menu.set_view_limit(180.);
        menu.set_width_limit(240.);
        for scale in [1.0, 1.25] {
            menu.window()
                .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                    scale_factor: scale,
                });
            assert!((1. ..=240.).contains(&menu.get_content_width()));
            assert!((1. ..=180.).contains(&menu.get_content_height()));
        }
    }
}

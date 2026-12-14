//! Preview-free screenshot parameters for a new desktop capture.
use super::*;
use crate::{ScreenshotSizeInput, bridge::dispatch_pointer_input};
use lexift_core::domain::{
    region_selection::{AspectRatio, SizeAxis},
    screenshot::{CustomCapture, CustomPreferences, ShortcutTrigger},
};
use std::cell::Cell;

#[path = "screenshot_custom_presets.rs"]
pub(crate) mod manager;

thread_local! {
    static VIEW: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

struct Panel {
    version: u64,
    window: ScreenshotSizeInput,
    lifecycle: WindowLifecycleCallbacks,
    origin: Option<lexift_core::ports::magnifier::WindowToken>,
    input: Rc<crate::screen_interaction::window::InputWork>,
    prepare: slint::Timer,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.prepare.stop();
        self.input.retire();
        (self.lifecycle.cancel_window_interaction)(self.window.window());
        let _ = self.window.hide();
    }
}

pub(crate) fn active() -> bool {
    VIEW.with(|slot| slot.borrow().is_some())
}

pub(crate) fn close() {
    let old = VIEW.with(|slot| slot.borrow_mut().take());
    if let Some(panel) = old {
        manager::retire(manager::Owner::Standalone(panel.version));
        drop(panel);
    }
    crate::bridge::schedule_idle_memory_trim();
}

fn parent(version: u64) -> Option<ScreenshotSizeInput> {
    VIEW.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|p| p.version == version)
            .map(|p| p.window.clone_strong())
    })
}

fn current(version: u64) -> bool {
    VIEW.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|panel| panel.version == version)
    })
}

fn post(version: u64, work: impl FnOnce() + 'static) {
    let input = VIEW.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|p| p.version == version)
            .map(|p| p.input.clone())
    });
    if let Some(input) = input {
        input.post(work);
    }
}

pub(crate) fn open() {
    if !super::delay::available() || active() {
        return;
    }
    let Some((lifecycle, prepare)) = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref()?;
        Some((r.lifecycle.clone(), r.prepare))
    }) else {
        return;
    };
    let anchor = (lifecycle.toolbar_cursor_position)().unwrap_or_default();
    let Some(area) = (lifecycle.popup_work_area)(anchor) else {
        return;
    };
    let origin = lifecycle.annotation_foreground.as_ref().and_then(|q| q());
    let Ok(window) = crate::screen_interaction::create(&lifecycle, ScreenshotSizeInput::new) else {
        return;
    };
    crate::theme::apply(&window);
    window.set_standalone(true);
    window.set_position_fields(true);
    window.set_delay_options(delay_options());
    let draft = crate::bridge::custom_screenshot_preferences();
    install(&window, draft);
    let ratio = Rc::new(Cell::new(draft.locked.then(|| aspect(draft.size))));
    let layout = (lifecycle.screenshot_displays)()
        .into_iter()
        .map(|(b, _)| b)
        .collect::<Vec<_>>();
    let last = FLOW.with(|slot| {
        let slot = slot.borrow();
        let last = slot.state.last_region.as_ref()?;
        lexift_core::domain::screenshot_presets::matches_layout(&last.layout, &layout)
            .then_some(last.bounds)
    });
    let version = NEXT
        .get()
        .checked_add(1)
        .expect("custom screenshot panel identity exhausted");
    NEXT.set(version);
    let weak = window.as_weak();
    let choices = Rc::new(RefCell::new(Vec::new()));
    let refreshed = choices.clone();
    let refresh = Rc::new(move || {
        if let Some(w) = weak.upgrade() {
            *refreshed.borrow_mut() = super::size_input::refresh_preset_options(&w, &layout, last);
        }
    });
    refresh();
    let weak = window.as_weak();
    let preset_ratio = ratio.clone();
    window.on_preset_requested(move |index| {
        let Some(window) = weak.upgrade() else { return };
        if window.get_preset_manager_open() {
            return;
        }
        if matches!(index, -2 | -3) {
            let refresh = refresh.clone();
            post(version, move || {
                let Some(window) = parent(version) else {
                    return;
                };
                let adding = if index == -2 {
                    let Some(draft) = read(&window) else {
                        window
                            .set_feedback(crate::i18n::tr("Invalid dimensions or position").into());
                        return;
                    };
                    if !(draft.fixed_size || draft.fixed_position) {
                        window.set_feedback(crate::i18n::tr("Set a fixed size or position").into());
                        return;
                    }
                    Some(draft)
                } else {
                    None
                };
                window.set_feedback("".into());
                manager::open(
                    manager::Owner::Standalone(version),
                    &window,
                    adding,
                    refresh,
                );
            });
            return;
        }
        let Some((label, data)) = preset_choice(&choices.borrow(), last, index) else {
            return;
        };
        install(&window, data);
        preset_ratio.set(data.locked.then(|| aspect(data.size)));
        window.set_preset_selection(label);
    });
    let weak = window.as_weak();
    let locked = ratio.clone();
    window.on_lock_requested(move |enable| {
        if let Some(window) = weak.upgrade() {
            locked.set(enable.then(|| size(&window)).flatten().map(aspect));
            window.set_locked(locked.get().is_some());
        }
    });
    let weak = window.as_weak();
    let swapped = ratio.clone();
    window.on_swap_requested(move || {
        if let Some(window) = weak.upgrade() {
            let width = window.get_width_text();
            window.set_width_text(window.get_height_text());
            window.set_height_text(width);
            swapped.set(swapped.get().map(AspectRatio::swapped));
        }
    });
    let weak = window.as_weak();
    window.on_dimension_edited(move |axis| {
        if let Some(w) = weak.upgrade() {
            constrain_dimension(
                axis,
                ratio.get(),
                w.get_width_text(),
                w.get_height_text(),
                |value| w.set_width_text(value),
                |value| w.set_height_text(value),
            );
        }
    });
    let weak = window.as_weak();
    window.on_draft_changed(move |_, _| {
        if let Some(window) = weak.upgrade() {
            validate(&window);
        }
    });
    let weak = window.as_weak();
    window.on_position_changed(move || {
        if let Some(window) = weak.upgrade() {
            validate(&window);
        }
    });
    validate(&window);
    window.on_apply(move |_, _| post(version, move || start(version)));
    window.on_cancel(move || post(version, close));
    window.on_escape_pressed(move || post(version, close));
    window.window().on_close_requested(move || {
        post(version, close);
        slint::CloseRequestResponse::KeepWindowShown
    });
    let weak = window.as_weak();
    let begin_drag = lifecycle.begin_window_drag;
    window.on_header_drag_requested(move |_, _| {
        if let Some(w) = weak.upgrade() {
            post(version, move || {
                begin_drag(w.window());
            });
        }
    });
    window
        .window()
        .set_position(slint::PhysicalPosition::new(area.left, area.top));
    VIEW.with(|slot| {
        *slot.borrow_mut() = Some(Panel {
            version,
            window,
            lifecycle,
            origin,
            input: crate::screen_interaction::window::InputWork::new(),
            prepare: slint::Timer::default(),
        });
    });
    crate::bridge::cancel_idle_memory_trim();
    present(version, prepare, area, 0);
}

fn delay_options() -> slint::ModelRc<slint::SharedString> {
    let delays = [
        crate::i18n::tr("Screenshot now"),
        "0.5 s".into(),
        "1 s".into(),
        "3 s".into(),
        "5 s".into(),
        "10 s".into(),
        "30 s".into(),
        "60 s".into(),
    ];
    slint::ModelRc::new(slint::VecModel::from(
        delays.map(slint::SharedString::from).to_vec(),
    ))
}

fn delay_index(ms: u32) -> i32 {
    CustomCapture::DELAYS
        .iter()
        .position(|delay| *delay == ms)
        .unwrap_or(0) as i32
}

pub(super) fn aspect(size: (u32, u32)) -> AspectRatio {
    AspectRatio::new(u64::from(size.0), u64::from(size.1))
}

fn constrain_dimension(
    axis: i32,
    ratio: Option<AspectRatio>,
    width: slint::SharedString,
    height: slint::SharedString,
    set_width: impl FnOnce(slint::SharedString),
    set_height: impl FnOnce(slint::SharedString),
) {
    let Some(ratio) = ratio else { return };
    let (axis, value) = if axis == 0 {
        (SizeAxis::Width, width)
    } else {
        (SizeAxis::Height, height)
    };
    if let Some(value) = value.trim().parse::<u32>().ok().filter(|v| *v != 0) {
        let (w, h) = ratio.dimensions(axis, value.into());
        match axis {
            SizeAxis::Width => set_height(h.to_string().into()),
            SizeAxis::Height => set_width(w.to_string().into()),
        }
    }
}

pub(super) fn install(window: &ScreenshotSizeInput, draft: CustomPreferences) {
    window.set_fixed_size(draft.fixed_size);
    window.set_fixed_position(draft.fixed_position);
    window.set_locked(draft.locked);
    window.set_delay_index(delay_index(draft.delay_ms));
    fill(window, draft.size, draft.position);
}

fn preset_choice(
    choices: &[(slint::SharedString, super::size_input::PresetGeometry)],
    last: Option<Rect>,
    index: i32,
) -> Option<(slint::SharedString, CustomPreferences)> {
    use super::size_input::PresetGeometry;
    let (label, geometry) = if index == -1 {
        (
            crate::i18n::tr("Last screenshot region").into(),
            PresetGeometry::Region(last?),
        )
    } else {
        choices.get(usize::try_from(index).ok()?)?.clone()
    };
    let mut result = CustomPreferences {
        fixed_size: true,
        ..Default::default()
    };
    match geometry {
        PresetGeometry::Custom(data) => return Some((label, data)),
        PresetGeometry::Size(w, h) => {
            result.size = (w as u32, h as u32);
            result.locked = true;
        }
        PresetGeometry::Region(b) => {
            result.size = (
                (i64::from(b.right) - i64::from(b.left)) as u32,
                (i64::from(b.bottom) - i64::from(b.top)) as u32,
            );
            result.position = Point {
                x: b.left,
                y: b.top,
            };
            result.fixed_position = true;
        }
    }
    Some((label, result))
}

fn fill(window: &ScreenshotSizeInput, size: (u32, u32), position: Point) {
    window.set_width_text(size.0.to_string().into());
    window.set_height_text(size.1.to_string().into());
    window.set_x_text(position.x.to_string().into());
    window.set_y_text(position.y.to_string().into());
}

fn size(window: &ScreenshotSizeInput) -> Option<(u32, u32)> {
    parse_size(window.get_width_text(), window.get_height_text())
}

fn parse_size(width: slint::SharedString, height: slint::SharedString) -> Option<(u32, u32)> {
    let width = width.trim().parse().ok()?;
    let height = height.trim().parse().ok()?;
    (width != 0 && height != 0).then_some((width, height))
}

fn validate(window: &ScreenshotSizeInput) {
    let valid_size = size(window).is_some();
    window.set_dimensions_valid(valid_size);
    window.set_valid(
        (!window.get_fixed_size() || valid_size)
            && (!window.get_fixed_position() || super::size_input::position(window).is_some()),
    );
}

fn present(
    version: u64,
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    area: Rect,
    attempt: u8,
) {
    let info = VIEW.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().filter(|p| p.version == version)?;
        Some((
            panel.window.clone_strong(),
            panel.lifecycle.clone(),
            panel.origin,
        ))
    });
    let Some((window, lifecycle, origin)) = info else {
        return;
    };
    if lifecycle
        .annotation_foreground
        .as_ref()
        .is_some_and(|query| query() != origin)
    {
        close();
        return;
    }
    let raw = window.window();
    match prepare(raw) {
        PassiveWindowPreparation::Pending if attempt < 8 => VIEW.with(|slot| {
            if let Some(panel) = slot.borrow().as_ref().filter(|p| p.version == version) {
                panel.prepare.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(16),
                    move || present(version, prepare, area, attempt + 1),
                );
            }
        }),
        PassiveWindowPreparation::Ready => {
            let place = || {
                let scale = raw.scale_factor().max(0.1);
                let work_width = (area.right - area.left).max(1) as u32;
                let work_height = (area.bottom - area.top).max(1) as u32;
                let width =
                    ((window.get_content_width() * scale).ceil() as u32).clamp(1, work_width);
                let height =
                    ((window.get_content_height() * scale).ceil() as u32).clamp(1, work_height);
                raw.set_size(slint::PhysicalSize::new(width, height));
                raw.set_position(slint::PhysicalPosition::new(
                    area.left + (work_width - width) as i32 / 2,
                    area.top + (work_height - height) as i32 / 2,
                ));
            };
            place();
            let weak = window.as_weak();
            let sink = Rc::new(move |event| {
                if current(version)
                    && let Some(window) = weak.upgrade()
                {
                    dispatch_pointer_input(window.window(), event);
                }
            });
            if !(lifecycle.configure_menu_window)(raw)
                || !(lifecycle.set_view_capture_exclusion)(raw, true)
                || window.show().is_err()
                || !(lifecycle.complete_passive_window_show)(raw, sink)
                || !(lifecycle.activate_user_requested_window)(raw)
            {
                close();
            } else {
                place();
                if window.get_fixed_size() {
                    window.invoke_focus_width();
                }
            }
        }
        _ => close(),
    }
}

fn start(version: u64) {
    if !super::delay::available() {
        return;
    }
    let request = VIEW.with(|slot| {
        let slot = slot.borrow();
        let panel = slot.as_ref().filter(|p| p.version == version)?;
        let w = &panel.window;
        if w.get_preset_manager_open() {
            return None;
        }
        Some((read(w)?, panel.lifecycle.clone(), panel.origin))
    });
    if let Some((options, lifecycle, origin)) = request {
        close();
        let trigger = ShortcutTrigger {
            point: (lifecycle.toolbar_cursor_position)(),
            foreground: lifecycle
                .annotation_foreground
                .as_ref()
                .and_then(|q| q())
                .or(origin),
        };
        emit(ScreenshotEvent::CustomRequested(trigger, options));
    }
}

fn read(w: &ScreenshotSizeInput) -> Option<CustomPreferences> {
    read_with_defaults(w, crate::bridge::custom_screenshot_preferences())
}

pub(super) fn read_with_defaults(
    w: &ScreenshotSizeInput,
    saved: CustomPreferences,
) -> Option<CustomPreferences> {
    Some(CustomPreferences {
        size: size(w).or((!w.get_fixed_size()).then_some(saved.size))?,
        position: super::size_input::position(w)
            .or((!w.get_fixed_position()).then_some(saved.position))?,
        fixed_size: w.get_fixed_size(),
        fixed_position: w.get_fixed_position(),
        locked: w.get_locked(),
        delay_ms: *CustomCapture::DELAYS.get(w.get_delay_index() as usize)?,
    })
}

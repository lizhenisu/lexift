//! Preview-free screenshot parameters for a new desktop capture.
use super::*;
use crate::{ScreenshotSizeInput, bridge::dispatch_pointer_input};
use lexift_core::domain::{
    region_selection::{AspectRatio, SizeAxis},
    screenshot::{CustomCapture, ShortcutTrigger},
};
use std::cell::Cell;

thread_local! {
    static VIEW: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
    static LAST: Cell<Option<Draft>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct Draft {
    size: (u32, u32),
    position: Point,
    fixed_size: bool,
    fixed_position: bool,
    locked: bool,
    delay: i32,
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

pub(crate) fn close() {
    let old = VIEW.with(|slot| slot.borrow_mut().take());
    drop(old);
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
    if !super::delay::available() || VIEW.with(|slot| slot.borrow().is_some()) {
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
    window.set_delay_options(slint::ModelRc::new(slint::VecModel::from(
        delays.map(slint::SharedString::from).to_vec(),
    )));
    let draft = LAST.get().unwrap_or(Draft {
        size: (500, 500),
        position: Point::default(),
        fixed_size: false,
        fixed_position: false,
        locked: false,
        delay: 0,
    });
    window.set_fixed_size(draft.fixed_size);
    window.set_fixed_position(draft.fixed_position);
    window.set_locked(draft.locked);
    window.set_delay_index(draft.delay);
    fill(&window, draft.size, draft.position);
    let ratio = Rc::new(Cell::new(draft.locked.then(|| {
        AspectRatio::new(u64::from(draft.size.0), u64::from(draft.size.1))
    })));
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
    let presets = super::size_input::refresh_preset_options(&window, &layout, last);
    let weak = window.as_weak();
    let preset_ratio = ratio.clone();
    window.on_preset_requested(move |index| {
        use super::size_input::PresetGeometry;
        let Some(window) = weak.upgrade() else { return };
        let row = if index == -1 {
            last.map(|b| {
                (
                    crate::i18n::tr("Last screenshot region").into(),
                    PresetGeometry::Region(b),
                )
            })
        } else {
            presets.get(index as usize).cloned()
        };
        let Some((label, options)) = row else { return };
        let (size, point, fixed_position) = match options {
            PresetGeometry::Size(w, h) => ((w as u32, h as u32), Point::default(), false),
            PresetGeometry::Region(b) => (
                (
                    (i64::from(b.right) - i64::from(b.left)) as u32,
                    (i64::from(b.bottom) - i64::from(b.top)) as u32,
                ),
                Point {
                    x: b.left,
                    y: b.top,
                },
                true,
            ),
        };
        fill(&window, size, point);
        window.set_fixed_size(true);
        window.set_fixed_position(fixed_position);
        window.set_locked(!fixed_position);
        preset_ratio
            .set((!fixed_position).then(|| AspectRatio::new(u64::from(size.0), u64::from(size.1))));
        window.set_preset_selection(label);
    });
    let weak = window.as_weak();
    let locked = ratio.clone();
    window.on_lock_requested(move |enable| {
        if let Some(window) = weak.upgrade() {
            locked.set(
                enable
                    .then(|| size(&window))
                    .flatten()
                    .map(|(w, h)| AspectRatio::new(w.into(), h.into())),
            );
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
        if let (Some(window), Some(ratio)) = (weak.upgrade(), ratio.get()) {
            let (axis, value) = if axis == 0 {
                (SizeAxis::Width, window.get_width_text())
            } else {
                (SizeAxis::Height, window.get_height_text())
            };
            if let Some(value) = value.parse::<u32>().ok().filter(|v| *v != 0) {
                let (w, h) = ratio.dimensions(axis, value.into());
                match axis {
                    SizeAxis::Width => window.set_height_text(h.to_string().into()),
                    SizeAxis::Height => window.set_width_text(w.to_string().into()),
                }
            }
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
    let version = NEXT
        .get()
        .checked_add(1)
        .expect("custom screenshot panel identity exhausted");
    NEXT.set(version);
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
    present(version, prepare, area, 0);
}

fn fill(window: &ScreenshotSizeInput, size: (u32, u32), position: Point) {
    window.set_width_text(size.0.to_string().into());
    window.set_height_text(size.1.to_string().into());
    window.set_x_text(position.x.to_string().into());
    window.set_y_text(position.y.to_string().into());
}

fn size(window: &ScreenshotSizeInput) -> Option<(u32, u32)> {
    let width = window.get_width_text().trim().parse().ok()?;
    let height = window.get_height_text().trim().parse().ok()?;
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
        let options = Draft {
            size: size(w)
                .or((!w.get_fixed_size()).then(|| LAST.get().map_or((500, 500), |d| d.size)))?,
            position: super::size_input::position(w)
                .or((!w.get_fixed_position()).then(Point::default))?,
            fixed_size: w.get_fixed_size(),
            fixed_position: w.get_fixed_position(),
            locked: w.get_locked(),
            delay: w.get_delay_index(),
        };
        let delay = *CustomCapture::DELAYS.get(options.delay as usize)?;
        let custom = CustomCapture {
            size: options.fixed_size.then_some(options.size),
            position: options.fixed_position.then_some(options.position),
            delay_ms: delay,
        };
        Some((options, custom, panel.lifecycle.clone(), panel.origin))
    });
    if let Some((options, custom, lifecycle, origin)) = request {
        LAST.set(Some(options));
        close();
        let trigger = ShortcutTrigger {
            point: (lifecycle.toolbar_cursor_position)(),
            foreground: lifecycle
                .annotation_foreground
                .as_ref()
                .and_then(|q| q())
                .or(origin),
        };
        emit(ScreenshotEvent::CustomRequested(trigger, custom));
    }
}

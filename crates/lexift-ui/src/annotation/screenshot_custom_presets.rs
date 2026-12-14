//! Transient editor for named screenshot parameters.
use super::*;
use crate::{CustomScreenshotPresetsWindow, ScreenshotSavePreviewWindow};
use lexift_core::domain::{
    screenshot_presets::{CustomEdit, CustomPreset, CustomPresets},
    settings::SettingsChange,
};

thread_local! {
    static MANAGER: RefCell<Option<Manager>> = const { RefCell::new(None) };
    static SEQUENCE: Cell<u64> = const { Cell::new(0) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    Standalone(u64),
    Selection(u64),
    Save(u64, u64),
}

#[derive(Clone)]
enum Parent {
    Size(slint::Weak<ScreenshotSizeInput>),
    Save(slint::Weak<ScreenshotSavePreviewWindow>),
}

enum LiveParent {
    Size(ScreenshotSizeInput),
    Save(ScreenshotSavePreviewWindow),
}

impl Parent {
    fn upgrade(&self) -> Option<LiveParent> {
        match self {
            Self::Size(w) => w.upgrade().map(LiveParent::Size),
            Self::Save(w) => w.upgrade().map(LiveParent::Save),
        }
    }
}

impl LiveParent {
    fn downgrade(&self) -> Parent {
        match self {
            Self::Size(w) => Parent::Size(w.as_weak()),
            Self::Save(w) => Parent::Save(w.as_weak()),
        }
    }

    fn window(&self) -> &slint::Window {
        match self {
            Self::Size(w) => w.window(),
            Self::Save(w) => w.window(),
        }
    }

    fn set_preset_manager_open(&self, open: bool) {
        match self {
            Self::Size(w) => w.set_preset_manager_open(open),
            Self::Save(w) => w.set_preset_manager_open(open),
        }
    }
}

struct Manager {
    generation: u64,
    owner: Owner,
    parent: Parent,
    window: CustomScreenshotPresetsWindow,
    lifecycle: WindowLifecycleCallbacks,
    input: Rc<crate::screen_interaction::window::InputWork>,
    preparation: slint::Timer,
    foreground: Option<lexift_core::ports::magnifier::WindowToken>,
    pending: Option<(u64, Option<u64>)>,
    baseline: CustomPreferences,
    ratio: Option<AspectRatio>,
    return_to_parent: Rc<dyn Fn()>,
}

fn sequence() -> u64 {
    let next = SEQUENCE
        .get()
        .checked_add(1)
        .expect("screenshot preset request identity exhausted");
    SEQUENCE.set(next);
    next
}

/// Retire the manager before its size panel is destroyed.
pub(crate) fn retire(owner: Owner) {
    let owned = MANAGER.with(|slot| slot.borrow().as_ref().is_some_and(|m| m.owner == owner));
    if owned {
        retire_manager(false, false);
    }
}

fn close(restore_focus: bool) {
    retire_manager(restore_focus, true);
}

fn retire_manager(restore_focus: bool, notify_parent: bool) {
    let Some(manager) = MANAGER.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    manager.preparation.stop();
    manager.input.retire();
    let query = &manager.lifecycle.annotation_foreground;
    let token = (manager.lifecycle.annotation_window_token)(manager.window.window());
    let restore_focus =
        restore_focus && token.is_some() && query.as_ref().and_then(|q| q()) == token;
    (manager.lifecycle.cancel_window_interaction)(manager.window.window());
    let _ = manager.window.hide();
    if notify_parent && let Some(parent) = manager.parent.upgrade() {
        parent.set_preset_manager_open(false);
        (manager.return_to_parent)();
        if restore_focus
            && (query.as_ref().and_then(|q| q()) == manager.foreground
                || query.as_ref().and_then(|q| q()) == token)
        {
            (manager.lifecycle.activate_user_requested_window)(parent.window());
        }
    }
}

pub(crate) fn exclusion() -> Option<lexift_core::ports::magnifier::WindowToken> {
    MANAGER.with(|slot| {
        let slot = slot.borrow();
        let manager = slot.as_ref()?;
        (manager.lifecycle.annotation_window_token)(manager.window.window())
    })
}

pub(crate) fn apply_theme() {
    MANAGER.with(|slot| {
        if let Some(m) = slot.borrow().as_ref() {
            crate::theme::apply(&m.window);
        }
    });
}

pub(crate) fn open(
    owner: Owner,
    parent: &ScreenshotSizeInput,
    adding: Option<CustomPreferences>,
    return_to_parent: Rc<dyn Fn()>,
) -> bool {
    open_owned(
        owner,
        LiveParent::Size(parent.clone_strong()),
        adding,
        return_to_parent,
    )
}

pub(crate) fn open_for_save(
    owner: (u64, u64),
    parent: &ScreenshotSavePreviewWindow,
    adding: Option<CustomPreferences>,
    return_to_parent: Rc<dyn Fn()>,
) -> bool {
    open_owned(
        Owner::Save(owner.0, owner.1),
        LiveParent::Save(parent.clone_strong()),
        adding,
        return_to_parent,
    )
}

fn open_owned(
    owner: Owner,
    parent: LiveParent,
    adding: Option<CustomPreferences>,
    return_to_parent: Rc<dyn Fn()>,
) -> bool {
    if MANAGER.with(|slot| slot.borrow().is_some()) {
        return false;
    }
    let Some((lifecycle, prepare)) = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref()?;
        Some((r.lifecycle.clone(), r.prepare))
    }) else {
        return false;
    };
    let Ok(window) =
        crate::screen_interaction::create(&lifecycle, CustomScreenshotPresetsWindow::new)
    else {
        return false;
    };
    let area =
        (lifecycle.popup_work_area)((lifecycle.toolbar_cursor_position)().unwrap_or_default());
    let Some(area) = area else { return false };
    let foreground = lifecycle.annotation_foreground.as_ref().and_then(|q| q());
    crate::theme::apply(&window);
    window.set_adding(adding.is_some());
    window.set_delays(delay_options());
    let generation = sequence();
    let input = crate::screen_interaction::window::InputWork::new();
    let work = input.clone();
    window.on_action(move |action| work.post(move || act(generation, action)));
    let work = input.clone();
    window.on_choose(move |index| work.post(move || choose(generation, index)));
    let work = input.clone();
    window.window().on_close_requested(move || {
        work.post(move || act(generation, 6));
        slint::CloseRequestResponse::KeepWindowShown
    });
    window.on_lock_requested(move |locked| {
        with_manager(generation, |manager| {
            manager.ratio = locked
                .then(|| read_size(&manager.window))
                .flatten()
                .map(aspect);
            manager.window.set_locked(manager.ratio.is_some());
        });
    });
    window.on_dimension_edited(move |axis| {
        with_manager(generation, |manager| {
            let w = &manager.window;
            constrain_dimension(
                axis,
                manager.ratio,
                w.get_width_text(),
                w.get_height_text(),
                |value| w.set_width_text(value),
                |value| w.set_height_text(value),
            );
        });
    });
    window
        .window()
        .set_position(slint::PhysicalPosition::new(area.left, area.top));
    let mut manager = Manager {
        generation,
        owner,
        parent: parent.downgrade(),
        window,
        lifecycle,
        input,
        preparation: slint::Timer::default(),
        foreground,
        pending: None,
        baseline: CustomPreferences::default(),
        ratio: None,
        return_to_parent,
    };
    let list = crate::bridge::custom_screenshot_presets();
    render(&manager, &list);
    if let Some(draft) = adding {
        fill(&mut manager, None, draft);
    } else if let Some(first) = list.entries.first() {
        manager.window.set_selected(0);
        fill(&mut manager, Some(first), first.parameters);
    } else {
        fill(&mut manager, None, CustomPreferences::default());
    }
    parent.set_preset_manager_open(true);
    MANAGER.with(|slot| *slot.borrow_mut() = Some(manager));
    present(generation, prepare, area, 0);
    true
}

fn with_manager(generation: u64, update: impl FnOnce(&mut Manager)) {
    MANAGER.with(|slot| {
        if let Some(m) = slot
            .borrow_mut()
            .as_mut()
            .filter(|m| m.generation == generation)
        {
            update(m);
        }
    });
}

fn present(
    generation: u64,
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    area: Rect,
    attempt: u8,
) {
    let view = MANAGER.with(|slot| {
        let slot = slot.borrow();
        let m = slot.as_ref().filter(|m| m.generation == generation)?;
        Some((
            m.window.clone_strong(),
            m.lifecycle.clone(),
            m.parent.clone(),
            m.foreground,
        ))
    });
    let Some((window, lifecycle, parent, foreground)) = view else {
        return;
    };
    let raw = window.window();
    match prepare(raw) {
        PassiveWindowPreparation::Pending if attempt < 8 => with_manager(generation, |m| {
            m.preparation.start(
                slint::TimerMode::SingleShot,
                Duration::from_millis(16),
                move || present(generation, prepare, area, attempt + 1),
            );
        }),
        PassiveWindowPreparation::Ready => {
            let Some(owner) = parent.upgrade() else {
                close(false);
                return;
            };
            let scale = raw.scale_factor().max(0.1);
            let area_width = (area.right - area.left).max(1) as u32;
            let area_height = (area.bottom - area.top).max(1) as u32;
            let width = ((window.get_initial_width() * scale).ceil() as u32).min(area_width);
            let height = ((500.0 * scale).ceil() as u32).min(area_height);
            raw.set_size(slint::PhysicalSize::new(width, height));
            raw.set_position(slint::PhysicalPosition::new(
                area.left + ((area_width - width) / 2) as i32,
                area.top + ((area_height - height) / 2) as i32,
            ));
            let weak = window.as_weak();
            let sink = Rc::new(move |event| {
                if let Some(w) = weak.upgrade() {
                    dispatch_pointer_input(w.window(), event);
                }
            });
            if !(lifecycle.attach_tool_window)(raw, owner.window())
                || !(lifecycle.set_view_capture_exclusion)(raw, true)
                || window.show().is_err()
                || !(lifecycle.complete_passive_window_show)(raw, sink)
            {
                close(false);
            } else if foreground.is_some()
                && lifecycle.annotation_foreground.as_ref().and_then(|q| q()) == foreground
                && (lifecycle.activate_user_requested_window)(raw)
            {
                window.invoke_focus_name();
            }
        }
        _ => close(false),
    }
}

fn read_size(w: &CustomScreenshotPresetsWindow) -> Option<(u32, u32)> {
    parse_size(w.get_width_text(), w.get_height_text())
}

fn fill(manager: &mut Manager, preset: Option<&CustomPreset>, data: CustomPreferences) {
    let w = &manager.window;
    w.set_preset_title(preset.map_or("", |p| &p.title).into());
    w.set_description(preset.map_or("", |p| &p.description).into());
    w.set_width_text(data.size.0.to_string().into());
    w.set_height_text(data.size.1.to_string().into());
    w.set_x_text(data.position.x.to_string().into());
    w.set_y_text(data.position.y.to_string().into());
    w.set_fixed_size(data.fixed_size);
    w.set_fixed_position(data.fixed_position);
    w.set_locked(data.locked);
    w.set_delay_index(delay_index(data.delay_ms));
    w.set_feedback("".into());
    w.set_confirming(0);
    manager.baseline = data;
    manager.ratio = data.locked.then(|| aspect(data.size));
}

fn read(manager: &Manager) -> Option<CustomPreferences> {
    let w = &manager.window;
    let pos = || {
        Some(Point {
            x: w.get_x_text().trim().parse().ok()?,
            y: w.get_y_text().trim().parse().ok()?,
        })
    };
    Some(CustomPreferences {
        size: read_size(w).or((!w.get_fixed_size()).then_some(manager.baseline.size))?,
        position: pos().or((!w.get_fixed_position()).then_some(manager.baseline.position))?,
        fixed_size: w.get_fixed_size(),
        fixed_position: w.get_fixed_position(),
        locked: w.get_locked(),
        delay_ms: *CustomCapture::DELAYS.get(w.get_delay_index() as usize)?,
    })
}

fn render(manager: &Manager, list: &CustomPresets) {
    let labels = list
        .entries
        .iter()
        .map(|p| slint::SharedString::from(p.title.as_str()))
        .collect::<Vec<_>>();
    manager
        .window
        .set_rows(slint::ModelRc::new(slint::VecModel::from(labels)));
}

fn choose(generation: u64, index: i32) {
    let list = crate::bridge::custom_screenshot_presets();
    with_manager(generation, |m| {
        if m.pending.is_some() || m.window.get_confirming() != 0 {
            return;
        }
        if let Some(preset) = list.entries.get(index as usize) {
            m.window.set_selected(index);
            fill(m, Some(preset), preset.parameters);
        }
    });
}

fn copy_title(list: &CustomPresets, title: &str) -> String {
    let suffix = crate::i18n::tr("Preset copy suffix");
    for number in 1..=list.entries.len() + 1 {
        let tail = if number == 1 {
            format!(" {suffix}")
        } else {
            format!(" {suffix} {number}")
        };
        let prefix: String = title
            .chars()
            .take(64usize.saturating_sub(tail.chars().count()))
            .collect();
        let candidate = format!("{}{tail}", prefix.trim_end());
        if !list
            .entries
            .iter()
            .any(|p| p.title.to_lowercase() == candidate.to_lowercase())
        {
            return candidate;
        }
    }
    unreachable!("a bounded preset list cannot fill all copy names")
}

fn act(generation: u64, action: i32) {
    if action == 6 {
        if MANAGER.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|m| m.generation == generation && m.pending.is_none())
        }) {
            close(true);
        }
        return;
    }
    let Some(handler) = EXPORT_HANDLER.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let list = crate::bridge::custom_screenshot_presets();
    let mut event = None;
    with_manager(generation, |m| {
        let w = &m.window;
        if m.pending.is_some() {
            return;
        }
        if action == 0 {
            w.set_selected(-1);
            fill(
                m,
                None,
                CustomPreferences {
                    fixed_size: true,
                    ..Default::default()
                },
            );
            m.window.invoke_focus_name();
            return;
        }
        let selected = list.entries.get(w.get_selected() as usize);
        let id = selected.map(|p| p.id);
        let edit = match (action, selected) {
            (1, _) => {
                let Some(parameters) = read(m) else {
                    w.set_feedback(crate::i18n::tr("Invalid dimensions or position").into());
                    return;
                };
                CustomEdit::Save {
                    id,
                    title: w.get_preset_title().to_string(),
                    description: w.get_description().to_string(),
                    parameters,
                }
            }
            (2, Some(p)) => CustomEdit::Duplicate {
                id: p.id,
                title: copy_title(&list, &p.title),
            },
            (3, Some(p)) if w.get_confirming() == 3 => CustomEdit::Delete(p.id),
            (4, _) if w.get_confirming() == 4 => CustomEdit::RestoreDefaults,
            _ => return,
        };
        let mut expected = list.clone();
        if let Err(error) = expected.apply(&edit) {
            w.set_feedback(crate::i18n::tr(error).into());
            return;
        }
        let select = match &edit {
            CustomEdit::Save { id, .. } => id.or(Some(expected.last_id)),
            CustomEdit::Duplicate { .. } => Some(expected.last_id),
            CustomEdit::Delete(_) | CustomEdit::RestoreDefaults => {
                expected.entries.first().map(|p| p.id)
            }
        };
        let request = sequence();
        m.pending = Some((request, select));
        w.set_busy(true);
        w.set_feedback("".into());
        event = Some(AppEvent::SettingsChangeRequested {
            change: SettingsChange::CustomScreenshotPresets { request, edit },
        });
    });
    if let Some(event) = event {
        handler(event);
    }
}

pub(crate) fn completed(request: u64, saved: bool) {
    let list = crate::bridge::custom_screenshot_presets();
    let mut dismiss = false;
    MANAGER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(m) = slot.as_mut() else { return };
        let Some((id, selected)) = m.pending else {
            return;
        };
        if id != request {
            return;
        }
        m.pending = None;
        m.window.set_busy(false);
        if !saved {
            m.window
                .set_feedback(crate::i18n::tr("Could not save screenshot preset").into());
            return;
        }
        if m.window.get_adding() {
            dismiss = true;
            return;
        }
        render(m, &list);
        let selected =
            selected.and_then(|id| list.entries.iter().enumerate().find(|(_, p)| p.id == id));
        m.window
            .set_selected(selected.map_or(-1, |(i, _)| i as i32));
        if let Some((_, p)) = selected {
            fill(m, Some(p), p.parameters);
        } else {
            fill(m, None, CustomPreferences::default());
        }
    });
    if dismiss {
        close(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_core::domain::{settings::ThemePreference, ui_language::UiLanguage};

    #[test]
    fn render_screenshot_preset_manager_in_all_languages_themes_and_scales() {
        slint::platform::set_platform(Box::new(super::super::super::tests::TestPlatform)).unwrap();
        for language in UiLanguage::ALL {
            crate::i18n::select(language);
            for (dark, theme) in [
                (false, ThemePreference::Light),
                (true, ThemePreference::Dark),
            ] {
                crate::theme::set_current(theme);
                for scale in [1., 1.25] {
                    for adding in [false, true] {
                        let window = CustomScreenshotPresetsWindow::new().unwrap();
                        window.set_adding(adding);
                        window.set_rows(slint::ModelRc::new(slint::VecModel::from(vec![
                            "First fixture".into(),
                            "Second fixture".into(),
                        ])));
                        window.set_delays(delay_options());
                        window.set_selected(0);
                        window.set_preset_title("First fixture".into());
                        window.set_description("Synthetic coordinates".into());
                        window.set_width_text("220".into());
                        window.set_height_text("140".into());
                        window.set_x_text("-125".into());
                        window.set_y_text("220".into());
                        window.set_fixed_size(true);
                        window.set_fixed_position(true);
                        window.set_locked(true);
                        window.set_delay_index(1);
                        crate::theme::apply(&window);
                        window.window().dispatch_event(
                            slint::platform::WindowEvent::ScaleFactorChanged {
                                scale_factor: scale,
                            },
                        );
                        let width = (window.get_initial_width() * scale).round() as u32;
                        let height = (500. * scale).round() as u32;
                        window
                            .window()
                            .set_size(slint::PhysicalSize::new(width, height));
                        let image = window.window().take_snapshot().unwrap();
                        assert_eq!((image.width(), image.height()), (width, height));
                        assert!(image.as_slice().iter().any(|p| p.a > 0 && p.r != p.g));
                        if std::env::var_os("LEXIFT_CUSTOM_PRESET_RENDER").is_some() {
                            crate::i18n::write_test_bitmap(
                                concat!(
                                    env!("CARGO_MANIFEST_DIR"),
                                    "/../../target/screenshot-interaction-rework/custom-preset-render"
                                ),
                                &format!(
                                    "{}-{}-{}-{}",
                                    language.code(),
                                    dark,
                                    (scale * 100.) as i32,
                                    adding
                                ),
                                width,
                                height,
                                image.as_slice().iter().map(|p| [p.r, p.g, p.b, p.a]),
                            );
                        }
                    }
                }
            }
        }
        crate::i18n::select(UiLanguage::EnglishUs);
        crate::theme::set_current(ThemePreference::Light);
    }
}

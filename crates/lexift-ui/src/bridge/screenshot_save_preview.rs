//! Save settings and owned file actions for one frozen screenshot.
use super::{PassiveWindowPreparation, WindowLifecycleCallbacks, dispatch_pointer_input};
use crate::annotation::screenshot::custom::manager;
use crate::{
    ScreenshotSavePreviewAction as Action, ScreenshotSavePreviewRequest,
    ScreenshotSavePreviewUpdate as Update, ScreenshotSavePreviewWindow,
};
use lexift_core::{
    AppEvent,
    domain::{
        geometry::Rect,
        image_resize::MAX_PIXELS,
        screenshot_save_paths::{self, Edit, Tag},
        settings::SettingsChange,
    },
    ports::{
        annotation_save::{
            ImageFormat, ImageOpenRequest, SaveSizeChoices, screenshot_save_filename,
        },
        magnifier::WindowToken,
    },
};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

type ActionSender = std::sync::mpsc::Sender<Action>;
type Owner = (u64, u64);
type Services = (
    fn(&slint::Window) -> PassiveWindowPreparation,
    WindowLifecycleCallbacks,
);

thread_local! {
    static SERVICES: RefCell<Option<Services>> = const { RefCell::new(None) };
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

struct View {
    owner: Owner,
    window: ScreenshotSavePreviewWindow,
    lifecycle: WindowLifecycleCallbacks,
    prepare: slint::Timer,
    original: [u32; 2],
    choices: SaveSizeChoices,
    ratio: [u32; 2],
    dimensions: [Option<u32>; 2],
    actions: ActionSender,
    tags: Vec<Tag>,
    tag_target: Option<String>,
    editing_tag: Option<String>,
    pending_tag: Option<u64>,
}

static NEXT_TAG_REQUEST: AtomicU64 = AtomicU64::new(1);

pub(super) fn init(
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    lifecycle: WindowLifecycleCallbacks,
) {
    SERVICES.with(|slot| *slot.borrow_mut() = Some((prepare, lifecycle)));
}

pub(super) fn shutdown() {
    close(Action::Cancel);
    SERVICES.with(|slot| slot.borrow_mut().take());
}

pub(super) fn active() -> bool {
    VIEW.with(|slot| slot.borrow().is_some())
}

pub(super) fn apply_theme() {
    VIEW.with(|slot| {
        if let Some(view) = slot.borrow().as_ref() {
            crate::theme::apply(&view.window);
        }
    });
}

pub(super) fn sync(tags: &[Tag]) {
    let stale = VIEW.with(|slot| {
        slot.borrow().as_ref().is_some_and(|view| {
            !crate::annotation::screenshot::output_current(view.owner.0, view.owner.1)
        })
    });
    if stale {
        close(Action::Cancel);
    } else {
        VIEW.with(|slot| {
            if let Some(view) = slot.borrow_mut().as_mut()
                && view.pending_tag.is_none()
                && view.tags != tags
            {
                view.tags = tags.to_vec();
                view.render_tags();
            }
        });
    }
}

fn close(choice: Action) {
    let Some(view) = VIEW.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    manager::retire(manager::Owner::Save(view.owner.0, view.owner.1));
    view.prepare.stop();
    (view.lifecycle.cancel_window_interaction)(view.window.window());
    if matches!(choice, Action::Dismiss)
        && let Some(preview) = (view.lifecycle.annotation_window_token)(view.window.window())
    {
        crate::annotation::screenshot::return_save_preview_focus(
            view.owner.0,
            view.owner.1,
            preview,
        );
    }
    let _ = view.window.hide();
    drop(view.window);
    let _ = view.actions.send(choice);
    super::schedule_idle_memory_trim();
}

pub(crate) fn current_window(owner: Owner) -> Option<ScreenshotSavePreviewWindow> {
    VIEW.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|view| view.owner == owner)
            .map(|view| view.window.clone_strong())
    })
}

const PERCENT_PRECISION: u64 = 1_000_000;

fn dimension_text(pixels: u32, original: u32, percent: bool) -> String {
    if !percent {
        return pixels.to_string();
    }
    let scaled = (u64::from(pixels) * 100 * PERCENT_PRECISION + u64::from(original) / 2)
        / u64::from(original);
    let whole = scaled / PERCENT_PRECISION;
    let fraction = scaled % PERCENT_PRECISION;
    if fraction == 0 {
        return whole.to_string();
    }
    format!("{whole}.{fraction:06}")
        .trim_end_matches('0')
        .into()
}

fn parse_dimension(text: &str, original: u32, percent: bool) -> Option<u32> {
    let text = text.trim();
    let pixels = if percent {
        let (whole, fraction) = text.split_once(['.', ',']).unwrap_or((text, ""));
        if (whole.is_empty() && fraction.is_empty())
            || fraction.len() > 6
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        let whole = if whole.is_empty() {
            0
        } else {
            whole.parse::<u128>().ok()?
        };
        let fraction = if fraction.is_empty() {
            0
        } else {
            fraction.parse::<u128>().ok()? * 10_u128.pow(6 - fraction.len() as u32)
        };
        let scaled = whole
            .checked_mul(u128::from(PERCENT_PRECISION))?
            .checked_add(fraction)?;
        let denominator = u128::from(100 * PERCENT_PRECISION);
        let rounded = scaled
            .checked_mul(u128::from(original))?
            .checked_add(denominator / 2)?
            / denominator;
        u64::try_from(rounded).ok()?
    } else {
        text.parse::<u64>().ok()?
    };
    (1..=MAX_PIXELS).contains(&pixels).then_some(pixels as u32)
}

impl View {
    fn size(&self) -> Option<[u32; 2]> {
        let [Some(w), Some(h)] = self.dimensions else {
            return None;
        };
        (u64::from(w) * u64::from(h) <= MAX_PIXELS).then_some([w, h])
    }

    fn update_preview(&self) {
        let size = self.size();
        self.window.set_valid(size.is_some());
        if let Some([w, h]) = size {
            self.window
                .set_output_ratio((w as f32 / h as f32).clamp(0.000_001, 1_000_000.));
        }
    }

    fn write_dimension(&self, axis: usize) {
        let text = self.dimensions[axis].map_or_else(String::new, |pixels| {
            dimension_text(pixels, self.original[axis], self.window.get_percent())
        });
        if axis == 0 {
            self.window.set_width_text(text.into());
        } else {
            self.window.set_height_text(text.into());
        }
    }
}

fn edit(owner: Owner, axis: i32) {
    let (axis, other) = if axis == 0 { (0, 1) } else { (1, 0) };
    VIEW.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(view) = slot.as_mut().filter(|view| view.owner == owner) else {
            return;
        };
        let window = &view.window;
        let text = if axis == 0 {
            window.get_width_text()
        } else {
            window.get_height_text()
        };
        let value = parse_dimension(&text, view.original[axis], window.get_percent());
        view.dimensions[axis] = value;
        if window.get_locked() {
            let source = u64::from(view.ratio[axis]);
            let target = u64::from(view.ratio[other]);
            view.dimensions[other] = value.and_then(|pixels| {
                let result = ((u64::from(pixels) * target + source / 2) / source).max(1);
                (result <= MAX_PIXELS).then_some(result as u32)
            });
            view.write_dimension(other);
        }
        window.set_preset_index(-1);
        view.update_preview();
    });
}

fn current_size(owner: Owner) -> Option<[u32; 2]> {
    VIEW.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|view| view.owner == owner)?
            .size()
    })
}

fn change_unit(owner: Owner, percent: bool) {
    VIEW.with(|slot| {
        let slot = slot.borrow();
        let Some(view) = slot.as_ref().filter(|view| view.owner == owner) else {
            return;
        };
        view.window.set_percent(percent);
        view.write_dimension(0);
        view.write_dimension(1);
    });
}

pub(super) fn open(request: ScreenshotSavePreviewRequest) {
    use Action::{Cancel, Native};
    let ScreenshotSavePreviewRequest {
        owner,
        frame,
        original,
        choices,
        anchor,
        directory,
        name,
        options,
        actions,
    } = request;
    if !crate::annotation::screenshot::output_current(owner.0, owner.1) {
        let _ = actions.send(Cancel);
        return;
    }
    let Some((prepare_window, lifecycle)) = SERVICES.with(|slot| slot.borrow().clone()) else {
        let _ = actions.send(Native);
        return;
    };
    let Ok(window) =
        crate::screen_interaction::create(&lifecycle, ScreenshotSavePreviewWindow::new)
    else {
        let _ = actions.send(Native);
        return;
    };
    close(Cancel);
    crate::theme::apply(&window);
    let raw = window.window();
    let width = (frame.bounds.right - frame.bounds.left) as u32;
    let height = (frame.bounds.bottom - frame.bounds.top) as u32;
    window.set_preview(slint::Image::from_rgba8_premultiplied(
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &frame.pixels,
            width,
            height,
        ),
    ));
    window.set_original_size(format!("{} × {} px", original[0], original[1]).into());
    install_choices(&window, &choices);
    window.set_directory(directory.into());
    window.set_allow_jpeg(options.formats.contains(&ImageFormat::Jpeg));
    window.set_jpeg(options.default_format == ImageFormat::Jpeg);
    window.set_file_name(
        screenshot_save_filename(&name, options.default_format)
            .unwrap_or(name)
            .into(),
    );
    window.on_switch_format(move |jpeg| change_format(owner, jpeg));
    window.on_paste_destination(move || paste_destination(owner));
    window.on_file_name_edited(move || {
        if let Some(window) = current_window(owner) {
            clear_file_feedback(&window);
        }
    });
    window.on_browse(move || request_browse(owner));
    window.on_select_path(move |index| select_path(owner, index));
    window.on_browse_tag(move || browse(owner, true));
    window.on_save_tag(move || request_tag_edit(owner, false));
    window.on_remove_tag(move || request_tag_edit(owner, true));

    window.on_edited(move |axis| edit(owner, axis));
    window.on_change_unit(move |percent| change_unit(owner, percent));
    window.on_lock_changed(move |locked| {
        if let Some(window) = current_window(owner) {
            if locked {
                let Some(size) = current_size(owner) else {
                    return;
                };
                VIEW.with(|slot| {
                    if let Some(view) = slot.borrow_mut().as_mut() {
                        view.ratio = size;
                    }
                });
            }
            window.set_locked(locked);
        }
    });
    window.on_select_preset(move |index| pick(owner, index));
    window.on_reset(move || {
        if let Some(w) = current_window(owner) {
            w.set_preset_index(0);
        }
        pick(owner, 0);
    });
    window.on_submit(move || request_save(owner));
    let cancel = move || {
        slint::Timer::single_shot(Duration::ZERO, move || {
            if current_window(owner).is_some_and(|window| {
                !window.get_busy() && !window.get_tag_busy() && !window.get_mode_offer_open()
            }) {
                close(Action::Dismiss);
            }
        })
    };
    window.on_cancel(cancel);
    raw.on_close_requested(move || {
        cancel();
        slint::CloseRequestResponse::KeepWindowShown
    });
    let anchor = crate::annotation::screenshot::save_preview_anchor(owner.0, owner.1, anchor);
    let area = (lifecycle.popup_work_area)(anchor);
    let foreground = lifecycle
        .annotation_foreground
        .as_ref()
        .and_then(|query| query())
        .filter(|&token| crate::annotation::screenshot::owns_output_foreground(token));
    if let Some(area) = area {
        raw.set_position(slint::PhysicalPosition::new(area.left, area.top));
    }
    VIEW.with(|slot| {
        let view = View {
            owner,
            window,
            lifecycle,
            prepare: Default::default(),
            original,
            choices,
            ratio: original,
            dimensions: original.map(Some),
            actions,
            tags: saved_paths(),
            tag_target: None,
            editing_tag: None,
            pending_tag: None,
        };
        view.write_dimension(0);
        view.write_dimension(1);
        view.update_preview();
        view.render_tags();
        *slot.borrow_mut() = Some(view);
    });
    super::cancel_idle_memory_trim();
    prepare(owner, prepare_window, area, foreground, 0);
}

pub(super) fn update(owner: Owner, update: Update) {
    let Some(window) = current_window(owner).filter(|window| window.get_busy()) else {
        return;
    };
    window.set_busy(false);
    match update {
        Update::Directory(Some(path)) => {
            window.set_directory(path.into());
            clear_file_feedback(&window);
            VIEW.with(|slot| {
                if let Some(view) = slot.borrow().as_ref() {
                    view.render_tags();
                }
            });
        }
        Update::Directory(None) => {}
        Update::PastedDestination {
            directory,
            name,
            format,
        } => {
            window.set_directory(directory.into());
            window.set_file_name(name.into());
            window.set_jpeg(format == ImageFormat::Jpeg);
            clear_file_feedback(&window);
            VIEW.with(|slot| {
                if let Some(view) = slot.borrow_mut().as_mut() {
                    view.tag_target = None;
                    view.render_tags();
                }
            });
        }
        Update::TagDirectory(path) => {
            if let Some(path) = path {
                window.set_tag_directory(path.into());
            }
        }
        Update::DirectoryUnavailable => {
            let label = crate::i18n::tr("Choose a valid folder").into();
            if window.get_tag_open() {
                window.set_tag_feedback(label);
            } else {
                window.set_replace(false);
                window.set_file_feedback(label);
            }
        }
        Update::Conflict => {
            window.set_replace(true);
            window
                .set_file_feedback(crate::i18n::tr("A file with this name already exists.").into());
        }
        Update::InvalidName => invalid_name(&window),
        Update::Failed => {
            window.set_replace(false);
            window
                .set_file_feedback(crate::i18n::tr("Could not save screenshot. Try again.").into());
        }
    }
}

fn paste_destination(owner: Owner) -> bool {
    VIEW.with(|slot| {
        let slot = slot.borrow();
        let Some(view) = slot
            .as_ref()
            .filter(|view| view.owner == owner && !view.window.get_busy())
        else {
            return false;
        };
        // Use the same Slint clipboard as the focused editor. Returning false
        // hands normal text paste, including cursor placement, back to it.
        let context = i_slint_core::window::WindowInner::from_pub(view.window.window()).context();
        let text = context
            .platform()
            .clipboard_text(i_slint_core::platform::Clipboard::DefaultClipboard);
        if text
            .as_deref()
            .is_some_and(|text| !screenshot_save_paths::looks_like_destination(text))
        {
            return false;
        }
        if view.actions.send(Action::PasteDestination(text)).is_ok() {
            view.window.set_busy(true);
        }
        true
    })
}

fn clear_file_feedback(window: &ScreenshotSavePreviewWindow) {
    window.set_replace(false);
    window.set_file_feedback(Default::default());
}

fn invalid_name(window: &ScreenshotSavePreviewWindow) {
    window.set_replace(false);
    window.set_file_feedback(
        crate::i18n::tr("Enter a valid file name matching the image format.").into(),
    );
}

fn format(jpeg: bool) -> ImageFormat {
    if jpeg {
        ImageFormat::Jpeg
    } else {
        ImageFormat::Png
    }
}

fn change_format(owner: Owner, jpeg: bool) {
    let Some(window) = current_window(owner).filter(|window| !window.get_busy()) else {
        return;
    };
    if jpeg == window.get_jpeg() {
        return;
    }
    let previous = format(window.get_jpeg());
    window.set_jpeg(jpeg);
    let name = window.get_file_name();
    if let Some((stem, suffix)) = name.rsplit_once('.')
        && previous.accepts_extension(suffix)
    {
        window.set_file_name(format!("{stem}.{}", format(jpeg).extension()).into());
    }
    clear_file_feedback(&window);
}

fn request_browse(owner: Owner) {
    browse(owner, false);
}

fn browse(owner: Owner, tag: bool) {
    VIEW.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(view) = slot
            .as_mut()
            .filter(|view| view.owner == owner && !view.window.get_busy())
        else {
            return;
        };
        let request = ImageOpenRequest {
            owner: (view.lifecycle.annotation_window_token)(view.window.window()),
            title: crate::i18n::tr("Save location"),
        };
        let action = if tag {
            Action::BrowseTag(request)
        } else {
            Action::Browse(request)
        };
        if view.actions.send(action).is_ok() {
            if !tag {
                view.tag_target = None;
            }
            view.window.set_busy(true);
        }
    });
}

fn saved_paths() -> Vec<Tag> {
    super::APP_WINDOW_REGISTRY.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|registry| registry.latest_state.settings.screenshot_save_paths.clone())
            .unwrap_or_default()
    })
}

impl View {
    fn tag_index(&self) -> Option<usize> {
        let current = self.window.get_directory();
        let target = self.tag_target.as_deref().unwrap_or(&current);
        self.tags.iter().position(|tag| tag.directory == target)
    }

    fn render_tags(&self) {
        let translate = |text| slint::SharedString::from(crate::i18n::tr(text));
        let current = self.window.get_directory();
        let active = self
            .tags
            .iter()
            .position(|tag| tag.directory == current.as_str());
        let mut rows = self
            .tags
            .iter()
            .map(|tag| tag.name.as_str().into())
            .collect::<Vec<_>>();
        rows.push(translate("Add path tag"));
        if self.tag_index().is_some() {
            rows.push(translate("Edit path tag"));
        }
        self.window
            .set_path_index(active.map_or(-1, |index| index as i32));
        self.window
            .set_paths(slint::ModelRc::new(slint::VecModel::from(rows)));
    }
}

fn select_path(owner: Owner, index: i32) {
    VIEW.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(view) = slot
            .as_mut()
            .filter(|view| view.owner == owner && !view.window.get_busy())
        else {
            return;
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let w = &view.window;
        if let Some(tag) = view.tags.get(index) {
            view.tag_target = Some(tag.directory.clone());
            view.render_tags();
            if view
                .actions
                .send(Action::UseDirectory(tag.directory.clone()))
                .is_ok()
            {
                w.set_busy(true);
            }
            return;
        }
        let editing = (index == view.tags.len() + 1)
            .then(|| view.tag_index().and_then(|index| view.tags.get(index)))
            .flatten()
            .cloned();
        if index != view.tags.len() && editing.is_none() {
            return;
        }
        view.editing_tag = editing.as_ref().map(|tag| tag.directory.clone());
        w.set_tag_name(editing.as_ref().map_or("", |tag| tag.name.as_str()).into());
        w.set_tag_directory(
            editing
                .as_ref()
                .map_or_else(|| w.get_directory(), |tag| tag.directory.as_str().into()),
        );
        w.set_tag_editing(editing.is_some());
        w.set_tag_feedback(Default::default());
        w.invoke_open_tag_editor();
    });
}

fn request_tag_edit(owner: Owner, removing: bool) {
    let handler = super::APP_WINDOW_REGISTRY.with(|slot| slot.borrow().as_ref()?.handler.clone());
    let Some(handler) = handler else { return };
    let event = VIEW.with(|slot| {
        let mut slot = slot.borrow_mut();
        let view = slot
            .as_mut()
            .filter(|view| view.owner == owner && view.pending_tag.is_none())?;
        let w = &view.window;
        if !w.get_tag_open() || w.get_busy() {
            return None;
        }
        let edit = if removing {
            Edit::Delete(view.editing_tag.clone()?)
        } else {
            Edit::Save {
                previous: view.editing_tag.clone(),
                tag: Tag {
                    directory: w.get_tag_directory().to_string(),
                    name: w.get_tag_name().to_string(),
                },
            }
        };
        if let Err(message) = screenshot_save_paths::apply(&mut view.tags.clone(), &edit) {
            w.set_tag_feedback(crate::i18n::tr(message).into());
            return None;
        }
        let request = NEXT_TAG_REQUEST.fetch_add(1, Ordering::Relaxed);
        view.pending_tag = Some(request);
        w.set_tag_busy(true);
        w.set_tag_feedback(Default::default());
        Some(AppEvent::SettingsChangeRequested {
            change: SettingsChange::ScreenshotSavePaths { request, edit },
        })
    });
    if let Some(event) = event {
        handler(event);
    }
}

pub(super) fn tags_completed(request: u64, saved: bool) {
    let tags = saved_paths();
    VIEW.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(view) = slot
            .as_mut()
            .filter(|view| view.pending_tag == Some(request))
        else {
            return;
        };
        view.pending_tag = None;
        view.window.set_tag_busy(false);
        if saved {
            view.tags = tags;
            view.tag_target = None;
            view.render_tags();
            view.window.invoke_close_tag_editor();
        } else {
            view.window
                .set_tag_feedback(crate::i18n::tr("Could not save path tags").into());
        }
    });
}

fn request_save(owner: Owner) {
    VIEW.with(|slot| {
        let slot = slot.borrow();
        let Some(view) = slot
            .as_ref()
            .filter(|view| view.owner == owner && !view.window.get_busy())
        else {
            return;
        };
        let window = &view.window;
        let Some(size) = view.size().filter(|_| !window.get_directory().is_empty()) else {
            return;
        };
        let format = format(window.get_jpeg());
        let Some(name) = screenshot_save_filename(&window.get_file_name(), format) else {
            invalid_name(window);
            return;
        };
        let action = Action::Save {
            size,
            name: name.clone(),
            format,
            replace: window.get_replace(),
        };
        if view.actions.send(action).is_ok() {
            window.set_file_name(name.into());
            window.set_busy(true);
        }
    });
}

fn install_choices(window: &ScreenshotSavePreviewWindow, choices: &SaveSizeChoices) {
    let rows = std::iter::once(choices.original.as_str().into())
        .chain(choices.sizes.iter().map(|choice| {
            let [w, h] = choice.size;
            format!("{} · {w} × {h}", choice.title).into()
        }))
        .chain(
            ["Add to preset list", "Manage screenshot presets"]
                .map(|key| crate::i18n::tr(key).into()),
        )
        .collect::<Vec<_>>();
    window.set_presets(slint::ModelRc::new(slint::VecModel::from(rows)));
}

fn refresh_choices(owner: Owner) {
    let Some(choices) = super::APP_WINDOW_REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let state = &slot.as_ref()?.latest_state;
        let last_size = state.screenshot.last_region.as_ref().and_then(|region| {
            let r = region.bounds;
            Some([
                u32::try_from(i64::from(r.right) - i64::from(r.left)).ok()?,
                u32::try_from(i64::from(r.bottom) - i64::from(r.top)).ok()?,
            ])
        });
        Some(crate::i18n::image_save_size_choices(
            state.settings.ui_language,
            &state.settings.custom_screenshot_presets,
            last_size,
        ))
    }) else {
        return;
    };
    VIEW.with(|slot| {
        if let Some(view) = slot
            .borrow_mut()
            .as_mut()
            .filter(|view| view.owner == owner)
        {
            view.window.set_preset_index(-1);
            install_choices(&view.window, &choices);
            view.choices = choices;
        }
    });
}

fn pick(owner: Owner, index: i32) {
    let action_start = VIEW.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|v| v.owner == owner)
            .map(|v| v.choices.sizes.len() as i32 + 1)
    });
    if let Some(start) = action_start
        && (index == start || index == start + 1)
    {
        let add = index == start;
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(window) = current_window(owner) else {
                return;
            };
            let adding = if add {
                let Some([w, h]) = current_size(owner) else {
                    return;
                };
                Some(lexift_core::domain::screenshot::CustomPreferences {
                    size: (w, h),
                    fixed_size: true,
                    locked: window.get_locked(),
                    ..Default::default()
                })
            } else {
                None
            };
            manager::open_for_save(
                owner,
                &window,
                adding,
                Rc::new(move || refresh_choices(owner)),
            );
        });
        return;
    }
    VIEW.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(view) = slot.as_mut().filter(|view| view.owner == owner) else {
            return;
        };
        let (size, locked) = if index == 0 {
            (view.original, true)
        } else {
            let Ok(choice_index) = usize::try_from(index.saturating_sub(1)) else {
                return;
            };
            let Some(choice) = view.choices.sizes.get(choice_index) else {
                return;
            };
            (choice.size, choice.locked)
        };
        view.ratio = size;
        view.dimensions = size.map(Some);
        view.window.set_locked(locked);
        view.window.set_preset_index(index);
        view.write_dimension(0);
        view.write_dimension(1);
        view.update_preview();
    });
}

fn prepare(
    owner: Owner,
    prepare_window: fn(&slint::Window) -> PassiveWindowPreparation,
    area: Option<Rect>,
    foreground: Option<WindowToken>,
    attempt: u8,
) {
    let Some(window) = current_window(owner) else {
        return;
    };
    let Some((_, lifecycle)) = SERVICES.with(|slot| slot.borrow().clone()) else {
        close(Action::Native);
        return;
    };
    let raw = window.window();
    match prepare_window(raw) {
        PassiveWindowPreparation::Pending if attempt < 12 => VIEW.with(|slot| {
            if let Some(view) = slot.borrow().as_ref().filter(|view| view.owner == owner) {
                view.prepare.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(16),
                    move || prepare(owner, prepare_window, area, foreground, attempt + 1),
                );
            }
        }),
        PassiveWindowPreparation::Ready => {
            if let Some(area) = area {
                let scale = raw.scale_factor().max(0.1);
                let w = (900. * scale).min((area.right - area.left) as f32 * 0.92) as u32;
                let h = (628. * scale).min((area.bottom - area.top) as f32 * 0.92) as u32;
                raw.set_size(slint::PhysicalSize::new(w, h));
                raw.set_position(slint::PhysicalPosition::new(
                    area.left + (area.right - area.left - w as i32) / 2,
                    area.top + (area.bottom - area.top - h as i32) / 2,
                ));
            }
            let weak = window.as_weak();
            let sink = Rc::new(move |event| {
                if let Some(window) = weak.upgrade() {
                    dispatch_pointer_input(window.window(), event);
                }
            });
            if !(lifecycle.set_view_capture_exclusion)(raw, true)
                || window.show().is_err()
                || !(lifecycle.complete_passive_window_show)(raw, sink)
            {
                close(Action::Native);
            } else {
                if foreground.is_some()
                    && lifecycle
                        .annotation_foreground
                        .as_ref()
                        .and_then(|query| query())
                        == foreground
                {
                    (lifecycle.activate_user_requested_window)(raw);
                }
                crate::annotation::screenshot::emit(
                    lexift_core::domain::screenshot::ScreenshotEvent::SavePreviewShown {
                        session: owner.0,
                        operation: owner.1,
                    },
                );
            }
        }
        _ => close(Action::Native),
    }
}

#[cfg(test)]
mod tests {
    use super::{dimension_text, parse_dimension};

    #[test]
    fn percentage_representation_round_trips_pixel_dimensions() {
        for original in [1, 3, 257, 1920, 3840, 39_999_999, 40_000_000] {
            for pixels in [1, 2, 11, 180, 2001, 39_999_999, 40_000_000] {
                let displayed = dimension_text(pixels, original, true);
                assert_eq!(parse_dimension(&displayed, original, true), Some(pixels));
            }
        }
    }

    #[test]
    fn percentage_editing_checks_rounding_and_bounds() {
        assert_eq!(parse_dimension("50", 3, true), Some(2));
        assert_eq!(parse_dimension("12,5", 8, true), Some(1));
        assert_eq!(parse_dimension(".5", 300, true), Some(2));
        assert_eq!(
            parse_dimension("100.000001", 40_000_000, true),
            Some(40_000_000)
        );
        for invalid in [
            "",
            "0",
            "-25",
            "1,2.3",
            "1.0000001",
            "100.000002",
            "99999999999999999999999999999999999999999",
        ] {
            assert_eq!(
                parse_dimension(invalid, 40_000_000, true),
                None,
                "{invalid}"
            );
        }
        assert_eq!(parse_dimension("12.5", 800, false), None);
    }
}

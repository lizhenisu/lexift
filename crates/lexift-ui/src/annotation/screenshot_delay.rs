//! Session-owned countdown and the screenshot button's transient duration menu.
use super::*;
use crate::bridge::{PopupPointerInput, dispatch_pointer_input};
use crate::{AnnotationChoiceWindow, ScreenshotCountdownWindow};
type Ready = Box<dyn FnOnce(lexift_core::Result<std::time::Instant>) + Send>;
const LONG_TRIM_MENU: u8 = 6;
const QUICK_SAVE_MENU: u8 = 7;
const LONG_AXIS_MENU: u8 = 8;
const WINDOW_PIN_MENU: u8 = 9;
const RECOGNITION_MENU: u8 = 10;
#[derive(Default)]
struct Views {
    recording: Option<(lexift_core::domain::screen_recording::Identity, u64)>,
    long_trim: Option<(u64, u64, u64)>,
    quick_owner: Option<(u64, u64)>,
    trim_foreground: Option<lexift_core::ports::magnifier::WindowToken>,
    menu_kind: u8,
    sequence: u64,
    menu: Option<AnnotationChoiceWindow>,
    countdown: Option<ScreenshotCountdownWindow>,
    session: u64,
    deadline: Option<Instant>,
    timer: slint::Timer,
    ready: Option<Ready>,
}
thread_local! { static VIEWS: RefCell<Views> = RefCell::new(Views::default()); }
type Services = (
    WindowLifecycleCallbacks,
    fn(&slint::Window) -> PassiveWindowPreparation,
);
fn services() -> Option<Services> {
    REGISTRY.with(|r| {
        r.borrow()
            .as_ref()
            .map(|r| (r.lifecycle.clone(), r.prepare))
    })
}
fn current(id: u64) -> bool {
    FLOW.with(|s| {
        let s = s.borrow();
        s.state.session == id && s.state.phase == ScreenshotPhase::CountingDown
    })
}
pub(crate) fn sync(state: &ScreenshotState) {
    let stale = VIEWS.with(|s| {
        s.borrow().countdown.is_some()
            && (s.borrow().session != state.session
                || !matches!(
                    state.phase,
                    ScreenshotPhase::CountingDown | ScreenshotPhase::Preparing
                ))
    });
    let menu_stale = VIEWS.with(|s| {
        let s = s.borrow();
        if matches!(s.menu_kind, 3..=5) {
            s.menu.is_some()
                && super::recording::audio_selection().map(|(id, revision, _)| (id, revision))
                    != s.recording
        } else if matches!(
            s.menu_kind,
            QUICK_SAVE_MENU | WINDOW_PIN_MENU | RECOGNITION_MENU
        ) {
            s.menu.is_some()
                && (s.quick_owner != Some((state.session, state.operation))
                    || state.phase != ScreenshotPhase::Editing)
        } else if s.menu_kind == LONG_AXIS_MENU {
            s.menu.is_some() && super::long::axis_menu_owner() != s.long_trim
        } else if s.menu_kind == LONG_TRIM_MENU {
            s.menu.is_some()
                && (super::long::trim_identity() != s.long_trim
                    || state.long.as_ref().is_none_or(|long| {
                        long.phase != lexift_core::domain::long_capture::workflow::Phase::Capturing
                    }))
        } else {
            s.menu.is_some() && s.menu_kind != 2 && state.active()
        }
    });
    if stale || menu_stale {
        clear();
    }
}
pub(crate) fn clear() {
    let old = VIEWS.with(|slot| {
        let mut s = slot.borrow_mut();
        s.sequence = s.sequence.wrapping_add(1);
        s.timer.stop();
        s.deadline = None;
        s.ready.take();
        (s.menu.take(), s.countdown.take())
    });
    if let Some((l, _)) = services()
        && let Some(w) = old.0
    {
        (l.set_popup_dismissal)(w.window(), false);
        let _ = w.hide();
    }
    if let Some(w) = old.1 {
        let _ = w.hide();
    }
}
fn choose(sequence: u64, index: Option<i32>) {
    let trim_sequence = super::long::trim_sequence();
    slint::Timer::single_shot(Duration::ZERO, move || {
        if !VIEWS.with(|s| s.borrow().sequence == sequence && s.borrow().menu.is_some()) {
            return;
        }
        let kind = VIEWS.with(|s| s.borrow().menu_kind);
        let recording = VIEWS.with(|s| s.borrow().recording);
        let long_trim = VIEWS.with(|s| s.borrow().long_trim);
        let quick_owner = VIEWS.with(|s| s.borrow().quick_owner);
        clear();
        if kind == 0 && index == Some(4) {
            crate::bridge::screenshot_presets::open(None);
            return;
        }
        if kind == 0 && index == Some(6) {
            super::custom::open();
            return;
        }
        if kind == 0 && index == Some(5) {
            super::screenshot::request_multi();
            return;
        }
        if kind == RECOGNITION_MENU {
            if quick_owner == quick_save_owner()
                && let Some(index @ (0 | 1)) = index
            {
                super::request_recognition(index == 1);
            }
            return;
        }
        if kind == WINDOW_PIN_MENU {
            if quick_owner != quick_save_owner() {
                return;
            }
            if index == Some(if super::masked_editing() { 0 } else { 2 }) {
                super::toggle_cursor();
                return;
            }
            if index == Some(0) && quick_owner == quick_save_owner() {
                super::request_window_pin(true);
            }
            if index == Some(1) && quick_owner == quick_save_owner() {
                super::save_preset();
            }
            return;
        }
        if kind == QUICK_SAVE_MENU {
            if index == Some(1)
                && quick_owner == quick_save_owner()
                && let Some((session, _)) = quick_owner
            {
                let owner = if super::long::busy() {
                    super::long::control_token()
                } else {
                    REGISTRY.with(|r| {
                        let r = r.borrow();
                        let r = r.as_ref()?;
                        let toolbar = r.toolbar_state.main.get()?;
                        (r.lifecycle.annotation_window_token)(toolbar.window())
                    })
                };
                emit(ScreenshotEvent::ChooseQuickDirectory {
                    session,
                    owner,
                    title: crate::i18n::tr("Change quick save directory"),
                });
            } else if index == Some(0) && quick_owner == quick_save_owner() {
                if super::long::busy() && !super::long::image_editing() {
                    super::long::quick_save();
                } else {
                    super::output(lexift_core::domain::screenshot::ScreenshotOutput::QuickSave);
                }
            }
            return;
        }
        if kind == LONG_AXIS_MENU {
            if super::long::axis_menu_owner() == long_trim
                && let Some(index) = index
            {
                super::long::change_axis(index);
            }
            return;
        }
        if kind == LONG_TRIM_MENU {
            use lexift_core::domain::long_capture::Trim;
            if let Some((session, operation, revision)) = long_trim
                && super::long::trim_identity() == long_trim
            {
                match index {
                    Some(0) => super::long::request_trim(Some(Trim::Above), trim_sequence),
                    Some(1) => super::long::request_trim(Some(Trim::Below), trim_sequence),
                    Some(2) => super::long::toggle_auto_trim(session, operation, revision),
                    _ => {}
                }
            }
            return;
        }
        if kind == 5 {
            if let (Some((identity, revision)), Some(index)) = (recording, index) {
                super::recording::countdown::choose(identity, revision, index);
            }
            return;
        }
        if kind == 4 {
            if let (Some((identity, revision)), Some(index)) = (recording, index) {
                super::recording::configure_video(identity, revision, index);
            }
            return;
        }
        if kind == 3 {
            if let (Some((identity, revision)), Some(index)) = (recording, index) {
                super::recording::configure_audio(identity, revision, index);
            }
            return;
        }
        if kind == 2 {
            if let Some(index) = index {
                super::super::image_transform::apply(index);
            }
            return;
        }
        if kind == 1 {
            if let Some(target) = index.and_then(|i| {
                [
                    lexift_core::domain::image_import::Target::FileEditor,
                    lexift_core::domain::image_import::Target::ClipboardPin,
                ]
                .get(i as usize)
                .copied()
            }) {
                super::super::image_import::request(target);
            }
            return;
        }
        if let Some(seconds) = index.and_then(|i| [0, 3, 5, 10].get(i as usize).copied()) {
            super::request_after(seconds);
        }
    });
}
pub(crate) fn menu() {
    menu_kind(0);
}
pub(crate) fn import_menu() {
    menu_kind(1);
}
pub(in crate::annotation) fn transform_menu() {
    menu_kind(2);
}
pub(super) fn recording_delay_menu() {
    menu_kind(5);
}
pub(super) fn video_menu() {
    menu_kind(4);
}
pub(super) fn audio_menu() {
    menu_kind(3);
}
pub(super) fn long_axis_menu() {
    menu_kind(LONG_AXIS_MENU);
}

pub(super) fn long_trim_menu() {
    menu_kind(LONG_TRIM_MENU);
}

pub(super) fn update_long_trim_menu() {
    let (above, below) = super::long::trim_options();
    let (checked, enabled) = super::long::auto_trim_option();
    let shortcuts = super::long::shortcuts_enabled();
    VIEWS.with(|views| {
        let views = views.borrow();
        if views.menu_kind == LONG_TRIM_MENU
            && let Some(menu) = &views.menu
        {
            menu.set_trim_above(above);
            menu.set_trim_below(below);
            menu.set_capture_shortcuts_enabled(shortcuts);
            menu.set_trim_auto_enabled(enabled);
            menu.set_checked_first(if checked { 2 } else { -1 });
        }
    });
}

pub(in crate::annotation) fn quick_save_menu() {
    menu_kind(QUICK_SAVE_MENU);
}

pub(in crate::annotation) fn window_pin_menu() {
    menu_kind(WINDOW_PIN_MENU);
}

pub(in crate::annotation) fn recognition_menu() {
    menu_kind(RECOGNITION_MENU);
}

fn quick_save_owner() -> Option<(u64, u64)> {
    FLOW.with(|flow| {
        let flow = flow.borrow();
        (flow.state.phase == ScreenshotPhase::Editing)
            .then_some((flow.state.session, flow.state.operation))
    })
}

fn menu_kind(kind: u8) {
    if matches!(kind, QUICK_SAVE_MENU | WINDOW_PIN_MENU | RECOGNITION_MENU) {
        if quick_save_owner().is_none() || super::history_editor::active() || pin_editor::active() {
            return;
        }
    } else if kind == LONG_AXIS_MENU {
        if super::long::axis_menu_owner().is_none() {
            return;
        }
    } else if kind == LONG_TRIM_MENU {
        if super::long::trim_identity().is_none() {
            return;
        }
    } else if matches!(kind, 3..=5) {
        if super::recording::audio_selection().is_none() {
            return;
        }
    } else if kind == 2 {
        if !super::super::image_transform::available() {
            return;
        }
    } else if !(if kind == 1 {
        super::super::image_import::available()
    } else {
        available()
    }) || super::active()
        || crate::ocr::screen_busy()
        || super::history_editor::active()
        || pin_editor::active()
    {
        return;
    }
    clear();
    crate::bridge::cancel_idle_memory_trim();
    let Some((l, _)) = services() else { return };
    let Ok(w) = crate::screen_interaction::create(&l, AnnotationChoiceWindow::new) else {
        return;
    };
    crate::theme::apply(&w);
    let labels: &[&str] = if kind == RECOGNITION_MENU {
        if super::masked_editing() {
            &["Recognize and copy", "View recognition result"]
        } else {
            &["Recognize text", "View recognition result"]
        }
    } else if kind == WINDOW_PIN_MENU {
        let (checked, enabled, frozen) = super::cursor_menu_state();
        let masked = super::masked_editing();
        let index = if masked { 0 } else { 2 };
        if checked {
            w.set_checked_first(index);
        }
        if !enabled {
            w.set_secondary_disabled_index(index);
        }
        let cursor_label = if enabled {
            "Include mouse pointer"
        } else if frozen {
            "Mouse pointer is outside the selection"
        } else {
            "No frozen mouse pointer"
        };
        if masked {
            &[cursor_label]
        } else if super::window_pin_available() {
            &["Window pin", "Save region as preset", cursor_label]
        } else {
            w.set_disabled_index(0);
            &[
                "Freeze or close the existing window pin first",
                "Save region as preset",
                cursor_label,
            ]
        }
    } else if kind == QUICK_SAVE_MENU {
        &["Quick save PNG", "Change quick save directory"]
    } else if kind == LONG_AXIS_MENU {
        w.set_checked_first(i32::from(
            super::long::axis() == lexift_core::domain::long_capture::Axis::Horizontal,
        ));
        &["Vertical", "Horizontal"]
    } else if kind == LONG_TRIM_MENU {
        w.set_capture_trim_menu(true);
        if super::long::axis() == lexift_core::domain::long_capture::Axis::Horizontal {
            &[
                "Trim left of current view",
                "Trim right of current view",
                "Auto trim",
            ]
        } else {
            &[
                "Trim above current view",
                "Trim below current view",
                "Auto trim",
            ]
        }
    } else if kind == 5 {
        &[
            "Start now",
            "Start after 3 seconds",
            "Start after 5 seconds",
            "Start after 10 seconds",
        ]
    } else if kind == 4 {
        &["30fps", "60fps", "Standard", "High quality"]
    } else if kind == 3 {
        &[
            "No audio",
            "System audio",
            "Microphone",
            "System audio and microphone",
        ]
    } else if kind == 2 {
        &[
            "Rotate left 90°",
            "Rotate right 90°",
            "Flip horizontally",
            "Flip vertically",
        ]
    } else if kind == 1 {
        &["Open image", "Pin image from clipboard"]
    } else {
        &[
            "Screenshot now",
            "Screenshot after 3 seconds",
            "Screenshot after 5 seconds",
            "Screenshot after 10 seconds",
            "Screenshot presets",
            "Multi-region screenshot",
            "Custom screenshot",
        ]
    };
    w.set_options(slint::ModelRc::new(slint::VecModel::from(
        labels
            .iter()
            .map(|s| crate::i18n::tr(s).into())
            .collect::<Vec<_>>(),
    )));
    let selection = matches!(kind, 3..=5)
        .then(super::recording::audio_selection)
        .flatten();
    if kind == 4 {
        let Some((_, _, video)) = super::recording::video_selection() else {
            return;
        };
        w.set_two_choice_groups(true);
        w.set_first_group_label(crate::i18n::tr("Frame rate").into());
        w.set_second_group_label(crate::i18n::tr("Video quality").into());
        w.set_checked_first(
            if video.frame_rate == lexift_core::domain::screen_recording::FrameRate::Fps30 {
                0
            } else {
                1
            },
        );
        w.set_checked_second(
            if video.quality == lexift_core::domain::screen_recording::Quality::Standard {
                2
            } else {
                3
            },
        );
    }
    w.set_selected(if kind == LONG_AXIS_MENU {
        w.get_checked_first()
    } else if kind == 5 {
        0
    } else if kind == 4 {
        w.get_checked_first()
    } else {
        selection.map(|(_, _, index)| index as i32).unwrap_or(0)
    });
    w.set_option_measurement(
        labels
            .iter()
            .map(|s| crate::i18n::tr(s))
            .collect::<Vec<_>>()
            .join("\n")
            .into(),
    );
    let trim_foreground = (kind == LONG_TRIM_MENU)
        .then(super::long::foreground)
        .flatten();
    let seq = VIEWS.with(|s| {
        let mut s = s.borrow_mut();
        s.sequence += 1;
        s.menu_kind = kind;
        s.quick_owner = matches!(kind, QUICK_SAVE_MENU | WINDOW_PIN_MENU | RECOGNITION_MENU)
            .then(quick_save_owner)
            .flatten();
        s.recording = selection.map(|(identity, revision, _)| (identity, revision));
        s.long_trim = if kind == LONG_AXIS_MENU {
            super::long::axis_menu_owner()
        } else {
            (kind == LONG_TRIM_MENU)
                .then(super::long::trim_identity)
                .flatten()
        };
        s.trim_foreground = trim_foreground;
        s.menu = Some(w.clone_strong());
        s.sequence
    });
    w.on_chosen(move |i| choose(seq, Some(i)));
    w.on_cancel(move || choose(seq, None));
    if kind == LONG_TRIM_MENU {
        update_long_trim_menu();
    }
    prepare_menu(seq, 0);
}
fn prepare_menu(seq: u64, attempt: u8) {
    slint::Timer::single_shot(
        Duration::from_millis(if attempt == 0 { 0 } else { 16 }),
        move || {
            let Some((l, prepare)) = services() else {
                return;
            };
            let window = VIEWS.with(|s| {
                let s = s.borrow();
                (s.sequence == seq)
                    .then(|| s.menu.as_ref().map(ComponentHandle::clone_strong))
                    .flatten()
            });
            let Some(w) = window else { return };
            let capture_trim = w.get_capture_trim_menu();
            if capture_trim
                && VIEWS.with(|views| views.borrow().trim_foreground) != super::long::foreground()
            {
                choose(seq, None);
                return;
            }
            match prepare(w.window()) {
                PassiveWindowPreparation::Pending if attempt < 20 => {
                    prepare_menu(seq, attempt + 1);
                    return;
                }
                PassiveWindowPreparation::Ready => {}
                _ => {
                    choose(seq, None);
                    return;
                }
            }
            if (capture_trim
                || VIEWS.with(|views| {
                    matches!(
                        views.borrow().menu_kind,
                        QUICK_SAVE_MENU | LONG_AXIS_MENU | WINDOW_PIN_MENU | RECOGNITION_MENU
                    )
                }) && super::long::busy()
                    && !super::long::image_editing())
                && !(l.set_view_capture_exclusion)(w.window(), true)
            {
                if attempt < 20 {
                    prepare_menu(seq, attempt + 1);
                } else {
                    tracing::warn!(sequence = seq, "Long capture trim menu exclusion failed");
                    choose(seq, None);
                }
                return;
            }
            let anchor = (l.toolbar_cursor_position)().unwrap_or_default();
            let Some(area) = (l.popup_work_area)(anchor) else {
                choose(seq, None);
                return;
            };
            let dpi = w.window().scale_factor();
            let width =
                (w.get_options_width().max(240.) * dpi).min((area.right - area.left) as f32) as u32;
            let height = (w.get_menu_height() * dpi) as u32;
            w.set_content_width(width as f32 / dpi);
            w.window().set_size(slint::PhysicalSize::new(width, height));
            w.window().set_position(slint::PhysicalPosition::new(
                anchor
                    .x
                    .clamp(area.left, (area.right - width as i32).max(area.left)),
                (anchor.y + 12).clamp(area.top, (area.bottom - height as i32).max(area.top)),
            ));
            let weak = w.as_weak();
            let sink = Rc::new(move |e| {
                if let PopupPointerInput::DismissRequested { cause } = e {
                    if capture_trim {
                        tracing::debug!(sequence = seq, ?cause, "Long capture trim menu dismissed");
                    }
                    choose(seq, None);
                } else if let Some(w) = weak.upgrade() {
                    dispatch_pointer_input(w.window(), e);
                }
            });
            if !(l.configure_menu_window)(w.window())
                || w.show().is_err()
                || !(l.complete_passive_window_show)(w.window(), sink)
                || !(l.set_popup_dismissal)(w.window(), true)
            {
                if capture_trim {
                    tracing::warn!(sequence = seq, "Long capture trim menu could not be shown");
                }
                choose(seq, None);
                return;
            }
            let active = (!capture_trim || super::long::shortcuts_enabled())
                && (l.activate_user_requested_window)(w.window());
            if capture_trim {
                tracing::debug!(sequence = seq, active, "Long capture trim menu shown");
            }
        },
    );
}
pub(crate) fn begin(id: u64, delay: Duration, ready: Ready) {
    clear();
    crate::bridge::cancel_idle_memory_trim();
    if !current(id) || !FLOW.with(|s| s.borrow().recovery.is_some()) {
        ready(Err(lexift_core::Error::new(
            "Screenshot suspension expired",
        )));
        return;
    }
    let Some((l, _)) = services() else {
        ready(Err(lexift_core::Error::new("Countdown unavailable")));
        return;
    };
    let Ok(w) = crate::screen_interaction::create(&l, ScreenshotCountdownWindow::new) else {
        ready(Err(lexift_core::Error::new("Countdown unavailable")));
        return;
    };
    crate::theme::apply(&w);
    w.set_seconds(remaining_seconds(Instant::now() + delay, Instant::now()));
    let anchor = (l.toolbar_cursor_position)().unwrap_or_default();
    let Some(area) = (l.popup_work_area)(anchor) else {
        ready(Err(lexift_core::Error::new(
            "Countdown work area unavailable",
        )));
        return;
    };
    w.window()
        .set_position(slint::PhysicalPosition::new(area.left, area.top));
    VIEWS.with(|s| {
        let mut s = s.borrow_mut();
        s.session = id;
        s.countdown = Some(w.clone_strong());
        s.ready = Some(ready);
    });
    w.on_cancel(move || {
        slint::Timer::single_shot(Duration::ZERO, move || {
            if current(id) {
                emit(ScreenshotEvent::Cancelled { session: id });
            }
        });
    });
    prepare_countdown(id, delay, area, 0);
}
fn prepare_countdown(id: u64, delay: Duration, area: Rect, attempt: u8) {
    slint::Timer::single_shot(
        Duration::from_millis(if attempt == 0 { 0 } else { 16 }),
        move || {
            if !current(id) {
                return;
            }
            let Some((l, prepare)) = services() else {
                return;
            };
            let Some(w) = VIEWS.with(|s| {
                s.borrow()
                    .countdown
                    .as_ref()
                    .map(ComponentHandle::clone_strong)
            }) else {
                return;
            };
            match prepare(w.window()) {
                PassiveWindowPreparation::Pending if attempt < 20 => {
                    prepare_countdown(id, delay, area, attempt + 1);
                    return;
                }
                PassiveWindowPreparation::Ready => {}
                _ => {
                    fail(id);
                    return;
                }
            }
            let dpi = w.window().scale_factor();
            for _ in 0..2 {
                w.window().set_size(slint::LogicalSize::new(
                    w.get_content_width()
                        .min((area.right - area.left) as f32 / dpi),
                    48.,
                ));
                let _ = w.window().take_snapshot();
            }
            let size = slint::PhysicalSize::new(
                (w.get_content_width()
                    .min((area.right - area.left) as f32 / dpi)
                    * dpi)
                    .ceil() as u32,
                (48. * dpi).ceil() as u32,
            );
            w.window().set_size(size);
            w.window().set_position(slint::PhysicalPosition::new(
                area.left + (area.right - area.left - size.width as i32) / 2,
                (area.bottom - size.height as i32 - (16. * dpi) as i32).max(area.top),
            ));
            let weak = w.as_weak();
            let sink = Rc::new(move |e| {
                if let Some(w) = weak.upgrade() {
                    dispatch_pointer_input(w.window(), e);
                }
            });
            if !(l.configure_countdown_window)(w.window())
                || w.show().is_err()
                || !(l.complete_passive_window_show)(w.window(), sink)
                || !(l.configure_countdown_window)(w.window())
            {
                fail(id);
                return;
            }
            let deadline = Instant::now() + delay;
            tracing::debug!(
                session = id,
                delay_ms = delay.as_millis(),
                "Screenshot countdown started after suspension"
            );
            let ready = VIEWS.with(|s| {
                let mut s = s.borrow_mut();
                s.deadline = Some(deadline);
                s.timer.start(
                    slint::TimerMode::Repeated,
                    Duration::from_millis(50),
                    move || tick(id),
                );
                s.ready.take()
            });
            if let Some(ready) = ready {
                ready(Ok(deadline));
            }
        },
    );
}
fn tick(id: u64) {
    if !current(id) {
        let handing_off = FLOW.with(|s| {
            let s = s.borrow();
            s.state.session == id && s.state.phase == ScreenshotPhase::Preparing
        });
        if handing_off {
            VIEWS.with(|s| s.borrow().timer.stop());
        } else {
            clear();
        }
        return;
    }
    VIEWS.with(|s| {
        let s = s.borrow();
        if let (Some(w), Some(end)) = (&s.countdown, s.deadline) {
            w.set_seconds(remaining_seconds(end, Instant::now()));
        }
    });
}
fn fail(id: u64) {
    clear();
    emit(ScreenshotEvent::Failed {
        session: id,
        error: crate::i18n::tr("Screenshot unavailable"),
    });
}
/// Rebase activation only at the explicit capture deadline, then retire feedback.
pub(crate) fn finish(id: u64) {
    let owned = VIEWS.with(|s| s.borrow().session == id && s.borrow().countdown.is_some());
    clear();
    if owned {
        tracing::debug!(session = id, "Screenshot countdown retired before capture");
        if let Some((l, _)) = services() {
            FLOW.with(|s| {
                s.borrow_mut().activation = l.annotation_foreground.as_ref().map(|q| q())
            });
        }
    }
}

/// Project a monotonic deadline; delayed UI ticks never extend the capture wait.
fn remaining_seconds(deadline: Instant, now: Instant) -> i32 {
    deadline.saturating_duration_since(now).as_secs_f64().ceil() as i32
}
#[cfg(test)]
#[path = "screenshot_delay_tests.rs"]
mod tests;

pub(crate) fn active() -> bool {
    VIEWS.with(|s| {
        let s = s.borrow();
        s.menu.is_some() || s.countdown.is_some()
    })
}
/// Called under the annotation registry borrow; never reenter Registry here.
pub(crate) fn retire_menu(l: &WindowLifecycleCallbacks) {
    let menu = VIEWS.with(|s| {
        let mut s = s.borrow_mut();
        s.sequence += 1;
        s.menu.take()
    });
    if let Some(w) = menu {
        (l.set_popup_dismissal)(w.window(), false);
        let _ = w.hide();
    }
}
thread_local! { static AVAILABLE: std::cell::Cell<bool> = const {std::cell::Cell::new(true)}; }
pub(super) fn available() -> bool {
    AVAILABLE.with(|v| v.get())
}
pub(crate) fn availability(state: &lexift_core::AppState) {
    let allowed = lexift_core::domain::screenshot::delay_available(state);
    AVAILABLE.with(|v| v.set(allowed));
    REGISTRY.with(|r| {
        if let Some(r) = r.borrow().as_ref()
            && let Some(w) = r.toolbar_state.main.get()
        {
            w.set_delay_available(allowed);
        }
    });
    // The live trim menu follows the capture session even as progress disables screenshot launch.
    if !allowed
        && VIEWS.with(|s| {
            let s = s.borrow();
            s.menu.is_some()
                && !matches!(
                    s.menu_kind,
                    LONG_TRIM_MENU
                        | QUICK_SAVE_MENU
                        | LONG_AXIS_MENU
                        | WINDOW_PIN_MENU
                        | RECOGNITION_MENU
                )
        })
    {
        clear();
    }
}

pub(super) fn menu_open() -> bool {
    VIEWS.with(|v| v.borrow().menu.is_some())
}

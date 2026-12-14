#[path = "screenshot_long_feedback.rs"]
pub(super) mod feedback;
// Session-owned live range, bounded preview and controls. Capture and matching stay outside UI.
use super::*;
use crate::{LongCaptureConfirmation, LongCaptureControl, LongCapturePreview, LongCaptureRange};
use lexift_core::domain::long_capture::{
    Feedback, Preview, Trim,
    auto_scroll::{Mode, Stop},
    workflow::{Command, Event, Phase},
};

#[derive(Default)]
struct View {
    session: u64,
    operation: u64,
    control: window::Slot<LongCaptureControl>,
    confirmation: window::Slot<LongCaptureConfirmation>,
    preview: window::Slot<LongCapturePreview>,
    ranges: Vec<RangeLayer>,
    source: Rect,
    screens: Vec<Rect>,
    work_areas: Vec<Rect>,
    area: Rect,
    presented: u64,
    trim_above: bool,
    trim_below: bool,
    trim_menu: Option<TrimMenu>,
    committed: bool,
    entry_focus: Option<lexift_core::ports::magnifier::WindowToken>,
    origin: Option<Option<lexift_core::ports::magnifier::WindowToken>>,
    editor: Option<slint::Weak<AnnotationCanvas>>,
    frozen: Option<Arc<CapturedRegion>>,
    original: Option<(Arc<Vec<CapturedRegion>>, Arc<ScreenCaptureFrame>)>,
    original_mask: Option<Arc<lexift_core::domain::screenshot_mask::Mask>>,
    drag: Option<toolbar::Drag>,
    source_drag: Option<SourceDrag>,
    retired_canvases: Vec<CanvasLayer>,
    preview_size: (usize, usize, usize),
    started: Option<std::time::Instant>,
    finish_started: Option<std::time::Instant>,
    notification: Option<(String, bool)>,
    notification_revision: u64,
}

struct RangeLayer {
    screen: Rect,
    window: window::Slot<LongCaptureRange>,
    frame: Option<tiny_skia::Pixmap>,
}

#[derive(Clone, Copy)]
struct SourceDrag {
    origin: Point,
    source: Rect,
    control_origin: slint::PhysicalPosition,
    sequence: u64,
}

struct TrimMenu {
    foreground: lexift_core::ports::magnifier::WindowToken,
    settling: bool,
}
thread_local! { static VIEW: RefCell<View> = RefCell::new(View::default()); }
fn send(event: Event) {
    emit(ScreenshotEvent::Long(event));
}
pub(crate) fn clear() {
    dismiss_notifications();
    super::long_editor::clear();
    VIEW.with(|v| *v.borrow_mut() = View::default());
}
/// Resolve hints only for the current visible control, never a retired capture owner.
pub(in crate::annotation) fn with_hint_window<T>(
    session: u64,
    operation: u64,
    revision: u64,
    f: impl FnOnce(&slint::Window) -> T,
) -> Option<T> {
    if !current(session, operation, revision)
        || FLOW.with(|f| {
            f.borrow().state.long.as_ref().is_none_or(|l| {
                matches!(
                    l.phase,
                    Phase::Finishing | Phase::FinishingRecognition | Phase::Editing
                )
            })
        })
    {
        return None;
    }
    VIEW.with(|v| {
        let v = v.borrow();
        if v.drag.is_some() || v.source_drag.is_some() {
            return None;
        }
        v.control.get().map(|w| f(w.window()))
    })
}
pub(super) fn attach_notification(
    r: &Registry,
    window: &slint::Window,
    session: u64,
    operation: u64,
) -> bool {
    VIEW.with(|v| {
        let v = v.borrow();
        v.session == session
            && v.operation == operation
            && v.control
                .get()
                .is_some_and(|w| (r.lifecycle.attach_tool_window)(window, w.window()))
    })
}
fn dismiss_notifications() {
    REGISTRY.with(|s| {
        if let Some(r) = s.borrow_mut().as_mut() {
            hints::clear_long(r);
        }
    });
    super::clear_long_feedback();
}
/// Only meaningful state transitions notify; progress frames never restart a toast timer.
fn notification(state: &ScreenshotState) -> Option<(String, bool)> {
    let l = state.long.as_ref()?;
    if state.phase != ScreenshotPhase::Editing || l.phase == Phase::Editing {
        return None;
    }
    if let Some(error) = state.error.as_ref() {
        return Some((error.clone(), true));
    }
    let (message, error) = if l.feedback == Feedback::Limit {
        ("Image limit reached. Finish the current capture.", true)
    } else if let Some(reason) = l.auto_scroll.reason {
        match reason {
            Stop::TargetTimeout => (
                "Automatic scrolling timed out waiting for the target.",
                false,
            ),
            Stop::TargetChanged => (
                "Automatic scrolling stopped because the target changed.",
                false,
            ),
            Stop::InputUnavailable => ("Automatic scrolling is unavailable.", true),
            Stop::Uncertain => (
                "Cannot match this frame. Scroll back to the last captured area.",
                true,
            ),
        }
    } else if l.phase == Phase::Paused {
        ("Capture paused", false)
    } else if matches!(l.phase, Phase::Capturing | Phase::Frozen) {
        match l.feedback {
            Feedback::Uncertain => (
                "Cannot match this frame. Scroll back to the last captured area.",
                true,
            ),
            _ => return None,
        }
    } else {
        return None;
    };
    Some((message.into(), error))
}
pub(in crate::annotation) fn image_editing() -> bool {
    if history_editor::active() {
        return true;
    }
    FLOW.with(|f| {
        f.borrow().state.active()
            && f.borrow()
                .state
                .long
                .as_ref()
                .is_some_and(|l| matches!(l.phase, Phase::Editing | Phase::Frozen))
    })
}
pub(in crate::annotation) fn busy() -> bool {
    VIEW.with(|v| v.borrow().confirmation.get().is_some())
        || FLOW.with(|f| {
            let f = f.borrow();
            f.state.active()
                && f.state
                    .long
                    .as_ref()
                    .is_some_and(|l| l.phase != Phase::Editing)
        })
}
pub(in crate::annotation) fn available(r: &Registry) -> bool {
    r.document.mode.is_mouse()
        && !busy()
        && !image_editing()
        && r.screenshot.as_ref().is_some_and(|e| {
            e.pin.is_none()
                && !e.region.dragging()
                && e.region.bounds().is_some_and(|b| {
                    FLOW.with(|f| {
                        let f = f.borrow();
                        f.state.history_position.is_none()
                            && f.state.history_request.is_none()
                            && f.state.history_presenting.is_none()
                            && lexift_core::domain::screenshot_presets::covers(b, &f.state.layout)
                    })
                })
        })
}
pub(in crate::annotation) fn request() {
    keyboard::commit_current();
    let start = REGISTRY.with(|s| {
        let mut s = s.borrow_mut();
        let r = s.as_mut()?;
        if !available(r) {
            return None;
        }
        size_input::close(r);
        let e = r.screenshot.as_ref()?;
        Some((e.id, e.region.bounds()?, r.document.session.has_content()))
    });
    if let Some((session, bounds, confirm)) = start {
        if confirm {
            open_confirmation(session, bounds, false);
        } else {
            request_start(session, bounds);
        }
    }
}

fn request_start(session: u64, bounds: Rect) {
    let source = foreground().filter(|&token| {
        super::owns_output_foreground(token)
            || REGISTRY.with(|r| {
                let r = r.borrow();
                r.as_ref().is_some_and(|r| {
                    VIEW.with(|v| {
                        let v = v.borrow();
                        v.session == session
                            && v.confirmation.get().is_some_and(|w| {
                                (r.lifecycle.annotation_window_token)(w.window()) == Some(token)
                            })
                    })
                })
            })
    });
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        v.session = session;
        v.entry_focus = source;
    });
    send(Event::Start { session, bounds });
}

fn valid(session: u64, operation: u64) -> bool {
    FLOW.with(|f| {
        let f = f.borrow();
        f.state.session == session
            && f.state.phase == ScreenshotPhase::Editing
            && (operation == 0 && f.state.long.is_none()
                || f.state
                    .long
                    .as_ref()
                    .is_some_and(|l| l.operation == operation))
    })
}
fn confirming_clear(session: u64, operation: u64) -> bool {
    valid(session, operation)
        && FLOW.with(|f| {
            f.borrow()
                .state
                .long
                .as_ref()
                .is_some_and(|long| matches!(long.phase, Phase::ConfirmingClear { .. }))
        })
}

fn current(session: u64, operation: u64, revision: u64) -> bool {
    valid(session, operation)
        && VIEW.with(|v| {
            let v = v.borrow();
            v.session == session
                && v.operation == operation
                && if operation == 0 {
                    v.confirmation.revision() == revision
                } else {
                    v.control.revision() == revision
                }
        })
}
fn cancel(session: u64, operation: u64, revision: u64) {
    if current(session, operation, revision) {
        if operation == 0 {
            clear();
        } else {
            super::cancel();
        }
    }
}
fn recognize(session: u64, operation: u64, revision: u64) {
    if !current(session, operation, revision) {
        return;
    }
    let bounds = VIEW.with(|v| {
        let v = v.borrow();
        if v.drag.is_some() {
            return None;
        }
        let window = v.control.get()?.window();
        let origin = window.position();
        let size = window.size();
        Some(Rect {
            left: origin.x,
            top: origin.y,
            right: origin.x + size.width as i32,
            bottom: origin.y + size.height as i32,
        })
    });
    let Some(bounds) = bounds else { return };
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow().as_ref() {
            FLOW.with(|f| {
                f.borrow_mut().ocr_context = Some(super::OcrFeedbackContext {
                    prepare: r.prepare,
                    lifecycle: r.lifecycle.clone(),
                    bounds,
                });
            });
        }
    });
    send(Event::FinishRecognition { session, operation });
}
fn fail(session: u64, operation: u64) {
    if operation == 0 {
        clear();
    } else {
        send(Event::Finished {
            session,
            operation,
            result: Err(lexift_core::Error::new(crate::i18n::tr(
                "Long capture unavailable. Select a smaller scrolling area.",
            ))),
        });
    }
}
fn image(frame: &CapturedRegion) -> slint::Image {
    slint::Image::from_rgba8_premultiplied(
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &frame.pixels,
            (frame.bounds.right - frame.bounds.left) as u32,
            (frame.bounds.bottom - frame.bounds.top) as u32,
        ),
    )
}
pub(crate) fn execute(command: Command) {
    match command {
        Command::Prepare {
            session,
            operation,
            bounds,
        } if valid(session, operation) => open_control(session, operation, bounds),
        Command::ConfirmClear { session, operation } if confirming_clear(session, operation) => {
            open_clear_confirmation(session, operation);
        }
        Command::Present {
            session,
            operation,
            sequence,
            axis,
            preview,
            ..
        } if valid(session, operation) && !image_editing() => {
            let first = VIEW.with(|v| {
                let mut v = v.borrow_mut();
                if v.session != session
                    || v.operation != operation
                    || sequence <= v.presented
                    || FLOW.with(|f| {
                        f.borrow().state.long.as_ref().is_some_and(|l| {
                            matches!(l.phase, Phase::Clearing | Phase::Stopped)
                                || (l.phase == Phase::AwaitingFrame && sequence <= l.sequence)
                        })
                    })
                {
                    return None;
                }
                v.presented = sequence;
                v.trim_above = false;
                v.trim_below = false;
                let first = !v.committed;
                v.committed = true;
                Some(first)
            });
            let Some(first) = first else { return };
            if first {
                REGISTRY.with(|s| {
                    if let Some(r) = s.borrow_mut().as_mut() {
                        let mask = r.document.session.image_mask.take();
                        VIEW.with(|v| v.borrow_mut().original_mask = mask);
                        r.document.session = Session::new();
                        r.sync_edit_scope();
                    }
                });
            }
            let above = preview.can_trim_on(axis, Trim::Above);
            let below = preview.can_trim_on(axis, Trim::Below);
            if present_preview(preview, axis) {
                VIEW.with(|v| {
                    let mut v = v.borrow_mut();
                    if v.session == session && v.operation == operation && v.presented == sequence {
                        v.trim_above = above;
                        v.trim_below = below;
                    }
                });
            }
            super::delay::update_long_trim_menu();
            if first {
                VIEW.with(|v| {
                    let mut v = v.borrow_mut();
                    if let Some(start) = v.started.take() {
                        tracing::debug!(
                            session,
                            operation,
                            elapsed_ms = start.elapsed().as_secs_f64() * 1000.,
                            "Long capture first feedback presented"
                        );
                    }
                });
            }
            sync();
        }
        Command::Restore { session, operation }
            if FLOW.with(|f| {
                let f = f.borrow();
                f.state.session == session
                    && f.state.phase == ScreenshotPhase::Editing
                    && f.state.long.is_none()
            }) =>
        {
            if !VIEW.with(|v| {
                let v = v.borrow();
                v.session == session && v.operation == operation
            }) {
                return;
            }
            let restored_source = FLOW.with(|f| f.borrow().state.bounds);
            let (original, mask, source, retired) = VIEW.with(|v| {
                let mut v = v.borrow_mut();
                (
                    v.original.take(),
                    v.original_mask.take(),
                    restored_source.unwrap_or(v.source),
                    std::mem::take(&mut v.retired_canvases),
                )
            });
            clear();
            REGISTRY.with(|s| {
                if let Some(r) = s.borrow_mut().as_mut() {
                    if let Some(mask) = mask {
                        r.document.session.image_mask = Some(mask);
                    }
                    if let (Some((frames, capture)), Some(e)) = (original, r.screenshot.as_mut()) {
                        e.frames = frames;
                        e.capture = capture;
                        e.region = RegionEditor::new(source);
                        e.preview = None;
                        e.revision = e.revision.wrapping_add(1);
                        FLOW.with(|f| f.borrow_mut().frames = Some(e.frames.clone()));
                        r.document.session.displays = e.frames.iter().map(|f| f.bounds).collect();
                        r.lifecycle.annotation_screen_capture =
                            Some(Arc::new(crate::FrozenCapture::new(e.frames.clone())));
                    }
                    if !retired.is_empty() {
                        r.canvas_state.canvases = retired;
                    }
                    if let Some(w) = r.toolbar_state.main.get() {
                        w.set_image_edit_mode(false);
                    }
                    r.toolbar_state.toolbar_owner = None;
                    sync_toolbar_owner(r);
                    for c in &r.canvas_state.canvases {
                        let _ = c.window.window().show();
                    }
                    if let Some(w) = r.toolbar_state.main.get() {
                        let _ = w.show();
                    }
                    r.canvas_state.annotation_ready = true;
                    r.queue_render();
                }
            });
        }
        Command::Edit {
            session,
            operation,
            image,
            target,
        } if valid(session, operation) => {
            let frozen = FLOW.with(|f| {
                f.borrow()
                    .state
                    .long
                    .as_ref()
                    .is_some_and(|l| l.phase == Phase::Frozen)
            });
            if frozen {
                VIEW.with(|v| v.borrow_mut().frozen = Some(image.clone()));
                REGISTRY.with(|s| {
                    if let Some(r) = s.borrow_mut().as_mut()
                        && let Some(e) = r.screenshot.as_mut()
                    {
                        e.frames = Arc::new(vec![(*image).clone()]);
                        e.region = RegionEditor::new(image.bounds);
                        FLOW.with(|f| f.borrow_mut().frames = Some(e.frames.clone()));
                    }
                });
                choose(session, operation, target);
            } else {
                super::long_editor::open(session, operation, image);
            }
        }
        _ => {}
    }
}
pub(super) fn axis() -> lexift_core::domain::long_capture::Axis {
    FLOW.with(|f| {
        f.borrow()
            .state
            .long
            .as_ref()
            .map_or(lexift_core::domain::long_capture::Axis::Vertical, |long| {
                long.axis
            })
    })
}

pub(super) fn axis_menu_owner() -> Option<(u64, u64, u64)> {
    let enabled = FLOW.with(|f| {
        let f = f.borrow();
        !f.state.quick_directory_pending
            && f.state.long.as_ref().is_some_and(|l| {
                (l.pending_capture.is_some() || (l.phase == Phase::Capturing && l.sequence != 0))
                    && !l.axis_locked
                    && l.axis_pending.is_none()
                    && !l.trim_pending
                    && l.auto_scroll.mode == Mode::Manual
            })
    });
    enabled.then(trim_identity).flatten()
}

pub(super) fn change_axis(index: i32) {
    use lexift_core::domain::long_capture::Axis;
    if let Some((session, operation, _)) = axis_menu_owner() {
        send(Event::ChangeAxis {
            session,
            operation,
            sequence: trim_sequence(),
            axis: if index == 0 {
                Axis::Vertical
            } else {
                Axis::Horizontal
            },
        });
    }
}

pub(super) fn trim_identity() -> Option<(u64, u64, u64)> {
    VIEW.with(|v| {
        let v = v.borrow();
        v.control
            .get()
            .map(|_| (v.session, v.operation, v.control.revision()))
    })
}

pub(super) fn auto_trim_option() -> (bool, bool) {
    FLOW.with(|f| {
        let f = f.borrow();
        let state = &f.state;
        state.long.as_ref().map_or((false, false), |long| {
            (
                long.auto_trim,
                state.phase == ScreenshotPhase::Editing
                    && long.phase == Phase::Capturing
                    && !state.quick_directory_pending
                    && !long.trim_pending
                    && long.axis_pending.is_none()
                    && long.auto_scroll.mode == Mode::Manual,
            )
        })
    })
}

pub(super) fn toggle_auto_trim(session: u64, operation: u64, revision: u64) {
    let (checked, enabled) = auto_trim_option();
    if enabled && current(session, operation, revision) {
        send(Event::SetAutoTrim {
            session,
            operation,
            enabled: !checked,
        });
    }
}

pub(super) fn trim_options() -> (bool, bool) {
    let allowed = FLOW.with(|f| {
        f.borrow().state.long.as_ref().is_some_and(|l| {
            l.phase == Phase::Capturing
                && !l.trim_pending
                && l.axis_pending.is_none()
                && l.auto_scroll.mode == Mode::Manual
        })
    });
    VIEW.with(|v| {
        let v = v.borrow();
        (allowed && v.trim_above, allowed && v.trim_below)
    })
}

pub(super) fn shortcuts_enabled() -> bool {
    FLOW.with(|f| f.borrow().state.long.as_ref().is_some_and(|l| l.shortcuts))
}

pub(super) fn trim_sequence() -> u64 {
    VIEW.with(|v| v.borrow().presented)
}

pub(super) fn foreground() -> Option<lexift_core::ports::magnifier::WindowToken> {
    let query = REGISTRY.with(|r| r.borrow().as_ref()?.lifecycle.annotation_foreground.clone())?;
    query()
}

fn arm_trim_menu(session: u64, operation: u64) {
    let Some(foreground) = foreground() else {
        return;
    };
    let allowed = FLOW.with(|f| {
        f.borrow()
            .state
            .long
            .as_ref()
            .is_some_and(|long| long.phase == Phase::Capturing && !long.trim_pending)
    });
    if !allowed {
        return;
    }
    VIEW.with(|v| {
        v.borrow_mut().trim_menu = Some(TrimMenu {
            foreground,
            settling: false,
        })
    });
    send(Event::Trim {
        session,
        operation,
        sequence: trim_sequence(),
        direction: None,
    });
}

fn present_settled_trim_menu(state: &ScreenshotState) {
    let menu = VIEW.with(|v| {
        let mut v = v.borrow_mut();
        let Some(long) = state.long.as_ref().filter(|long| {
            state.session == v.session
                && long.operation == v.operation
                && long.phase == Phase::Capturing
        }) else {
            v.trim_menu = None;
            return None;
        };
        let request = v.trim_menu.as_mut()?;
        if long.trim_pending {
            request.settling = true;
            return None;
        }
        if !request.settling {
            return None;
        }
        let request = v.trim_menu.take()?;
        Some((
            v.session,
            v.operation,
            v.control.revision(),
            request.foreground,
        ))
    });
    if let Some((session, operation, revision, owner)) = menu {
        slint::Timer::single_shot(Duration::ZERO, move || {
            if current(session, operation, revision) && foreground() == Some(owner) {
                super::delay::long_trim_menu();
            }
        });
    }
}

pub(super) fn request_trim(direction: Option<Trim>, sequence: u64) {
    let Some((session, operation, revision)) = trim_identity() else {
        return;
    };
    if !current(session, operation, revision) {
        return;
    }
    let (above, below) = trim_options();
    let automatic = FLOW.with(|f| {
        f.borrow()
            .state
            .long
            .as_ref()
            .is_some_and(|l| l.phase == Phase::Capturing && l.auto_scroll.mode != Mode::Manual)
    });
    if automatic
        || matches!(direction, Some(Trim::Above)) && above
        || matches!(direction, Some(Trim::Below)) && below
    {
        if !automatic && sequence != trim_sequence() {
            return;
        }
        send(Event::Trim {
            session,
            operation,
            sequence,
            direction,
        });
    }
}

pub(super) fn control_token() -> Option<lexift_core::ports::magnifier::WindowToken> {
    REGISTRY.with(|r| {
        let r = r.borrow();
        let r = r.as_ref()?;
        VIEW.with(|v| (r.lifecycle.annotation_window_token)(v.borrow().control.get()?.window()))
    })
}

pub(super) fn control_save_anchor(
    session: u64,
    operation: u64,
) -> Option<lexift_core::domain::geometry::Point> {
    VIEW.with(|slot| {
        let v = slot.borrow();
        if (v.session, v.operation) != (session, operation) {
            return None;
        }
        Some(super::window_center(v.control.get()?.window()))
    })
}

pub(super) fn quick_save() {
    if let Some((session, operation, revision)) = trim_identity()
        && current(session, operation, revision)
    {
        choose(session, operation, Some(ScreenshotOutput::QuickSave));
    }
}

fn choose(session: u64, operation: u64, target: Option<ScreenshotOutput>) {
    if target.is_none() {
        VIEW.with(|v| {
            v.borrow_mut()
                .finish_started
                .get_or_insert_with(std::time::Instant::now);
        });
    }
    let frozen = VIEW.with(|v| v.borrow().frozen.clone());
    if let Some(image) = frozen {
        if let Some(kind) = target {
            sync();
            output(kind);
        } else {
            send(Event::OpenEditor {
                session,
                operation,
                image,
            });
        }
    } else {
        send(Event::Finish {
            session,
            operation,
            target,
        });
    }
}
pub(super) fn open_confirmation(session: u64, bounds: Rect, window_pin: bool) {
    clear();
    let created = REGISTRY.with(|s| {
        let s = s.borrow();
        let r = s.as_ref()?;
        let w =
            crate::screen_interaction::create(&r.lifecycle, LongCaptureConfirmation::new).ok()?;
        crate::theme::apply(&w);
        w.set_confirmation(true);
        if window_pin {
            w.set_heading(crate::i18n::tr("Window pin").into());
            w.set_message(crate::i18n::tr("The live image comes from the source window. Screenshot annotations will not be included.").into());
        }
        Some((w, r.lifecycle.annotation_foreground.as_ref().map(|q| q())))
    });
    let Some((w, origin)) = created else { return };
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        v.session = session;
        v.source = bounds;
        v.origin = origin;
        v.confirmation.open(w);
    });
    VIEW.with(|v| {
        let v = v.borrow();
        let w = v.confirmation.get().unwrap();
        let rev = v.confirmation.revision();
        let work = v.confirmation.input();
        w.on_cancel(move || work.post(move || cancel(session, 0, rev)));
        let work = v.confirmation.input();
        w.on_confirm(move || {
            work.post(move || {
                if current(session, 0, rev) {
                    if window_pin {
                        clear();
                        super::start_window_pin(session);
                    } else {
                        VIEW.with(|v| v.borrow().confirmation.retire_input());
                        request_start(session, bounds);
                    }
                }
            })
        });
    });
    prepare_confirmation(session, 0, 0);
}

fn open_clear_confirmation(session: u64, operation: u64) {
    let window = REGISTRY.with(|r| {
        let r = r.borrow();
        crate::screen_interaction::create(&r.as_ref()?.lifecycle, LongCaptureConfirmation::new).ok()
    });
    let Some(window) = window else {
        send(Event::ClearDecision {
            session,
            operation,
            confirmed: false,
            do_not_ask: false,
        });
        return;
    };
    crate::theme::apply(&window);
    window.set_message(crate::i18n::tr("Clear the current long screenshot?").into());
    window.set_confirm_label(crate::i18n::tr("Clear long screenshot").into());
    window.set_checkbox_label(crate::i18n::tr("Do not ask again").into());
    let revision = VIEW.with(|v| v.borrow_mut().confirmation.open(window.clone_strong()));
    let work = VIEW.with(|v| v.borrow().confirmation.input());
    let confirm = work.clone();
    window.on_confirm(move || {
        confirm.post(move || clear_decision(session, operation, revision, true))
    });
    let cancel = work.clone();
    window.on_cancel(move || {
        cancel.post(move || clear_decision(session, operation, revision, false))
    });
    window.window().on_close_requested(move || {
        work.post(move || clear_decision(session, operation, revision, false));
        slint::CloseRequestResponse::KeepWindowShown
    });
    prepare_confirmation(session, operation, 0);
}

fn clear_decision(session: u64, operation: u64, revision: u64, confirmed: bool) {
    if !confirming_clear(session, operation) {
        return;
    }
    let pair = VIEW.with(|v| {
        let v = v.borrow();
        if v.confirmation.revision() != revision {
            return None;
        }
        Some((
            v.confirmation.get()?.clone_strong(),
            v.control.get()?.clone_strong(),
        ))
    });
    let Some((dialog, control)) = pair else {
        return;
    };
    let do_not_ask = dialog.get_checkbox_checked();
    activate_confirmation_target(dialog.window(), control.window());
    drop(VIEW.with(|v| std::mem::take(&mut v.borrow_mut().confirmation)));
    send(Event::ClearDecision {
        session,
        operation,
        confirmed,
        do_not_ask,
    });
}

fn activate_confirmation_target(from: &slint::Window, to: &slint::Window) {
    let fns = REGISTRY.with(|r| {
        let r = r.borrow();
        let life = &r.as_ref()?.lifecycle;
        Some((
            life.annotation_window_token.clone(),
            life.activate_user_requested_window,
        ))
    });
    if let Some((token, activate)) = fns
        && let Some(from) = token(from)
        && foreground() == Some(from)
    {
        activate(to);
    }
}

fn prepare_confirmation(session: u64, operation: u64, attempt: u8) {
    if !(if operation == 0 {
        valid(session, operation)
    } else {
        confirming_clear(session, operation)
    }) {
        return;
    }
    let result = REGISTRY.with(|s| {
        let s = s.borrow();
        let r = s.as_ref()?;
        VIEW.with(|v| {
            let v = v.borrow();
            let w = v.confirmation.get()?;
            let a = (r.lifecycle.popup_work_area)(Point {
                x: v.source.left,
                y: v.source.top,
            })?;
            let dpi = w.window().scale_factor();
            let width = (w.get_content_width() * dpi).min((a.right - a.left) as f32);
            let height = (w.get_content_height() * dpi).min((a.bottom - a.top) as f32);
            w.window().set_position(slint::PhysicalPosition::new(
                a.left + ((a.right - a.left - width as i32) / 2),
                a.top + ((a.bottom - a.top - height as i32) / 2),
            ));
            w.window()
                .set_size(slint::PhysicalSize::new(width as u32, height as u32));
            Some((
                (r.prepare)(w.window()),
                (r.lifecycle.configure_menu_window)(w.window()),
            ))
        })
    });
    if matches!(result, Some((PassiveWindowPreparation::Ready, true))) && attempt > 0 {
        let shown = REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref()?;
            VIEW.with(|v| {
                let v = v.borrow();
                let w = v.confirmation.get()?;
                let weak = w.as_weak();
                let sink = v.confirmation.input().pointer_sink(move |e| {
                    if let Some(w) = weak.upgrade() {
                        crate::bridge::dispatch_pointer_input(w.window(), e);
                    }
                });
                Some(
                    w.show().is_ok()
                        && (r.lifecycle.complete_passive_window_show)(w.window(), sink),
                )
            })
        }) == Some(true);
        if !shown {
            dismiss_unavailable_confirmation(session, operation);
            return;
        }
        if operation != 0 {
            let pair = VIEW.with(|v| {
                let v = v.borrow();
                Some((
                    v.control.get()?.clone_strong(),
                    v.confirmation.get()?.clone_strong(),
                ))
            });
            if let Some((control, dialog)) = pair {
                dialog.invoke_focus_cancel();
                activate_confirmation_target(control.window(), dialog.window());
            }
        }
    } else if attempt < 20 && !matches!(result, None | Some((PassiveWindowPreparation::Failed, _)))
    {
        VIEW.with(|v| {
            v.borrow()
                .confirmation
                .prepare_after(Duration::from_millis(16), move || {
                    prepare_confirmation(session, operation, attempt + 1)
                })
        });
    } else {
        dismiss_unavailable_confirmation(session, operation);
    }
}

fn dismiss_unavailable_confirmation(session: u64, operation: u64) {
    if operation == 0 {
        clear();
    } else {
        let revision = VIEW.with(|v| v.borrow().confirmation.revision());
        clear_decision(session, operation, revision, false);
    }
}
fn intersects(a: Rect, b: Rect) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn center(rect: Rect) -> Point {
    Point {
        x: rect.left.midpoint(rect.right),
        y: rect.top.midpoint(rect.bottom),
    }
}
/// Prefer external placement; the capture adapter excludes these owned windows even when clamped inside.
fn placement(source: Rect, areas: &[Rect], w: i32, h: i32, gap: i32) -> Option<Rect> {
    for a in areas {
        if w > a.right - a.left - 2 * gap || h > a.bottom - a.top - 2 * gap {
            continue;
        }
        let at = |x: i32, y: i32| {
            let x = x.clamp(a.left + gap, a.right - w - gap);
            let y = y.clamp(a.top + gap, a.bottom - h - gap);
            Rect {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            }
        };
        for (x, y) in [
            (source.left, source.bottom + gap),
            (source.left, source.top - h - gap),
        ] {
            let b = at(x, y);
            if !intersects(b, source) {
                return Some(b);
            }
        }
        return Some(at(source.left, source.bottom + gap));
    }
    None
}
fn open_control(session: u64, operation: u64, bounds: Rect) {
    let (entry_focus, confirmation) = VIEW.with(|v| {
        let mut v = v.borrow_mut();
        if v.session == session && v.operation == 0 {
            (v.entry_focus.take(), std::mem::take(&mut v.confirmation))
        } else {
            (None, Default::default())
        }
    });
    clear();
    let started = std::time::Instant::now();
    let made = REGISTRY.with(|s| {
        let s = s.borrow();
        let r = s.as_ref()?;
        let screens = (r.lifecycle.annotation_displays)();
        if !lexift_core::domain::screenshot_presets::covers(bounds, &screens) {
            return None;
        }
        let area = (r.lifecycle.popup_work_area)(center(bounds))?;
        let work_areas = screens
            .iter()
            .copied()
            .map(|screen| (r.lifecycle.popup_work_area)(center(screen)))
            .collect::<Option<Vec<_>>>()?;
        let w = crate::screen_interaction::create(&r.lifecycle, LongCaptureControl::new).ok()?;
        let preview =
            crate::screen_interaction::create(&r.lifecycle, LongCapturePreview::new).ok()?;
        crate::theme::apply(&w);
        crate::theme::apply(&preview);
        let ranges = screens
            .iter()
            .copied()
            .map(|screen| {
                let range =
                    crate::screen_interaction::create(&r.lifecycle, LongCaptureRange::new).ok()?;
                crate::theme::apply(&range);
                let mut window = window::Slot::default();
                window.open(range);
                Some(RangeLayer {
                    screen,
                    window,
                    frame: None,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some((
            w,
            preview,
            ranges,
            screens,
            work_areas,
            area,
            r.lifecycle.annotation_foreground.as_ref().map(|q| q()),
        ))
    });
    let Some((w, preview, ranges, screens, work_areas, area, origin)) = made else {
        fail(session, operation);
        return;
    };
    FLOW.with(|f| {
        if let Some(long) = &f.borrow().state.long {
            w.set_show_start_stop(long.entry_mode.waits_for_start());
            w.set_horizontal(long.axis == lexift_core::domain::long_capture::Axis::Horizontal);
        }
    });
    let original = REGISTRY.with(|s| {
        s.borrow()
            .as_ref()?
            .screenshot
            .as_ref()
            .map(|e| (e.frames.clone(), e.capture.clone()))
    });
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        v.session = session;
        v.operation = operation;
        v.started = Some(started);
        v.source = bounds;
        v.screens = screens;
        v.work_areas = work_areas;
        v.area = area;
        v.entry_focus = entry_focus;
        v.origin = origin;
        v.original = original;
        v.confirmation = confirmation;
        v.control.open(w);
        v.preview.open(preview);
        v.ranges = ranges;
    });
    VIEW.with(|v| {
        let v = v.borrow();
        let w = v.control.get().unwrap();
        let rev = v.control.revision();
        let generation = REGISTRY.with(|r| r.borrow().as_ref().unwrap().generation);
        hints::bind_long_control(
            w,
            generation,
            hints::Owner::LongControl {
                session,
                operation,
                revision: rev,
            },
        );
        let work = v.control.input();
        w.on_cancel(move || work.post(move || cancel(session, operation, rev)));
        let work = v.control.input();
        let toggle = work.clone();
        w.on_toggle_capture(move || {
            toggle.post(move || {
                if current(session, operation, rev) {
                    send(Event::ToggleCapture { session, operation });
                }
            });
        });
        w.on_finish(move || {
            work.post(move || {
                if current(session, operation, rev) {
                    choose(session, operation, None);
                }
            })
        });
        let recognition = v.control.input();
        w.on_recognize(move || {
            recognition.post(move || recognize(session, operation, rev));
        });
        let work = v.control.input();
        let quick_input = work.clone();
        w.on_quick_save_menu(move || {
            quick_input.post(move || {
                if current(session, operation, rev) {
                    super::delay::quick_save_menu();
                }
            })
        });
        w.on_output(move |kind| {
            work.post(move || {
                if current(session, operation, rev) {
                    choose(
                        session,
                        operation,
                        Some(match kind {
                            1 => ScreenshotOutput::Save,
                            2 => ScreenshotOutput::Pin,
                            3 => ScreenshotOutput::QuickSave,
                            _ => ScreenshotOutput::Copy,
                        }),
                    );
                }
            })
        });
        let work = v.control.input();
        let axis_work = work.clone();
        w.on_axis_menu(move || {
            axis_work.post(move || {
                if current(session, operation, rev) {
                    super::delay::long_axis_menu();
                }
            });
        });
        let auto_request = std::rc::Rc::new(std::cell::Cell::new(None));
        let pressed = auto_request.clone();
        w.on_auto_scroll_pressed(move |active| {
            // A target loss can update the button before the queued click is handled.
            let request = FLOW.with(|flow| {
                let flow = flow.borrow();
                let long = flow.state.long.as_ref()?;
                Some(Event::SetAutoScroll {
                    session,
                    operation,
                    generation: long.auto_scroll.generation,
                    active,
                })
            });
            pressed.set(request);
        });
        w.on_auto_scroll(move || {
            let Some(request) = auto_request.take() else {
                return;
            };
            work.post(move || {
                if current(session, operation, rev) {
                    send(request);
                }
            })
        });
        let work = v.control.input();
        w.on_trim_menu(move || {
            work.post(move || {
                if current(session, operation, rev) {
                    arm_trim_menu(session, operation);
                }
            });
        });
        let work = v.control.input();
        w.on_trim(move |index| {
            let sequence = trim_sequence();
            work.post(move || {
                if current(session, operation, rev) {
                    request_trim(
                        Some(if index == 0 { Trim::Above } else { Trim::Below }),
                        sequence,
                    );
                }
            });
        });
        let work = v.control.input();
        w.on_pause(move || {
            work.post(move || {
                if current(session, operation, rev) {
                    let paused = FLOW.with(|f| {
                        f.borrow()
                            .state
                            .long
                            .as_ref()
                            .is_some_and(|l| l.phase == Phase::Capturing)
                    });
                    send(Event::Pause {
                        session,
                        operation,
                        paused,
                    });
                }
            })
        });
        w.on_drag_requested(move |x, y| {
            if current(session, operation, rev) {
                REGISTRY.with(|s| {
                    if let Some(r) = s.borrow_mut().as_mut() {
                        r.hints.clear();
                    }
                });
                let window =
                    VIEW.with(|v| v.borrow().control.get().map(ComponentHandle::clone_strong));
                if let Some(window) = window {
                    // Native geometry queries may dispatch input; do not retain a View borrow.
                    let d = window.window().scale_factor();
                    let drag = toolbar::Drag::new(window.window().position(), x * d, y * d, d);
                    if current(session, operation, rev) {
                        VIEW.with(|v| v.borrow_mut().drag = Some(drag));
                    }
                }
            }
        });
        w.on_source_drag_requested(move |x, y| {
            begin_source_drag(session, operation, rev, x, y);
        });
        let work = v.control.input();
        w.window().on_close_requested(move || {
            work.post(move || cancel(session, operation, rev));
            slint::CloseRequestResponse::KeepWindowShown
        });
    });
    prepare(session, operation, 0);
}
fn prepare(session: u64, operation: u64, attempt: u8) {
    if !valid(session, operation) {
        return;
    }
    let prepared = REGISTRY.with(|s| {
        let s = s.borrow();
        let r = s.as_ref()?;
        VIEW.with(|v| {
            let mut v = v.borrow_mut();
            let w = v.control.get()?;
            let dpi = w.window().scale_factor().max(0.1);
            let a = v.area;
            let source = v.source;
            let b = placement(
                source,
                &[a],
                (w.get_content_width() * dpi).ceil() as i32,
                (w.get_content_height() * dpi).ceil() as i32,
                (8. * dpi).ceil() as i32,
            )?;
            w.window()
                .set_position(slint::PhysicalPosition::new(b.left, b.top));
            w.window().set_size(slint::PhysicalSize::new(
                (b.right - b.left) as u32,
                (b.bottom - b.top) as u32,
            ));
            let preview = v.preview.get()?;
            preview
                .window()
                .set_position(slint::PhysicalPosition::new(source.right + 8, source.top));
            preview
                .window()
                .set_size(slint::PhysicalSize::new((204. * dpi) as u32, 100));
            let mut states = vec![(r.prepare)(w.window()), (r.prepare)(preview.window())];
            let owned =
                r.canvas_state.canvases.first().is_some_and(|c| {
                    (r.lifecycle.attach_tool_window)(w.window(), c.window.window())
                });
            let mut roles = owned
                && (r.lifecycle.configure_menu_window)(w.window())
                && (r.lifecycle.configure_hint_window)(preview.window())
                && (r.lifecycle.configure_capture_feedback)(preview.window());
            for layer in &v.ranges {
                let range = layer.window.get()?;
                let screen = layer.screen;
                let native = range.window();
                native.set_position(slint::PhysicalPosition::new(screen.left, screen.top));
                native.set_size(slint::PhysicalSize::new(
                    (screen.right - screen.left) as u32,
                    (screen.bottom - screen.top) as u32,
                ));
                states.push((r.prepare)(native));
                roles &= (r.lifecycle.configure_hint_window)(native)
                    && (r.lifecycle.configure_capture_feedback)(native);
            }
            v.preview_size = (
                (200. * dpi).round() as usize,
                ((a.bottom - a.top) as f32 - 20. * dpi).max(1.) as usize,
                ((a.right - a.left) as f32 - 20. * dpi).max(1.) as usize,
            );
            Some((states, roles))
        })
    });
    if prepared.as_ref().is_some_and(|(states, roles)| {
        *roles && states.iter().all(|s| *s == PassiveWindowPreparation::Ready)
    }) && attempt > 0
    {
        let shown = REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref()?;
            let mut excluded = capture_exclusions(r);
            VIEW.with(|v| {
                let mut v = v.borrow_mut();
                let source = v.source;
                for layer in &mut v.ranges {
                    let range = layer.window.get()?;
                    excluded.push((r.lifecycle.annotation_window_token)(range.window())?);
                    if !render_range(
                        range,
                        layer.screen,
                        source,
                        &mut layer.frame,
                        &*r.lifecycle.annotation_frame_presenter,
                    ) {
                        return None;
                    }
                }
                let w = v.control.get()?;
                let preview = v.preview.get()?;
                for native in [w.window(), preview.window()] {
                    excluded.push((r.lifecycle.annotation_window_token)(native)?);
                }
                let weak = w.as_weak();
                let rev = v.control.revision();
                let work = v.control.input();
                let sink = work.pointer_sink(move |event| {
                    if !current(session, operation, rev) {
                        return;
                    }
                    if move_source_input(session, operation, rev, event) || move_control(event) {
                        return;
                    }
                    if let Some(w) = weak.upgrade() {
                        crate::bridge::dispatch_pointer_input(w.window(), event);
                    }
                });
                w.show().ok()?;
                if !(r.lifecycle.complete_passive_window_show)(w.window(), sink) {
                    return None;
                }
                Some((rev, excluded))
            })
        });
        if let Some((revision, excluded)) = shown {
            transfer_entry_focus(session, operation, revision);
            if !current(session, operation, revision) {
                return;
            }
            retire_entry_windows();
            let preview_size = VIEW.with(|v| v.borrow().preview_size);
            send(Event::Ready {
                session,
                operation,
                excluded,
                control_window: control_token(),
                preview_size,
            });
        } else {
            fail(session, operation);
        }
    } else if attempt < 20
        && prepared.as_ref().is_some_and(|(states, _)| {
            states
                .iter()
                .all(|s| *s != PassiveWindowPreparation::Failed)
        })
    {
        VIEW.with(|v| {
            v.borrow()
                .control
                .prepare_after(Duration::from_millis(16), move || {
                    prepare(session, operation, attempt + 1)
                })
        });
    } else {
        fail(session, operation);
    }
}

/// Transfer only the foreground held by the window that requested this capture.
fn transfer_entry_focus(session: u64, operation: u64, revision: u64) {
    if !current(session, operation, revision) {
        return;
    }
    let target = VIEW.with(|v| {
        let mut v = v.borrow_mut();
        Some((v.entry_focus.take()?, v.control.get()?.clone_strong()))
    });
    let Some((source, window)) = target else {
        return;
    };
    let activate = REGISTRY.with(|r| {
        Some(
            r.borrow()
                .as_ref()?
                .lifecycle
                .activate_user_requested_window,
        )
    });
    if let Some(activate) = activate
        && foreground() == Some(source)
    {
        window.invoke_focus_input();
        let activated = activate(window.window());
        tracing::debug!(
            session,
            operation,
            activated,
            "Long capture entry focus handoff"
        );
    }
}

fn retire_entry_windows() {
    drop(VIEW.with(|v| std::mem::take(&mut v.borrow_mut().confirmation)));
    REGISTRY.with(|s| {
        let mut s = s.borrow_mut();
        let Some(r) = s.as_mut() else { return };
        keyboard::finish(r);
        size_input::close(r);
        handoff::cancel(r);
        r.close_panel();
        r.hints.clear();
        r.toolbar_state.main.cancel_scheduled();
        for c in &r.canvas_state.canvases {
            let _ = c.window.window().hide();
        }
        if let Some(w) = r.toolbar_state.main.get() {
            let _ = w.hide();
        }
        r.canvas_state.annotation_ready = false;
        if let Some(e) = r.screenshot.as_mut() {
            e.preview = None;
            e.revision = e.revision.wrapping_add(1);
        }
    });
}

fn begin_source_drag(session: u64, operation: u64, revision: u64, x: f32, y: f32) {
    if !current(session, operation, revision) {
        return;
    }
    let start = FLOW.with(|f| {
        let f = f.borrow();
        let long = f.state.long.as_ref()?;
        (long.phase == Phase::Stopped && !f.state.quick_directory_pending)
            .then_some((long.capture_source(), long.sequence))
    });
    let Some((source, sequence)) = start else {
        return;
    };
    let control = VIEW.with(|v| {
        let v = v.borrow();
        if v.drag.is_some() || v.source_drag.is_some() {
            return None;
        }
        v.control.get().map(ComponentHandle::clone_strong)
    });
    let Some(control) = control else { return };
    let window = control.window();
    let origin = window.position();
    let dpi = window.scale_factor();
    if !current(session, operation, revision) {
        return;
    }
    VIEW.with(|v| {
        v.borrow_mut().source_drag = Some(SourceDrag {
            origin: Point {
                x: origin.x.saturating_add((x * dpi).round() as i32),
                y: origin.y.saturating_add((y * dpi).round() as i32),
            },
            source,
            control_origin: origin,
            sequence,
        });
    });
    REGISTRY.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.hints.clear();
        }
    });
    control.set_moving_source(true);
}

fn end_source_drag() -> Option<SourceDrag> {
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        let drag = v.source_drag.take()?;
        if let Some(w) = v.control.get() {
            w.set_moving_source(false);
        }
        Some(drag)
    })
}

fn cancel_source_drag(session: u64, operation: u64, revision: u64) -> bool {
    let Some(drag) = end_source_drag() else {
        return false;
    };
    present_source(
        session,
        operation,
        revision,
        drag.source,
        Some(drag.control_origin),
    );
    true
}

fn move_source_input(
    session: u64,
    operation: u64,
    revision: u64,
    event: PopupPointerInput,
) -> bool {
    let Some(drag) = VIEW.with(|v| v.borrow().source_drag) else {
        return false;
    };
    if matches!(event, PopupPointerInput::LeftCancelled { .. }) {
        cancel_source_drag(session, operation, revision);
        return false;
    }
    let moved = matches!(event, PopupPointerInput::Moved { .. });
    if !moved && !matches!(event, PopupPointerInput::LeftReleased { .. }) {
        return false;
    }
    let cursor = REGISTRY.with(|r| {
        Some(
            r.borrow()
                .as_ref()?
                .lifecycle
                .toolbar_cursor_position
                .clone(),
        )
    });
    let Some(point) = cursor.and_then(|cursor| cursor()) else {
        if !moved {
            cancel_source_drag(session, operation, revision);
        }
        return moved;
    };
    let delta = Point {
        x: point.x.saturating_sub(drag.origin.x),
        y: point.y.saturating_sub(drag.origin.y),
    };
    let source = VIEW.with(|v| {
        lexift_core::domain::long_capture::workflow::move_source(
            drag.source,
            &v.borrow().screens,
            delta,
        )
    });
    let Some(source) = source else {
        if !moved {
            cancel_source_drag(session, operation, revision);
        }
        return moved;
    };
    let anchor = slint::PhysicalPosition::new(
        drag.control_origin
            .x
            .saturating_add(source.left - drag.source.left),
        drag.control_origin
            .y
            .saturating_add(source.top - drag.source.top),
    );
    let shown = present_source(session, operation, revision, source, Some(anchor));
    if !moved {
        if shown && current(session, operation, revision) && end_source_drag().is_some() {
            send(Event::MoveSource {
                session,
                operation,
                sequence: drag.sequence,
                from: drag.source,
                delta,
            });
        } else if current(session, operation, revision) {
            cancel_source_drag(session, operation, revision);
        }
    }
    moved
}

fn render_range(
    range: &LongCaptureRange,
    screen: Rect,
    source: Rect,
    cache: &mut Option<tiny_skia::Pixmap>,
    present: impl Fn(&slint::Window, &[u8], u32, u32) -> bool,
) -> bool {
    let window = range.window();
    if !intersects(screen, source) {
        *cache = None;
        return !window.is_visible() || range.hide().is_ok();
    }
    let dpi = window.scale_factor().max(0.1);
    let colors = range.global::<crate::Colors>();
    let primary = colors.get_primary();
    let mask = colors.get_capture_mask();
    if let Some(frame) = cache {
        feedback::repaint_range(frame, screen, source, dpi, primary, mask);
    } else {
        *cache = feedback::range(screen, source, dpi, primary, mask);
    }
    let Some(frame) = cache.as_ref() else {
        return false;
    };
    range.set_selection_x((source.left - screen.left) as f32 / dpi);
    range.set_selection_y((source.top - screen.top) as f32 / dpi);
    range.set_selection_width((source.right - source.left) as f32 / dpi);
    range.set_selection_height((source.bottom - source.top) as f32 / dpi);
    (window.is_visible() || range.show().is_ok())
        && present(window, frame.data(), frame.width(), frame.height())
}

fn present_source(
    session: u64,
    operation: u64,
    revision: u64,
    source: Rect,
    anchor: Option<slint::PhysicalPosition>,
) -> bool {
    if !current(session, operation, revision) {
        return false;
    }
    let present = REGISTRY.with(|r| {
        r.borrow()
            .as_ref()
            .map(|r| r.lifecycle.annotation_frame_presenter.clone())
    });
    let Some(present) = present else { return false };
    let handles = VIEW.with(|v| {
        let mut v = v.borrow_mut();
        let previous = v.source;
        let control = v.control.get()?.clone_strong();
        let ranges = v
            .ranges
            .iter_mut()
            .filter_map(|layer| {
                let range = layer.window.get()?.clone_strong();
                Some((layer.screen, range, layer.frame.take()))
            })
            .collect::<Vec<_>>();
        Some((ranges, control, v.area, previous, v.work_areas.clone()))
    });
    let Some((mut ranges, control, old_area, previous, work_areas)) = handles else {
        return false;
    };
    let shown = previous == source
        || ranges.iter_mut().all(|(screen, range, frame)| {
            current(session, operation, revision)
                && render_range(range, *screen, source, frame, &*present)
        });
    if !shown {
        for (screen, range, frame) in &mut ranges {
            if !current(session, operation, revision) {
                return false;
            }
            render_range(range, *screen, previous, frame, &*present);
        }
    }
    if !current(session, operation, revision) {
        return false;
    }
    let position = Point {
        x: source.right - 1,
        y: source.bottom - 1,
    };
    let area = work_areas
        .iter()
        .copied()
        .find(|area| area.contains(position))
        .or_else(|| REGISTRY.with(|r| (r.borrow().as_ref()?.lifecycle.popup_work_area)(position)))
        .unwrap_or(old_area);
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        for (layer, (_, _, frame)) in v.ranges.iter_mut().zip(ranges) {
            layer.frame = frame;
        }
        if shown {
            v.source = source;
            v.area = area;
        }
    });
    if shown && previous != source {
        let w = control.window();
        let size = w.size();
        let position = anchor.unwrap_or_else(|| {
            let position = w.position();
            slint::PhysicalPosition::new(
                position.x.saturating_add(source.left - previous.left),
                position.y.saturating_add(source.top - previous.top),
            )
        });
        let candidate = Rect {
            left: position.x,
            top: position.y,
            right: position.x.saturating_add(size.width as i32),
            bottom: position.y.saturating_add(size.height as i32),
        };
        let position = if lexift_core::domain::screenshot_presets::covers(candidate, &work_areas) {
            position
        } else {
            slint::PhysicalPosition::new(
                position
                    .x
                    .clamp(area.left, (area.right - size.width as i32).max(area.left)),
                position
                    .y
                    .clamp(area.top, (area.bottom - size.height as i32).max(area.top)),
            )
        };
        if current(session, operation, revision) {
            w.set_position(position);
        }
    }
    shown
}

fn move_control(event: PopupPointerInput) -> bool {
    let Some(lifecycle) = REGISTRY.with(|s| s.borrow().as_ref().map(|r| r.lifecycle.clone()))
    else {
        return false;
    };
    let Some((session, operation, revision, drag, window, area)) = VIEW.with(|v| {
        let v = v.borrow();
        Some((
            v.session,
            v.operation,
            v.control.revision(),
            v.drag?,
            v.control.get()?.clone_strong(),
            v.area,
        ))
    }) else {
        return false;
    };
    if !current(session, operation, revision) {
        return false;
    }
    match event {
        PopupPointerInput::Moved { .. } | PopupPointerInput::LeftReleased { .. } => {
            if let Some(p) = (lifecycle.toolbar_cursor_position)() {
                let dpi = window.window().scale_factor().max(0.1);
                let raw = drag.position(slint::PhysicalPosition::new(p.x, p.y), dpi);
                let area = (lifecycle.popup_work_area)(p).unwrap_or(area);
                let size = slint::PhysicalSize::new(
                    (window.get_content_width() * dpi) as u32,
                    (window.get_content_height() * dpi) as u32,
                );
                // WM_SIZE / pointer messages can reenter this route. Keep both registries unborrowed.
                window.window().set_size(size);
                if current(session, operation, revision) {
                    window.window().set_position(slint::PhysicalPosition::new(
                        raw.x
                            .clamp(area.left, (area.right - size.width as i32).max(area.left)),
                        raw.y
                            .clamp(area.top, (area.bottom - size.height as i32).max(area.top)),
                    ));
                }
            }
        }
        _ => {}
    }
    if matches!(
        event,
        PopupPointerInput::LeftReleased { .. } | PopupPointerInput::LeftCancelled { .. }
    ) && current(session, operation, revision)
    {
        VIEW.with(|v| v.borrow_mut().drag = None);
    }
    matches!(event, PopupPointerInput::Moved { .. })
}
/// Keep a tall vertical preview clear of both the capture and its controls where space permits.
fn vertical_preview_left(
    source: Rect,
    area: Rect,
    control: Option<Rect>,
    y: i32,
    width: i32,
    height: i32,
    gap: i32,
) -> i32 {
    let before = source.left - width - gap;
    let after = source.right + gap;
    let max_x = (area.right - width).max(area.left);
    let candidates = [
        Some(after),
        Some(before),
        control.map(|bar| bar.right + gap),
        control.map(|bar| bar.left - width - gap),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|&x| {
            (area.left..=max_x).contains(&x)
                && (x <= before || x >= after)
                && control.is_none_or(|bar| {
                    !intersects(
                        bar,
                        Rect {
                            left: x,
                            top: y,
                            right: x + width,
                            bottom: y + height,
                        },
                    )
                })
        })
        .unwrap_or_else(|| {
            if after <= max_x {
                after
            } else if before >= area.left {
                before
            } else {
                (source.right - width - gap).clamp(area.left, max_x)
            }
        })
}

fn present_preview(p: Preview, axis: lexift_core::domain::long_capture::Axis) -> bool {
    let horizontal = axis == lexift_core::domain::long_capture::Axis::Horizontal;
    REGISTRY.with(|s| {
        let s = s.borrow();
        let Some(r) = s.as_ref() else { return false };
        VIEW.with(|v| {
            let v = v.borrow();
            let Some(w) = v.preview.get() else {
                return false;
            };
            let d = w.window().scale_factor().max(0.1);
            let gap = (8. * d) as i32;
            let a = v.area;
            let frame = feedback::preview(
                &p,
                d,
                w.global::<crate::Colors>().get_primary(),
                w.global::<crate::Colors>().get_success(),
            )
            .and_then(|frame| {
                feedback::fit_preview(
                    frame,
                    (a.right - a.left).max(1) as u32,
                    (a.bottom - a.top - 2 * gap).max(1) as u32,
                )
            });
            let Some(frame) = frame else { return false };
            let width = frame.width() as i32;
            let height = frame.height() as i32;
            let src = v.source;
            let max_x = (a.right - width).max(a.left);
            let max_y = (a.bottom - height).max(a.top);
            let (x, y) = if horizontal {
                let x = src.left.clamp(a.left, max_x);
                let mut below = src.bottom + gap;
                let mut above = src.top - height - gap;
                if let Some(control) = v.control.get() {
                    let pos = control.window().position();
                    let size = control.window().size();
                    if x < pos.x + size.width as i32 && x + width > pos.x {
                        if below < pos.y + size.height as i32 && below + height > pos.y {
                            below = pos.y + size.height as i32 + gap;
                        }
                        if above < pos.y + size.height as i32 && above + height > pos.y {
                            above = pos.y - height - gap;
                        }
                    }
                }
                let y = if below <= max_y {
                    below
                } else if above >= a.top {
                    above
                } else {
                    above.clamp(a.top, max_y)
                };
                (x, y)
            } else {
                let y = (src.bottom - height)
                    .clamp(a.top + gap, (a.bottom - height - gap).max(a.top + gap));
                let control = v.control.get().map(|control| {
                    let pos = control.window().position();
                    let size = control.window().size();
                    Rect {
                        left: pos.x,
                        top: pos.y,
                        right: pos.x + size.width as i32,
                        bottom: pos.y + size.height as i32,
                    }
                });
                let x = vertical_preview_left(src, a, control, y, width, height, gap);
                (x, y)
            };
            w.window().set_position(slint::PhysicalPosition::new(x, y));
            w.window()
                .set_size(slint::PhysicalSize::new(width as u32, height as u32));
            w.set_preview(image(&p.image));
            let (left, top, width, height) = feedback::marker(&p);
            w.set_current_left(left);
            w.set_current_top(top);
            w.set_current_width(width);
            w.set_current_height(height);
            w.set_clipped_top(p.visible.top > 0);
            w.set_clipped_bottom(p.visible.bottom < p.extent.bottom);
            w.set_clipped_left(p.visible.left > 0);
            w.set_clipped_right(p.visible.right < p.extent.right);
            if !w.window().is_visible() {
                let _ = w.show();
                (r.lifecycle.configure_capture_feedback)(w.window());
            }
            (r.lifecycle.annotation_frame_presenter)(
                w.window(),
                frame.data(),
                frame.width(),
                frame.height(),
            )
        })
    })
}
pub(in crate::annotation) fn sync() {
    let state = FLOW.with(|f| f.borrow().state.clone());
    if let Some(long) = &state.long {
        let update = VIEW.with(|v| {
            let v = v.borrow();
            let source = long.capture_source();
            (v.operation == long.operation
                && v.source != source
                && (v.source_drag.is_none() || long.phase != Phase::Stopped))
                .then_some((v.control.revision(), source))
        });
        if let Some((revision, source)) = update {
            end_source_drag();
            present_source(state.session, long.operation, revision, source, None);
        }
    }
    let next = notification(&state);
    let changed = VIEW.with(|slot| {
        let mut v = slot.borrow_mut();
        if v.notification == next {
            None
        } else {
            v.notification = next.clone();
            v.notification_revision = v.notification_revision.wrapping_add(1);
            Some((v.notification_revision, v.control.revision()))
        }
    });
    if matches!(
        state.phase,
        ScreenshotPhase::Output | ScreenshotPhase::Recognizing
    ) || state
        .long
        .as_ref()
        .is_none_or(|l| l.phase == Phase::Editing)
    {
        dismiss_notifications();
    } else if let Some((version, control)) = changed {
        if let Some((message, error)) = next {
            if let Some(l) = state.long.as_ref() {
                let (session, operation) = (state.session, l.operation);
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if current(session, operation, control)
                        && VIEW.with(|v| v.borrow().notification_revision == version)
                    {
                        super::show_long_feedback(session, operation, &message, error);
                    }
                });
            }
        } else {
            super::clear_long_feedback();
        }
    }
    VIEW.with(|slot| {
        let mut v = slot.borrow_mut();
        if let Some(l) = state.long.as_ref().filter(|l| l.operation == v.operation)
            && l.phase == Phase::Stopped
        {
            v.presented = v.presented.max(l.sequence);
            v.trim_above = false;
            v.trim_below = false;
            if let Some(preview) = v.preview.get() {
                let _ = preview.hide();
                preview.set_preview(Default::default());
            }
        }
        let (Some(l), Some(w)) = (state.long.as_ref(), v.control.get()) else {
            return;
        };
        if l.operation != v.operation {
            return;
        }
        w.set_ready(l.width > 0);
        w.set_shortcuts_enabled(l.shortcuts);
        w.set_stopped(l.phase == Phase::Stopped);
        w.set_horizontal(l.axis == lexift_core::domain::long_capture::Axis::Horizontal);
        w.set_axis_enabled(
            (l.pending_capture.is_some() || (l.phase == Phase::Capturing && l.sequence != 0))
                && !l.axis_locked
                && l.axis_pending.is_none()
                && !l.trim_pending
                && l.auto_scroll.mode == Mode::Manual
                && !state.quick_directory_pending,
        );
        if l.phase != Phase::Capturing || l.auto_scroll.mode != Mode::Manual {
            w.set_auto_stop_hover(false);
        } else if l.auto_scroll.reason == Some(Stop::TargetChanged)
            && (w.get_auto_waiting() || w.get_auto_running())
        {
            // Win32 updates the cursor before dispatching the button press. Keep the stop
            // affordance if target loss arrived while the pointer was landing on it.
            let cursor =
                REGISTRY.with(|r| (r.borrow().as_ref()?.lifecycle.toolbar_cursor_position)());
            if let Some(cursor) = cursor {
                let origin = w.window().position();
                let dpi = w.window().scale_factor();
                w.set_auto_stop_hover(w.invoke_auto_scroll_contains(
                    (cursor.x - origin.x) as f32 / dpi,
                    (cursor.y - origin.y) as f32 / dpi,
                ));
            }
        }
        w.set_auto_waiting(l.auto_scroll.mode == Mode::Waiting);
        w.set_auto_running(l.auto_scroll.mode == Mode::Running);
        w.set_paused(l.phase == Phase::Paused);
        w.set_frozen(l.phase == Phase::Frozen);
        w.set_trim_pending(l.trim_pending);
        w.set_finishing(
            l.trim_pending
                || l.axis_pending.is_some()
                || state.quick_directory_pending
                || matches!(
                    l.phase,
                    Phase::Finishing
                        | Phase::FinishingRecognition
                        | Phase::ConfirmingClear { .. }
                        | Phase::Clearing
                )
                || matches!(
                    state.phase,
                    ScreenshotPhase::Output | ScreenshotPhase::Recognizing
                ),
        );
        // Keep the last confirmed dimensions visible until a fresh first frame arrives.
        if l.width != 0 {
            w.set_dimensions(format!("{} × {} px", l.width, l.height).into());
        } else if l.pending_capture.is_some() {
            w.set_dimensions(
                format!(
                    "{} × {} px",
                    l.source.right - l.source.left,
                    l.source.bottom - l.source.top
                )
                .into(),
            );
        }
        if matches!(
            state.phase,
            ScreenshotPhase::Output | ScreenshotPhase::Recognizing
        ) {
            // A visible, disabled control can pass its existing focus to the save preview.
            if state.output_kind != Some(ScreenshotOutput::Save) || state.save_preview_presented {
                let _ = w.hide();
            }
            for layer in &v.ranges {
                if let Some(range) = layer.window.get() {
                    let _ = range.hide();
                }
            }
            if let Some(preview) = v.preview.get() {
                let _ = preview.hide();
            }
        } else if l.phase == Phase::Frozen && !w.window().is_visible() {
            // A cancelled dialog or failed output retains the frozen result, not a capture worker.
            for layer in &v.ranges {
                if intersects(layer.screen, v.source)
                    && let Some(range) = layer.window.get()
                {
                    let _ = range.show();
                }
            }
            if let Some(preview) = v.preview.get() {
                let _ = preview.show();
            }
            let _ = w.show();
        }
    });
    super::delay::update_long_trim_menu();
    present_settled_trim_menu(&state);
}
pub(in crate::annotation) fn source_area() -> Option<Rect> {
    if history_editor::active() {
        return history_editor::area();
    }
    VIEW.with(|v| {
        let v = v.borrow();
        (v.operation != 0).then_some(v.area)
    })
}
pub(in crate::annotation) fn set_editor(window: &AnnotationCanvas) {
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        v.editor = Some(window.as_weak());
    });
}
pub(in crate::annotation) fn editor() -> Option<AnnotationCanvas> {
    VIEW.with(|v| v.borrow().editor.as_ref().and_then(|w| w.upgrade()))
}

/// Retire capture UI only after the replacement renderer has produced the feedback frame.
pub(in crate::annotation) fn editor_presented(session: u64) {
    if history_editor::active() {
        history_editor::presented();
        return;
    }
    if !FLOW.with(|f| {
        let f = f.borrow();
        f.state.session == session
            && f.state.phase == ScreenshotPhase::Editing
            && f.state
                .long
                .as_ref()
                .is_some_and(|l| l.phase == Phase::Editing)
    }) {
        return;
    }
    let pending = VIEW.with(|v| {
        let v = v.borrow();
        if v.session != session || v.control.get().is_none() {
            return None;
        }
        Some((v.editor.as_ref()?.upgrade()?, v.origin))
    });
    let Some((w, origin)) = pending else { return };
    if w.window().take_snapshot().is_err() {
        return;
    }
    REGISTRY.with(|s| {
        if let Some(r) = s.borrow().as_ref()
            && origin
                .zip(r.lifecycle.annotation_foreground.as_ref().map(|q| q()))
                .is_some_and(|(a, b)| a.is_some() && a == b)
        {
            (r.lifecycle.activate_user_requested_window)(w.window());
            w.invoke_focus_input();
        }
    });
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        if v.session == session {
            if let Some(start) = v.finish_started.take() {
                tracing::debug!(
                    session,
                    elapsed_ms = start.elapsed().as_secs_f64() * 1000.,
                    "Long image editor first feedback presented"
                );
            }
            v.control.clear();
            v.ranges.clear();
            v.preview.clear();
            v.frozen = None;
            v.drag = None;
            v.origin = None;
            v.retired_canvases.clear();
        }
    });
}
pub(in crate::annotation) fn editor_origin(
    origin: Option<Option<lexift_core::ports::magnifier::WindowToken>>,
) {
    VIEW.with(|v| v.borrow_mut().origin = origin);
}

pub(in crate::annotation) fn retain_canvases(old: Vec<CanvasLayer>) {
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        if v.retired_canvases.is_empty() {
            v.retired_canvases = old;
        }
    });
}
pub(in crate::annotation) fn editor_unavailable(session: u64, operation: u64) {
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        if v.session == session && v.operation == operation {
            v.finish_started = None;
        }
    });
    send(Event::EditorUnavailable { session, operation });
}

pub(in crate::annotation) fn frozen() -> bool {
    FLOW.with(|f| {
        f.borrow()
            .state
            .long
            .as_ref()
            .is_some_and(|l| l.phase == Phase::Frozen)
    })
}

pub(in crate::annotation) fn take_retired_canvases() -> Vec<CanvasLayer> {
    VIEW.with(|v| std::mem::take(&mut v.borrow_mut().retired_canvases))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{TestPlatform, lifecycle};
    use super::*;
    fn fixture() -> (Rc<RefCell<Vec<ScreenshotEvent>>>, Rect) {
        fixture_on(Box::new(TestPlatform))
    }
    fn fixture_on(
        platform: Box<dyn slint::platform::Platform>,
    ) -> (Rc<RefCell<Vec<ScreenshotEvent>>>, Rect) {
        slint::platform::set_platform(platform).unwrap();
        let screen = Rect {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 900,
        };
        let mut life = lifecycle();
        life.annotation_displays = Rc::new(move || vec![screen]);
        life.popup_work_area = Rc::new(move |_| Some(screen));
        crate::annotation::init(|_| PassiveWindowPreparation::Ready, life);
        let events = Rc::new(RefCell::new(vec![]));
        let copied = events.clone();
        crate::annotation::set_handler(Rc::new(move |event| {
            if let lexift_core::AppEvent::Screenshot(e) = event {
                copied.borrow_mut().push(e);
            }
        }));
        let bounds = Rect {
            left: 100,
            top: 100,
            right: 300,
            bottom: 500,
        };
        FLOW.with(|f| {
            f.borrow_mut().state = lexift_core::domain::screenshot::ScreenshotState {
                session: 81,
                phase: ScreenshotPhase::Editing,
                bounds: Some(bounds),
                layout: vec![screen],
                ..Default::default()
            }
        });
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.generation = 9;
            r.document.mode = InteractionMode::Mouse;
            r.toolbar_state.main.open(AnnotationToolbar::new().unwrap());
            let w = AnnotationCanvas::new().unwrap();
            w.window().set_size(slint::PhysicalSize::new(1200, 900));
            r.canvas_state.canvases.push(CanvasLayer::new(w, screen));
            let frames = Arc::new(vec![CapturedRegion {
                bounds: screen,
                pixels: [120, 130, 140, 255].repeat(1200 * 900),
            }]);
            r.screenshot = Some(Editing {
                pin: None,
                id: 81,
                frames: frames.clone(),
                capture: Arc::new(ScreenCaptureFrame {
                    revision: 1,
                    serial: 1,
                    regions: frames.as_ref().clone(),
                }),
                region: RegionEditor::new(bounds),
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
        });
        (events, bounds)
    }
    fn pump() {
        for _ in 0..30 {
            slint::platform::update_timers_and_animations();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[test]
    fn control_hints_and_notifications_have_delay_deduplication_and_retired_ownership() {
        use slint::platform::{
            Platform, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        };
        use std::cell::Cell;
        struct Clock(Rc<Cell<Duration>>);
        impl Platform for Clock {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
            fn duration_since_start(&self) -> Duration {
                self.0.get()
            }
        }
        let clock = Rc::new(Cell::new(Duration::ZERO));
        let (_, bounds) = fixture_on(Box::new(Clock(clock.clone())));
        let advance = |ms| {
            clock.set(Duration::from_millis(ms));
            slint::platform::update_timers_and_animations();
        };
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.lifecycle.configure_hint_window = Rc::new(|_| true);
            r.lifecycle.attach_tool_window = Rc::new(|_, _| true);
            r.lifecycle.complete_toolbar_show = Rc::new(|_, _| true);
        });
        FLOW.with(|f| {
            f.borrow_mut().state.long = Some(lexift_core::domain::long_capture::workflow::State {
                operation: 3,
                source: bounds,
                phase: Phase::Capturing,
                sequence: 1,
                width: 200,
                height: 400,
                feedback: Feedback::Unchanged,
                target: None,
                auto_scroll: Default::default(),
                trim_pending: false,
                axis: lexift_core::domain::long_capture::Axis::Vertical,
                axis_locked: false,
                auto_trim: false,
                shortcuts: true,
                entry_mode: Default::default(),
                pending_capture: None,
                moved_source: None,
                axis_pending: None,
                axis_request: 0,
            })
        });
        REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            let r = r.as_mut().unwrap();
            r.lifecycle.configure_capture_feedback = Rc::new(|_| true);
            r.lifecycle.annotation_frame_presenter = Rc::new(|_, pixels, width, height| {
                assert_eq!(pixels.len(), width as usize * height as usize * 4);
                assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|c| *c <= p[3]))
            });
        });
        let control = LongCaptureControl::new().unwrap();
        control.show().unwrap();
        let rev = VIEW.with(|v| {
            let mut v = v.borrow_mut();
            v.session = 81;
            v.operation = 3;
            v.area = Rect {
                left: 0,
                top: 0,
                right: 1200,
                bottom: 900,
            };
            v.control.open(control.clone_strong())
        });
        hints::bind_long_control(
            &control,
            9,
            hints::Owner::LongControl {
                session: 81,
                operation: 3,
                revision: rev,
            },
        );
        let hint_visible = || {
            REGISTRY.with(|r| {
                r.borrow()
                    .as_ref()
                    .unwrap()
                    .hints
                    .window
                    .get()
                    .is_some_and(|w| w.window().is_visible())
            })
        };
        control.global::<crate::AnnotationHints>().invoke_requested(
            "Copy image".into(),
            160.,
            4.,
            32.,
            32.,
        );
        advance(0);
        advance(999);
        assert!(!hint_visible());
        advance(1000);
        assert!(hint_visible());
        control
            .global::<crate::AnnotationHints>()
            .invoke_cancelled(160., 4.);
        advance(1001);
        assert!(!hint_visible());
        sync();
        advance(1002);
        assert!(FLOW.with(|f| f.borrow().toast.get().is_none()));
        FLOW.with(|f| f.borrow_mut().state.long.as_mut().unwrap().phase = Phase::Paused);
        sync();
        advance(1010);
        advance(1030);
        advance(1050);
        let toast_visible = || {
            FLOW.with(|f| {
                f.borrow()
                    .toast
                    .get()
                    .is_some_and(|w| w.window().is_visible())
            })
        };
        assert!(toast_visible());
        let revision = FLOW.with(|f| f.borrow().toast.revision());
        for _ in 0..20 {
            sync();
        }
        advance(1060);
        assert_eq!(FLOW.with(|f| f.borrow().toast.revision()), revision);
        advance(4051);
        assert!(!toast_visible());
        sync();
        advance(4060);
        assert!(!toast_visible());
        FLOW.with(|f| f.borrow_mut().state.long.as_mut().unwrap().phase = Phase::Capturing);
        sync();
        FLOW.with(|f| f.borrow_mut().state.long.as_mut().unwrap().phase = Phase::Paused);
        sync();
        // A resume received before a deferred pause notification invalidates it.
        FLOW.with(|f| f.borrow_mut().state.long.as_mut().unwrap().phase = Phase::Capturing);
        sync();
        advance(4070);
        assert!(!toast_visible());
        FLOW.with(|f| f.borrow_mut().state.long.as_mut().unwrap().feedback = Feedback::Uncertain);
        sync();
        advance(4080);
        advance(4100);
        advance(4120);
        assert!(toast_visible());
        FLOW.with(|f| f.borrow_mut().state.phase = ScreenshotPhase::Output);
        sync();
        assert!(!toast_visible());
        // Delayed input from a retained, replaced control must never resurrect its hint.
        FLOW.with(|f| f.borrow_mut().state.phase = ScreenshotPhase::Editing);
        VIEW.with(|v| {
            v.borrow_mut()
                .control
                .open(LongCaptureControl::new().unwrap());
        });
        control.global::<crate::AnnotationHints>().invoke_requested(
            "retired".into(),
            160.,
            4.,
            32.,
            32.,
        );
        advance(4200);
        advance(5300);
        assert!(!hint_visible());
        let revision = VIEW.with(|v| {
            let mut v = v.borrow_mut();
            v.drag = Some(toolbar::Drag::new(
                slint::PhysicalPosition::new(0, 0),
                0.,
                0.,
                1.,
            ));
            v.control.revision()
        });
        let queried = Rc::new(Cell::new(false));
        let observed = queried.clone();
        REGISTRY.with(|r| {
            r.borrow_mut()
                .as_mut()
                .unwrap()
                .lifecycle
                .toolbar_cursor_position = Rc::new(move || {
                // Native geometry bridges may reenter input and hint ownership resolution.
                assert!(current(81, 3, revision));
                assert!(REGISTRY.with(|r| r.try_borrow_mut().is_ok()));
                assert!(VIEW.with(|v| v.try_borrow_mut().is_ok()));
                observed.set(true);
                Some(Point { x: 40, y: 80 })
            });
        });
        assert!(move_control(PopupPointerInput::Moved { x: 40., y: 80. }));
        assert!(queried.get());
        move_control(PopupPointerInput::LeftReleased { x: 40., y: 80. });
        assert!(VIEW.with(|v| v.borrow().drag.is_none()));
        clear();
        assert!(FLOW.with(|f| f.borrow().toast.get().is_none()));
    }
    #[test]
    fn live_range_preview_and_direct_output_share_revision_and_retire_callbacks() {
        let (events, bounds) = fixture();
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.lifecycle.configure_hint_window = Rc::new(|_| true);
            r.lifecycle.configure_capture_feedback = Rc::new(|_| true);
            r.lifecycle.annotation_click_through = Rc::new(|_, _| true);
            r.lifecycle.annotation_window_token =
                Rc::new(|_| Some(lexift_core::ports::magnifier::WindowToken(91)));
        });
        FLOW.with(|f| {
            f.borrow_mut().state.long = Some(lexift_core::domain::long_capture::workflow::State {
                operation: 3,
                source: bounds,
                phase: Phase::Preparing,
                sequence: 0,
                width: 0,
                height: 0,
                feedback: Feedback::Unchanged,
                target: None,
                auto_scroll: Default::default(),
                trim_pending: false,
                axis: lexift_core::domain::long_capture::Axis::Vertical,
                axis_locked: false,
                auto_trim: false,
                shortcuts: true,
                entry_mode: Default::default(),
                pending_capture: None,
                moved_source: None,
                axis_pending: None,
                axis_request: 0,
            })
        });
        execute(Command::Prepare {
            session: 81,
            operation: 3,
            bounds,
        });
        pump();
        assert!(events.borrow().iter().any(|e|matches!(e,ScreenshotEvent::Long(Event::Ready{preview_size,..}) if preview_size.0>0&&preview_size.1>0)));
        VIEW.with(|v| {
            let v = v.borrow();
            assert!(v.ranges[0].window.get().unwrap().window().is_visible());
            assert!(!v.preview.get().unwrap().window().is_visible());
            assert!(v.control.get().unwrap().get_content_height() < 100.);
        });
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            let l = f.state.long.as_mut().unwrap();
            l.phase = Phase::Capturing;
            l.sequence = 1;
            l.width = 200;
            l.height = 800;
        });
        let image = Arc::new(CapturedRegion {
            bounds: Rect {
                left: 0,
                top: 0,
                right: 200,
                bottom: 800,
            },
            pixels: vec![255; 200 * 800 * 4],
        });
        let preview = Preview {
            image: Arc::new(CapturedRegion {
                bounds: Rect {
                    left: 0,
                    top: 0,
                    right: 100,
                    bottom: 100,
                },
                pixels: vec![255; 100 * 100 * 4],
            }),
            extent: image.bounds,
            visible: Rect {
                top: 600,
                ..image.bounds
            },
            body: None,
            current: Rect {
                top: 700,
                ..image.bounds
            },
        };
        execute(Command::Present {
            session: 81,
            operation: 3,
            sequence: 1,
            axis: Default::default(),
            first: true,
            preview: preview.clone(),
        });
        let old = VIEW.with(|v| {
            let v = v.borrow();
            assert!(v.preview.get().unwrap().window().is_visible());
            assert_eq!(v.preview.get().unwrap().get_current_top(), 0.5);
            v.control.get().unwrap().clone_strong()
        });
        execute(Command::Present {
            session: 81,
            operation: 3,
            sequence: 0,
            axis: Default::default(),
            first: true,
            preview,
        });
        VIEW.with(|v| assert_eq!(v.borrow().presented, 1));
        old.invoke_output(1);
        pump();
        assert!(events.borrow().iter().any(|e| matches!(
            e,
            ScreenshotEvent::Long(Event::Finish {
                target: Some(ScreenshotOutput::Save),
                ..
            })
        )));
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.state.long.as_mut().unwrap().phase = Phase::Frozen;
            f.state.bounds = Some(image.bounds);
        });
        execute(Command::Edit {
            session: 81,
            operation: 3,
            image,
            target: Some(ScreenshotOutput::Copy),
        });
        pump();
        assert!(events.borrow().iter().any(|e|matches!(e,ScreenshotEvent::Output{kind:ScreenshotOutput::Copy,request,..} if request.snapshot.monitor.bottom==800&&request.snapshot.scale==1.)));
        let count = events.borrow().len();
        clear();
        old.invoke_output(2);
        pump();
        assert_eq!(events.borrow().len(), count);
        crate::annotation::shutdown();
    }
    #[test]
    fn presented_long_image_revision_rejects_late_preview_failure() {
        let (events, bounds) = fixture();
        FLOW.with(|f| {
            f.borrow_mut().state.long = Some(lexift_core::domain::long_capture::workflow::State {
                operation: 3,
                source: bounds,
                phase: Phase::Editing,
                sequence: 3,
                width: 200,
                height: 800,
                feedback: Feedback::Accepted,
                target: None,
                auto_scroll: Default::default(),
                trim_pending: false,
                axis: lexift_core::domain::long_capture::Axis::Vertical,
                axis_locked: false,
                auto_trim: false,
                shortcuts: true,
                entry_mode: Default::default(),
                pending_capture: None,
                moved_source: None,
                axis_pending: None,
                axis_request: 0,
            })
        });
        let w = AnnotationCanvas::new().unwrap();
        set_editor(&w);
        let (generation, revision) = REGISTRY.with(|s| {
            let s = s.borrow();
            let r = s.as_ref().unwrap();
            (r.generation, r.canvas_state.canvases[0].revision())
        });
        super::super::super::frozen_editor::present(
            generation,
            81,
            11,
            Some(vec![
                tiny_skia::Pixmap::new(1, 1).unwrap(),
                tiny_skia::Pixmap::new(1, 1).unwrap(),
            ]),
            vec![(revision, None)],
        );
        REGISTRY.with(|s| {
            assert_eq!(
                s.borrow()
                    .as_ref()
                    .unwrap()
                    .screenshot
                    .as_ref()
                    .unwrap()
                    .presented,
                11
            )
        });
        super::super::super::frozen_editor::present(
            generation,
            81,
            10,
            None,
            vec![(revision, None)],
        );
        assert!(
            !events
                .borrow()
                .iter()
                .any(|e| matches!(e, ScreenshotEvent::Failed { .. }))
        );
        clear();
        crate::annotation::shutdown();
    }

    #[test]
    fn resized_oriented_text_input_clips_in_screen_space_instead_of_source_partitions() {
        fixture();
        let full = Rect {
            left: -500,
            top: -300,
            right: 100,
            bottom: 500,
        };
        FLOW.with(|f| {
            f.borrow_mut().state.long = Some(lexift_core::domain::long_capture::workflow::State {
                operation: 3,
                source: full,
                phase: Phase::Editing,
                sequence: 3,
                width: 600,
                height: 800,
                feedback: Feedback::Accepted,
                target: None,
                auto_scroll: Default::default(),
                trim_pending: false,
                axis: lexift_core::domain::long_capture::Axis::Vertical,
                axis_locked: false,
                auto_trim: false,
                shortcuts: true,
                entry_mode: Default::default(),
                pending_capture: None,
                moved_source: None,
                axis_pending: None,
                axis_request: 0,
            })
        });
        let w = AnnotationCanvas::new().unwrap();
        w.set_image_view(true);
        w.set_source_left(full.left as f32);
        w.set_source_top(full.top as f32);
        w.set_frame(slint::Image::from_rgba8_premultiplied(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(600, 800),
        ));
        w.window().set_size(slint::LogicalSize::new(900., 700.));
        w.show().unwrap();
        set_editor(&w);
        super::super::super::image_navigation::bind(&w);
        for direction in lexift_core::domain::image_transform::Orientation::ALL {
            for ratio in [(1, 2), (2, 1)] {
                let scale =
                    lexift_core::domain::image_resize::ImageScale::new(ratio.0, ratio.1).unwrap();
                super::super::super::image_navigation::orient(&w, full, direction);
                super::super::super::image_navigation::content(&w, full, true, scale);
                let input = AnnotationTextInput::new().unwrap();
                let mut text =
                    parameters::text(&AnnotationValues::default(), "Arial".into(), "ABC".into());
                text.font_size = 12.;
                let at = (-200., 100.);
                let bounds = crate::annotation_text::text_bounds(at, &text, 1.);
                super::super::super::editor::place(&input, bounds, 1., &text, &[full]);
                assert!(
                    input.window().size().width > 1 && input.window().size().height > 1,
                    "{direction:?} {ratio:?}"
                );
                let zoom = super::super::long_editor::view_zoom().unwrap();
                assert!(
                    (input.get_text_size() * input.window().scale_factor() - 12. * zoom).abs()
                        < 0.001
                );
            }
        }
        clear();
        crate::annotation::shutdown();
    }
    #[test]
    fn retired_desktop_toolbar_owner_cannot_index_replacement_image_canvas() {
        fixture();
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.toolbar_state.toolbar_owner = Some((1, 999, 999));
            // No physical toolbar hit: this must exercise the stale cached-owner fallback.
            r.canvas_state.canvases = vec![CanvasLayer::new(
                AnnotationCanvas::new().unwrap(),
                Rect {
                    left: 4000,
                    top: 4000,
                    right: 4600,
                    bottom: 6000,
                },
            )];
            assert_eq!(r.canvas_state.canvases.len(), 1);
            assert!(sync_toolbar_owner(r));
            assert_eq!(r.toolbar_state.toolbar_owner.unwrap().0, 0);
        });
        clear();
        crate::annotation::shutdown();
    }
    #[test]
    fn confirmation_does_not_clear_until_first_frame_and_old_callbacks_retire() {
        let (events, bounds) = fixture();
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.document
                .session
                .add(super::super::tests::object(Bounds::from_corners(
                    (120., 120.),
                    (160., 160.),
                )));
        });
        request();
        pump();
        assert!(busy());
        let (w, revision) = VIEW.with(|v| {
            let v = v.borrow();
            (
                v.confirmation.get().unwrap().clone_strong(),
                v.confirmation.revision(),
            )
        });
        assert!(w.get_confirmation());
        assert!(
            events
                .borrow()
                .iter()
                .all(|e| !matches!(e, ScreenshotEvent::Long(_)))
        );
        w.invoke_cancel();
        pump();
        assert!(!busy());
        REGISTRY.with(|s| assert!(s.borrow().as_ref().unwrap().document.session.has_content()));
        w.invoke_confirm();
        pump();
        assert!(
            events
                .borrow()
                .iter()
                .all(|e| !matches!(e, ScreenshotEvent::Long(_))),
            "retired confirmation cannot start a new capture"
        );
        assert!(!current(81, 0, revision));
        // A new confirmed start still leaves the original document until a successful fresh frame.
        request();
        pump();
        VIEW.with(|v| v.borrow().confirmation.get().unwrap().invoke_confirm());
        pump();
        assert!(
            matches!(events.borrow().last(),Some(ScreenshotEvent::Long(Event::Start{session:81,bounds:b})) if *b==bounds)
        );
        clear();
        crate::annotation::shutdown();
    }
    #[test]
    fn stale_progress_and_restore_cannot_replace_new_session_or_document() {
        let (_events, bounds) = fixture();
        let state = lexift_core::domain::long_capture::workflow::State {
            operation: 3,
            source: bounds,
            phase: Phase::Capturing,
            sequence: 3,
            width: 200,
            height: 800,
            feedback: Feedback::Accepted,
            target: None,
            auto_scroll: Default::default(),
            trim_pending: false,
            axis: lexift_core::domain::long_capture::Axis::Vertical,
            axis_locked: false,
            auto_trim: false,
            shortcuts: true,
            entry_mode: Default::default(),
            pending_capture: None,
            moved_source: None,
            axis_pending: None,
            axis_request: 0,
        };
        FLOW.with(|f| f.borrow_mut().state.long = Some(state));
        VIEW.with(|v| {
            let mut v = v.borrow_mut();
            v.session = 81;
            v.operation = 3;
            v.presented = 3;
            v.committed = true;
        });
        let thumbnail = Arc::new(CapturedRegion {
            bounds: Rect {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            },
            pixels: vec![255; 4],
        });
        execute(Command::Present {
            session: 81,
            operation: 3,
            sequence: 2,
            axis: Default::default(),
            first: true,
            preview: Preview {
                image: thumbnail.clone(),
                extent: thumbnail.bounds,
                visible: thumbnail.bounds,
                body: None,
                current: thumbnail.bounds,
            },
        });
        VIEW.with(|v| assert_eq!(v.borrow().presented, 3));
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.state.long.as_mut().unwrap().phase = Phase::Editing;
        });
        execute(Command::Present {
            session: 81,
            operation: 3,
            sequence: 4,
            axis: Default::default(),
            first: true,
            preview: Preview {
                image: thumbnail.clone(),
                extent: thumbnail.bounds,
                visible: thumbnail.bounds,
                body: None,
                current: thumbnail.bounds,
            },
        });
        VIEW.with(|v| assert_eq!(v.borrow().presented, 3));
        execute(Command::Restore {
            session: 81,
            operation: 3,
        });
        assert!(
            image_editing(),
            "old restore cannot clear the result editor"
        );
        let (generation, old_canvas) = REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            let old = r.canvas_state.canvases[0].revision();
            let w = AnnotationCanvas::new().unwrap();
            r.canvas_state.canvases = vec![CanvasLayer::new(w, bounds)];
            (r.generation, old)
        });
        super::super::super::frozen_editor::present(
            generation,
            81,
            100,
            None,
            vec![(old_canvas, None)],
        );
        check_display_layout();
        REGISTRY.with(|s| {
            assert!(
                s.borrow().as_ref().unwrap().screenshot.is_some(),
                "image-space bounds are not a changed monitor layout"
            )
        });
        assert!(
            !_events
                .borrow()
                .iter()
                .any(|e| matches!(e, ScreenshotEvent::Failed { .. })),
            "failed old canvas previews cannot close the replacement editor"
        );
        clear();
        crate::annotation::shutdown();
    }
    #[test]
    fn crop_editor_native_routing_history_cancel_and_output_snapshot() {
        let (events, _) = fixture();
        let full = Rect {
            left: 0,
            top: 0,
            right: 600,
            bottom: 2000,
        };
        FLOW.with(|f| {
            let mut f = f.borrow_mut();
            f.state.bounds = Some(full);
            f.state.long = Some(lexift_core::domain::long_capture::workflow::State {
                operation: 3,
                source: full,
                phase: Phase::Editing,
                sequence: 1,
                width: 600,
                height: 2000,
                feedback: Feedback::Accepted,
                target: None,
                auto_scroll: Default::default(),
                trim_pending: false,
                axis: lexift_core::domain::long_capture::Axis::Vertical,
                axis_locked: false,
                auto_trim: false,
                shortcuts: true,
                entry_mode: Default::default(),
                pending_capture: None,
                moved_source: None,
                axis_pending: None,
                axis_request: 0,
            });
        });
        let w = AnnotationCanvas::new().unwrap();
        w.set_image_view(true);
        w.window().set_size(slint::PhysicalSize::new(960, 760));
        w.set_frame(slint::Image::from_rgba8_premultiplied(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(600, 2000),
        ));
        set_editor(&w);
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.screenshot.as_mut().unwrap().region = RegionEditor::new(full);
            r.canvas_state.canvases = vec![CanvasLayer::new(w.clone_strong(), full)];
        });
        image_navigation::bind(&w);
        image_crop::begin();
        assert!(w.get_image_cropping());
        let before = REGISTRY.with(|s| s.borrow().as_ref().unwrap().document.session.can_undo());
        let p = image_navigation::map(&w, [100., 200.], false).unwrap();
        let q = image_navigation::map(&w, [500., 1800.], false).unwrap();
        let header = w.get_image_header_height();
        image_navigation::native(
            &w,
            PopupPointerInput::LeftPressed {
                x: p[0],
                y: p[1] + header,
            },
        );
        image_navigation::native(
            &w,
            PopupPointerInput::Moved {
                x: q[0],
                y: q[1] + header,
            },
        );
        image_navigation::scroll(&w, [200., 200.], 0., 60., false);
        image_navigation::native(
            &w,
            PopupPointerInput::LeftReleased {
                x: q[0],
                y: q[1] + header,
            },
        );
        assert!(
            (w.get_crop_left() - 100.).abs() <= 1. && (w.get_crop_bottom() - 1800.).abs() <= 1.
        );
        super::output(ScreenshotOutput::Copy);
        assert!(events.borrow().is_empty());
        image_crop::finish(true);
        assert!(!w.get_image_cropping());
        let saved = REGISTRY.with(|s| {
            s.borrow()
                .as_ref()
                .unwrap()
                .document
                .session
                .image_crop
                .unwrap()
        });
        assert_eq!(w.get_content_left(), saved.left as f32);
        super::super::undo();
        assert_eq!(w.get_content_left(), 0.);
        super::super::redo();
        assert_eq!(w.get_content_left(), saved.left as f32);
        image_crop::begin();
        assert_eq!(w.get_content_left(), 0.);
        let p = image_navigation::map(&w, [300., 1000.], false).unwrap();
        image_navigation::pointer(&w, 0, p);
        image_navigation::pointer(&w, 1, [p[0] + 30., p[1] + 20.]);
        image_navigation::lost_focus();
        assert_eq!(w.get_crop_left(), saved.left as f32);
        super::super::escape_from(super::super::current_focus_origin());
        assert!(!w.get_image_cropping());
        assert!(!before);
        super::output(ScreenshotOutput::Copy);
        assert!(events.borrow().iter().any(|e|matches!(e,ScreenshotEvent::Output{request,..} if request.snapshot.monitor==saved && request.snapshot.monitors==vec![(full,1.)])));
        image_crop::begin();
        clear();
        assert!(!image_crop::active());
        crate::annotation::shutdown();
    }
    #[test]
    fn entry_focus_uses_the_owned_request_once_and_leaves_external_focus_alone() {
        use lexift_core::ports::magnifier::WindowToken;
        use std::cell::Cell;

        thread_local! {
            static FRONT: Cell<Option<WindowToken>> = const { Cell::new(None) };
            static ACTIVATIONS: Cell<u8> = const { Cell::new(0) };
        }
        let (_events, bounds) = fixture();
        let source = REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            let r = r.as_mut().unwrap();
            r.lifecycle.annotation_window_token =
                Rc::new(|w| Some(WindowToken(w as *const slint::Window as isize)));
            r.lifecycle.annotation_foreground = Some(Rc::new(|| FRONT.get()));
            r.lifecycle.activate_user_requested_window = |_| {
                assert!(REGISTRY.with(|r| r.try_borrow_mut().is_ok()));
                assert!(VIEW.with(|v| v.try_borrow_mut().is_ok()));
                ACTIVATIONS.set(ACTIVATIONS.get() + 1);
                true
            };
            (r.lifecycle.annotation_window_token)(r.canvas_state.canvases[0].window.window())
                .unwrap()
        });
        FRONT.set(Some(WindowToken(-1)));
        request_start(81, bounds);
        assert!(VIEW.with(|v| v.borrow().entry_focus.is_none()));

        FRONT.set(Some(source));
        request_start(81, bounds);
        assert_eq!(VIEW.with(|v| v.borrow().entry_focus), Some(source));
        FLOW.with(|f| {
            f.borrow_mut().state.long = Some(lexift_core::domain::long_capture::workflow::State {
                operation: 3,
                source: bounds,
                phase: Phase::Preparing,
                sequence: 0,
                width: 0,
                height: 0,
                feedback: Feedback::Accepted,
                target: None,
                auto_scroll: Default::default(),
                trim_pending: false,
                axis: Default::default(),
                axis_locked: false,
                auto_trim: false,
                shortcuts: true,
                entry_mode: Default::default(),
                pending_capture: None,
                moved_source: None,
                axis_pending: None,
                axis_request: 0,
            });
        });
        let revision = VIEW.with(|v| {
            let mut v = v.borrow_mut();
            v.operation = 3;
            v.control.open(LongCaptureControl::new().unwrap())
        });
        transfer_entry_focus(81, 3, revision.wrapping_add(1));
        assert_eq!(ACTIVATIONS.get(), 0);
        transfer_entry_focus(81, 3, revision);
        transfer_entry_focus(81, 3, revision);
        assert_eq!(ACTIVATIONS.get(), 1);

        VIEW.with(|v| v.borrow_mut().entry_focus = Some(source));
        FRONT.set(Some(WindowToken(-1)));
        transfer_entry_focus(81, 3, revision);
        FRONT.set(Some(source));
        transfer_entry_focus(81, 3, revision);
        assert_eq!(ACTIVATIONS.get(), 1);
        clear();
        crate::annotation::shutdown();
    }

    #[test]
    fn auto_scroll_key_switches_once_and_respects_toolbar_availability() {
        use slint::platform::{Key, WindowEvent};
        use std::cell::Cell;

        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let control = LongCaptureControl::new().unwrap();
        let desired = Rc::new(Cell::new(None));
        let pressed = desired.clone();
        control.on_auto_scroll_pressed(move |active| pressed.set(Some(active)));
        let requests = Rc::new(RefCell::new(Vec::new()));
        let received = requests.clone();
        control.on_auto_scroll(move || received.borrow_mut().push(desired.take().unwrap()));
        control.show().unwrap();
        control.invoke_focus_input();
        let window = control.window();
        let press = |text: slint::SharedString| {
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
        };

        press("a".into());
        control.set_ready(true);
        press("a".into());
        control.set_auto_waiting(true);
        window.dispatch_event(WindowEvent::KeyPressRepeated { text: "a".into() });
        press("a".into());
        control.set_auto_waiting(false);
        control.set_auto_running(true);
        press("A".into());
        window.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        press("a".into());
        window.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        control.set_paused(true);
        press("a".into());
        control.set_paused(false);
        control.set_frozen(true);
        press("a".into());
        control.set_frozen(false);
        control.set_finishing(true);
        press("a".into());

        control.set_finishing(false);
        control.set_ready(false);
        control.set_auto_running(false);
        control.set_stopped(true);
        press("a".into());
        control.set_stopped(false);
        control.set_auto_waiting(true);
        press("a".into());

        assert_eq!(*requests.borrow(), [true, false, false, true, false]);
    }

    #[test]
    fn long_capture_output_shortcuts_respect_control_readiness() {
        use slint::platform::{Key, PointerEventButton, WindowEvent};

        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let control = LongCaptureControl::new().unwrap();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let output = calls.clone();
        control.on_output(move |kind| output.borrow_mut().push(kind));
        let edit = calls.clone();
        control.on_finish(move || edit.borrow_mut().push(4));
        let toggle = calls.clone();
        control.on_toggle_capture(move || toggle.borrow_mut().push(5));
        let recognize = calls.clone();
        control.on_recognize(move || recognize.borrow_mut().push(6));
        let cancel = calls.clone();
        control.on_cancel(move || cancel.borrow_mut().push(7));
        let trim = calls.clone();
        control.on_trim(move |side| trim.borrow_mut().push(8 + side));
        let auto_scroll = calls.clone();
        control.on_auto_scroll(move || auto_scroll.borrow_mut().push(10));
        control.show().unwrap();
        let window = control.window();
        let status = slint::LogicalPosition::new(36., 18.);
        window.dispatch_event(WindowEvent::PointerPressed {
            position: status,
            button: PointerEventButton::Left,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: status,
            button: PointerEventButton::Left,
        });
        let key = |text: slint::SharedString, down| {
            window.dispatch_event(if down {
                WindowEvent::KeyPressed { text }
            } else {
                WindowEvent::KeyReleased { text }
            });
        };
        let press = |text: &str| {
            key(text.into(), true);
            key(text.into(), false);
        };

        key(Key::Control.into(), true);
        press("c");
        key(Key::Control.into(), false);
        key(Key::Shift.into(), true);
        press("C");
        key(Key::Shift.into(), false);
        key(Key::Control.into(), true);
        control.set_ready(true);
        press("c");
        press("s");
        press("t");
        key(Key::Shift.into(), true);
        press("S");
        press("T");
        key(Key::Shift.into(), false);
        key(Key::Control.into(), false);
        press("e");
        press("c");
        key(Key::Shift.into(), true);
        key("C".into(), true);
        window.dispatch_event(WindowEvent::KeyPressRepeated { text: "C".into() });
        key("C".into(), false);
        key(Key::Shift.into(), false);
        key("l".into(), true);
        window.dispatch_event(WindowEvent::KeyPressRepeated { text: "l".into() });
        key("l".into(), false);

        control.set_finishing(true);
        key(Key::Control.into(), true);
        press("t");
        key(Key::Control.into(), false);
        press("e");
        press("l");
        key(Key::Shift.into(), true);
        press("C");
        key(Key::Shift.into(), false);
        control.set_finishing(false);
        control.set_ready(false);
        control.set_stopped(true);
        press("l");
        assert_eq!(*calls.borrow(), [0, 1, 2, 3, 4, 6, 5, 5]);
        calls.borrow_mut().clear();
        control.set_ready(true);
        control.set_stopped(false);
        control.set_shortcuts_enabled(false);
        for text in ["a", "e", "j", "k", "l"] {
            press(text);
        }
        key(Key::Escape.into(), true);
        key(Key::Escape.into(), false);
        key(Key::Shift.into(), true);
        press("C");
        key(Key::Shift.into(), false);
        key(Key::Control.into(), true);
        for text in ["c", "s", "t", "w"] {
            press(text);
        }
        key(Key::Shift.into(), true);
        press("S");
        key(Key::Shift.into(), false);
        key(Key::Control.into(), false);
        assert!(calls.borrow().is_empty());

        // The ordinary toolbar actions remain available while shortcut handling is off.
        let cancel_button = slint::LogicalPosition::new(control.get_content_width() - 20., 20.);
        for event in [
            WindowEvent::PointerPressed {
                position: cancel_button,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position: cancel_button,
                button: PointerEventButton::Left,
            },
        ] {
            window.dispatch_event(event);
        }
        assert_eq!(*calls.borrow(), [7]);
        control.set_shortcuts_enabled(true);
        control.invoke_focus_input();
        press("j");
        assert_eq!(*calls.borrow(), [7, 8]);
    }

    #[test]
    fn controls_render_every_language_theme_and_dpi() {
        use slint::platform::{
            Platform, PointerEventButton, WindowAdapter, WindowEvent,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        };
        struct Backend(Rc<RefCell<Vec<Rc<MinimalSoftwareWindow>>>>);
        impl Platform for Backend {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
                self.0.borrow_mut().push(w.clone());
                Ok(w)
            }
        }
        let windows = Rc::new(RefCell::new(vec![]));
        slint::platform::set_platform(Box::new(Backend(windows.clone()))).unwrap();
        let w = LongCaptureControl::new().unwrap();
        let adapter = windows.borrow()[0].clone();
        let confirmation = LongCaptureConfirmation::new().unwrap();
        let confirm_adapter = windows.borrow()[1].clone();
        let editor = AnnotationCanvas::new().unwrap();
        let editor_adapter = windows.borrow()[2].clone();
        let clear_confirmation = LongCaptureConfirmation::new().unwrap();
        let clear_adapter = windows.borrow()[3].clone();
        editor.set_image_view(true);
        let mut image = vec![255u8; 600 * 2000 * 4];
        for y in 0..2000 {
            if y % 100 < 2 {
                for x in 0..600 {
                    let i = (y * 600 + x) * 4;
                    image[i..i + 3].copy_from_slice(&[80, 100, 140]);
                }
            }
        }
        editor.set_frame(slint::Image::from_rgba8_premultiplied(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&image, 600, 2000),
        ));
        let dragged = Rc::new(std::cell::Cell::new(0));
        let observed = dragged.clone();
        editor.on_header_drag_requested(move || observed.set(observed.get() + 1));
        let draw = |adapter: &Rc<MinimalSoftwareWindow>, name: String, width: u32, height: u32| {
            adapter.set_size(slint::PhysicalSize::new(width, height));
            let mut pixels = vec![slint::Rgb8Pixel::default(); (width * height) as usize];
            adapter.request_redraw();
            adapter.draw_if_needed(|r| {
                r.render(&mut pixels, width as usize);
            });
            assert!(pixels.windows(2).any(|p| p[0] != p[1]));
            if let Ok(directory) = std::env::var("LEXIFT_LONG_RENDER_DIR") {
                crate::i18n::write_test_bitmap(
                    &directory,
                    &name,
                    width,
                    height,
                    pixels.iter().map(|p| [p.r, p.g, p.b, 255]),
                );
            }
            pixels
        };
        w.set_ready(true);
        w.set_dimensions("600 × 2400 px".into());
        for language in lexift_core::domain::ui_language::UiLanguage::ALL {
            crate::i18n::select(language);
            clear_confirmation
                .set_message(crate::i18n::tr("Clear the current long screenshot?").into());
            clear_confirmation.set_confirm_label(crate::i18n::tr("Clear long screenshot").into());
            clear_confirmation.set_checkbox_label(crate::i18n::tr("Do not ask again").into());
            for dark in [false, true] {
                w.global::<crate::Colors>().set_preference(i32::from(dark));
                confirmation
                    .global::<crate::Colors>()
                    .set_preference(i32::from(dark));
                clear_confirmation
                    .global::<crate::Colors>()
                    .set_preference(i32::from(dark));
                editor
                    .global::<crate::Colors>()
                    .set_preference(i32::from(dark));
                for scale in [1., 1.25] {
                    for adapter in [&adapter, &confirm_adapter, &clear_adapter, &editor_adapter] {
                        adapter
                            .window()
                            .dispatch_event(WindowEvent::ScaleFactorChanged {
                                scale_factor: scale,
                            });
                    }
                    draw(
                        &adapter,
                        format!("control-{}-{dark}-{scale}", language.code()),
                        (w.get_content_width() * scale) as u32,
                        (w.get_content_height() * scale) as u32,
                    );
                    let fixed_width = w.get_content_width();
                    assert_eq!(w.get_content_height(), 40.);
                    w.set_stopped(true);
                    w.set_ready(false);
                    let stopped_width = w.get_content_width();
                    assert!(stopped_width > fixed_width);
                    draw(
                        &adapter,
                        format!("stopped-move-{}-{dark}-{scale}", language.code()),
                        (stopped_width * scale) as u32,
                        (40. * scale) as u32,
                    );
                    w.set_stopped(false);
                    for (name, dimensions, paused, finishing, ready) in [
                        ("maximum", "32000000 × 1 px", false, false, true),
                        ("paused", "32768 × 32768 px", true, false, true),
                        ("busy", "600 × 2400 px", false, true, true),
                        ("preparing", "0 × 0 px", false, false, false),
                    ] {
                        w.set_dimensions(dimensions.into());
                        w.set_paused(paused);
                        w.set_finishing(finishing);
                        w.set_ready(ready);
                        assert_eq!(w.get_content_width(), fixed_width);
                        draw(
                            &adapter,
                            format!("control-{name}-{}-{dark}-{scale}", language.code()),
                            (fixed_width * scale) as u32,
                            (40. * scale) as u32,
                        );
                    }
                    w.set_ready(true);
                    w.set_paused(false);
                    w.set_finishing(false);
                    w.set_dimensions("600 × 2400 px".into());
                    w.set_horizontal(true);
                    w.set_axis_enabled(true);
                    w.set_dimensions("2400 × 600 px".into());
                    let horizontal_width = w.get_content_width();
                    assert_eq!(horizontal_width, fixed_width);
                    draw(
                        &adapter,
                        format!("horizontal-control-{}-{dark}-{scale}", language.code()),
                        (horizontal_width * scale) as u32,
                        (40. * scale) as u32,
                    );
                    w.set_auto_waiting(true);
                    draw(
                        &adapter,
                        format!("horizontal-waiting-{}-{dark}-{scale}", language.code()),
                        (fixed_width * scale) as u32,
                        (40. * scale) as u32,
                    );
                    w.set_auto_waiting(false);
                    w.set_horizontal(false);
                    w.set_axis_enabled(false);
                    w.set_dimensions("600 × 2400 px".into());
                    draw(
                        &confirm_adapter,
                        format!("confirmation-{}-{dark}-{scale}", language.code()),
                        (confirmation.get_content_width() * scale) as u32,
                        (confirmation.get_content_height() * scale) as u32,
                    );
                    assert!(
                        clear_confirmation.get_content_height() > confirmation.get_content_height()
                    );
                    let clear_width =
                        (clear_confirmation.get_content_width() * scale).ceil() as u32;
                    let clear_height =
                        (clear_confirmation.get_content_height() * scale).ceil() as u32;
                    let pixels = draw(
                        &clear_adapter,
                        format!("clear-confirmation-{}-{dark}-{scale}", language.code()),
                        clear_width,
                        clear_height,
                    );
                    let button_row = (clear_height - (34. * scale) as u32) * clear_width;
                    assert_eq!(
                        pixels[(button_row + clear_width - 5) as usize],
                        pixels[(button_row + 4) as usize],
                        "{} clear confirmation should leave a margin after the primary button",
                        language.code(),
                    );
                    editor.set_image_pixel_scale(scale);
                    editor_adapter.set_size(slint::PhysicalSize::new(
                        (960. * scale) as u32,
                        (760. * scale) as u32,
                    ));
                    crate::annotation::image_navigation::bind(&editor);
                    editor.invoke_fit_image();
                    draw(
                        &editor_adapter,
                        format!("editor-{}-{dark}-{scale}", language.code()),
                        (960. * scale) as u32,
                        (760. * scale) as u32,
                    );
                    editor.set_image_cropping(true);
                    editor.set_crop_left(80.);
                    editor.set_crop_top(200.);
                    editor.set_crop_right(520.);
                    editor.set_crop_bottom(1800.);
                    editor.invoke_fit_image();
                    let crop_pixels = draw(
                        &editor_adapter,
                        format!("crop-{}-{dark}-{scale}", language.code()),
                        (960. * scale) as u32,
                        (760. * scale) as u32,
                    );
                    let sample = |source: [f32; 2]| {
                        let p = image_navigation::map(&editor, source, false).unwrap();
                        crop_pixels[((p[1] + editor.get_image_header_height() * scale).round()
                            as usize)
                            * (960. * scale) as usize
                            + p[0].round() as usize]
                    };
                    assert!(
                        sample([300., 550.]).r > 240,
                        "crop interior stays unchanged"
                    );
                    for source in [[20., 550.], [580., 550.], [300., 150.], [300., 1850.]] {
                        assert!(
                            sample(source).r < 210,
                            "only the four exterior bands are dimmed: {source:?}"
                        );
                    }
                    editor.set_image_cropping(false);
                    assert!(editor.get_image_zoom() * scale <= 1.);
                    let before = dragged.get();
                    editor.window().dispatch_event(WindowEvent::PointerPressed {
                        position: slint::LogicalPosition::new(200., 16.),
                        button: PointerEventButton::Left,
                    });
                    editor
                        .window()
                        .dispatch_event(WindowEvent::PointerReleased {
                            position: slint::LogicalPosition::new(200., 16.),
                            button: PointerEventButton::Left,
                        });
                    assert_eq!(
                        dragged.get(),
                        before + 1,
                        "the visible top title bar must own its drag hit target"
                    );
                }
            }
        }

        w.set_horizontal(true);
        w.set_auto_running(true);
        let intent = Rc::new(std::cell::Cell::new(None));
        let observed = intent.clone();
        w.on_auto_scroll_pressed(move |active| observed.set(Some(active)));
        let clicks = Rc::new(std::cell::Cell::new(0));
        let observed = clicks.clone();
        w.on_auto_scroll(move || observed.set(observed.get() + 1));
        let y = w.get_content_height() / 2.;
        let hit = |x| w.invoke_auto_scroll_contains(x as f32, y);
        let left = (0..w.get_content_width() as u32).find(|&x| hit(x)).unwrap();
        let right = (left..w.get_content_width() as u32)
            .find(|&x| !hit(x))
            .unwrap();
        let position = slint::LogicalPosition::new((left + right) as f32 / 2., y);
        w.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        assert_eq!(intent.get(), Some(false));
        w.set_auto_running(false);
        w.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        assert_eq!(intent.get(), Some(false));
        assert_eq!(clicks.get(), 1);

        assert!(w.invoke_auto_scroll_contains(position.x, position.y));
        w.set_auto_stop_hover(true);
        w.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        assert_eq!(intent.get(), Some(false));
        w.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        assert!(!w.get_auto_stop_hover());
        assert_eq!(clicks.get(), 2);
    }
    #[test]
    fn tall_preview_moves_beside_the_controls_without_covering_the_source() {
        let area = Rect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1420,
        };
        let source = Rect {
            left: 229,
            top: 178,
            right: 629,
            bottom: 778,
        };
        let controls = Rect {
            left: 229,
            top: 788,
            right: 992,
            bottom: 838,
        };
        assert_eq!(
            vertical_preview_left(source, area, Some(controls), 394, 256, 384, 10),
            639
        );
        assert_eq!(
            vertical_preview_left(source, area, Some(controls), 10, 256, 1376, 10),
            1002
        );
    }

    #[test]
    fn controls_never_overlap_capture_even_at_edges() {
        let area = Rect {
            left: -1600,
            top: 0,
            right: 0,
            bottom: 900,
        };
        for s in [1., 1.25] {
            for source in [
                Rect {
                    left: -1300,
                    top: 100,
                    right: -700,
                    bottom: 800,
                },
                Rect {
                    left: -1600,
                    top: 0,
                    right: -1000,
                    bottom: 600,
                },
            ] {
                let b = placement(
                    source,
                    &[area],
                    (464. * s) as i32,
                    (72. * s) as i32,
                    (8. * s) as i32,
                )
                .unwrap();
                assert!(!intersects(b, source));
                assert!(
                    b.left >= area.left
                        && b.right <= area.right
                        && b.top >= area.top
                        && b.bottom <= area.bottom
                );
            }
        }
        assert!(placement(area, &[area], 296, 72, 8).is_some());
    }
}

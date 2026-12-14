//! Frozen screenshots reuse the editor document and window workflows, never live capture.
use super::*;
use crate::screen_interaction::selection as selection_host;
use lexift_core::{
    AppEvent,
    domain::{
        annotation_export::ExportRequest,
        region_selection::{DisplaySelection, RegionEditor},
        screenshot::{
            PinSizeDecision, ScreenshotEvent, ScreenshotOutput, ScreenshotPhase, ScreenshotState,
        },
    },
    ports::screen_capture::{CapturedRegion, ScreenCaptureFrame},
};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicBool;

pub(super) use super::frozen_editor::{Editing, frame, render};

#[path = "screenshot_recording.rs"]
pub(crate) mod recording;
#[path = "screenshot_refresh.rs"]
pub(crate) mod refresh;

#[path = "screenshot_click.rs"]
pub(crate) mod click;
#[path = "screenshot_focus.rs"]
pub(super) mod handoff;
#[path = "screenshot_keyboard.rs"]
pub(super) mod keyboard;
pub(crate) use keyboard::tool_shortcut;
#[path = "screenshot_long.rs"]
pub(crate) mod long;
#[path = "image_editor.rs"]
pub(in crate::annotation) mod long_editor;
#[path = "screenshot_mask_adjust.rs"]
pub(super) mod mask_adjust;
#[path = "screenshot_mode_offer.rs"]
mod mode_offer;
#[path = "screenshot_rounding.rs"]
pub(super) mod rounding;
#[path = "screenshot_size_input.rs"]
pub(super) mod size_input;
#[path = "screenshot_style.rs"]
mod style;

#[path = "screenshot_custom.rs"]
pub(crate) mod custom;
#[path = "screenshot_delay.rs"]
pub(crate) mod delay;

struct Recovery {
    document: editor_document::EditorDocument,
    toolbar: Option<(slint::PhysicalPosition, bool)>,
    lifecycle: WindowLifecycleCallbacks,
}
struct OcrFeedbackContext {
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    lifecycle: WindowLifecycleCallbacks,
    bounds: Rect,
}

struct SaveEditorSurfaces {
    session: u64,
    operation: u64,
    generation: u64,
    toolbar: Option<u64>,
    editor: slint::Weak<crate::AnnotationCanvas>,
}
#[derive(Clone, Copy)]
pub(crate) enum MaskEditorEntry {
    Tool { group: usize, tool: i32 },
    LongCapture,
    Recording,
}

#[derive(Default)]
struct Flow {
    click: click::State,
    arrow_width: Option<i32>,
    display_selection: DisplaySelection,
    activation: Option<Option<lexift_core::ports::magnifier::WindowToken>>,
    focus_return: Option<crate::bridge::ScreenshotFocusReturn>,
    save_editor: Option<SaveEditorSurfaces>,
    shortcut_point: Option<lexift_core::domain::geometry::Point>,
    state: ScreenshotState,
    recovery: Option<Recovery>,
    frames: Option<Arc<Vec<CapturedRegion>>>,
    raw_frames: Option<Arc<Vec<CapturedRegion>>>,
    toast: window::Slot<crate::ScreenshotToastWindow>,
    toast_timer: slint::Timer,
    toast_operation: Option<u64>,
    refresh_feedback: Option<(u64, u64)>,
    ocr_context: Option<OcrFeedbackContext>,
    mask_confirmation: window::Slot<crate::LongCaptureConfirmation>,
    pin_size_owner: Option<(u64, u64)>,
    mask_input_screen: Option<Rect>,
    mask_entry: Option<(u64, u64, MaskEditorEntry)>,
    mask_capture: Option<(u64, u64, MaskEditorEntry)>,
    mask_draft: Option<mask_adjust::Draft>,
    mask_move: Option<mask_adjust::Move>,
    mask_ignore_release: bool,
    mask_toolbar_suppressed: bool,
    rounding: rounding::State,
}

pub(super) fn remember_arrow_width(r: &Registry, width: i32) {
    if image_resize::screenshot_pixel_units(r) {
        FLOW.with(|s| {
            let mut flow = s.borrow_mut();
            if flow.state.phase == ScreenshotPhase::Editing
                && flow.state.recording.is_none()
                && r.screenshot
                    .as_ref()
                    .is_some_and(|edit| edit.id == flow.state.session)
            {
                flow.arrow_width = Some(width);
            }
        });
    }
}

fn restore_arrow_width(r: &mut Registry) {
    if let Some(width) = FLOW.with(|s| s.borrow().arrow_width) {
        r.document
            .parameter_values
            .defaults_mut(Kind::Arrow.tool())
            .size = width;
    }
}
thread_local! { static FLOW:RefCell<Flow>=RefCell::new(Flow::default()); }
pub(crate) fn next_display_selection(
    session: u64,
    displays: &[Rect],
    point: Point,
) -> Option<Rect> {
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        if flow.state.session != session
            || !matches!(
                flow.state.phase,
                ScreenshotPhase::Selecting | ScreenshotPhase::Editing
            )
        {
            return None;
        }
        let bounds = flow.display_selection.next(displays, point)?;
        tracing::debug!(session, ?bounds, "Screenshot display selection applied");
        Some(bounds)
    })
}
pub(super) fn preview_cursor(
    id: u64,
) -> Option<Arc<lexift_core::domain::screenshot_cursor::Cursor>> {
    FLOW.with(|flow| {
        let flow = flow.try_borrow().ok()?;
        (flow.state.session == id && flow.state.active())
            .then(|| flow.state.preview_cursor())
            .flatten()
    })
}

fn cursor_menu_state() -> (bool, bool, bool) {
    FLOW.with(|flow| {
        let state = &flow.borrow().state;
        (
            state.include_cursor,
            state.cursor_toggle_allowed(),
            state.cursor.is_some(),
        )
    })
}

fn toggle_cursor() {
    let id = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref()?;
        let editor = r.screenshot.as_ref()?;
        (!r.gesture.is_some() && !editor.region.dragging()).then_some(editor.id)
    });
    if let Some(id) = id {
        emit(ScreenshotEvent::ToggleCursor(id));
    }
}
pub(crate) fn active() -> bool {
    FLOW.with(|s| {
        let s = s.borrow();
        s.state.active() || s.recovery.is_some()
    })
}
pub(crate) fn request_multi() {
    let trigger = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref()?;
        Some(lexift_core::domain::screenshot::ShortcutTrigger {
            point: (r.lifecycle.toolbar_cursor_position)(),
            foreground: r
                .lifecycle
                .annotation_foreground
                .as_ref()
                .and_then(|query| query()),
        })
    });
    if let Some(trigger) = trigger {
        emit(ScreenshotEvent::MultiRequested(trigger));
    }
}

pub(crate) fn emit(event: ScreenshotEvent) {
    let handler = EXPORT_HANDLER.with(|h| h.borrow().clone());
    if let Some(handler) = handler {
        handler(AppEvent::Screenshot(event));
    }
}
/// Freeze the actual desktop document without constructing a toolbar or canvas.
pub(crate) fn freeze_shortcut(id: u64, trigger: lexift_core::domain::screenshot::ShortcutTrigger) {
    custom::close();
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        flow.activation = Some(trigger.foreground);
        flow.shortcut_point = trigger.point;
    });
    let request = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        if r.export.pending()
            || r.gesture.is_some()
            || !r.pending_drawing.is_none()
            || r.toolbar_state.toolbar_drag.is_some()
            || r.toolbar_state.toolbar_press.is_some()
            || pin_editor::active()
            || history_editor::active()
        {
            tracing::debug!(
                id,
                exporting = r.export.pending(),
                gesture = r.gesture.is_some(),
                pending_drawing = !r.pending_drawing.is_none(),
                toolbar_drag = r.toolbar_state.toolbar_drag.is_some(),
                toolbar_press = r.toolbar_state.toolbar_press.is_some(),
                pin_editor = pin_editor::active(),
                image_editor = history_editor::active(),
                "Screenshot shortcut snapshot blocked"
            );
            return None;
        }
        let origin = if r.toolbar_state.main.get().is_some() {
            lexift_core::domain::screenshot::CaptureOrigin::Toolbar
        } else {
            lexift_core::domain::screenshot::CaptureOrigin::Background
        };
        let point = FLOW
            .with(|s| s.borrow().shortcut_point)
            .or_else(|| (r.lifecycle.toolbar_cursor_position)())?;
        let displays = (r.lifecycle.screenshot_displays)();
        let (monitor, scale) = displays
            .iter()
            .copied()
            .find(|(b, _)| {
                point.x >= b.left && point.x < b.right && point.y >= b.top && point.y < b.bottom
            })
            .or_else(|| displays.first().copied())?;
        if origin == lexift_core::domain::screenshot::CaptureOrigin::Background {
            r.generation = r
                .generation
                .checked_add(1)
                .expect("annotation identity exhausted");
        }
        let retiring = retiring_foreground(r);
        if r.editor.window().is_some() {
            finish_text_edit_registry(r, true);
        }
        r.finish_style_edit();
        r.close_panel();
        if let Some((old, query)) = retiring {
            retired_foreground(old, query());
        }
        r.document.session.finish_rectangle_erase();
        let snapshot = export::snapshot_at(r, monitor, scale)?;
        Some((
            origin,
            ExportRequest {
                session: r.generation,
                request: id,
                snapshot: Arc::new(snapshot),
            },
        ))
    });
    match request {
        Some((origin, request)) => emit(ScreenshotEvent::ShortcutFrozen {
            id,
            origin,
            request,
        }),
        None => emit(ScreenshotEvent::ShortcutUnavailable { id }),
    }
}
pub(crate) fn sync(state: &ScreenshotState) {
    let preview_opened = FLOW.with(|slot| {
        let previous = &slot.borrow().state;
        state.save_preview_presented
            && state.session == previous.session
            && state.operation == previous.operation
            && !previous.save_preview_presented
    });
    if preview_opened {
        if state.save_preview_takes_over_capture() {
            if state.long.is_some() {
                long::clear();
            }
            retire_for_save_preview(state.session);
        } else if state.long.as_ref().is_some_and(|long| {
            long.phase == lexift_core::domain::long_capture::workflow::Phase::Editing
        }) {
            suspend_editor_for_save(state.session, state.operation);
        }
    } else if !state.save_preview_presented {
        let suspended = FLOW.with(|slot| slot.borrow_mut().save_editor.take());
        if let Some(suspended) = suspended
            && state.phase == ScreenshotPhase::Editing
            && (suspended.session, suspended.operation) == (state.session, state.operation)
        {
            restore_editor_after_save(suspended, None);
        }
    }
    mode_offer::sync(state.mode_offer);
    selection_host::sync_multi(state);
    delay::sync(state);
    crate::screen_interaction::pixel_picker::sync(state);
    let view_finished = FLOW.with(|slot| {
        let previous = &slot.borrow().state;
        previous.session == state.session
            && previous.phase == ScreenshotPhase::Recognizing
            && state.phase == ScreenshotPhase::Editing
            && state.ocr_output == lexift_core::domain::ocr::Output::View
    });
    let output_after_move = mask_adjust::pending_move_output().and_then(|kind| {
        FLOW.with(|slot| {
            let previous = &slot.borrow().state;
            let revision = previous.mask_revision.as_ref()?;
            (state.session == previous.session
                && state.phase == ScreenshotPhase::Editing
                && state.mask_revision.is_none()
                && state
                    .masked_edit
                    .as_ref()
                    .is_some_and(|e| e.request == revision.edit.request))
            .then_some((state.session, revision.edit.request, kind))
        })
    });
    let freehand_visibility_changed = mask_adjust::hidden_freehand()
        != state
            .masked_edit
            .as_ref()
            .is_some_and(|edit| edit.freehand_presentation.hidden());
    let feedback = FLOW.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.state.session != state.session
            || state.phase != ScreenshotPhase::Editing
            || slot.state.mask_revision.is_some() && state.mask_revision.is_none()
        {
            slot.mask_move = None;
        }
        if slot.state.session != state.session {
            slot.toast_timer.stop();
            slot.toast.clear();
            slot.ocr_context = None;
            slot.mask_draft = None;
            slot.mask_ignore_release = false;
            slot.mask_toolbar_suppressed = false;
            slot.rounding = Default::default();
            slot.rounding.style.start(state.decoration);
        } else if slot.state.decoration != state.decoration {
            slot.rounding.style.load(state.decoration);
        }
        let changed = slot.state.error != state.error
            || slot.state.session != state.session
            || slot.state.operation != state.operation
            || (slot.state.refresh.is_some() && state.refresh.is_none());
        if slot.state.session != state.session || slot.state.phase != state.phase {
            tracing::debug!(session=state.session, operation=state.operation,
                previous=?slot.state.phase, phase=?state.phase,
                history=state.last_region.is_some(), reusable=state.reusable_region().is_some(),
                "Screenshot view phase changed");
        }
        if slot.state.phase == ScreenshotPhase::Refreshing
            && state.phase == ScreenshotPhase::Editing
            && state.error.is_some()
        {
            slot.refresh_feedback = Some((state.session, state.operation));
        } else if slot.state.session != state.session
            || slot.state.operation != state.operation
            || state.error.is_none()
        {
            slot.refresh_feedback = None;
        }
        slot.state = state.clone();
        changed && state.error.is_some()
    });
    sync_pin_size_prompt(state);
    if state.ocr_result.is_some()
        && matches!(
            state.phase,
            ScreenshotPhase::Selecting | ScreenshotPhase::Editing
        )
        && (state.masked_edit.is_some() || state.confirmed_mask().is_some())
    {
        let id = state.session;
        slint::Timer::single_shot(Duration::ZERO, move || show_ocr_feedback(id));
    }
    if view_finished {
        if state.ocr_result.is_some() {
            let id = state.session;
            slint::Timer::single_shot(Duration::ZERO, move || show_ocr_feedback(id));
        } else {
            FLOW.with(|s| s.borrow_mut().ocr_context = None);
        }
    }
    if feedback && state.long.is_none() && state.phase != ScreenshotPhase::Refreshing {
        let state = state.clone();
        slint::Timer::single_shot(Duration::ZERO, move || show_feedback(&state));
    }
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            if let Some(main) = r.toolbar_state.main.get() {
                if main.get_masked_screenshot() {
                    main.set_recognition_busy(state.masked_ocr_from.is_some());
                }
                main.set_output_busy(
                    state.quick_directory_pending
                        || mask_adjust::active()
                        || matches!(
                            state.phase,
                            ScreenshotPhase::Output
                                | ScreenshotPhase::Recognizing
                                | ScreenshotPhase::Refreshing
                        ),
                );
                main.set_feedback(crate::i18n::tr(state.error.as_deref().unwrap_or("")).into());
                main.set_long_capture_available(long::available(r));
                main.set_refresh_available(refresh::available(r));
                main.set_recording_available(recording::available(r));
                main.set_refresh_busy(state.phase == ScreenshotPhase::Refreshing);
            }
            if r.screenshot.is_some() {
                if output_after_move.is_some()
                    || (freehand_visibility_changed && state.phase == ScreenshotPhase::Editing)
                {
                    queue_adjustment_toolbar(r);
                }
                if state.phase != ScreenshotPhase::Editing {
                    // Older preparation snapshots can still be delivered during the UI handoff.
                    // Only an actual output for this editor revokes its pending focus request.
                    if matches!(
                        state.phase,
                        ScreenshotPhase::Output
                            | ScreenshotPhase::Recognizing
                            | ScreenshotPhase::Refreshing
                    ) && r.screenshot.as_ref().is_some_and(|e| e.id == state.session)
                    {
                        handoff::cancel(r);
                    }
                    size_input::close(r);
                }
                if state.phase != ScreenshotPhase::Recording {
                    r.queue_render();
                }
            }
        }
    });
    long::sync();
    recording::sync(state);
    if let Some((session, request, kind)) = output_after_move {
        mask_adjust::queue_committed_output(session, request, kind);
    }
}

pub(crate) fn apply_history_region(session: u64, bounds: Rect) {
    keyboard::apply_history_region(session, bounds);
}

/// The preview owns the frozen output. Retire its input hosts while retaining
/// the pre-capture document and focus handoff until the output completes.
fn retire_for_save_preview(session: u64) {
    selection_host::close_screenshot(session);
    crate::screen_interaction::pixel_picker::clear();
    crate::screen_interaction::size_label::clear();
    crate::screen_interaction::screenshot_help::clear();
    FLOW.with(|slot| {
        let mut flow = slot.borrow_mut();
        flow.frames = None;
        flow.toast_timer.stop();
        flow.toast.clear();
    });
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut()
            && r.screenshot.as_ref().is_some_and(|e| e.id == session)
        {
            r.screenshot = None;
            r.close();
        }
    });
    tracing::debug!(session, "Screenshot hosts retired for save preview");
}
pub(super) fn request() {
    request_after(0);
}
pub(super) fn request_after(seconds: u8) {
    if seconds > 0 && !delay::available() {
        return;
    }
    pin_editor::finish_now();
    if active() || crate::ocr::screen_busy() {
        return;
    }
    FLOW.with(|s| {
        let mut s = s.borrow_mut();
        s.toast_timer.stop();
        s.toast.clear();
        s.ocr_context = None;
    });
    let request = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        FLOW.with(|s| {
            s.borrow_mut().activation = r.lifecycle.annotation_foreground.as_ref().map(|q| q())
        });
        if r.export.pending() {
            return None;
        }
        if r.editor.window().is_some() {
            finish_text_edit_registry(r, true);
        }
        r.finish_style_edit();
        cancel_active_gesture(r);
        r.close_panel();
        r.document.session.finish_rectangle_erase();
        let snapshot = export::snapshot(r)?;
        Some(ExportRequest {
            session: r.generation,
            request: 1,
            snapshot: Arc::new(snapshot),
        })
    });
    if let Some(request) = request {
        if seconds == 0 {
            emit(ScreenshotEvent::Requested(request));
        } else {
            emit(ScreenshotEvent::Delayed { request, seconds });
        }
    }
}
type ForegroundRetirement = (
    lexift_core::ports::magnifier::WindowToken,
    Rc<dyn Fn() -> Option<lexift_core::ports::magnifier::WindowToken>>,
);

/// Keep authorization across synchronous teardown of an exact document-owned
/// window, never across an already changed external foreground.
fn retiring_foreground(r: &Registry) -> Option<ForegroundRetirement> {
    let query = r.lifecycle.annotation_foreground.clone()?;
    let old = query()?;
    if !FLOW.with(|f| f.borrow().activation == Some(Some(old))) {
        return None;
    }
    let owned = r
        .canvas_state
        .canvases
        .iter()
        .map(|c| c.window.window())
        .chain(r.toolbar_state.main.get().map(ComponentHandle::window))
        .chain(r.toolbar_state.panel.get().map(ComponentHandle::window))
        .chain(r.editor.window().map(ComponentHandle::window))
        .chain(r.toolbar_state.watermark.get().map(ComponentHandle::window))
        .chain(
            r.toolbar_state
                .menus
                .current
                .as_ref()
                .map(|m| m.window.window()),
        )
        .any(|w| (r.lifecycle.annotation_window_token)(w) == Some(old));
    owned.then_some((old, query))
}

pub(crate) fn suspend(id: u64) {
    mode_offer::close();
    if !FLOW.with(|s| {
        let s = s.borrow();
        s.state.session == id
            && matches!(
                s.state.phase,
                ScreenshotPhase::Preparing | ScreenshotPhase::CountingDown
            )
            && s.recovery.is_none()
    }) {
        return;
    }
    let recovery = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        let toolbar = r
            .toolbar_state
            .main
            .get()
            .map(|main| (main.window().position(), main.get_collapsed()));
        let retiring = retiring_foreground(r);
        let capture_focus = r.lifecycle.screenshot_focus_return;
        FLOW.with(|flow| {
            let mut flow = flow.borrow_mut();
            flow.focus_return = flow
                .activation
                .flatten()
                .and_then(|token| capture_focus?(token));
        });
        let document = std::mem::take(&mut r.document);
        r.close();
        if let Some((old, query)) = retiring {
            retired_foreground(old, query());
        }
        Some(Recovery {
            document,
            toolbar,
            lifecycle: r.lifecycle.clone(),
        })
    });
    let suspended = recovery.is_some();
    FLOW.with(|s| s.borrow_mut().recovery = recovery);
    if suspended {
        crate::pinned_screenshot::set_annotation_interaction(false);
    }
    if !FLOW.with(|s| s.borrow().recovery.is_some()) {
        emit(ScreenshotEvent::Failed {
            session: id,
            error: crate::i18n::tr("Screenshot unavailable"),
        });
    }
}
pub(crate) fn retired_foreground(
    old: lexift_core::ports::magnifier::WindowToken,
    now: Option<lexift_core::ports::magnifier::WindowToken>,
) {
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        if (flow.state.phase == ScreenshotPhase::Preparing || flow.state.shortcut_pending.is_some())
            && flow.activation == Some(Some(old))
        {
            flow.activation = Some(now);
        }
    });
}
pub(crate) fn suspended_pointer(
    id: u64,
) -> lexift_core::Result<Option<lexift_core::domain::geometry::Point>> {
    FLOW.with(|s| {
        let s = s.borrow();
        if s.state.session != id || s.state.phase != ScreenshotPhase::Preparing {
            return Err(lexift_core::Error::new("Screenshot suspension expired"));
        }
        let recovery = s
            .recovery
            .as_ref()
            .ok_or_else(|| lexift_core::Error::new("Screenshot suspension failed"))?;
        Ok((recovery.lifecycle.toolbar_cursor_position)())
    })
}
pub(crate) fn prepare_history_show(session: u64, request: u64) -> bool {
    if !FLOW.with(|flow| {
        let flow = flow.borrow();
        flow.state.session == session && flow.state.history_presenting == Some(request)
    }) {
        return false;
    }
    let editor = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(r) = slot
            .as_mut()
            .filter(|r| r.screenshot.as_ref().is_some_and(|edit| edit.id == session))
        {
            retire_editor_for_selection(r);
            true
        } else {
            false
        }
    });
    if !editor {
        let origin = selection_host::close_for_history(session);
        FLOW.with(|flow| flow.borrow_mut().activation = Some(origin));
    } else {
        selection_host::close_screenshot(session);
    }
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        flow.display_selection = Default::default();
        flow.mask_input_screen = None;
        flow.mask_draft = None;
        flow.mask_move = None;
    });
    true
}

#[cfg(test)]
pub(crate) fn show(
    id: u64,
    frames: Arc<Vec<CapturedRegion>>,
    capture: Arc<dyn lexift_core::ports::screen_capture::ScreenCapturePort>,
    windows: Vec<lexift_core::domain::window_candidate::WindowCandidate>,
    raw_frames: Option<Arc<Vec<CapturedRegion>>>,
) {
    show_with_history(id, frames, capture, windows, raw_frames, false);
}

pub(crate) fn show_with_history(
    id: u64,
    frames: Arc<Vec<CapturedRegion>>,
    capture: Arc<dyn lexift_core::ports::screen_capture::ScreenCapturePort>,
    windows: Vec<lexift_core::domain::window_candidate::WindowCandidate>,
    raw_frames: Option<Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>>,
    history_available: bool,
) {
    if !FLOW.with(|s| {
        let s = s.borrow();
        s.state.session == id && s.state.phase == ScreenshotPhase::Selecting && s.recovery.is_some()
    }) {
        return;
    }
    crate::screen_interaction::size_label::clear();
    crate::screen_interaction::screenshot_help::clear();
    FLOW.with(|s| {
        let mut flow = s.borrow_mut();
        flow.frames = Some(frames.clone());
        flow.raw_frames = raw_frames.clone();
    });
    crate::screen_interaction::pixel_picker::begin(
        id,
        frames.clone(),
        Rc::new(|| {
            selection_host::refresh_picker();
            REGISTRY.with(|s| {
                if let Some(r) = s.borrow_mut().as_mut()
                    && r.screenshot.is_some()
                {
                    r.queue_render();
                }
            });
        }),
    );
    selection_host::set_screenshot(true);
    selection_host::set_handler(Rc::new(move |event| match event {
        selection_host::SelectionEvent::Ready { generation } => {
            if generation == id
                && FLOW.with(|s| {
                    let s = s.borrow();
                    s.state.session == id
                        && s.state.phase == ScreenshotPhase::Selecting
                        && s.recovery.is_some()
                })
            {
                crate::pinned_screenshot::set_frozen(true);
                let request = FLOW.with(|s| s.borrow().state.history_presenting);
                if let Some(request) = request {
                    emit(ScreenshotEvent::HistoryFrameShown {
                        session: id,
                        request,
                    });
                }
                let preset =
                    FLOW.with(|s| s.borrow().state.preset_region.as_ref().map(|p| p.bounds));
                let custom_bounds = REGISTRY.with(|registry| {
                    let registry = registry.borrow();
                    let r = registry.as_ref()?;
                    let cursor = (r.lifecycle.toolbar_cursor_position)().unwrap_or_default();
                    FLOW.with(|s| {
                        let s = s.borrow();
                        s.state
                            .custom_capture?
                            .initial_bounds(&s.state.layout, cursor)
                    })
                });
                if let Some(bounds) = preset.or(custom_bounds) {
                    slint::Timer::single_shot(Duration::ZERO, move || {
                        selection_host::submit_preset(id, bounds)
                    });
                }
            }
        }
        selection_host::SelectionEvent::ReuseRegion {
            session,
            host,
            request,
            newer,
        } => {
            emit(ScreenshotEvent::ReuseRegion {
                session,
                host,
                request,
                newer,
            });
        }
        selection_host::SelectionEvent::BrowseFrame { session, newer } => {
            emit(ScreenshotEvent::BrowseFrame { session, newer });
        }
        selection_host::SelectionEvent::QueryElements(query) => {
            emit(ScreenshotEvent::QueryElements(query))
        }
        selection_host::SelectionEvent::CancelElements { session, request } => {
            emit(ScreenshotEvent::CancelElements { session, request })
        }
        selection_host::SelectionEvent::Windows(event) => emit(event),
        selection_host::SelectionEvent::Multi(session, action) => {
            emit(ScreenshotEvent::Multi(session, action))
        }
        selection_host::SelectionEvent::Cancelled => cancel(),
        selection_host::SelectionEvent::Failed { error, .. } => {
            emit(ScreenshotEvent::Failed { session: id, error })
        }
        selection_host::SelectionEvent::SelectionSubmitted { selection, focus } => {
            // A quick pointer selection can submit before every monitor reports
            // feedback. Its own input window is now active, so pin retirement is safe.
            crate::pinned_screenshot::set_frozen(true);
            emit(ScreenshotEvent::Selected {
                session: id,
                bounds: selection.bounds,
            });
            REGISTRY.with(|slot| {
                if let Some(r) = slot.borrow_mut().as_mut() {
                    r.screenshot = Some(Editing {
                        pin: None,
                        id,
                        frames: frames.clone(),
                        capture: Arc::new(ScreenCaptureFrame {
                            revision: id,
                            serial: 1,
                            regions: frames.as_ref().clone(),
                        }),
                        region: RegionEditor::new(selection.bounds),
                        preview: None,
                        revision: 0,
                        accepted_after: 0,
                        image_content: None,
                        presented: 0,
                        feedback_placement: None,
                        toolbar_adjustment: 0,
                        toolbar_hidden_by_user: false,
                        keyboard: Default::default(),
                        initial_focus: focus,
                        help: Default::default(),
                        size_input: Default::default(),
                    });
                    r.document.session.image_pixel_parameters = true;
                    restore_arrow_width(r);
                    r.document.mode = InteractionMode::Mouse;
                    r.sync_edit_scope();
                    r.lifecycle.annotation_screen_capture = Some(capture.clone());
                    r.lifecycle.annotation_renderer = None;
                }
            });
            toggle(Instant::now());
        }
    }));
    selection_host::sync(id, selection_host::HostPhase::Capturing);
    let state = FLOW.with(|s| s.borrow().state.clone());
    selection_host::sync_multi(&state);
    let frames = FLOW.with(|s| s.borrow().frames.clone().unwrap());
    let origin = FLOW.with(|s| s.borrow().activation);
    selection_host::show_screenshot_with_candidates(
        &state,
        frames,
        origin,
        windows,
        raw_frames,
        history_available,
    );
    if FLOW.with(|f| std::mem::take(&mut f.borrow_mut().mask_ignore_release)) {
        selection_host::discard_mask_release(id);
    }
    if let Some(screen) = FLOW.with(|f| f.borrow().mask_input_screen) {
        selection_host::place_mask_controls(id, screen);
    }
}
pub(super) fn mask_confirmation_open() -> bool {
    FLOW.with(|s| s.borrow().mask_confirmation.get().is_some())
}

pub(crate) fn request_mask_tool(session: u64, version: u64, tool: i32) {
    if !(0..NAMES.len() as i32).contains(&tool) {
        return;
    }
    let group = tools::group(tool as usize);
    request_mask_editor(session, version, MaskEditorEntry::Tool { group, tool });
}

pub(crate) fn request_mask_editor(session: u64, version: u64, entry: MaskEditorEntry) {
    let accepted = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        if f.state.session != session
            || f.state.mode_version != version
            || !f.state.can_switch_mode()
        {
            return false;
        }
        f.mask_entry = Some((session, version, entry));
        true
    });
    if accepted {
        emit(ScreenshotEvent::AnnotateMask { session, version });
    }
}

pub(super) fn mask_capture_presented(session: u64, activated: bool) {
    let pending = FLOW.with(|slot| {
        let mut flow = slot.borrow_mut();
        let (id, request, _) = flow.mask_capture?;
        (id == session && current_mask_editor(&flow.state, id, request))
            .then(|| flow.mask_capture.take())
            .flatten()
    });
    if let Some((id, request, entry)) = pending.filter(|_| activated) {
        slint::Timer::single_shot(Duration::ZERO, move || {
            if !FLOW.with(|slot| current_mask_editor(&slot.borrow().state, id, request))
                || !REGISTRY.with(|slot| {
                    slot.borrow().as_ref().is_some_and(|r| {
                        r.lifecycle
                            .annotation_foreground
                            .as_ref()
                            .is_none_or(|query| {
                                query().is_some_and(|front| {
                                    r.canvas_state.canvases.iter().any(|canvas| {
                                        (r.lifecycle.annotation_window_token)(
                                            canvas.window.window(),
                                        ) == Some(front)
                                    })
                                })
                            })
                    })
                })
            {
                return;
            }
            match entry {
                MaskEditorEntry::LongCapture => long::request(),
                MaskEditorEntry::Recording => recording::request(),
                MaskEditorEntry::Tool { .. } => {}
            }
        });
    }
}

fn current_mask_editor(state: &ScreenshotState, session: u64, request: u64) -> bool {
    state.session == session
        && state.phase == ScreenshotPhase::Editing
        && state.long.is_none()
        && state.recording.is_none()
        && state
            .masked_edit
            .as_ref()
            .is_some_and(|edit| !edit.preparing && edit.request == request)
}

pub(crate) fn mask_editor_prepared(
    session: u64,
    request: u64,
    result: lexift_core::Result<Arc<ScreenCaptureFrame>>,
) {
    if let Some(edit) = FLOW.with(|slot| {
        let flow = slot.borrow();
        (flow.state.session == session && flow.state.phase == ScreenshotPhase::Editing)
            .then_some(flow.state.mask_revision.as_ref())
            .flatten()
            .filter(|r| r.edit.request == request)
            .map(|r| (r.edit.clone(), r.history))
    }) {
        let (edit, history) = edit;
        let result = result.and_then(|capture| {
            REGISTRY.with(|slot| {
                let mut slot = slot.borrow_mut();
                let r = slot
                    .as_mut()
                    .ok_or_else(|| lexift_core::Error::new("Screenshot unavailable"))?;
                let e = r
                    .screenshot
                    .as_mut()
                    .filter(|e| e.id == session)
                    .ok_or_else(|| lexift_core::Error::new("Screenshot unavailable"))?;
                e.region = RegionEditor::new(edit.bounds);
                e.capture = capture.clone();
                e.accepted_after = e.revision.wrapping_add(1);
                r.document.session.image_mask = if history.is_some_and(|(mode, _)| {
                    mode == lexift_core::domain::screenshot::SelectionMode::Rectangle
                }) {
                    None
                } else {
                    Some(edit.mask)
                };
                r.lifecycle.annotation_screen_capture =
                    Some(Arc::new(crate::FrozenCapture::from_frame(capture)));
                if mask_adjust::pending_move_output().is_none() {
                    mask_adjust::finish_move(r);
                }
                r.queue_render();
                Ok(())
            })
        });
        if result.is_err() {
            REGISTRY.with(|slot| {
                if let Some(r) = slot.borrow_mut().as_mut() {
                    mask_adjust::finish_move(r);
                    r.queue_render();
                }
            });
        }
        tracing::debug!(
            session,
            request,
            applied = result.is_ok(),
            "Screenshot mask revision prepared"
        );
        emit(ScreenshotEvent::MaskEditorPrepared {
            session,
            request,
            result,
        });
        return;
    }
    let Some(edit) = FLOW.with(|slot| {
        let flow = slot.borrow();
        (flow.state.session == session && flow.state.phase == ScreenshotPhase::Selecting)
            .then_some(flow.state.masked_edit.as_ref())
            .flatten()
            .filter(|e| e.request == request && e.preparing)
            .cloned()
    }) else {
        return;
    };
    let entry = FLOW.with(|f| {
        let mut f = f.borrow_mut();
        let version = f.state.mode_version;
        f.mask_entry
            .take()
            .filter(|&(id, revision, _)| id == session && revision == version)
            .map(|(_, _, entry)| entry)
    });
    let capture = match result {
        Ok(capture) => capture,
        Err(error) => {
            emit(ScreenshotEvent::MaskEditorPrepared {
                session,
                request,
                result: Err(error),
            });
            return;
        }
    };
    let Some(frames) = FLOW.with(|s| s.borrow().frames.clone()) else {
        return;
    };
    let Some(focus) = selection_host::retire_for_editor(None) else {
        emit(ScreenshotEvent::MaskEditorPrepared {
            session,
            request,
            result: Err(lexift_core::Error::new("Screenshot unavailable")),
        });
        return;
    };
    FLOW.with(|s| s.borrow_mut().mask_input_screen = Some(focus.screen));
    emit(ScreenshotEvent::MaskEditorPrepared {
        session,
        request,
        result: Ok(()),
    });
    crate::pinned_screenshot::set_frozen(true);
    crate::screen_interaction::pixel_picker::clear();
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            let mut editor = Editing::with_capture(session, edit.bounds, frames, capture.clone());
            editor.initial_focus = Some(focus);
            r.screenshot = Some(editor);
            r.document = Default::default();
            r.document.session.image_pixel_parameters = true;
            restore_arrow_width(r);
            r.document.session.image_mask = Some(edit.mask);
            r.document.mode = InteractionMode::Mouse;
            if let Some(MaskEditorEntry::Tool { group, tool }) = entry {
                r.document.selected[group] = tool;
                r.document.mode = InteractionMode::Tool(group);
                if tool == 9 {
                    adopt_watermark_style(r);
                }
            }
            r.sync_edit_scope();
            r.lifecycle.annotation_screen_capture =
                Some(Arc::new(crate::FrozenCapture::from_frame(capture)));
            r.lifecycle.annotation_renderer = None;
        }
    });
    if let Some(entry @ (MaskEditorEntry::LongCapture | MaskEditorEntry::Recording)) = entry {
        FLOW.with(|f| f.borrow_mut().mask_capture = Some((session, request, entry)));
    }
    toggle(Instant::now());
}

pub(super) fn masked_editing() -> bool {
    FLOW.with(|s| {
        let s = s.borrow();
        s.state.masked_edit.as_ref().is_some_and(|e| !e.preparing)
    })
}

pub(super) fn return_to_mask() -> bool {
    if mask_adjust::active() {
        return mask_adjust::key(0);
    }
    let Some((session, request)) = FLOW.with(|s| {
        let s = s.borrow();
        (s.state.phase == ScreenshotPhase::Editing)
            .then(|| Some((s.state.session, s.state.masked_edit.as_ref()?.request)))
            .flatten()
    }) else {
        return masked_editing();
    };
    if REGISTRY.with(|slot| {
        slot.borrow().as_ref().is_some_and(|r| {
            r.document.session.can_undo()
                || !r.document.session.objects.is_empty()
                || r.document.session.watermark.is_some()
                || r.editor.window().is_some()
        })
    }) {
        confirm_return_to_mask(session, request);
    } else {
        finish_return_to_mask(session, request);
    }
    true
}

fn confirm_return_to_mask(session: u64, request: u64) {
    if FLOW.with(|s| s.borrow().mask_confirmation.get().is_some()) {
        return;
    }
    let Some((lifecycle, prepare, origin, position, toolbar_size, scale)) = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref()?;
        let toolbar = r.toolbar_state.main.get()?;
        Some((
            r.lifecycle.clone(),
            r.prepare,
            r.lifecycle
                .annotation_foreground
                .as_ref()
                .and_then(|get| get()),
            toolbar.window().position(),
            toolbar.window().size(),
            toolbar.window().scale_factor(),
        ))
    }) else {
        return;
    };
    let Ok(dialog) =
        crate::screen_interaction::create(&lifecycle, crate::LongCaptureConfirmation::new)
    else {
        return;
    };
    crate::theme::apply(&dialog);
    dialog.set_minimum_content_width(320.);
    dialog.set_heading(crate::i18n::tr("Return to selection").into());
    dialog.set_message(crate::i18n::tr("Discard the current annotations?").into());
    dialog.set_confirm_label(crate::i18n::tr("Discard").into());
    let width = (dialog.get_content_width() * scale).round() as u32;
    let height = (dialog.get_content_height() * scale).round() as u32;
    dialog
        .window()
        .set_size(slint::PhysicalSize::new(width, height));
    let bounds = Rect {
        left: position.x,
        top: position.y,
        right: position.x + toolbar_size.width as i32,
        bottom: position.y + toolbar_size.height as i32,
    };
    let work = (lifecycle.popup_work_area)(Point {
        x: bounds.left,
        y: bounds.top,
    });
    let target = placement::place_toolbar_popup(
        bounds,
        width,
        height,
        work,
        (8. * scale) as i32,
        placement::Side::Before,
    );
    dialog
        .window()
        .set_position(slint::PhysicalPosition::new(target.x, target.y));
    open_confirmation(dialog, lifecycle, prepare, origin, move |choice| {
        if matches!(choice, PinSizeDecision::Continue { .. }) {
            finish_return_to_mask(session, request);
        }
    });
}

fn sync_pin_size_prompt(state: &ScreenshotState) {
    let owner = state
        .pin_size_prompt
        .as_ref()
        .map(|_| (state.session, state.operation));
    let changed = FLOW.with(|slot| {
        let mut flow = slot.borrow_mut();
        if flow.pin_size_owner == owner {
            return false;
        }
        if flow.pin_size_owner.is_some() {
            flow.mask_confirmation.clear();
        }
        flow.pin_size_owner = owner;
        true
    });
    if !changed {
        return;
    }
    let Some((session, operation)) = owner else {
        return;
    };
    let bounds = state.pin_size_prompt.as_ref().unwrap().bounds;
    let response = move |decision| {
        emit(ScreenshotEvent::PinSizeDecided {
            session,
            operation,
            decision,
        })
    };
    let created =
        REGISTRY.with(|slot| {
            let slot = slot.borrow();
            let r = slot.as_ref()?;
            let l = &r.lifecycle;
            let origin =
                l.annotation_foreground
                    .as_ref()
                    .and_then(|get| get())
                    .filter(|&token| {
                        selection_host::owns_window(token)
                            || r.toolbar_state.main.get().is_some_and(|w| {
                                (l.annotation_window_token)(w.window()) == Some(token)
                            })
                            || r.canvas_state.canvases.iter().any(|c| {
                                (l.annotation_window_token)(c.window.window()) == Some(token)
                            })
                    });
            let dialog =
                crate::screen_interaction::create(l, crate::LongCaptureConfirmation::new).ok()?;
            Some((dialog, l.clone(), r.prepare, origin))
        });
    let Some((dialog, lifecycle, prepare, origin)) = created else {
        slint::Timer::single_shot(Duration::ZERO, move || {
            response(PinSizeDecision::Unavailable)
        });
        return;
    };
    crate::theme::apply(&dialog);
    dialog.set_heading(crate::i18n::tr("Screenshot size warning").into());
    dialog.set_message(
        crate::i18n::tr("This screenshot is very small. Pin it at its original size?").into(),
    );
    dialog.set_confirm_label(crate::i18n::tr("Continue").into());
    dialog.set_confirm_by_default(true);
    dialog.set_show_close_button(true);
    dialog.set_checkbox_label(crate::i18n::tr("Do not ask again").into());
    let anchor = Point {
        x: bounds.left.midpoint(bounds.right),
        y: bounds.top.midpoint(bounds.bottom),
    };
    let scale = (lifecycle.screenshot_displays)()
        .iter()
        .find(|(rect, _)| {
            rect.left <= anchor.x
                && anchor.x < rect.right
                && rect.top <= anchor.y
                && anchor.y < rect.bottom
        })
        .map_or(1., |(_, scale)| *scale);
    let width = (dialog.get_content_width() * scale).round() as u32;
    let height = (dialog.get_content_height() * scale).round() as u32;
    dialog
        .window()
        .set_size(slint::PhysicalSize::new(width, height));
    if let Some(work) = (lifecycle.popup_work_area)(anchor) {
        dialog.window().set_position(slint::PhysicalPosition::new(
            work.left + ((work.right - work.left - width as i32) / 2).max(0),
            work.top + ((work.bottom - work.top - height as i32) / 2).max(0),
        ));
    }
    open_confirmation(dialog, lifecycle, prepare, origin, response);
}

fn open_confirmation(
    dialog: crate::LongCaptureConfirmation,
    lifecycle: WindowLifecycleCallbacks,
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    origin: Option<lexift_core::ports::magnifier::WindowToken>,
    response: impl Fn(PinSizeDecision) + 'static,
) {
    let response: Rc<dyn Fn(PinSizeDecision)> = Rc::new(response);
    let revision = FLOW.with(|slot| {
        let mut flow = slot.borrow_mut();
        let revision = flow.mask_confirmation.open(dialog);
        let dlg = flow.mask_confirmation.get().unwrap();
        let work = flow.mask_confirmation.input();
        let confirm = response.clone();
        let weak = dlg.as_weak();
        dlg.on_confirm(move || {
            let remember = weak.upgrade().is_some_and(|dlg| dlg.get_checkbox_checked());
            let confirm = confirm.clone();
            work.post(move || {
                complete_confirmation(revision, PinSizeDecision::Continue { remember }, &*confirm)
            });
        });
        let work = flow.mask_confirmation.input();
        let cancel = response.clone();
        dlg.on_cancel(move || {
            let cancel = cancel.clone();
            work.post(move || complete_confirmation(revision, PinSizeDecision::Cancel, &*cancel));
        });
        let work = flow.mask_confirmation.input();
        let dismiss = response.clone();
        dlg.window().on_close_requested(move || {
            let dismiss = dismiss.clone();
            work.post(move || complete_confirmation(revision, PinSizeDecision::Cancel, &*dismiss));
            slint::CloseRequestResponse::KeepWindowShown
        });
        revision
    });
    prepare_confirmation(revision, lifecycle, prepare, origin, response, 0);
}

fn prepare_confirmation(
    revision: u64,
    lifecycle: WindowLifecycleCallbacks,
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    origin: Option<lexift_core::ports::magnifier::WindowToken>,
    response: Rc<dyn Fn(PinSizeDecision)>,
    attempt: u8,
) {
    let candidate = FLOW.with(|slot| {
        let flow = slot.borrow();
        if flow.mask_confirmation.revision() != revision {
            return None;
        }
        Some((
            flow.mask_confirmation.get()?.clone_strong(),
            flow.mask_confirmation.input(),
        ))
    });
    let Some((dialog, input)) = candidate else {
        return;
    };
    match prepare(dialog.window()) {
        PassiveWindowPreparation::Ready => {
            let weak = dialog.as_weak();
            let sink = input.pointer_sink(move |event| {
                if let Some(w) = weak.upgrade() {
                    crate::bridge::dispatch_pointer_input(w.window(), event);
                }
            });
            if !(lifecycle.configure_menu_window)(dialog.window())
                || !(lifecycle.set_view_capture_exclusion)(dialog.window(), true)
                || dialog.show().is_err()
                || !(lifecycle.complete_passive_window_show)(dialog.window(), sink)
            {
                complete_confirmation(revision, PinSizeDecision::Unavailable, &*response);
            } else if origin.is_some()
                && lifecycle
                    .annotation_foreground
                    .as_ref()
                    .and_then(|get| get())
                    == origin
            {
                dialog.invoke_focus_default();
                (lifecycle.activate_user_requested_window)(dialog.window());
            }
        }
        PassiveWindowPreparation::Pending if attempt < 20 => {
            FLOW.with(|slot| {
                slot.borrow().mask_confirmation.prepare_after(
                    Duration::from_millis(16),
                    move || {
                        prepare_confirmation(
                            revision,
                            lifecycle.clone(),
                            prepare,
                            origin,
                            response.clone(),
                            attempt + 1,
                        );
                    },
                );
            });
        }
        _ => complete_confirmation(revision, PinSizeDecision::Unavailable, &*response),
    }
}

fn complete_confirmation(
    revision: u64,
    decision: PinSizeDecision,
    response: &dyn Fn(PinSizeDecision),
) {
    let current = FLOW.with(|slot| {
        let mut flow = slot.borrow_mut();
        if flow.mask_confirmation.revision() != revision {
            return false;
        }
        flow.mask_confirmation.clear();
        true
    });
    if current {
        response(decision);
    }
}

pub(super) fn mask_editor_failed(session: u64) -> bool {
    let request = FLOW.with(|slot| {
        let flow = slot.borrow();
        (flow.state.session == session && flow.state.phase == ScreenshotPhase::Editing)
            .then(|| flow.state.masked_edit.as_ref().map(|edit| edit.request))
            .flatten()
    });
    if let Some(request) = request {
        finish_return_to_mask(session, request);
        emit(ScreenshotEvent::MaskEditorUnavailable { session, request });
    }
    request.is_some()
}

fn finish_return_to_mask(session: u64, request: u64) {
    if !FLOW.with(|s| {
        let s = s.borrow();
        s.state.session == session
            && s.state.phase == ScreenshotPhase::Editing
            && s.state
                .masked_edit
                .as_ref()
                .is_some_and(|e| e.request == request)
    }) {
        return;
    }
    FLOW.with(|s| s.borrow_mut().mask_capture = None);
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            retire_editor_for_selection(r);
        }
    });
    emit(ScreenshotEvent::ReturnToMask { session, request });
}

pub(super) fn right_pressed(index: usize, x: f32, y: f32) {
    if mask_adjust::hidden_freehand() && !mask_adjust::active() {
        let (session, request) = FLOW.with(|f| {
            let f = f.borrow();
            (
                f.state.session,
                f.state.masked_edit.as_ref().unwrap().request,
            )
        });
        emit(ScreenshotEvent::ClearDismissedFreehand { session, request });
        return;
    }
    if let Some((session, request)) = mask_adjust::take_pointer_move() {
        REGISTRY.with(|slot| {
            if let Some(r) = slot.borrow_mut().as_mut() {
                retire_editor_for_selection(r);
            }
        });
        FLOW.with(|f| f.borrow_mut().mask_ignore_release = true);
        emit(ScreenshotEvent::ClearEditedMaskDuringMove { session, request });
        return;
    }
    enum Action {
        FinishDrawing,
        Reselect(u64),
    }
    let action = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        let editing = r.screenshot.as_ref()?;
        let session = editing.id;
        let layer = r.canvas_state.canvases.get(index)?;
        let bounds = editing.region.bounds()?;
        let (px, py) =
            crate::screen_interaction::screen_point(layer.bounds, (x, y), layer.input_scale());
        if editing.pin.is_some()
            || mask_adjust::active()
            || mask_confirmation_open()
            || size_input::busy(r)
            || rounding::style_open()
            || r.editor.window().is_some()
            || r.parameter_edit.dragging()
            || r.toolbar_state.watermark.get().is_some()
            || r.toolbar_state.menus.current.is_some()
            || px < bounds.left as f32
            || px >= bounds.right as f32
            || py < bounds.top as f32
            || py >= bounds.bottom as f32
            || !r.document.session.image_contains(Point {
                x: px.floor() as i32,
                y: py.floor() as i32,
            })
            || !FLOW.with(|s| {
                let s = s.borrow();
                s.state.session == session
                    && s.state.phase == ScreenshotPhase::Editing
                    && !s.state.quick_directory_pending
                    && s.state.long.is_none()
                    && s.state.recording.is_none()
                    && s.state.color_pending.is_none()
            })
        {
            return None;
        }
        if matches!(
            r.gesture(),
            Some(Gesture::Draw {
                kind: Kind::Arrow | Kind::Pencil | Kind::Rectangle | Kind::Ellipse,
            })
        ) {
            return Some(Action::FinishDrawing);
        }
        if r.gesture.is_some() || !r.pending_drawing.is_none() {
            return None;
        }
        if r.document.session.selected.is_some() {
            r.finish_style_edit();
            deselect_object(r);
            r.hovered = None;
            cursor::refresh(r);
            r.queue_render();
            return None;
        }
        if !picker_available(r)
            || masked_editing()
            || r.document.session.can_undo()
            || !r.document.session.objects.is_empty()
            || r.document.session.watermark.is_some()
        {
            return None;
        }
        retire_editor_for_selection(r);
        Some(Action::Reselect(session))
    });
    match action {
        // Use the existing terminal drawing transaction. A later physical
        // release no longer owns this stroke and cannot commit it twice.
        Some(Action::FinishDrawing) => canvas_pointer(index, 2, x, y),
        Some(Action::Reselect(session)) => emit(ScreenshotEvent::ReselectRectangle(session)),
        None => {}
    }
}

fn retire_editor_for_selection(r: &mut Registry) {
    let foreground = r.lifecycle.annotation_foreground.clone();
    let current = foreground.as_ref().and_then(|get| get());
    let owned = current.is_some()
        && (r
            .canvas_state
            .canvases
            .iter()
            .any(|c| (r.lifecycle.annotation_window_token)(c.window.window()) == current)
            || r.toolbar_state
                .main
                .get()
                .is_some_and(|w| (r.lifecycle.annotation_window_token)(w.window()) == current));
    r.screenshot = None;
    r.close();
    r.document = Default::default();
    let origin = if owned {
        foreground.and_then(|get| get())
    } else {
        None
    };
    FLOW.with(|s| s.borrow_mut().activation = Some(origin));
}

pub(crate) fn cancel() {
    if recording::active() {
        recording::cancel();
        return;
    }
    if history_editor::active() {
        history_editor::close();
        return;
    }
    let id = FLOW.with(|s| s.borrow().state.session);
    emit(ScreenshotEvent::Cancelled { session: id });
}

/// Return the initiating application's focus before retiring the current owner.
pub(super) fn cancel_from_drawing_window(
    owner: Option<lexift_core::ports::magnifier::WindowToken>,
) {
    if let Some(owner) = owner
        && let Some(handoff) = FLOW.with(|flow| flow.borrow_mut().focus_return.take())
    {
        handoff(owner);
    }
    cancel();
}

pub(super) fn cancel_edited_mask_move(session: u64, request: u64) {
    emit(ScreenshotEvent::CancelEditedMaskMove { session, request });
}
pub(crate) fn restore(id: u64) {
    recording::clear();
    delay::clear();
    long::clear();
    let recovery = FLOW.with(|s| {
        let mut s = s.borrow_mut();
        if s.state.session != id {
            return None;
        };
        s.frames = None;
        s.raw_frames = None;
        s.click = click::State::default();
        s.mask_confirmation.clear();
        s.mask_input_screen = None;
        s.mask_entry = None;
        s.mask_capture = None;
        s.mask_draft = None;
        s.mask_move = None;
        s.mask_ignore_release = false;
        s.mask_toolbar_suppressed = false;
        s.rounding = Default::default();
        s.focus_return = None;
        s.save_editor = None;
        s.recovery.take()
    });
    let Some(recovery) = recovery else { return };
    refresh::clear();
    crate::screen_interaction::pixel_picker::clear();
    crate::screen_interaction::size_label::clear();
    crate::screen_interaction::screenshot_help::clear();
    crate::pinned_screenshot::set_frozen(false);
    selection_host::close();
    selection_host::set_handler(Rc::new(|_| {}));
    let had_toolbar = recovery.toolbar.is_some();
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            r.screenshot = None;
            r.close();
            r.document = recovery.document;
            r.lifecycle = recovery.lifecycle;
            r.set_mode(InteractionMode::Mouse);
            r.toolbar_state.resume = recovery.toolbar;
        }
    });
    if had_toolbar {
        toggle(Instant::now());
    } else {
        crate::bridge::schedule_idle_memory_trim();
    }
    show_ocr_feedback(id);
    mode_offer::show_if_ready();
}
pub(crate) fn shutdown() {
    custom::close();
    mode_offer::close();
    recording::clear();
    refresh::clear();
    delay::clear();
    long::clear();
    crate::screen_interaction::pixel_picker::clear();
    crate::screen_interaction::size_label::clear();
    crate::screen_interaction::screenshot_help::clear();
    selection_host::close();
    selection_host::set_handler(Rc::new(|_| {}));
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            r.screenshot = None;
        }
    });
    FLOW.with(|s| *s.borrow_mut() = Flow::default());
}
pub(super) fn editor_ocr_owner() -> Option<lexift_core::domain::editor_ocr::Owner> {
    FLOW.with(|s| {
        let s = s.borrow();
        Some(lexift_core::domain::editor_ocr::Owner::Long {
            session: s.state.session,
            operation: s.state.long.as_ref()?.operation,
        })
    })
}
pub(crate) fn masked_recognition_current((session, operation): (u64, u64)) -> bool {
    FLOW.with(|s| {
        let s = s.borrow();
        s.state.session == session
            && s.state.operation == operation
            && s.state.masked_ocr_view
            && s.state.phase == ScreenshotPhase::Recognizing
    })
}
pub(crate) fn close_mask_recognition((session, operation): (u64, u64)) {
    emit(ScreenshotEvent::CloseMaskRecognition { session, operation });
}
pub(crate) fn cancel_mask_recognition() -> bool {
    let identity = FLOW.with(|s| {
        let s = s.borrow();
        (s.state.masked_ocr_from.is_some() && !s.state.masked_ocr_view)
            .then_some((s.state.session, s.state.operation))
    });
    if let Some(identity) = identity {
        close_mask_recognition(identity);
    }
    identity.is_some()
}
pub(crate) fn request_mask_recognition(view: bool, selecting: bool) {
    if mask_adjust::active() {
        return;
    }
    let Some((session, version)) = FLOW.with(|s| {
        let s = s.borrow();
        (s.state.phase
            == if selecting {
                ScreenshotPhase::Selecting
            } else {
                ScreenshotPhase::Editing
            })
        .then_some((s.state.session, s.state.mode_version))
    }) else {
        return;
    };
    let ready = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(r) = slot.as_mut() else { return false };
        if !selecting {
            if r.gesture.is_some()
                || !r.pending_drawing.is_none()
                || r.parameter_edit.dragging()
                || mask_confirmation_open()
            {
                return false;
            }
            finish_text_edit_registry(r, true);
            r.finish_style_edit();
            r.close_panel();
        }
        let point = (r.lifecycle.toolbar_cursor_position)().unwrap_or_default();
        FLOW.with(|s| {
            s.borrow_mut().ocr_context = Some(OcrFeedbackContext {
                prepare: r.prepare,
                lifecycle: r.lifecycle.clone(),
                bounds: Rect {
                    left: point.x,
                    top: point.y,
                    right: point.x.saturating_add(1),
                    bottom: point.y.saturating_add(1),
                },
            })
        });
        true
    });
    if ready {
        emit(ScreenshotEvent::RecognizeMask {
            session,
            version,
            output: if view {
                lexift_core::domain::ocr::Output::View
            } else {
                lexift_core::domain::ocr::Output::Copy
            },
        });
    }
}

pub(super) fn recognizing() -> bool {
    (recording::active() && !recording::can_annotate())
        || image_resize::busy()
        || image_transform::busy()
        || editor_ocr::busy()
        || long::busy()
        || FLOW.with(|s| {
            matches!(
                s.borrow().state.phase,
                ScreenshotPhase::Recognizing | ScreenshotPhase::Refreshing
            )
        })
}
/// Freeze only crop identity here; OCR pixels are owned by the App capture session.
pub(super) fn recognize_text() {
    request_recognition(false);
}

pub(super) fn request_recognition(view: bool) {
    if refresh::held_active() {
        return;
    }
    if masked_editing() {
        request_mask_recognition(view, false);
        return;
    }
    if long::image_editing() {
        if !view {
            editor_ocr::request();
        }
        return;
    }
    if image_crop::active() {
        return;
    }
    if long::busy() {
        return;
    }
    if FLOW.with(|s| s.borrow().state.phase != ScreenshotPhase::Editing) {
        return;
    }
    keyboard::commit_current();
    let request = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        let editing = r
            .screenshot
            .as_ref()
            .filter(|e| e.pin.is_none() && !e.region.dragging())?;
        let (id, bounds) = (editing.id, editing.region.bounds()?);
        // The invoking toolbar selects the feedback display even for cross-screen crops.
        let main = r.toolbar_state.main.get()?;
        let p = main.window().position();
        let size = main.window().size();
        let anchor = Rect {
            left: p.x,
            top: p.y,
            right: p.x + size.width as i32,
            bottom: p.y + size.height as i32,
        };
        let point = (r.lifecycle.toolbar_cursor_position)()
            .filter(|p| {
                p.x >= anchor.left && p.x < anchor.right && p.y >= anchor.top && p.y < anchor.bottom
            })
            .unwrap_or(Point {
                x: anchor.left + (anchor.right - anchor.left) / 2,
                y: anchor.top + (anchor.bottom - anchor.top) / 2,
            });
        let context = OcrFeedbackContext {
            prepare: r.prepare,
            lifecycle: r.lifecycle.clone(),
            bounds: Rect {
                left: point.x,
                top: point.y,
                right: point.x.saturating_add(1),
                bottom: point.y.saturating_add(1),
            },
        };
        size_input::close(r);
        finish_text_edit_registry(r, true);
        cancel_active_gesture(r);
        r.finish_style_edit();
        r.close_watermark_input();
        r.close_panel();
        deselect_object(r);
        FLOW.with(|s| s.borrow_mut().ocr_context = Some(context));
        Some(if view {
            ScreenshotEvent::ViewRecognition {
                session: id,
                bounds,
            }
        } else {
            ScreenshotEvent::Recognize {
                session: id,
                bounds,
            }
        })
    });
    if let Some(event) = request {
        // Block queued input immediately, before the Core snapshot returns through the UI queue.
        FLOW.with(|s| s.borrow_mut().state.phase = ScreenshotPhase::Recognizing);
        emit(event);
    }
}
pub(super) fn output(kind: ScreenshotOutput) {
    output_image(kind, None);
}

pub(super) fn output_window_draft(
    kind: ScreenshotOutput,
    edit_request: u64,
    target: lexift_core::domain::screenshot_windows::DraftOutput,
) {
    // Refresh the confirmed controls even if the output is rejected or cancelled.
    REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            mask_adjust::sync(r);
            r.queue_render();
        }
    });
    output_image(kind, Some((edit_request, target)));
}

fn output_image(
    kind: ScreenshotOutput,
    window_draft: Option<(u64, lexift_core::domain::screenshot_windows::DraftOutput)>,
) {
    if refresh::held_active()
        || mask_adjust::active()
        || rounding::style_dragging()
        || image_resize::busy()
        || image_transform::busy()
        || editor_ocr::busy()
    {
        return;
    }
    if history_editor::active() {
        history_editor::output(kind);
        return;
    }
    if image_crop::active() {
        return;
    }
    if long::busy() && !long::frozen() {
        return;
    }
    REGISTRY.with(|s| {
        if let Some(r) = s.borrow_mut().as_mut() {
            size_input::close(r);
            rounding::close_radius(r);
        }
    });
    keyboard::commit_current();
    let state = FLOW.with(|s| s.borrow().state.clone());
    if state.phase != ScreenshotPhase::Editing
        || state
            .masked_edit
            .as_ref()
            .is_some_and(|e| !e.freehand_presentation.output_available())
        || FLOW.with(|s| s.borrow().mask_confirmation.get().is_some())
    {
        return;
    }
    if matches!(
        kind,
        ScreenshotOutput::Copy
            | ScreenshotOutput::Save
            | ScreenshotOutput::QuickSave
            | ScreenshotOutput::Pin
    ) && REGISTRY.with(|slot| {
        slot.borrow().as_ref().is_some_and(|r| {
            r.screenshot
                .as_ref()
                .is_some_and(|editing| editing.id == state.session)
                && r.gesture.is_none()
                && r.pending_drawing.polyline().is_some()
        })
    }) {
        // Output includes placed nodes. The hover endpoint belongs to the preview.
        finish_polyline();
    }
    let request = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref()?;
        let editing = r.screenshot.as_ref()?;
        if editing.id != state.session {
            return None;
        };
        let bounds = if long::image_editing() {
            r.document.session.image_crop.or(editing.region.bounds())?
        } else {
            editing.region.bounds()?
        };
        let mut snapshot = export::snapshot_at(
            r,
            bounds,
            r.canvas_state
                .canvases
                .first()?
                .window
                .window()
                .scale_factor(),
        )?;
        if long::image_editing() {
            snapshot.scale = 1.;
            snapshot.monitors = vec![(editing.region.bounds()?, 1.)];
        } else if r.document.session.image_mask.is_none() {
            Arc::get_mut(&mut snapshot.session)?.screenshot_decoration = rounding::decoration();
        }
        Some(ExportRequest {
            session: state.session,
            request: state.operation + 1,
            snapshot: Arc::new(snapshot),
        })
    });
    if let Some(request) = request {
        let event = if let Some((edit_request, target)) = window_draft {
            ScreenshotEvent::WindowDraftOutput {
                edit_request,
                target,
                kind,
                request,
            }
        } else {
            ScreenshotEvent::Output {
                session: state.session,
                operation: request.request,
                kind,
                request,
            }
        };
        emit(event);
    }
}
pub(super) fn pointer(r: &mut Registry, index: usize, event: i32, x: f32, y: f32) -> bool {
    if mask_adjust::pointer(r, index, event, x, y) || rounding::pointer(r, index, event, x, y) {
        return true;
    }
    if recording::active() {
        return !recording::can_annotate() || r.document.mode.is_mouse();
    }
    if recognizing() || mask_confirmation_open() {
        return true;
    }
    if long::image_editing() {
        if FLOW.with(|f| f.borrow().state.phase == ScreenshotPhase::Output) {
            return true;
        }
        return r.document.mode.is_mouse();
    }
    // Keep the input host/pointer current even while the numeric popup consumes
    // gestures, so dismissed input cannot restore a hint underneath the cursor.
    if r.document.session.image_mask.is_none() {
        pointer_help(r, index, event, x, y);
    }
    if size_input::pointer(r, index, event, x, y) {
        return true;
    }
    if event == 0 {
        keyboard::finish(r);
    }
    let Some(editing) = r.screenshot.as_mut() else {
        return false;
    };
    let Some(layer) = r.canvas_state.canvases.get_mut(index) else {
        return true;
    };
    let scale = layer.scale();
    let (px, py) = editing
        .pin
        .and_then(|(id, _)| pin_editor::input_point(id, x, y))
        .unwrap_or_else(|| {
            crate::screen_interaction::screen_point(layer.bounds, (x, y), layer.input_scale())
        });
    let point = Point {
        x: px.round() as i32,
        y: py.round() as i32,
    };
    layer.last_pointer = (event != 4).then_some((px, py));
    if editing.pin.is_some() {
        if r.document.mode.is_mouse() {
            return true;
        }
        let bounds = editing.region.bounds().unwrap();
        return event == 0
            && (!r.document.session.image_contains(point)
                || point.x < bounds.left
                || point.x >= bounds.right
                || point.y < bounds.top
                || point.y >= bounds.bottom);
    }
    let output = FLOW.with(|s| s.borrow().state.phase == ScreenshotPhase::Output);
    if output {
        return true;
    }
    if r.document.session.image_mask.is_some() {
        if r.document.mode.is_mouse() {
            return mask_adjust::move_pointer(r, event, point, scale);
        }
        return FLOW.with(|s| s.borrow().mask_confirmation.get().is_some())
            || event == 0 && !r.document.session.image_contains(point);
    }
    let body = r.document.mode.is_mouse()
        && editing.region.hit(point, scale, true)
            == Some(lexift_core::domain::region_selection::RegionAdjustment::Move);
    match event {
        0 if r.document.mode.is_mouse() => {
            if click::press_editor(editing.id, point, scale, body) {
                return true;
            }
        }
        1 if editing.region.dragging() => click::move_pressed(editing.id, point),
        2 => click::release(editing.id, point),
        3 => click::clear_candidate(editing.id),
        _ => {}
    }
    let desktop = editing.desktop_bounds();
    if editing.region.dragging() {
        let keys = editing.keyboard.drag_keys;
        match event {
            1 => editing.region.update_with_keys(point, desktop, keys),
            2 => {
                editing.region.update_with_keys(point, desktop, keys);
                editing.region.finish();
                editing.keyboard.drag_keys.space = false;
            }
            3 => {
                editing.region.cancel();
                editing.keyboard.drag_keys.space = false;
            }
            _ => {}
        }
        if event == 2
            && let Some(bounds) = editing.region.bounds()
        {
            let id = editing.id;
            slint::Timer::single_shot(Duration::ZERO, move || {
                emit(ScreenshotEvent::Selected {
                    session: id,
                    bounds,
                });
            });
        }
        if matches!(event, 2 | 3) {
            queue_adjustment_toolbar(r);
        }
        return true;
    }
    let bounds = editing.region.bounds().unwrap();
    let inside = point.x >= bounds.left
        && point.x < bounds.right
        && point.y >= bounds.top
        && point.y < bounds.bottom;
    if r.document.mode.is_mouse() {
        if event == 0 && editing.region.begin(point, scale, true) {
            queue_adjustment_toolbar(r);
            return true;
        }
        return true;
    }
    event == 0 && !inside
}
fn pointer_help(r: &mut Registry, index: usize, event: i32, x: f32, y: f32) {
    let before = help_feedback(r).map(|h| (h.host, h.bounds));
    let Some(e) = r.screenshot.as_mut().filter(|e| e.pin.is_none()) else {
        return;
    };
    let Some(layer) = r.canvas_state.canvases.get(index) else {
        return;
    };
    let (px, py) =
        crate::screen_interaction::screen_point(layer.bounds, (x, y), layer.input_scale());
    let point = Point {
        x: px.round() as i32,
        y: py.round() as i32,
    };
    let picker_changed = if event == 4 {
        crate::screen_interaction::pixel_picker::location().is_some_and(|p| {
            p.x >= layer.bounds.left
                && p.x < layer.bounds.right
                && p.y >= layer.bounds.top
                && p.y < layer.bounds.bottom
        }) && crate::screen_interaction::pixel_picker::point(e.id, None)
    } else {
        crate::screen_interaction::pixel_picker::point(
            e.id,
            Some(Point {
                x: px.floor() as i32,
                y: py.floor() as i32,
            }),
        )
    };
    let host = r
        .canvas_state
        .canvases
        .iter()
        .find(|c| {
            point.x >= c.bounds.left
                && point.x < c.bounds.right
                && point.y >= c.bounds.top
                && point.y < c.bounds.bottom
        })
        .map_or(layer.bounds, |c| c.bounds);
    e.help.pointer(
        if event == 4 { layer.bounds } else { host },
        (event != 4).then_some(point),
    );
    if picker_changed || before != help_feedback(r).map(|h| (h.host, h.bounds)) {
        r.queue_render();
    }
}

/// Freeze help placement, visibility and pixels with the same geometry as the preview job.
pub(super) fn help_feedback(
    r: &Registry,
) -> Option<crate::screen_interaction::screenshot_help::Feedback> {
    if r.document.session.image_mask.is_some() {
        return None;
    }
    if long::busy() || long::image_editing() {
        return None;
    }
    use crate::screen_interaction::screenshot_help::Stage;
    let e = r.screenshot.as_ref().filter(|e| e.pin.is_none())?;
    let screens = r
        .canvas_state
        .canvases
        .iter()
        .map(|c| (c.bounds, c.scale()))
        .collect::<Vec<_>>();
    let host = e.help.host().or_else(|| screens.first().map(|s| s.0))?;
    let area = (r.lifecycle.popup_work_area)(Point {
        x: host.left,
        y: host.top,
    });
    let active = if e.region.dragging() || e.region.keyboard_adjusting() {
        e.region.bounds()
    } else {
        let bounds = gestures::display_draft(&r.gesture, &r.pending_drawing)
            .map(|o| o.bounds)
            .or_else(|| {
                r.gesture.as_ref().and_then(|_| {
                    r.document
                        .session
                        .selected
                        .and_then(|i| r.document.session.objects.get(i).map(|o| o.bounds))
                })
            })
            .or_else(|| {
                r.gesture.as_ref().and_then(|_| {
                    r.document
                        .session
                        .rectangle_erase_geometry()
                        .map(|g| g.bounds)
                })
            });
        bounds.map(|b| Rect {
            left: b.left.floor() as i32,
            top: b.top.floor() as i32,
            right: b.right.ceil() as i32,
            bottom: b.bottom.ceil() as i32,
        })
    };
    let blocked = size_input::busy(r)
        || rounding::style_open()
        || r.editor.window().is_some()
        || r.parameter_edit.dragging()
        || r.toolbar_state.watermark.get().is_some()
        || r.toolbar_state
            .panel
            .get()
            .is_some_and(|p| p.get_menu() || p.get_parameter_input_active())
        || r.toolbar_state.menus.current.is_some()
        || FLOW.with(|s| {
            let s = s.borrow();
            s.state.session != e.id || s.state.phase != ScreenshotPhase::Editing
        });
    e.help.feedback(
        &screens,
        area,
        if r.document.mode.is_mouse() {
            Stage::Mouse
        } else {
            Stage::Draw
        },
        active,
        blocked,
    )
}
/// Window/control changes need feedback even when the immutable document did not change.
pub(super) fn refresh_help(r: &mut Registry) {
    if r.screenshot.as_ref().is_some_and(|e| e.pin.is_none()) {
        r.queue_render();
    }
}
pub(super) fn picker_available(r: &Registry) -> bool {
    r.document.session.image_mask.is_none()
        && !rounding::style_open()
        && !long::busy()
        && !long::image_editing()
        && r.screenshot.as_ref().is_some_and(|e| e.pin.is_none())
        && r.document.mode.is_mouse()
        && !size_input::busy(r)
        && r.editor.window().is_none()
        && !r.parameter_edit.dragging()
        && r.toolbar_state.watermark.get().is_none()
        && r.toolbar_state.panel.get().is_none()
        && r.toolbar_state.menus.current.is_none()
        && FLOW.with(|s| s.borrow().state.phase == ScreenshotPhase::Editing)
}

pub(super) fn picker_feedback(
    r: &Registry,
) -> Option<crate::screen_interaction::pixel_picker::Feedback> {
    if !picker_available(r) {
        return None;
    }
    let screens = r
        .canvas_state
        .canvases
        .iter()
        .map(|c| (c.bounds, c.scale()))
        .collect::<Vec<_>>();
    let point = crate::screen_interaction::pixel_picker::location()?;
    crate::screen_interaction::pixel_picker::set_origin(r.screenshot.as_ref()?.region.bounds());
    let toolbar = r
        .toolbar_state
        .main
        .get()
        .map(ComponentHandle::window)
        .filter(|window| window.is_visible())
        .map(|window| {
            let position = window.position();
            let size = window.size();
            Rect {
                left: position.x,
                top: position.y,
                right: position.x + size.width as i32,
                bottom: position.y + size.height as i32,
            }
        });
    crate::screen_interaction::pixel_picker::editor_feedback(
        &screens,
        (r.lifecycle.popup_work_area)(point),
        toolbar,
    )
}
pub(super) fn cancel_region(r: &mut Registry) -> bool {
    let cancelled = r.screenshot.as_mut().is_some_and(|e| {
        e.keyboard.drag_keys.space = false;
        e.region.cancel()
    });
    if cancelled {
        queue_adjustment_toolbar(r);
    }
    cancelled
}

/// Defer native visibility changes until the pointer callback releases the Registry.
pub(super) fn queue_adjustment_toolbar(r: &mut Registry) {
    let Some(editing) = r.screenshot.as_mut().filter(|e| e.pin.is_none()) else {
        return;
    };
    editing.toolbar_adjustment = editing.toolbar_adjustment.wrapping_add(1);
    let (id, epoch, hidden) = (
        editing.id,
        editing.toolbar_adjustment,
        editing.region.dragging() || mask_adjust::moving() || mask_adjust::hidden_freehand(),
    );
    let generation = r.generation;
    let revision = r.toolbar_state.main.revision();
    r.hints.clear();
    slint::Timer::single_shot(Duration::ZERO, move || {
        let restore = REGISTRY.with(|s| {
            let mut slot = s.borrow_mut();
            let Some(r) = slot.as_mut().filter(|r| {
                r.generation == generation && r.toolbar_state.main.revision() == revision
            }) else {
                return false;
            };
            if !r.screenshot.as_ref().is_some_and(|e| {
                e.pin.is_none()
                    && e.id == id
                    && e.toolbar_adjustment == epoch
                    && (e.region.dragging()
                        || mask_adjust::moving()
                        || mask_adjust::hidden_freehand())
                        == hidden
            }) {
                return false;
            };
            r.hints.clear();
            if hidden {
                let _guards = r.pause_native_pointer_inputs();
                if let Some(main) = r.toolbar_state.main.get() {
                    let _ = main.hide();
                }
                false
            } else {
                true
            }
        });
        if restore {
            toolbar_workflow::show_main(generation, revision, 0);
        }
    });
}

/// Immutable feedback travels with the frame job; it never moves a native window.
pub(super) fn label_feedback(
    r: &Registry,
) -> Option<crate::screen_interaction::size_label::Feedback> {
    if long::busy() || long::image_editing() {
        return None;
    }
    let moved = mask_adjust::move_preview().map(|(bounds, _)| bounds);
    if r.document.session.image_mask.is_some() && moved.is_none() {
        return None;
    }
    let editing = r.screenshot.as_ref().filter(|e| e.pin.is_none())?;
    let bounds = moved.or_else(|| editing.region.bounds())?;
    let screens = r
        .canvas_state
        .canvases
        .iter()
        .map(|c| (c.bounds, c.scale()))
        .collect::<Vec<_>>();
    let area = (r.lifecycle.popup_work_area)(Point {
        x: bounds.left,
        y: bounds.top,
    });
    crate::screen_interaction::size_label::layout(bounds, &screens, area)
}

pub(crate) fn masked_output_current(session: u64, operation: u64) -> bool {
    output_current(session, operation)
        && FLOW.with(|slot| {
            let flow = slot.borrow();
            flow.state.windows.is_some()
                || flow.state.polygon.is_some()
                || flow.state.combine.is_some()
        })
}

pub(crate) fn owns_output_foreground(token: lexift_core::ports::magnifier::WindowToken) -> bool {
    REGISTRY.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|r| super::capture_exclusions(r).contains(&token))
    }) || selection_host::owns_window(token)
        || long::control_token() == Some(token)
}

pub(crate) fn output_current(session: u64, operation: u64) -> bool {
    FLOW.with(|s| {
        let s = s.borrow();
        s.state.session == session
            && s.state.operation == operation
            && s.state.phase == ScreenshotPhase::Output
    })
}

pub(crate) fn save_preview_anchor(
    session: u64,
    operation: u64,
    anchor: lexift_core::domain::geometry::Point,
) -> lexift_core::domain::geometry::Point {
    use lexift_core::domain::long_capture::workflow::Phase;
    let long = FLOW.with(|slot| {
        let flow = slot.borrow();
        if (flow.state.session, flow.state.operation) != (session, operation) {
            return None;
        }
        flow.state
            .long
            .as_ref()
            .map(|long| (long.phase, long.operation))
    });
    // Output pixels in a long image no longer share the editor's desktop coordinates.
    match long {
        Some((Phase::Editing, _)) => long::editor().map(|editor| window_center(editor.window())),
        Some((Phase::Frozen, operation)) => long::control_save_anchor(session, operation),
        _ => None,
    }
    .unwrap_or(anchor)
}

fn window_center(window: &slint::Window) -> lexift_core::domain::geometry::Point {
    let position = window.position();
    let size = window.size();
    lexift_core::domain::geometry::Point {
        x: position.x.saturating_add((size.width / 2) as i32),
        y: position.y.saturating_add((size.height / 2) as i32),
    }
}

pub(crate) fn return_save_preview_focus(
    session: u64,
    operation: u64,
    preview: lexift_core::ports::magnifier::WindowToken,
) {
    let suspended = FLOW.with(|slot| {
        let mut flow = slot.borrow_mut();
        let suspended = flow.save_editor.as_ref()?;
        ((suspended.session, suspended.operation) == (session, operation))
            .then(|| flow.save_editor.take())
            .flatten()
    });
    if let Some(suspended) = suspended {
        restore_editor_after_save(suspended, Some(preview));
        return;
    }
    let handoff = FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        (flow.state.session == session
            && flow.state.operation == operation
            && flow.state.phase == ScreenshotPhase::Output
            && flow.state.save_preview_takes_over_capture())
        .then(|| flow.focus_return.take())
        .flatten()
    });
    if let Some(handoff) = handoff {
        handoff(preview);
    }
}

/// Keep the editor document and viewport alive behind the save preview.
fn suspend_editor_for_save(session: u64, operation: u64) {
    let Some(editor) = long::editor().filter(|editor| editor.window().is_visible()) else {
        return;
    };
    let surfaces = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot
            .as_ref()
            .filter(|r| r.screenshot.as_ref().is_some_and(|e| e.id == session))?;
        let main = &r.toolbar_state.main;
        let toolbar = main
            .get()
            .filter(|toolbar| toolbar.window().is_visible())
            .map(slint::ComponentHandle::clone_strong);
        Some((r.generation, main.revision(), toolbar))
    });
    let Some((generation, toolbar_revision, toolbar)) = surfaces else {
        return;
    };
    FLOW.with(|slot| {
        slot.borrow_mut().save_editor = Some(SaveEditorSurfaces {
            session,
            operation,
            generation,
            toolbar: toolbar.as_ref().map(|_| toolbar_revision),
            editor: editor.as_weak(),
        });
    });
    if let Some(toolbar) = toolbar {
        let _ = toolbar.hide();
    }
    let _ = editor.hide();
}

fn restore_editor_after_save(
    suspended: SaveEditorSurfaces,
    preview: Option<lexift_core::ports::magnifier::WindowToken>,
) {
    let Some(editor) = suspended.editor.upgrade() else {
        return;
    };
    if !long::editor().is_some_and(|current| std::ptr::eq(current.window(), editor.window())) {
        return;
    }
    let surfaces = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        let r = slot.as_ref().filter(|r| {
            r.generation == suspended.generation
                && r.screenshot
                    .as_ref()
                    .is_some_and(|e| e.id == suspended.session)
        })?;
        let main = &r.toolbar_state.main;
        let toolbar = (suspended.toolbar == Some(main.revision()))
            .then(|| main.get())
            .flatten()
            .map(slint::ComponentHandle::clone_strong);
        Some((toolbar, r.lifecycle.clone()))
    });
    let Some((toolbar, lifecycle)) = surfaces else {
        return;
    };
    if editor.show().is_err() {
        return;
    }
    if let Some(toolbar) = toolbar {
        let _ = toolbar.show();
    }
    if let Some(preview) = preview
        && lifecycle
            .annotation_foreground
            .as_ref()
            .and_then(|read| read())
            == Some(preview)
    {
        editor.invoke_focus_input();
        (lifecycle.activate_user_requested_window)(editor.window());
    }
}

fn show_ocr_feedback(id: u64) {
    let context = FLOW.with(|slot| {
        let mut s = slot.borrow_mut();
        if s.state.session != id
            || !(s.state.phase == ScreenshotPhase::Idle
                || matches!(
                    s.state.phase,
                    ScreenshotPhase::Selecting | ScreenshotPhase::Editing
                ) && s.state.confirmed_mask().is_some()
                || s.state.phase == ScreenshotPhase::Editing
                    && s.state.ocr_output == lexift_core::domain::ocr::Output::View)
        {
            return None;
        }
        let OcrFeedbackContext {
            prepare,
            lifecycle,
            bounds,
        } = s.ocr_context.take()?;
        let outcome = s.state.ocr_result?;
        s.toast_timer.stop();
        s.toast.clear();
        let toast =
            crate::screen_interaction::create(&lifecycle, crate::ScreenshotToastWindow::new)
                .ok()?;
        crate::theme::apply(&toast);
        toast.set_message(crate::i18n::tr(outcome.message()).into());
        toast.set_passive(true);
        toast.set_error(outcome != lexift_core::domain::screenshot::OcrOutcome::Copied);
        s.toast_operation = None;
        s.toast.open(toast);
        Some((prepare, lifecycle, bounds, s.toast.revision()))
    });
    if let Some((prepare, lifecycle, bounds, revision)) = context {
        show_toast(id, bounds, prepare, lifecycle, true, revision, 0);
    }
}

fn show_feedback(state: &ScreenshotState) {
    if !FLOW.with(|f| {
        let f = f.borrow();
        f.state.session == state.session
            && f.state.operation == state.operation
            && f.state.phase == state.phase
            && f.state.error == state.error
    }) {
        return;
    }
    if state.phase == ScreenshotPhase::Refreshing {
        return;
    }
    if state.error.as_deref() == Some("Display layout changed. Reselect the screenshot region.")
        && let Some(point) =
            REGISTRY.with(|r| (r.borrow().as_ref()?.lifecycle.toolbar_cursor_position)())
    {
        crate::bridge::image_history::show_passive_feedback(
            point,
            "Display layout changed. Reselect the screenshot region.",
            true,
        );
        return;
    }
    let passive = matches!(
        state.phase,
        ScreenshotPhase::Selecting | ScreenshotPhase::Recording
    ) || FLOW
        .with(|f| f.borrow().refresh_feedback == Some((state.session, state.operation)));
    let Some(message) = state.error.as_ref() else {
        return;
    };
    let context = REGISTRY.with(|s| {
        let s = s.borrow();
        let r = s.as_ref()?;
        let bounds = if let Some(window) = r.toolbar_state.main.get() {
            let p = window.window().position();
            let size = window.window().size();
            Rect {
                left: p.x,
                top: p.y,
                right: p.x + size.width as i32,
                bottom: p.y + size.height as i32,
            }
        } else if state.phase == ScreenshotPhase::Recording {
            recording::preview::feedback_bounds()
                .or_else(|| state.recording.as_ref().map(|r| r.monitor))?
        } else if state.phase == ScreenshotPhase::Selecting {
            let point = (r.lifecycle.toolbar_cursor_position)()?;
            Rect {
                left: point.x,
                top: point.y,
                right: point.x.saturating_add(1),
                bottom: point.y.saturating_add(1),
            }
        } else {
            return None;
        };
        Some((r.prepare, r.lifecycle.clone(), bounds))
    });
    let Some((prepare, lifecycle, bounds)) = context else {
        return;
    };
    FLOW.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.state.session != state.session {
            return;
        };
        slot.toast.clear();
        let Ok(toast) =
            crate::screen_interaction::create(&lifecycle, crate::ScreenshotToastWindow::new)
        else {
            return;
        };
        crate::theme::apply(&toast);
        toast.set_message(crate::i18n::error(message).into());
        toast.set_passive(passive);
        toast.set_error(true);
        toast.on_dismissed(|| {
            slint::Timer::single_shot(Duration::ZERO, || {
                FLOW.with(|s| s.borrow_mut().toast.clear())
            })
        });
        slot.toast_operation = None;
        slot.toast.open(toast);
    });
    let revision = FLOW.with(|s| s.borrow().toast.revision());
    show_toast(
        state.session,
        bounds,
        prepare,
        lifecycle,
        passive,
        revision,
        0,
    );
}
/// Long capture borrows the passive screen toast, with an independent operation guard.
fn clear_long_feedback() {
    FLOW.with(|slot| {
        let mut s = slot.borrow_mut();
        if s.toast_operation.take().is_some() {
            s.toast_timer.stop();
            s.toast.clear();
        }
    });
}
fn show_long_feedback(session: u64, operation: u64, message: &str, error: bool) {
    let context = REGISTRY.with(|s| {
        let s = s.borrow();
        let r = s.as_ref()?;
        let bounds = long::source_area()?;
        let toast =
            crate::screen_interaction::create(&r.lifecycle, crate::ScreenshotToastWindow::new)
                .ok()?;
        crate::theme::apply(&toast);
        toast.set_message(
            if error {
                crate::i18n::error(message)
            } else {
                crate::i18n::tr(message)
            }
            .into(),
        );
        toast.set_passive(true);
        toast.set_error(error);
        // Register the toast below the live control owner before its first visible frame.
        Some((r.prepare, r.lifecycle.clone(), bounds, toast))
    });
    let Some((prepare, lifecycle, bounds, toast)) = context else {
        return;
    };
    // Native ownership must be assigned after preparation has materialized the HWND.
    let revision = FLOW.with(|slot| {
        let mut s = slot.borrow_mut();
        if s.state.session != session
            || s.state.phase != ScreenshotPhase::Editing
            || !s.state.long.as_ref().is_some_and(|l| {
                l.operation == operation
                    && l.phase != lexift_core::domain::long_capture::workflow::Phase::Editing
            })
        {
            return None;
        }
        s.toast_timer.stop();
        s.toast.clear();
        s.toast_operation = Some(operation);
        Some(s.toast.open(toast))
    });
    if let Some(revision) = revision {
        show_toast(session, bounds, prepare, lifecycle, true, revision, 0);
    }
}
fn show_toast(
    id: u64,
    bounds: Rect,
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    lifecycle: WindowLifecycleCallbacks,
    ocr: bool,
    revision: u64,
    attempt: u8,
) {
    FLOW.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.state.session != id || slot.toast.revision() != revision {
            return;
        };
        let Some(toast) = slot.toast.get() else {
            return;
        };
        if let Some(operation) = slot.toast_operation
            && (slot.state.phase != ScreenshotPhase::Editing
                || !slot.state.long.as_ref().is_some_and(|l| {
                    l.operation == operation
                        && l.phase != lexift_core::domain::long_capture::workflow::Phase::Editing
                }))
        {
            slot.toast.clear();
            return;
        }
        if ocr
            && let Some(area) = (lifecycle.popup_work_area)(Point {
                x: bounds.left,
                y: bounds.top,
            })
        {
            // Establish the destination monitor before measuring logical toast content.
            toast.window().set_position(slint::PhysicalPosition::new(
                area.left + (area.right - area.left) / 2,
                area.bottom - 250,
            ));
        }
        match prepare(toast.window()) {
            PassiveWindowPreparation::Ready => {
                if let Some(operation) = slot.toast_operation {
                    let attached = REGISTRY.with(|r| {
                        r.borrow().as_ref().is_some_and(|r| {
                            long::attach_notification(r, toast.window(), id, operation)
                        })
                    });
                    if !attached {
                        slot.toast.clear();
                        return;
                    }
                }
                let area = (lifecycle.popup_work_area)(Point {
                    x: bounds.left,
                    y: bounds.top,
                });
                if ocr && (area.is_none() || !(lifecycle.configure_hint_window)(toast.window())) {
                    slot.toast.clear();
                    return;
                }
                let toast = toast.as_weak();
                slot.toast.prepare_after(Duration::ZERO, move || {
                    if let Some(toast) = toast.upgrade() {
                        let lifecycle = lifecycle.clone();
                        crate::screen_interaction::toast::prepare(
                            &toast,
                            crate::screen_interaction::toast::Placement::ScreenshotFeedback(
                                bounds, area, ocr,
                            ),
                            move |ready| finish_toast(id, revision, lifecycle.clone(), ocr, ready),
                        );
                    }
                });
            }
            PassiveWindowPreparation::Pending if attempt < 20 => {
                slot.toast
                    .prepare_after(Duration::from_millis(16), move || {
                        show_toast(
                            id,
                            bounds,
                            prepare,
                            lifecycle.clone(),
                            ocr,
                            revision,
                            attempt + 1,
                        )
                    })
            }
            _ => slot.toast.clear(),
        }
    });
}

fn finish_toast(
    id: u64,
    revision: u64,
    lifecycle: WindowLifecycleCallbacks,
    passive: bool,
    ready: bool,
) {
    FLOW.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.state.session != id || slot.toast.revision() != revision {
            return;
        }
        let Some(toast) = slot.toast.get() else {
            return;
        };
        let shown = ready
            && if slot.toast_operation.is_some() {
                hints::show_capture_feedback(&lifecycle, toast.window())
            } else {
                toast.show().is_ok()
            };
        if !shown {
            slot.toast.clear();
            return;
        }
        slot.toast_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_secs(if passive { 3 } else { 5 }),
            move || {
                FLOW.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    if slot.state.session == id && slot.toast.revision() == revision {
                        slot.toast.clear();
                    }
                })
            },
        );
    });
}

pub(super) fn toolbar_ready(generation: u64, revision: u64) {
    let live = REGISTRY.with(|s| {
        s.borrow().as_ref().is_some_and(|r| {
            r.generation == generation
                && r.toolbar_state.main.revision() == revision
                && r.toolbar_state.main.get().is_some()
        })
    });
    if !live {
        return;
    }
    let session = FLOW.with(|s| s.borrow().state.session);
    click::flush(session);
    let state = FLOW.with(|s| {
        let s = s.borrow();
        if s.state.error.is_some() && s.state.long.is_none() && s.toast.get().is_none() {
            Some(s.state.clone())
        } else {
            None
        }
    });
    if let Some(state) = state {
        slint::Timer::single_shot(Duration::ZERO, move || show_feedback(&state));
    }
}

pub(super) fn sync_region_feedback(r: &mut Registry) {
    if long::busy() || long::image_editing() {
        return;
    }
    position_region_toolbar(r, false);
    mask_adjust::sync(r);
}

/// The sole screenshot toolbar placement path, used before show and for live crop feedback.
/// Forced preparation bypasses cached placement after native window preparation or DPI changes.
pub(super) fn position_region_toolbar(r: &mut Registry, force: bool) -> bool {
    if recording::active() || long::busy() || long::image_editing() {
        return true;
    }
    let Some(editing) = r.screenshot.as_ref().filter(|e| e.pin.is_none()) else {
        return false;
    };
    let Some(bounds) = editing.region.bounds() else {
        return true;
    };
    if r.toolbar_state.toolbar_drag.is_some() || editing.region.keyboard_adjusting() {
        return true;
    }
    let Some(main) = r.toolbar_state.main.get() else {
        return true;
    };
    let size = main.window().size();
    let area = (r.lifecycle.popup_work_area)(Point {
        x: bounds.left,
        y: bounds.bottom,
    });
    let point = region_toolbar_position(bounds, size, area, main.window().scale_factor());
    let placement = (point, size);
    if force || editing.feedback_placement != Some(placement) {
        let _guards = r.pause_native_pointer_inputs();
        main.window()
            .set_position(slint::PhysicalPosition::new(point.x, point.y));
        r.screenshot.as_mut().unwrap().feedback_placement = Some(placement);
    }
    true
}

/// Place the movable toolbar independently of the crop caption.
fn region_toolbar_position(
    bounds: Rect,
    size: slint::PhysicalSize,
    area: Option<Rect>,
    scale: f32,
) -> Point {
    placement::place_toolbar_popup(
        bounds,
        size.width,
        size.height,
        area,
        (8. * scale) as i32,
        placement::Side::After,
    )
}

#[cfg(test)]
#[path = "screenshot_tests.rs"]
mod tests;

#[cfg(debug_assertions)]
pub(super) fn diagnostic_state() -> ScreenshotState {
    FLOW.with(|s| s.borrow().state.clone())
}

thread_local! {
    static WINDOW_PIN_AVAILABLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WINDOW_PIN_AT_AVAILABLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WINDOW_PIN_MASK_AVAILABLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn sync_window_pin(state: &lexift_core::AppState) {
    WINDOW_PIN_AVAILABLE.set(lexift_core::domain::pinned_image::live::available(state));
    WINDOW_PIN_AT_AVAILABLE.set(lexift_core::domain::pinned_image::live::available_at(state));
    WINDOW_PIN_MASK_AVAILABLE.set(lexift_core::domain::pinned_image::live::available_mask(
        state,
    ));
}

fn window_pin_available() -> bool {
    WINDOW_PIN_AVAILABLE.get()
}

pub(crate) fn request_window_pin_at(session: u64, point: Point) {
    if WINDOW_PIN_AT_AVAILABLE.get() {
        super::emit_pin(lexift_core::domain::pinned_image::Event::Live(
            lexift_core::domain::pinned_image::live::Event::StartAt { session, point },
        ));
    }
}

pub(crate) fn request_window_pin_mask(session: u64, version: u64) {
    if WINDOW_PIN_MASK_AVAILABLE.get() {
        super::emit_pin(lexift_core::domain::pinned_image::Event::Live(
            lexift_core::domain::pinned_image::live::Event::StartMask { session, version },
        ));
    }
}

pub(crate) fn window_pin_anchor(session: u64, operation: u64) -> Option<Point> {
    if !output_current(session, operation) {
        return None;
    }
    FLOW.with(|f| {
        let flow = f.borrow();
        let bounds = flow
            .state
            .bounds
            .or_else(|| flow.state.confirmed_mask()?.bounds());
        bounds.map(|b| Point {
            x: b.left,
            y: b.top,
        })
    })
}

fn request_window_pin(confirm_annotations: bool) {
    if !window_pin_available() {
        return;
    }
    keyboard::commit_current();
    let candidate = REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let r = r.as_mut()?;
        if r.gesture.is_some() || r.screenshot.as_ref()?.region.dragging() {
            return None;
        }
        finish_text_edit_registry(r, true);
        r.finish_style_edit();
        r.close_watermark_input();
        r.close_panel();
        size_input::close(r);
        let editor = r.screenshot.as_ref()?;
        Some((
            editor.id,
            editor.region.bounds()?,
            confirm_annotations && r.document.session.has_content(),
        ))
    });
    if let Some((session, bounds, confirm)) = candidate {
        if confirm {
            long::open_confirmation(session, bounds, true);
        } else {
            start_window_pin(session);
        }
    }
}

fn start_window_pin(session: u64) {
    if !window_pin_available() {
        return;
    }
    super::emit_pin(lexift_core::domain::pinned_image::Event::Live(
        lexift_core::domain::pinned_image::live::Event::Start { session },
    ));
}

pub(super) fn save_preset() {
    keyboard::commit_current();
    let bounds = REGISTRY.with(|r| {
        let r = r.borrow();
        let r = r.as_ref()?;
        let editor = r.screenshot.as_ref()?;
        (r.gesture.is_none() && !editor.region.dragging())
            .then(|| editor.region.bounds())
            .flatten()
    });
    let region = FLOW.with(|f| {
        let f = f.borrow();
        if !f.state.editable() || f.state.long.is_some() {
            return None;
        }
        Some(lexift_core::domain::screenshot::LastRegion {
            bounds: bounds?,
            layout: f.state.layout.clone(),
        })
    });
    if let Some(region) = region {
        crate::bridge::screenshot_presets::open(Some(region));
    }
}

//! Temporary capture visibility and one-version presentation; never closes the document.
use super::*;
use lexift_core::ports::magnifier::WindowToken;
use lexift_core::{
    Error, Result,
    domain::screenshot::refresh::{Event, Stage},
};
use std::cell::Cell;

struct Context {
    session: u64,
    operation: u64,
    generation: u64,
    canvases: Vec<u64>,
    old_frames: Arc<Vec<CapturedRegion>>,
    old_capture: Arc<ScreenCaptureFrame>,
    feedback: Vec<super::super::frame::PresentedFrame>,
    revision: Option<u64>,
    started: Instant,
    held: bool,
    await_pins: bool,
}

#[derive(Clone, Copy)]
struct HeldRefresh {
    session: u64,
    owner: u64,
    operation: Option<u64>,
    down: bool,
    presented: bool,
    click_pending: bool,
    pins_revealed: bool,
}

thread_local! { static HELD: Cell<Option<HeldRefresh>> = const { Cell::new(None) }; }
thread_local! {static BUILDING:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};}
pub(in crate::annotation) fn render_allowed() -> bool {
    BUILDING.get() || FLOW.with(|f| f.borrow().state.phase != ScreenshotPhase::Refreshing)
}
thread_local! {static CONTEXT:RefCell<Option<Context>>=const {RefCell::new(None)};}
type CaptureReady = Box<dyn FnOnce(Result<()>) + Send>;
struct PinDrawWait {
    session: u64,
    operation: u64,
    pending: Vec<WindowToken>,
    ready: CaptureReady,
    timeout: slint::Timer,
}
thread_local! {static PIN_DRAW: RefCell<Option<PinDrawWait>> = const { RefCell::new(None) };}

/// A visible pin can still have an empty compositor surface after ShowWindow.
/// Start capture only after the temporarily revealed windows have redrawn.
pub(crate) fn suspend_with_ready(session: u64, operation: u64, ready: CaptureReady) {
    if let Err(error) = suspend(session, operation) {
        ready(Err(error));
        return;
    }
    let await_pins = CONTEXT.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|context| context.await_pins)
    });
    let pending = if await_pins {
        crate::pinned_screenshot::request_capture_redraws()
    } else {
        Vec::new()
    };
    if pending.is_empty() {
        ready(Ok(()));
        return;
    }
    let timeout = slint::Timer::default();
    timeout.start(
        slint::TimerMode::SingleShot,
        Duration::from_secs(2),
        move || {
            if let Some(wait) = take_pin_draw(session, operation) {
                (wait.ready)(Err(Error::new("Screenshot refresh failed")));
            }
        },
    );
    PIN_DRAW.with(|slot| {
        *slot.borrow_mut() = Some(PinDrawWait {
            session,
            operation,
            pending,
            ready,
            timeout,
        })
    });
}

fn take_pin_draw(session: u64, operation: u64) -> Option<PinDrawWait> {
    PIN_DRAW.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|wait| wait.session == session && wait.operation == operation)
        {
            let wait = slot.take().unwrap();
            wait.timeout.stop();
            Some(wait)
        } else {
            None
        }
    })
}

pub(crate) fn waiting_for_pin_redraw() -> bool {
    PIN_DRAW.with(|wait| wait.borrow().is_some())
}

pub(crate) fn pin_redraw_requested(window: WindowToken) {
    let identity = PIN_DRAW.with(|slot| {
        let slot = slot.borrow();
        let wait = slot
            .as_ref()
            .filter(|wait| wait.pending.contains(&window))?;
        Some((wait.session, wait.operation))
    });
    if let Some((session, operation)) = identity {
        // The native event arrives before the backend draws. Finish on the
        // following event-loop turn, then the capture worker fences DWM.
        slint::Timer::single_shot(Duration::ZERO, move || {
            let done = PIN_DRAW.with(|slot| {
                let mut slot = slot.borrow_mut();
                let Some(wait) = slot
                    .as_mut()
                    .filter(|wait| wait.session == session && wait.operation == operation)
                else {
                    return false;
                };
                wait.pending.retain(|&candidate| candidate != window);
                wait.pending.is_empty()
            });
            if done && let Some(wait) = take_pin_draw(session, operation) {
                (wait.ready)(Ok(()));
            }
        });
    }
}

fn send(e: Event) {
    emit(ScreenshotEvent::Refresh(e));
}
pub(crate) fn clear() {
    PIN_DRAW.with(|slot| slot.borrow_mut().take());
    retire_hold();
    if let Some(context) = CONTEXT.with(|s| s.borrow_mut().take()) {
        if !context.held {
            hide_capture_pins(context.session);
        }
        REGISTRY.with(|slot| {
            if let Some(r) = slot
                .borrow()
                .as_ref()
                .filter(|r| r.generation == context.generation)
            {
                set_capture_exclusion(r, false);
            }
        });
    }
}

pub(super) fn held_active() -> bool {
    HELD.get().is_some()
}

pub(super) fn begin_hold(r: &Registry, owner: u64) {
    let Some(editor) = r.screenshot.as_ref().filter(|_| available(r)) else {
        return;
    };
    if HELD.get().is_some() {
        return;
    }
    HELD.set(Some(HeldRefresh {
        session: editor.id,
        owner,
        operation: None,
        down: true,
        presented: false,
        click_pending: false,
        pins_revealed: false,
    }));
    schedule_held(editor.id);
}

pub(in crate::annotation) fn held_pointer(index: usize, event: i32) -> bool {
    let Some(mut held) = HELD.get() else {
        return false;
    };
    if matches!(event, 2 | 3)
        && REGISTRY.with(|slot| {
            slot.borrow().as_ref().is_some_and(|r| {
                r.screenshot.as_ref().is_some_and(|e| e.id == held.session)
                    && r.canvas_state
                        .canvases
                        .get(index)
                        .is_some_and(|c| c.revision() == held.owner)
            })
        })
    {
        held.down = false;
        held.click_pending = event == 2 && !held.presented;
        if let Some(operation) = held.operation {
            HELD.set(Some(held));
            send(Event::HeldReleased(held.session, operation));
        } else {
            retire_hold();
            if held.click_pending {
                schedule_click(held.session);
            }
        }
    }
    true
}

fn schedule_held(session: u64) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        if HELD
            .get()
            .is_some_and(|held| held.session == session && held.operation.is_none() && held.down)
        {
            request_frame(true);
        }
    });
}

fn schedule_click(session: u64) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        if FLOW.with(|flow| flow.borrow().state.session == session) {
            request();
        }
    });
}

fn retire_hold() {
    if let Some(held) = HELD.take().filter(|held| held.pins_revealed) {
        hide_capture_pins(held.session);
    }
}

fn hide_capture_pins(session: u64) {
    crate::pinned_screenshot::capture_visibility(false);
    if !set_refresh_order(session, false) {
        tracing::debug!(session, "Screenshot refresh order already retired");
    }
}

fn held_finished(session: u64, operation: u64, success: bool) {
    let Some(mut held) = HELD
        .get()
        .filter(|h| h.session == session && h.operation == Some(operation))
    else {
        return;
    };
    if success && held.down {
        held.operation = None;
        HELD.set(Some(held));
        schedule_held(session);
    } else {
        retire_hold();
        if !success && held.click_pending {
            // A tap runs one complete refresh even if released before the
            // first held frame can be presented.
            schedule_click(session);
        }
    }
}
fn current(r: &Registry, session: u64, operation: u64) -> bool {
    CONTEXT.with(|s| {
        s.borrow().as_ref().is_some_and(|c| {
            c.session == session
                && c.operation == operation
                && c.generation == r.generation
                && r.screenshot.as_ref().is_some_and(|e| e.id == session)
                && r.canvas_state
                    .canvases
                    .iter()
                    .map(|c| c.revision())
                    .eq(c.canvases.iter().copied())
        })
    })
}
pub(super) fn available(r: &Registry) -> bool {
    FLOW.with(|f| {
        let f = f.borrow();
        f.state.phase == ScreenshotPhase::Editing
            && f.state.long.is_none()
            && f.state.history_position.is_none()
            && f.state.history_request.is_none()
            && f.state.history_presenting.is_none()
    }) && r
        .screenshot
        .as_ref()
        .is_some_and(|e| e.pin.is_none() && !e.region.dragging())
        && r.gesture.is_none()
        && r.pending_drawing.is_none()
        && r.toolbar_state.toolbar_drag.is_none()
        && !r.export.pending()
        && !rounding::style_dragging()
        && !image_transform::busy()
        && !image_crop::active()
}
pub(in crate::annotation) fn request() {
    if HELD.get().is_none() {
        request_frame(false);
    }
}

fn request_frame(held: bool) {
    let allowed = REGISTRY.with(|s| s.borrow().as_ref().is_some_and(available));
    if !allowed {
        if held {
            retire_hold();
        }
        return;
    }
    FLOW.with(|f| {
        let mut f = f.borrow_mut();
        f.toast_timer.stop();
        f.toast.clear();
    });
    keyboard::commit_current();
    let request = REGISTRY.with(|s| {
        let mut s = s.borrow_mut();
        let r = s.as_mut()?;
        if !available(r) {
            return None;
        }
        finish_text_edit_registry(r, true);
        r.finish_style_edit();
        size_input::close(r);
        r.close_panel();
        r.close_watermark_input();
        let e = r.screenshot.as_ref()?;
        let snapshot = export::snapshot_at(
            r,
            e.region.bounds()?,
            r.canvas_state.canvases.first()?.scale(),
        )?;
        Some(ExportRequest {
            session: e.id,
            request: FLOW.with(|f| f.borrow().state.operation + 1),
            snapshot: Arc::new(snapshot),
        })
    });
    if let Some(request) = request {
        if held {
            HELD.set(HELD.get().map(|mut state| {
                state.operation = Some(request.request);
                state
            }));
            send(Event::HeldRequested(request));
        } else {
            send(Event::Requested(request));
        }
    } else if held {
        retire_hold();
    }
}
fn set_capture_exclusion(r: &Registry, excluded: bool) -> bool {
    // Visit every view even when one failed, so restoration still clears the others.
    capture_views(r).fold(true, |ok, window| {
        (r.lifecycle.set_view_capture_exclusion)(window, excluded) & ok
    })
}

fn capture_views(r: &Registry) -> impl Iterator<Item = &slint::Window> {
    r.canvas_state
        .canvases
        .iter()
        .map(|c| c.window.window())
        .chain(r.toolbar_state.main.get().map(ComponentHandle::window))
}

fn reveal_pins_behind_editor(session: u64, operation: u64) -> bool {
    let Some(mut held) = HELD
        .get()
        .filter(|h| h.session == session && h.operation == Some(operation))
    else {
        return false;
    };
    if held.pins_revealed {
        return true;
    }
    held.pins_revealed = true;
    HELD.set(Some(held));
    set_refresh_order(session, true) && crate::pinned_screenshot::capture_visibility(true)
}

fn set_refresh_order(session: u64, active: bool) -> bool {
    REGISTRY.with(|s| {
        let s = s.borrow();
        let Some(r) = s
            .as_ref()
            .filter(|r| r.screenshot.as_ref().is_some_and(|e| e.id == session))
        else {
            return false;
        };
        let views = capture_views(r)
            .map(|w| (r.lifecycle.annotation_window_token)(w))
            .collect::<Option<Vec<_>>>();
        views.is_some_and(|views| (r.lifecycle.order_screenshot_refresh_views)(&views, active))
    })
}

pub(crate) fn suspend(session: u64, operation: u64) -> Result<()> {
    let result = REGISTRY.with(|s| {
        let mut s = s.borrow_mut();
        let r = s
            .as_mut()
            .ok_or_else(|| Error::new("Screenshot refresh failed"))?;
        let state = FLOW.with(|f| f.borrow().state.clone());
        let pending = state
            .refresh
            .as_ref()
            .filter(|p| {
                state.session == session && p.operation == operation && p.stage == Stage::Suspending
            })
            .ok_or_else(|| Error::new("Screenshot refresh cancelled"))?;
        let held = pending.held;
        let await_pins = !held || !HELD.get().is_some_and(|h| h.pins_revealed);
        let e = r
            .screenshot
            .as_ref()
            .filter(|e| e.id == session && e.pin.is_none())
            .ok_or_else(|| Error::new("Screenshot refresh failed"))?;
        if r.gesture.is_some() || e.region.dragging() {
            return Err(Error::new("Screenshot refresh failed"));
        }
        if !lexift_core::domain::screenshot::refresh::layout_matches(
            &pending.request.snapshot.monitors,
            &(r.lifecycle.screenshot_displays)(),
        ) {
            return Err(Error::new(
                "Display layout changed. Start a new screenshot.",
            ));
        }
        CONTEXT.with(|s| {
            *s.borrow_mut() = Some(Context {
                session,
                operation,
                generation: r.generation,
                canvases: r
                    .canvas_state
                    .canvases
                    .iter()
                    .map(|c| c.revision())
                    .collect(),
                old_frames: e.frames.clone(),
                old_capture: e.capture.clone(),
                feedback: Vec::new(),
                revision: None,
                started: Instant::now(),
                held,
                await_pins,
            })
        });
        if !set_capture_exclusion(r, true) {
            return Err(Error::new("Screenshot refresh failed"));
        }
        r.hints.clear();
        r.close_panel();
        r.render_state.frame_tasks.cancel_render();
        if let Some(e) = r.screenshot.as_mut() {
            e.accepted_after = e.revision + 1;
            if let Some(p) = &e.preview {
                p.retire_before(e.accepted_after);
            }
        }
        CONTEXT.with(|slot| {
            slot.borrow_mut().as_mut().unwrap().feedback = r
                .canvas_state
                .canvases
                .iter_mut()
                .map(|canvas| std::mem::take(&mut canvas.presented))
                .collect();
        });
        Ok(())
    });
    result?;
    let held = CONTEXT.with(|s| s.borrow().as_ref().is_some_and(|c| c.held));
    let ready = if held {
        reveal_pins_behind_editor(session, operation)
    } else {
        set_refresh_order(session, true) && crate::pinned_screenshot::capture_visibility(true)
    };
    ready
        .then_some(())
        .ok_or_else(|| Error::new("Screenshot refresh failed"))
}
pub(crate) fn install(
    session: u64,
    operation: u64,
    frames: Arc<Vec<CapturedRegion>>,
    rollback: bool,
) {
    let active = FLOW.with(|f| {
        let f = f.borrow();
        f.state.session == session
            && f.state
                .refresh
                .as_ref()
                .filter(|p| {
                    p.operation == operation
                        && p.stage
                            == if rollback {
                                Stage::RollingBack
                            } else {
                                Stage::Presenting
                            }
                })
                .is_some()
    });
    if !active {
        return;
    }
    if rollback {
        take_pin_draw(session, operation);
        let result = REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let Some(r) = s.as_mut() else {
                return false;
            };
            // A suspension rejected before changing windows needs no rollback raster.
            if CONTEXT.with(|c| c.borrow().is_none()) {
                return true;
            }
            if !current(r, session, operation) {
                return false;
            }
            let replayed = CONTEXT.with(|s| {
                let mut s = s.borrow_mut();
                let c = s.as_mut().unwrap();
                if let Some(e) = r.screenshot.as_mut() {
                    e.frames = c.old_frames.clone();
                    e.capture = c.old_capture.clone();
                    e.accepted_after = e.revision + 1;
                    if let Some(p) = &e.preview {
                        p.retire_before(e.accepted_after);
                    }
                }
                for (layer, old) in r.canvas_state.canvases.iter_mut().zip(c.feedback.drain(..)) {
                    layer.presented = old;
                }
                r.canvas_state.canvases.iter().all(|layer| {
                    layer.presented.replay(|p| {
                        (r.lifecycle.annotation_frame_presenter)(
                            layer.window.window(),
                            p.data(),
                            p.width(),
                            p.height(),
                        )
                    })
                })
            });
            replayed && paint_barrier(r)
        });
        if result {
            send(Event::RolledBack { session, operation });
        } else {
            emit(ScreenshotEvent::Failed {
                session,
                error: crate::i18n::tr("Screenshot refresh failed"),
            });
        }
        return;
    }
    let result = REGISTRY.with(|s| {
        let mut s = s.borrow_mut();
        let r = s.as_mut()?;
        if !current(r, session, operation) {
            return None;
        }
        // Native show/DPI delivery can finish after the initial editor's asset
        // preparation. Warm the exact installed DPI/theme keys before this feedback.
        for layer in &r.canvas_state.canvases {
            crate::screen_interaction::pixel_picker::prepare(layer.scale(), &r.lifecycle).ok()?;
            crate::screen_interaction::size_label::prepare(layer.scale(), &r.lifecycle).ok()?;
        }
        let e = r.screenshot.as_mut()?;
        e.frames = frames.clone();
        e.capture = Arc::new(ScreenCaptureFrame {
            revision: session,
            serial: operation,
            regions: frames.as_ref().clone(),
        });
        e.accepted_after = e.revision + 1;
        crate::screen_interaction::pixel_picker::replace_frames(session, frames);
        // The shared worker renders exact content/feedback off-thread. Its old
        // queued revisions have already been retired at suspension.
        BUILDING.set(true);
        super::render(r);
        BUILDING.set(false);
        let revision = r.screenshot.as_ref()?.revision;
        CONTEXT.with(|s| s.borrow_mut().as_mut().unwrap().revision = Some(revision));
        Some(())
    });
    if result.is_none() {
        send(Event::Presented {
            session,
            operation,
            result: Err(Error::new("Screenshot refresh failed")),
        });
    }
}
fn paint_barrier(r: &Registry) -> bool {
    let windows = r
        .canvas_state
        .canvases
        .iter()
        .filter_map(|c| (r.lifecycle.annotation_window_token)(c.window.window()))
        .collect::<Vec<_>>();
    windows.len() == r.canvas_state.canvases.len()
        && (r.lifecycle.complete_screenshot_refresh)(&windows, true)
}

pub(in crate::annotation) fn accepts_frame(session: u64, revision: u64) -> bool {
    CONTEXT.with(|slot| {
        let slot = slot.borrow();
        let Some(context) = slot.as_ref().filter(|c| c.session == session) else {
            return true;
        };
        context.revision == Some(revision)
            && (!context.held || HELD.get().is_some_and(|h| h.session == session && h.down))
            && FLOW.with(|s| {
                s.borrow()
                    .state
                    .refresh
                    .as_ref()
                    .is_some_and(|p| p.stage == Stage::Presenting)
            })
    })
}
/// Called only after all software feedback frames were installed for the same job.
pub(in crate::annotation) fn presented(
    generation: u64,
    session: u64,
    revision: u64,
    success: bool,
) -> bool {
    let operation = CONTEXT.with(|s| {
        s.borrow()
            .as_ref()
            .filter(|c| {
                c.generation == generation && c.session == session && c.revision == Some(revision)
            })
            .map(|c| c.operation)
    });
    let Some(operation) = operation else {
        return false;
    };
    let layout_valid = REGISTRY.with(|s| {
        s.borrow().as_ref().is_some_and(|r| {
            FLOW.with(|f| {
                f.borrow().state.refresh.as_ref().is_some_and(|p| {
                    lexift_core::domain::screenshot::refresh::layout_matches(
                        &p.request.snapshot.monitors,
                        &(r.lifecycle.screenshot_displays)(),
                    )
                })
            })
        })
    });
    let success = success
        && layout_valid
        && REGISTRY.with(|s| s.borrow().as_ref().is_some_and(paint_barrier));
    if success
        && let Some(mut held) = HELD
            .get()
            .filter(|held| held.session == session && held.operation == Some(operation))
    {
        held.presented = true;
        HELD.set(Some(held));
    }
    send(Event::Presented {
        session,
        operation,
        result: if success {
            Ok(())
        } else {
            Err(Error::new(if layout_valid {
                "Screenshot refresh failed"
            } else {
                "Display layout changed. Start a new screenshot."
            }))
        },
    });
    true
}
pub(in crate::annotation) fn render_failed(session: u64) -> bool {
    let operation = CONTEXT.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|c| c.session == session)
            .map(|c| c.operation)
    });
    let Some(operation) = operation else {
        return false;
    };
    send(Event::Presented {
        session,
        operation,
        result: Err(Error::new("Screenshot refresh failed")),
    });
    true
}
pub(crate) fn finish(session: u64, operation: u64, success: bool) {
    if !FLOW.with(|f| {
        let f = f.borrow();
        f.state.session == session
            && f.state.operation == operation
            && f.state.phase == ScreenshotPhase::Editing
            && f.state.refresh.is_none()
    }) {
        return;
    }
    let context = CONTEXT.with(|s| {
        let mut s = s.borrow_mut();
        if s.as_ref()
            .is_some_and(|c| c.session == session && c.operation == operation)
        {
            s.take()
        } else {
            None
        }
    });
    held_finished(session, operation, success);
    let Some(c) = context else {
        return;
    };
    if !c.held {
        hide_capture_pins(session);
    }
    REGISTRY.with(|s| {
        let mut s = s.borrow_mut();
        let Some(r) = s.as_mut().filter(|r| r.generation == c.generation) else {
            return;
        };
        if !success {
            crate::screen_interaction::pixel_picker::replace_frames(session, c.old_frames);
        }
        if !set_capture_exclusion(r, false) {
            tracing::warn!(
                session,
                operation,
                "Could not restore screenshot view capture policy"
            );
        }
        if HELD.get().is_none() {
            r.queue_render();
        }
        tracing::debug!(
            session,
            operation,
            success,
            elapsed_ms = c.started.elapsed().as_millis(),
            "Screenshot refresh complete"
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_core::{AppCommand, AppState, domain::screenshot::ScreenshotCommand};
    thread_local! {static ACTIVATIONS:Cell<u32>=const{Cell::new(0)};}
    #[test]
    fn refresh_preserves_document_rolls_back_pixels_and_ignores_old_window_callbacks() {
        slint::platform::set_platform(super::super::tests::position_platform()).unwrap();
        let screens = vec![
            (
                Rect {
                    left: -300,
                    top: 0,
                    right: 0,
                    bottom: 200,
                },
                1.25,
            ),
            (
                Rect {
                    left: 0,
                    top: 0,
                    right: 300,
                    bottom: 200,
                },
                1.,
            ),
        ];
        let mut life = super::super::tests::lifecycle();
        let displays = screens.clone();
        life.screenshot_displays = Rc::new(move || displays.clone());
        let foreground = Rc::new(Cell::new(Some(WindowToken(9))));
        let query = foreground.clone();
        life.annotation_foreground = Some(Rc::new(move || query.get()));
        life.annotation_window_token = Rc::new(|_| Some(WindowToken(1)));
        life.complete_screenshot_refresh = Rc::new(|_, _| true);
        life.set_view_capture_exclusion = Rc::new(|_, _| true);
        life.order_screenshot_refresh_views = Rc::new(|_, _| true);
        ACTIVATIONS.set(0);
        life.activate_user_requested_window = |_| {
            ACTIVATIONS.set(ACTIVATIONS.get() + 1);
            true
        };
        crate::annotation::init(|_| PassiveWindowPreparation::Ready, life.clone());
        crate::screen_interaction::size_label::prepare(1., &life).unwrap();
        let old = Arc::new(
            screens
                .iter()
                .map(|(bounds, _)| CapturedRegion {
                    bounds: *bounds,
                    pixels: [40, 80, 120, 255].repeat(300 * 200),
                })
                .collect::<Vec<_>>(),
        );
        let selection = Rect {
            left: -100,
            top: 50,
            right: 100,
            bottom: 150,
        };
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            r.generation = 31;
            r.toolbar_state.main.open(AnnotationToolbar::new().unwrap());
            for (bounds, scale) in &screens {
                let w = AnnotationCanvas::new().unwrap();
                w.window()
                    .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                        scale_factor: *scale,
                    });
                w.window().set_size(slint::PhysicalSize::new(300, 200));
                r.canvas_state.canvases.push(CanvasLayer::new(w, *bounds));
            }
            r.screenshot = Some(Editing::image(7, selection, old.clone()));
            r.document
                .session
                .add(super::super::tests::object(Bounds::from_corners(
                    (-50., 70.),
                    (50., 90.),
                )));
            r.document.session.undo();
        });
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            let saved = r.screenshot.as_ref().unwrap().capture.clone();
            for color in [
                [95, 125, 135, 255],
                [113, 111, 157, 255],
                [86, 132, 124, 255],
            ] {
                let regions = screens
                    .iter()
                    .map(|(b, _)| CapturedRegion {
                        bounds: *b,
                        pixels: color.repeat(300 * 200),
                    })
                    .collect();
                r.screenshot.as_mut().unwrap().capture = Arc::new(ScreenCaptureFrame {
                    revision: 7,
                    serial: 2,
                    regions,
                });
                let pixmap = frame(r, 0).unwrap();
                let at = (80 * 300 + 250) * 4;
                assert_eq!(
                    &pixmap.data()[at..at + 4],
                    &color,
                    "unannotated editor feedback must preserve exact opaque source channels"
                );
            }
            r.screenshot.as_mut().unwrap().capture = saved;
        });
        let core = Rc::new(RefCell::new(AppState::default()));
        {
            let mut c = core.borrow_mut();
            c.screenshot.session = 7;
            c.screenshot.bounds = Some(selection);
            c.screenshot.phase = ScreenshotPhase::Editing;
        }
        let commands = Rc::new(RefCell::new(Vec::new()));
        let out = commands.clone();
        let state = core.clone();
        crate::annotation::set_handler(Rc::new(move |e| {
            let (cmd, s) = {
                let mut c = state.borrow_mut();
                let cmd = c.reduce(e);
                (cmd, c.screenshot.clone())
            };
            out.borrow_mut().extend(cmd);
            super::super::sync(&s);
        }));
        super::super::sync(&core.borrow().screenshot);
        let snapshot = REGISTRY
            .with(|s| export::snapshot_at(s.borrow().as_ref().unwrap(), selection, 1.).unwrap());
        // Failure after real suspension returns the same buffers and preserves redo.
        for operation in 1..=2 {
            emit(ScreenshotEvent::Refresh(Event::Requested(ExportRequest {
                session: 7,
                request: operation,
                snapshot: Arc::new(snapshot.clone()),
            })));
            suspend(7, operation).unwrap();
            assert!(!REGISTRY.with(|s| available(s.borrow().as_ref().unwrap())));
            emit(ScreenshotEvent::Refresh(Event::Suspended {
                session: 7,
                operation,
                result: Ok(()),
            }));
            if operation == 1 {
                emit(ScreenshotEvent::Refresh(Event::Captured {
                    session: 7,
                    operation,
                    result: Err(Error::new("Screenshot refresh failed")),
                }));
                install(7, operation, old.clone(), true);
                assert!(core.borrow().screenshot.editable());
                REGISTRY.with(|s| {
                    let s = s.borrow();
                    let r = s.as_ref().unwrap();
                    assert!(Arc::ptr_eq(&r.screenshot.as_ref().unwrap().frames, &old));
                    assert!(r.document.session.can_redo());
                });
                foreground.set(Some(WindowToken(99)));
                finish(7, operation, false);
            } else {
                emit(ScreenshotEvent::Refresh(Event::Captured {
                    session: 7,
                    operation,
                    result: Ok(()),
                }));
                let candidate = Arc::new(
                    screens
                        .iter()
                        .map(|(bounds, _)| CapturedRegion {
                            bounds: *bounds,
                            pixels: [60, 200, 90, 255].repeat(300 * 200),
                        })
                        .collect(),
                );
                install(7, operation, candidate, false);
                let (generation, revision, rasters, labels) = REGISTRY.with(|s| {
                    let s = s.borrow();
                    let r = s.as_ref().unwrap();
                    let e = r.screenshot.as_ref().unwrap();
                    (
                        r.generation,
                        e.revision,
                        (0..2).map(|i| frame(r, i).unwrap()).collect::<Vec<_>>(),
                        r.canvas_state
                            .canvases
                            .iter()
                            .map(|c| (c.revision(), None))
                            .collect(),
                    )
                });
                foreground.set(Some(WindowToken(100))); // Explicit user switch while the candidate is being prepared.
                super::super::super::frozen_editor::present(
                    generation,
                    7,
                    revision,
                    Some(rasters),
                    labels,
                );
                assert_eq!(
                    core.borrow().screenshot.refresh.as_ref().unwrap().stage,
                    Stage::Committing
                );
                assert!(!core.borrow().screenshot.editable());
                emit(ScreenshotEvent::Refresh(Event::Committed {
                    session: 7,
                    operation,
                    result: Ok(()),
                }));
                finish(7, operation, true);
                assert_eq!(core.borrow().screenshot.frame_version, 1);
                assert!(!presented(generation, 7, revision, true));
                install(7, 1, old.clone(), true);
            }
        }
        assert_eq!(
            ACTIVATIONS.get(),
            0,
            "external foreground must never be reclaimed"
        );
        REGISTRY.with(|s| {
            let mut s = s.borrow_mut();
            let r = s.as_mut().unwrap();
            assert_eq!(
                r.screenshot.as_ref().unwrap().region.bounds(),
                Some(selection)
            );
            assert!(r.document.session.redo());
            assert_eq!(r.document.session.objects.len(), 1);
            assert_eq!(
                &r.screenshot.as_ref().unwrap().frames[0].pixels[..4],
                &[60, 200, 90, 255]
            );
        });
        assert!(commands.borrow().iter().any(|c| matches!(
            c,
            AppCommand::Screenshot(ScreenshotCommand::Refresh(
                lexift_core::domain::screenshot::refresh::Command::Commit { .. }
            ))
        )));
        clear();
        crate::annotation::shutdown();
    }
}

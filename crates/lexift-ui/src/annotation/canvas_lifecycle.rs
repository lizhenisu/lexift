//! Annotation canvas lifecycle; scoped to its owning session.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BootstrapAction {
    Create(usize),
    Advance(usize),
    ShowToolbar,
}

pub(super) fn bootstrap_action(
    created: usize,
    total: usize,
    states: impl Iterator<Item = CanvasBootstrap>,
    cursor: usize,
) -> BootstrapAction {
    if created < total {
        return BootstrapAction::Create(created);
    }
    let cursor = if created == 0 { 0 } else { cursor % created };
    let mut before_cursor = None;
    for (index, state) in states.enumerate() {
        if !matches!(state, CanvasBootstrap::Ready | CanvasBootstrap::Prepared) {
            if index >= cursor {
                return BootstrapAction::Advance(index);
            }
            before_cursor.get_or_insert(index);
        }
    }
    before_cursor.map_or(BootstrapAction::ShowToolbar, BootstrapAction::Advance)
}

/// Advance one screen stage per event-loop turn; a pending native window does
/// not hold up preparation of the other monitors.
pub(super) fn bootstrap_tick(generation: u64, revision: u64) {
    let callback_start = Instant::now();
    REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        let Some(r) = slot
            .as_mut()
            .filter(|r| r.generation == generation && r.toolbar_state.main.revision() == revision)
        else {
            return;
        };
        let action = bootstrap_action(
            r.canvas_state.canvases.len(),
            r.canvas_state.pending_displays.len(),
            r.canvas_state
                .canvases
                .iter()
                .map(|canvas| canvas.bootstrap),
            r.canvas_state.bootstrap_cursor,
        );
        match action {
            BootstrapAction::Create(index) => create_canvas(r, index),
            BootstrapAction::Advance(index) => {
                r.canvas_state.bootstrap_cursor = (index + 1) % r.canvas_state.canvases.len();
                match r.canvas_state.canvases[index].bootstrap {
                    CanvasBootstrap::Prepare(attempt) => show_canvas(r, index, attempt),
                    CanvasBootstrap::Present => render_initial_canvas(r, index),
                    CanvasBootstrap::Ready | CanvasBootstrap::Prepared => unreachable!(),
                }
            }
            BootstrapAction::ShowToolbar => {
                if r.canvas_state
                    .canvases
                    .iter()
                    .any(|layer| layer.bootstrap == CanvasBootstrap::Prepared)
                {
                    for index in 0..r.canvas_state.canvases.len() {
                        if r.canvas_state.canvases[index].bootstrap == CanvasBootstrap::Prepared {
                            show_prepared_canvas(r, index);
                            if r.generation != generation {
                                return;
                            }
                        }
                    }
                } else {
                    let revision = r.toolbar_state.main.revision();
                    r.toolbar_state
                        .main
                        .prepare_after(Duration::from_millis(16), move || {
                            show_main(generation, revision, 0)
                        });
                    return;
                }
            }
        }
        if r.generation == generation {
            if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
                timing.largest_callback = timing.largest_callback.max(callback_start.elapsed());
            }
            r.toolbar_state
                .main
                .prepare_after(Duration::from_millis(16), move || {
                    bootstrap_tick(generation, revision)
                });
        }
    });
}

pub(super) fn create_canvas(r: &mut Registry, index: usize) {
    let bounds = r.canvas_state.pending_displays[index];
    let start = Instant::now();
    let Ok(window) = crate::screen_interaction::create(&r.lifecycle, AnnotationCanvas::new) else {
        r.close();
        return;
    };
    window.set_frame(slint::Image::default());
    let layer = CanvasLayer::new(window, bounds);
    let generation = r.generation;
    let revision = layer.revision();
    let window = match &layer.window {
        canvas::Surface::Canvas(w) => w,
        canvas::Surface::Pin(_) => unreachable!(),
    };
    window.on_region_key(screenshot::keyboard::bind(
        window.window(),
        generation,
        screenshot::keyboard::Owner::Canvas(index, revision),
    ));
    window.on_pointer(move |kind, x, y| {
        if canvas_current(generation, index, revision) {
            canvas_pointer(index, kind, x, y);
        }
    });
    window.on_brush_size_scrolled(move |delta| {
        if canvas_current(generation, index, revision) {
            brush_size_scrolled(index, delta);
        }
    });
    window.on_middle_pressed(move |x, y| {
        if canvas_current(generation, index, revision) {
            screenshot::keyboard::pin_at_pointer(index, x, y);
        }
    });
    window.on_region_scrolled(move |x, y, delta| {
        canvas_current(generation, index, revision)
            && screenshot::keyboard::scroll(index, x, y, delta)
    });
    window.on_mask_draft_key(move |action| {
        canvas_current(generation, index, revision) && screenshot::mask_adjust::key(action)
    });
    let right_input = layer.input();
    window.on_region_right_pressed(move |x, y| {
        if canvas_current(generation, index, revision) {
            screenshot::mask_adjust::end_move_on_input();
        }
        later_canvas(&right_input, generation, index, revision, move || {
            screenshot::right_pressed(index, x, y);
        });
    });
    let round_input = layer.input();
    window.on_round_control(move |action| {
        later_canvas(&round_input, generation, index, revision, move || {
            screenshot::rounding::control(revision, action);
        });
    });
    let input = layer.input();
    let lifecycle = r.lifecycle.clone();
    window.on_escape_requested(move || {
        if canvas_current(generation, index, revision) {
            screenshot::mask_adjust::end_move_on_input();
        }
        let origin = focus_origin(&lifecycle);
        later_canvas(&input, generation, index, revision, move || {
            escape_from(origin)
        });
    });
    let input = layer.input();
    window.on_undo_requested(move || later_canvas(&input, generation, index, revision, undo));
    let input = layer.input();
    window.on_redo_requested(move || later_canvas(&input, generation, index, revision, redo));
    let input = layer.input();
    window.on_history_key(move |action| {
        later_canvas(&input, generation, index, revision, move || {
            history_key(action)
        })
    });
    let input = layer.input();
    window.on_delete_requested(move || {
        later_canvas(&input, generation, index, revision, delete_selected)
    });
    let input = layer.input();
    window.on_finish_path_requested(move || {
        later_canvas(&input, generation, index, revision, finish_polyline)
    });
    let input = layer.input();
    window.on_backspace_requested(move || {
        later_canvas(&input, generation, index, revision, backspace_polyline)
    });
    let input = layer.input();
    window.window().on_close_requested(move || {
        later_canvas(&input, generation, index, revision, close);
        slint::CloseRequestResponse::KeepWindowShown
    });
    r.canvas_state.canvases.push(layer);
    if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
        let elapsed = start.elapsed();
        timing.canvas_create += elapsed;
        timing.largest_stage = timing.largest_stage.max(elapsed);
        timing.per_screen.push(CanvasColdTiming {
            create: elapsed,
            ..Default::default()
        });
    }
}

pub(super) fn show_canvas(r: &mut Registry, index: usize, attempt: u8) {
    let layer = &r.canvas_state.canvases[index];
    let stage_start = Instant::now();
    let rect = layer.bounds;
    let width = (rect.right - rect.left).max(1) as u32;
    let height = (rect.bottom - rect.top).max(1) as u32;
    layer
        .window
        .window()
        .set_size(slint::PhysicalSize::new(width, height));
    layer
        .window
        .window()
        .set_position(slint::PhysicalPosition::new(rect.left, rect.top));
    let frozen = r
        .screenshot
        .as_ref()
        .and_then(|e| e.frames.iter().find(|f| f.bounds == rect));
    let preparation = match layer.prepare(&r.lifecycle, frozen) {
        PassiveWindowPreparation::Ready => (r.prepare)(layer.window.window()),
        status => status,
    };
    let frozen_input = r.screenshot.as_ref().is_some_and(|e| e.pin.is_none());
    let preparation = if matches!(preparation, PassiveWindowPreparation::Ready)
        && frozen_input
        && layer.window.window().size() != slint::PhysicalSize::new(width, height)
    {
        // Native preparation can finish before Winit dispatches the hidden window resize.
        // Slint's snapshot uses the adapter size, so defer layout until that event arrives.
        PassiveWindowPreparation::Pending
    } else {
        preparation
    };
    if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
        let elapsed = stage_start.elapsed();
        timing.canvas_prepare += elapsed;
        timing.largest_stage = timing.largest_stage.max(elapsed);
        timing.per_screen[index].prepare += elapsed;
    }
    match preparation {
        PassiveWindowPreparation::Ready => {
            // Native pixel presentation bypasses Slint rendering. Prepare its input
            // tree while hidden so hit testing and root keyboard focus are ready.
            if frozen_input && let Err(error) = layer.window.window().take_snapshot() {
                tracing::warn!(index, %error, "Screenshot canvas input preparation failed");
                r.close();
                return;
            }
            if frozen_input
                && let Err(error) = crate::screen_interaction::size_label::prepare(
                    r.canvas_state.canvases[index].scale(),
                    &r.lifecycle,
                )
            {
                tracing::warn!(index, %error, "Screenshot size feedback preparation failed");
                r.close();
                return;
            }
            if frozen_input {
                if let Err(error) = crate::screen_interaction::pixel_picker::prepare(
                    r.canvas_state.canvases[index].scale(),
                    &r.lifecycle,
                ) {
                    tracing::warn!(index, %error, "Screenshot pixel picker preparation failed");
                    r.close();
                    return;
                }
                let host = r.canvas_state.canvases[index].bounds;
                let area = (r.lifecycle.popup_work_area)(Point {
                    x: host.left,
                    y: host.top,
                })
                .unwrap_or(host);
                if let Err(error) = crate::screen_interaction::screenshot_help::prepare(
                    r.canvas_state.canvases[index].scale(),
                    area,
                    &r.lifecycle,
                ) {
                    tracing::warn!(index, %error, "Screenshot keyboard help preparation failed");
                    r.close();
                    return;
                }
                if let Some(point) = (r.lifecycle.toolbar_cursor_position)()
                    && point.x >= host.left
                    && point.x < host.right
                    && point.y >= host.top
                    && point.y < host.bottom
                {
                    r.screenshot
                        .as_mut()
                        .unwrap()
                        .help
                        .pointer(host, Some(point));
                    crate::screen_interaction::pixel_picker::point(
                        r.screenshot.as_ref().unwrap().id,
                        Some(point),
                    );
                }
            }
            r.canvas_state.canvases[index].bootstrap = CanvasBootstrap::Prepared;
        }
        PassiveWindowPreparation::Pending if attempt < 20 => {
            let retry_start = Instant::now();
            if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
                let elapsed = retry_start.elapsed();
                timing.canvas_retry += elapsed;
                timing.largest_stage = timing.largest_stage.max(elapsed);
                timing.per_screen[index].retry += elapsed;
                timing.per_screen[index].retries += 1;
            }
            r.canvas_state.canvases[index].bootstrap = CanvasBootstrap::Prepare(attempt + 1);
        }
        _ => r.close(),
    }
}

/// Reveal only after every screen passed hidden preparation.
pub(super) fn show_prepared_canvas(r: &mut Registry, index: usize) {
    let layer = &r.canvas_state.canvases[index];

    let show_start = Instant::now();
    if layer.host.show().is_err() {
        r.close();
        return;
    }
    if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
        let elapsed = show_start.elapsed();
        timing.canvas_show += elapsed;
        timing.largest_stage = timing.largest_stage.max(elapsed);
        timing.per_screen[index].show += elapsed;
    }
    let native_start = Instant::now();
    if !(r.lifecycle.complete_passive_window_show)(
        layer.host.window.window(),
        pointer_canvas(
            layer.window.as_weak(),
            r.generation,
            index,
            layer.revision(),
            layer.input(),
        ),
    ) {
        r.close();
        return;
    }
    if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
        let elapsed = native_start.elapsed();
        timing.canvas_native_complete += elapsed;
        timing.largest_stage = timing.largest_stage.max(elapsed);
        timing.per_screen[index].native_complete += elapsed;
    }
    (r.lifecycle.annotation_click_through)(
        layer.window.window(),
        r.document.mode.is_mouse() && r.screenshot.is_none(),
    );
    settle_canvas(r, index, layer.revision(), 2);
    r.canvas_state.canvases[index].bootstrap = CanvasBootstrap::Present;
}

/// Present one complete blank monitor frame before its canvas accepts drawing.
/// The native layered bitmap is retained here until Windows hit testing of an
/// unpresented Slint canvas has been verified on supported DPI layouts.
pub(super) fn render_initial_canvas(r: &mut Registry, index: usize) {
    let raster_start = Instant::now();
    let frame = if r.screenshot.is_some() {
        screenshot::frame(r, index)
    } else {
        let layer = &r.canvas_state.canvases[index];
        crate::annotation_render::render(
            &r.document.session,
            layer.bounds,
            layer.window.window().scale_factor(),
            None,
            None,
        )
    };
    let Some(frame) = frame else {
        r.close();
        return;
    };
    let label = screenshot::label_feedback(r)
        .filter(|label| label.host == r.canvas_state.canvases[index].bounds);
    let bar = screenshot::rounding::bar(r, label.as_ref());
    let label = label
        .filter(|_| r.document.mode.is_mouse())
        .map(|l| screenshot::size_input::Hit {
            crop: l.crop,
            bounds: l.bounds,
        });
    let layer = &mut r.canvas_state.canvases[index];
    if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
        let elapsed = raster_start.elapsed();
        timing.raster += elapsed;
        timing.largest_stage = timing.largest_stage.max(elapsed);
        timing.per_screen[index].raster += elapsed;
    }
    let present_start = Instant::now();
    let presented = layer.presented.submit(frame, |frame| {
        (r.lifecycle.annotation_frame_presenter)(
            layer.host.window.window(),
            frame.data(),
            frame.width(),
            frame.height(),
        )
    });
    if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
        let elapsed = present_start.elapsed();
        timing.native_present += elapsed;
        timing.largest_stage = timing.largest_stage.max(elapsed);
        timing.per_screen[index].present += elapsed;
    }
    if !presented {
        r.close();
        return;
    }
    // The bootstrap raster already contains these controls: make its hit
    // geometry available without waiting for the first background redraw.
    if let Some(bar) = bar {
        if let canvas::Surface::Canvas(window) = &layer.window {
            screenshot::rounding::sync_accessibility(window, layer.scale(), Some(&bar));
        }
        screenshot::rounding::presented(Some((layer.revision(), bar)));
    }
    if let Some(e) = r.screenshot.as_mut() {
        e.size_input
            .presented
            .insert(r.canvas_state.canvases[index].revision(), label);
    }
    r.canvas_state.canvases[index].signature = Some(render_signature(
        &r.document.session,
        r.canvas_state.canvases[index].bounds,
        r.canvas_state.canvases[index]
            .window
            .window()
            .scale_factor(),
        None,
        None,
    ));
    r.canvas_state.canvases[index].host.presented();
    r.canvas_state.canvases[index].bootstrap = CanvasBootstrap::Ready;
    if r.canvas_state
        .canvases
        .iter()
        .all(|layer| matches!(layer.bootstrap, CanvasBootstrap::Ready))
        && let Some(editing) = r.screenshot.as_ref().filter(|e| e.pin.is_none())
    {
        let generation = r.generation;
        let session = editing.id;
        let canvases: Vec<_> = r
            .canvas_state
            .canvases
            .iter()
            .map(|c| c.revision())
            .collect();
        slint::Timer::single_shot(Duration::ZERO, move || {
            screenshot::handoff::complete(generation, session, &canvases);
        });
    }
}

pub(super) fn settle_canvas(r: &Registry, index: usize, revision: u64, remaining: u8) {
    let generation = r.generation;
    r.canvas_state.canvases[index].position_after(Duration::from_millis(32), move || {
        REGISTRY.with(|slot| {
            let slot = slot.borrow();
            let Some(r) = slot.as_ref().filter(|r| r.generation == generation) else {
                return;
            };
            let Some(layer) = r
                .canvas_state
                .canvases
                .get(index)
                .filter(|layer| layer.revision() == revision)
            else {
                return;
            };
            let bounds = layer.bounds;
            layer
                .window
                .window()
                .set_position(slint::PhysicalPosition::new(bounds.left, bounds.top));
            layer.window.window().set_size(slint::PhysicalSize::new(
                (bounds.right - bounds.left) as u32,
                (bounds.bottom - bounds.top) as u32,
            ));
            if remaining > 0 {
                settle_canvas(r, index, revision, remaining - 1);
            }
        });
    });
}

pub(super) fn canvas_current(generation: u64, index: usize, revision: u64) -> bool {
    REGISTRY.with(|slot| {
        slot.borrow().as_ref().is_some_and(|r| {
            r.generation == generation
                && r.canvas_state
                    .canvases
                    .get(index)
                    .is_some_and(|layer| layer.revision() == revision)
        })
    })
}

pub(super) fn later_canvas(
    input: &Rc<window::InputWork>,
    generation: u64,
    index: usize,
    revision: u64,
    action: impl FnOnce() + 'static,
) {
    input.post(move || {
        if canvas_current(generation, index, revision) {
            action();
        }
    });
}

pub(super) fn pointer_canvas(
    weak: slint::Weak<AnnotationCanvas>,
    generation: u64,
    index: usize,
    revision: u64,
    input_work: Rc<window::InputWork>,
) -> crate::bridge::PopupPointerSink {
    registry_pointer(
        input_work,
        Rc::new(move |input| {
            if canvas_current(generation, index, revision)
                && let Some(window) = weak.upgrade()
            {
                if let PopupPointerInput::MiddlePressed { x, y } = input {
                    let scale = window.window().scale_factor().max(0.1);
                    screenshot::keyboard::pin_at_pointer(index, x / scale, y / scale);
                    return;
                }
                if let PopupPointerInput::LeftCancelled { x, y } = input {
                    let scale = window.window().scale_factor().max(0.1);
                    window.invoke_pointer(3, x / scale, y / scale);
                }
                dispatch(window.window(), input);
            }
        }),
    )
}

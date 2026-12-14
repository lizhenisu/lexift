//! Annotation session startup, cancellation and teardown coordination.
use super::*;
pub(crate) fn shutdown() {
    pin_editor::shutdown();
    screenshot::shutdown();
    let retired = REGISTRY.with(|s| {
        s.borrow_mut().take().map(|mut r| {
            let session = r.generation;
            r.close();
            session
        })
    });
    if let Some(session) = retired {
        emit_export(lexift_core::domain::annotation_export::ExportEvent::Closed { session });
    }
    EXPORT_HANDLER.with(|h| h.borrow_mut().take());
}
pub(crate) fn close() {
    if screenshot::recording::active() {
        screenshot::recording::cancel();
        return;
    }
    if history_editor::active() {
        history_editor::close();
        return;
    }
    if pin_editor::active() {
        pin_editor::finish();
        return;
    }
    let retired = REGISTRY.with(|s| {
        s.borrow_mut().as_mut().map(|r| {
            let session = r.generation;
            r.close();
            session
        })
    });
    // Dispatch after releasing the view borrow, before another export worker can start.
    if let Some(session) = retired {
        emit_export(lexift_core::domain::annotation_export::ExportEvent::Closed { session });
    }
    crate::bridge::schedule_idle_memory_trim();
}
#[cfg(test)]
pub(super) fn escape() {
    escape_from(current_focus_origin());
}

pub(super) fn escape_from(origin: focus::Origin) {
    if pin_editor::current().is_some_and(|(id, _)| crate::pinned_screenshot::zoom::cancel_pan(id)) {
        return;
    }
    if editor_ocr::cancel() {
        return;
    }
    if pin_editor::current().is_some_and(|(id, _)| crate::pinned_screenshot::cancel_recognition(id))
    {
        return;
    }
    if REGISTRY.with(|s| s.borrow_mut().as_mut().is_some_and(image_crop::cancel)) {
        return;
    }
    if image_navigation::escape() {
        return;
    }
    if screenshot::recognizing() {
        if screenshot::cancel_mask_recognition() || screenshot::masked_editing() {
            return;
        }
        screenshot::cancel();
        return;
    }
    if let Some((session, request)) = screenshot::mask_adjust::take_pointer_move() {
        screenshot::cancel_edited_mask_move(session, request);
        return;
    }
    if REGISTRY.with(|s| {
        s.borrow_mut()
            .as_mut()
            .is_some_and(screenshot::size_input::close)
    }) {
        return;
    }
    let crop_cancelled = REGISTRY.with(|s| {
        s.borrow_mut()
            .as_mut()
            .is_some_and(screenshot::cancel_region)
    });
    if crop_cancelled {
        REGISTRY.with(|s| {
            if let Some(r) = s.borrow_mut().as_mut() {
                r.queue_render();
            }
        });
        return;
    }
    let restored = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(r) = slot.as_mut() else { return false };
        let Some(drag) = r.toolbar_state.toolbar_drag.take() else {
            return false;
        };
        if let Some(main) = r.toolbar_state.main.get() {
            main.window().set_position(drag.origin);
        }
        true
    });
    if restored {
        reposition_panel();
        return;
    }

    if choice::dismiss_from(origin) {
        return;
    }
    let editing = REGISTRY.with(|slot| {
        let slot = slot.borrow();
        slot.as_ref().and_then(|r| {
            if r.editor.window().is_some() {
                Some((r.generation, true, 0))
            } else if r.toolbar_state.watermark.get().is_some() {
                Some((r.generation, false, r.toolbar_state.watermark.revision()))
            } else {
                None
            }
        })
    });
    if let Some((generation, text, revision)) = editing {
        if text {
            finish_text_edit(generation, false);
        } else {
            close_watermark_input(generation, revision);
        }
        return;
    }
    let first = REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        let r = slot.as_mut()?;
        if screenshot::rounding::close(r) {
            return Some(r.generation);
        }
        if !r.render_state.mosaic.pending.is_empty() {
            cancel_active_gesture(r);
            mosaic::cancel_pending(r);
            return Some(r.generation);
        }
        if cancel_active_gesture(r) {
            refresh_hovered(r);
            return Some(r.generation);
        }
        if r.document.session.selected.is_some() {
            deselect_object(r);
            refresh_hovered(r);
            cursor::refresh(r);
            return Some(r.generation);
        }
        None
    });
    if let Some(generation) = first {
        schedule_render(generation);
        return;
    }
    let has_panel = REGISTRY.with(|s| {
        s.borrow()
            .as_ref()
            .is_some_and(|r| r.toolbar_state.panel.get().is_some())
    });
    if has_panel {
        let target = REGISTRY.with(|s| {
            let mut slot = s.borrow_mut();
            let r = slot.as_mut()?;
            r.close_panel();
            let main = r.toolbar_state.main.get()?.clone_strong();
            permits_focus_activation(r, origin)
                .then_some((main, r.lifecycle.activate_user_requested_window))
        });
        // Escape is an explicit keyboard action; keep the next Escape in this UI session.
        if let Some((main, activate)) = target {
            activate(main.window());
        }
    } else {
        if pin_editor::active() {
            pin_editor::finish();
        } else if history_editor::active() {
            history_editor::close();
        } else if screenshot::active() {
            if (screenshot::mask_adjust::hidden_freehand() && !screenshot::mask_adjust::active())
                || !screenshot::return_to_mask()
            {
                screenshot::cancel();
            }
        } else {
            close();
        }
    }
}

pub(super) fn finish_polyline() {
    if image_crop::active() {
        image_crop::finish(true);
        return;
    }
    if screenshot::recognizing() {
        return;
    }
    let generation = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        finish_placed_polyline(r).then_some(r.generation)
    });
    if let Some(generation) = generation {
        schedule_render(generation);
    }
}

/// Commit placed vertices and retire the pointer preview as one annotation edit.
pub(super) fn finish_placed_polyline(r: &mut Registry) -> bool {
    let Some(progress) = r.pending_drawing.finish_polyline() else {
        return false;
    };
    if let drawing::Progress::Retired(Some(object)) = progress {
        r.document.session.add(*object);
    }
    if matches!(r.gesture(), Some(Gesture::PlacePoint)) {
        r.gesture = None;
    }
    sync_history_controls(r);
    cursor::refresh(r);
    true
}

pub(super) fn backspace_polyline() {
    if screenshot::recognizing() {
        return;
    }
    let generation = REGISTRY.with(|slot| {
        let mut slot = slot.borrow_mut();
        let r = slot.as_mut()?;
        if matches!(
            r.pending_drawing.backspace_polyline()?,
            drawing::Progress::Retired(_)
        ) && matches!(r.gesture(), Some(Gesture::PlacePoint))
        {
            r.gesture = None;
        }
        Some(r.generation)
    });
    if let Some(generation) = generation {
        schedule_render(generation);
    }
}

pub(crate) fn toggle(requested_at: Instant) {
    if is_open() {
        close();
        return;
    }
    crate::bridge::cancel_idle_memory_trim();
    let callback_start = Instant::now();
    let opened = REGISTRY.with(|s| {
        let mut slot = s.borrow_mut();
        let r = slot.as_mut()?;
        if !r.canvas_state.cold_open_measured {
            r.canvas_state.cold_open_timing = Some(ColdOpenTiming {
                requested_at: Some(requested_at),
                ui_queue: requested_at.elapsed(),
                ..Default::default()
            });
        }
        let toolbar_start = Instant::now();
        let Ok(main) = crate::screen_interaction::create(&r.lifecycle, AnnotationToolbar::new)
        else {
            r.close();
            return None;
        };
        crate::theme::apply(&main);
        main.set_screenshot_mode(r.screenshot.is_some());
        main.set_tools(ModelRc::new(VecModel::from(toolbar_tools(r))));
        main.set_masked_screenshot(
            r.screenshot.as_ref().is_some_and(|e| e.pin.is_none())
                && r.document.session.image_mask.is_some()
                && !history_editor::active(),
        );
        main.set_image_edit_mode(history_editor::active());
        main.set_history_image(history_editor::active());
        main.set_pin_edit_mode(r.screenshot.as_ref().is_some_and(|e| e.pin.is_some()));
        if let Some((_, collapsed)) = r.toolbar_state.resume {
            main.set_collapsed(collapsed);
        }
        r.generation = r.generation.wrapping_add(1);
        let generation = r.generation;
        let revision = r.toolbar_state.main.open(main);
        let main = r.toolbar_state.main.get().unwrap();
        hints::bind_toolbar(main, generation, hints::Owner::Toolbar(revision));
        let input = r.toolbar_state.main.input();
        main.on_tool_clicked(move |group, menu| {
            later_main(&input, generation, revision, move || {
                open_panel(group as usize, menu)
            })
        });
        let input = r.toolbar_state.main.input();
        main.on_collapse_requested(move || {
            later_main(&input, generation, revision, toggle_toolbar_collapse)
        });
        let input = r.toolbar_state.main.input();
        main.on_region_key(screenshot::keyboard::bind(
            main.window(),
            generation,
            screenshot::keyboard::Owner::Toolbar(revision),
        ));
        main.on_operate_requested(move || {
            later_main(&input, generation, revision, activate_mouse_mode)
        });
        let input = r.toolbar_state.main.input();
        main.on_recording_requested(move || {
            later_main(&input, generation, revision, screenshot::recording::request)
        });
        let input = r.toolbar_state.main.input();
        main.on_undo_requested(move || later_main(&input, generation, revision, undo));
        let input = r.toolbar_state.main.input();
        main.on_redo_requested(move || later_main(&input, generation, revision, redo));
        let input = r.toolbar_state.main.input();
        main.on_history_key(move |action| {
            later_main(&input, generation, revision, move || history_key(action))
        });
        let input = r.toolbar_state.main.input();
        main.on_mask_adjust_requested(move |add| {
            later_main(&input, generation, revision, move || {
                screenshot::mask_adjust::begin(add)
            });
        });
        let input = r.toolbar_state.main.input();
        let more_input = input.clone();
        main.on_window_pin_menu(move || {
            later_main(
                &more_input,
                generation,
                revision,
                screenshot::delay::window_pin_menu,
            )
        });
        let quick_input = input.clone();
        main.on_quick_save_menu(move || {
            later_main(
                &quick_input,
                generation,
                revision,
                screenshot::delay::quick_save_menu,
            )
        });
        main.on_download_requested(move || {
            later_main(&input, generation, revision, || {
                if pin_editor::active() {
                    pin_editor::output(lexift_core::domain::pinned_image::Output::Save);
                } else if screenshot::active() || history_editor::active() {
                    screenshot::output(lexift_core::domain::screenshot::ScreenshotOutput::Save);
                } else {
                    export::start();
                }
            })
        });
        let input = r.toolbar_state.main.input();
        main.set_import_available(super::image_import::available());
        main.set_recognize_text_available(true);
        let import_input = input.clone();
        main.on_image_open_requested(move || {
            later_main(&import_input, generation, revision, || {
                super::image_import::request(lexift_core::domain::image_import::Target::FileEditor)
            });
        });
        let import_input = input.clone();
        main.on_image_import_menu(move || {
            later_main(
                &import_input,
                generation,
                revision,
                screenshot::delay::import_menu,
            );
        });
        main.on_image_history_requested(move || {
            slint::Timer::single_shot(Duration::ZERO, || {
                let request = REGISTRY.with(|slot| {
                    let r = slot.borrow();
                    let r = r.as_ref()?;
                    let anchor = r.toolbar_state.main.get()?.window().position();
                    Some(Point {
                        x: anchor.x,
                        y: anchor.y,
                    })
                });
                if let Some(anchor) = request {
                    EXPORT_HANDLER.with(|h| {
                        if let Some(handler) = h.borrow().clone() {
                            handler(lexift_core::AppEvent::ImageHistory(
                                lexift_core::domain::image_history::workflow::Event::Open {
                                    anchor,
                                },
                            ));
                        }
                    });
                }
            });
        });
        let delay_input = input.clone();
        main.on_screenshot_delay_menu(move || {
            later_main(&delay_input, generation, revision, screenshot::delay::menu);
        });
        main.on_screenshot_requested(move || {
            later_main(&input, generation, revision, screenshot::request)
        });
        let input = r.toolbar_state.main.input();
        main.on_copy_screenshot_requested(move || {
            later_main(&input, generation, revision, || {
                if pin_editor::active() {
                    pin_editor::output(lexift_core::domain::pinned_image::Output::Copy);
                } else {
                    screenshot::output(lexift_core::domain::screenshot::ScreenshotOutput::Copy)
                }
            })
        });
        let input = r.toolbar_state.main.input();
        main.on_refresh_requested(move || {
            later_main(&input, generation, revision, screenshot::refresh::request)
        });
        let input = r.toolbar_state.main.input();
        main.on_recognize_text_requested(move || {
            later_main(&input, generation, revision, screenshot::recognize_text)
        });
        let input = r.toolbar_state.main.input();
        main.on_recognition_menu(move || {
            later_main(
                &input,
                generation,
                revision,
                screenshot::delay::recognition_menu,
            )
        });
        let input = r.toolbar_state.main.input();
        main.on_crop_requested(move || later_main(&input, generation, revision, image_crop::begin));
        let input = r.toolbar_state.main.input();
        main.on_transform_requested(move || {
            later_main(
                &input,
                generation,
                revision,
                screenshot::delay::transform_menu,
            )
        });
        let input = r.toolbar_state.main.input();
        main.on_crop_action(move |apply| {
            later_main(&input, generation, revision, move || {
                image_crop::finish(apply)
            })
        });
        let input = r.toolbar_state.main.input();
        main.on_long_capture_requested(move || {
            later_main(&input, generation, revision, screenshot::long::request)
        });
        let input = r.toolbar_state.main.input();
        main.on_pin_screenshot_requested(move || {
            later_main(&input, generation, revision, || {
                screenshot::output(lexift_core::domain::screenshot::ScreenshotOutput::Pin)
            })
        });
        main.set_can_download(export::available(r));
        let input = r.toolbar_state.main.input();
        main.on_delete_requested(move || later_main(&input, generation, revision, delete_selected));
        let input = r.toolbar_state.main.input();
        main.on_finish_path_requested(move || {
            later_main(&input, generation, revision, finish_polyline)
        });
        let input = r.toolbar_state.main.input();
        main.on_backspace_requested(move || {
            later_main(&input, generation, revision, backspace_polyline)
        });
        let input = r.toolbar_state.main.input();
        main.on_finish_requested(move || {
            later_main(&input, generation, revision, || {
                if pin_editor::active() {
                    pin_editor::finish();
                } else if screenshot::active() {
                    if !screenshot::return_to_mask() {
                        screenshot::cancel();
                    }
                } else {
                    close();
                }
            })
        });
        let input = r.toolbar_state.main.input();
        let lifecycle = r.lifecycle.clone();
        main.on_escape_requested(move || {
            let origin = focus_origin(&lifecycle);
            later_main(&input, generation, revision, move || escape_from(origin));
        });
        let lifecycle = r.lifecycle.clone();
        main.on_drag_requested(move || {
            let origin = focus_origin(&lifecycle);
            if !main_current(generation, revision) {
                return;
            }
            choice::dismiss_from(origin);
            REGISTRY.with(|slot| {
                if let Some(r) = slot.borrow_mut().as_mut()
                    && permits_focus_activation(r, origin)
                {
                    r.toolbar_state.main.cancel_position();
                    r.toolbar_state.toolbar_drag = r.toolbar_state.toolbar_press;
                }
            });
        });
        let input = r.toolbar_state.main.input();
        main.window().on_close_requested(move || {
            later_main(&input, generation, revision, close);
            slint::CloseRequestResponse::KeepWindowShown
        });
        main.window()
            .set_size(slint::LogicalSize::new(main.get_toolbar_width(), 54.));
        if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
            let elapsed = toolbar_start.elapsed();
            timing.toolbar_create += elapsed;
            timing.largest_stage = timing.largest_stage.max(elapsed);
        }
        r.sync_mode_display();
        let query_start = Instant::now();
        r.canvas_state.pending_displays = if history_editor::active() {
            vec![]
        } else if r.screenshot.as_ref().is_some_and(|e| e.pin.is_some()) {
            r.canvas_state.canvases.iter().map(|c| c.bounds).collect()
        } else {
            (r.lifecycle.annotation_displays)()
        };
        if !history_editor::active() && !r.screenshot.as_ref().is_some_and(|e| e.pin.is_some()) {
            r.document.session.displays = r.canvas_state.pending_displays.clone();
        }
        if let Some(timing) = r.canvas_state.cold_open_timing.as_mut() {
            let elapsed = query_start.elapsed();
            timing.display_query += elapsed;
            timing.largest_stage = timing.largest_stage.max(elapsed);
            timing.largest_callback = timing.largest_callback.max(callback_start.elapsed());
        }
        r.toolbar_state
            .main
            .prepare_after(Duration::from_millis(16), move || {
                bootstrap_tick(generation, revision)
            });
        Some(generation)
    });
    if let Some(session) = opened {
        emit_export(lexift_core::domain::annotation_export::ExportEvent::Opened { session });
    }
}

impl Registry {
    /// Child teardown can synchronously forward native input to any session window.
    /// Keep those callbacks outside the coordinator borrow without retiring owners.
    pub(super) fn pause_native_pointer_inputs(&self) -> Vec<window::PointerPause> {
        let mut guards = self.toolbar_state.pause_inputs();
        guards.extend(self.canvas_state.pause_inputs());
        if let Some(edit) = self.editor.edit() {
            guards.push(edit.pause_pointer());
        }
        guards
    }

    pub(super) fn close(&mut self) {
        screenshot::delay::retire_menu(&self.lifecycle);
        screenshot::size_input::close(self);
        screenshot::keyboard::invalidate(self);
        let _pointer_guards = self.pause_native_pointer_inputs();
        crate::pinned_screenshot::set_annotation_interaction(true);
        if let Some(editing) = self.screenshot.take() {
            tracing::debug!(
                session = editing.id,
                "Closing annotation registry with an active frozen editor"
            );
            if let Some((id, edit)) = editing.pin {
                pin_editor::retain_closing(self, id, edit);
            } else {
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if screenshot::mask_editor_failed(editing.id) {
                        return;
                    }
                    screenshot::emit(lexift_core::domain::screenshot::ScreenshotEvent::Failed {
                        session: editing.id,
                        error: crate::i18n::tr("Screenshot unavailable"),
                    })
                });
            }
        }
        self.hints.clear();
        self.fonts.subscription = None;
        defer_export(
            lexift_core::domain::annotation_export::ExportEvent::Closed {
                session: self.generation,
            },
        );
        self.export.cancel();
        drag_timing::clear();
        self.toolbar_state.toolbar_drag = None;
        self.toolbar_state.toolbar_press = None;
        // Invalidate queued input before native teardown can emit callbacks.
        // No parameter replay or editor restoration belongs to a dying session.
        self.generation = self.generation.wrapping_add(1);
        self.toolbar_state.main.retire_input();
        self.toolbar_state.panel.retire_input();
        self.toolbar_state.watermark.retire_input();
        self.editor.retire_input();
        self.toolbar_state.menus.retire_input();
        for canvas in &self.canvas_state.canvases {
            canvas.retire_input();
        }
        self.focus.cancel();
        if let Some(active) = self.gesture.take() {
            let _ = active.cancel(&mut self.document.session);
        }
        self.pending_drawing.cancel();
        self.render_state
            .native_presenter
            .close(self.lifecycle.annotation_renderer.as_ref());
        self.render_state.scene_compiler.clear();
        self.render_state.scene_revision = 0;
        if let Some(timing) = self.canvas_state.cold_open_timing.take() {
            timing.report("cancelled", self.canvas_state.pending_displays.len());
            self.canvas_state.cold_open_measured = true;
        }
        self.close_panel();
        self.editor.clear();
        self.close_watermark_input();
        (self.lifecycle.annotation_magnifier_sync)(&[], &[]);
        if let Some(capture) = &self.lifecycle.annotation_screen_capture {
            capture.clear();
        }
        self.render_state.mosaic = mosaic::State::default();
        crate::annotation_sticker::clear_cache();
        self.timer.stop();
        self.toolbar_state.layout_timer.stop();
        self.render_state.magnifier_timer.stop();
        self.render_state.frame_tasks.clear();
        self.canvas_state.annotation_ready = false;
        self.canvas_state.pending_displays.clear();
        self.canvas_state.bootstrap_cursor = 0;
        self.render_state.magnifier_sync = MagnifierSync::Cold;
        self.render_state.magnifier_sync_revision =
            self.render_state.magnifier_sync_revision.wrapping_add(1);
        self.render_state.first_magnifier_timing = None;
        self.render_state.first_magnifier_measured = false;
        self.pending_edit_panel = false;
        self.document.mode = InteractionMode::Tool(0);
        self.document.session.clear();
        self.toolbar_state.toolbar_owner = None;
        self.canvas_state.canvases.clear();
        self.toolbar_state.main.clear();
        self.document.parameter_values = parameters::State::new();
        if !self.fonts.names().is_empty() {
            self.reset_font_defaults();
        }
        self.document.selected = [0, 4, 7, 9, 10, 11, 13];
        self.hovered = None;
        self.sync_edit_scope();
    }
}

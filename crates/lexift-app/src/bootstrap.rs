use std::sync::Arc;

use i_slint_backend_winit::{WinitWindowAccessor, winit::window::ResizeDirection};
use lexift_core::ports::instance::InstanceStatus;
use lexift_core::ports::tray::{TrayHandler, TrayPort};

use crate::{controller::AppController, lifecycle, wiring::AppServices};

pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    lexift_observability::init();
    lifecycle::on_start();

    #[cfg(not(feature = "m1-demo"))]
    let platform = lexift_platform::PlatformCapabilities::new();
    #[cfg(feature = "m1-demo")]
    let platform = lexift_platform::PlatformCapabilities::mock();
    let instance = platform.instance();
    if let Some(instance) = &instance
        && instance.acquire()? == InstanceStatus::AlreadyRunning
    {
        tracing::info!("another Lexift instance is already running");
        lifecycle::on_exit();
        return Ok(());
    }

    // Slint fixes the renderer when the platform is selected, before any window is created.
    // Keep its built-in environment override for diagnostics and per-machine preferences.
    #[cfg(not(feature = "renderer-diagnostic"))]
    let renderer = if std::env::var_os("SLINT_BACKEND").is_some() {
        None
    } else if lexift_platform::prefer_software_renderer() {
        Some("software")
    } else {
        Some("femtovg")
    };
    let _shell_policy = lexift_platform::protect_window_thread()?;
    let selector = slint::BackendSelector::new().backend_name("winit".into());
    #[cfg(not(feature = "renderer-diagnostic"))]
    let selector = if let Some(renderer) = renderer {
        selector.renderer_name(renderer.into())
    } else {
        selector
    };
    #[cfg(target_os = "windows")]
    let selector =
        selector.with_winit_window_attributes_hook(lexift_platform::default_window_attributes);
    selector.select()?;
    #[cfg(not(feature = "renderer-diagnostic"))]
    tracing::info!(
        renderer = renderer.unwrap_or("environment override"),
        "Slint renderer selected"
    );
    #[cfg(not(feature = "renderer-diagnostic"))]
    let software_renderer = renderer == Some("software")
        || std::env::var("SLINT_BACKEND")
            .is_ok_and(|value| value.eq_ignore_ascii_case("winit-software"));
    #[cfg(feature = "renderer-diagnostic-software")]
    let software_renderer = true;
    #[cfg(all(
        feature = "renderer-diagnostic",
        not(feature = "renderer-diagnostic-software")
    ))]
    let software_renderer = false;

    let services = AppServices::for_current_build(platform)?;
    services
        .state
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .deepseek_environment_key = std::env::var("LEXIFT_DEEPSEEK_API_KEY")
        .ok()
        .is_some_and(|s| !s.trim().is_empty());
    let initial_state = services
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let screen_for_popup = services.screen.clone();
    let screen_for_toolbar = services.screen.clone();
    let screen_for_annotation = services.screen.clone();
    let magnifier_for_annotation = lexift_platform::annotation_magnifier_port();
    let magnifier_for_refresh = magnifier_for_annotation.clone();
    let screen_capture_for_annotation = lexift_platform::annotation_screen_capture_port();
    let renderer_for_annotation = lexift_platform::annotation_render_port();
    let tray_for_cancel = services.tray.clone();
    let history_runtime = lexift_platform::clipboard_history_capabilities()
        .ok()
        .and_then(|ports| crate::clipboard_history::HistoryRuntime::new(ports).ok());
    let history_supported = history_runtime.is_some();
    let ui = lexift_ui::Ui::new(
        &initial_state,
        |window| {
            // Keep Winit's Shell registration consistent with the native auxiliary policy
            // before the first show. This also covers every annotation-owned window.
            match window.with_winit_window(lexift_platform::configure_menu_window) {
                Some(Ok(())) => {}
                None => return lexift_ui::PassiveWindowPreparation::Pending,
                Some(Err(error)) => {
                    tracing::warn!(%error, "auxiliary window shell policy is unavailable");
                    return lexift_ui::PassiveWindowPreparation::Failed;
                }
            }
            match lexift_platform::configure_passive_tool_window(&window.window_handle()) {
                Ok(lexift_platform::PassiveToolWindowPreparation::Ready) => {
                    lexift_ui::PassiveWindowPreparation::Ready
                }
                Ok(lexift_platform::PassiveToolWindowPreparation::Pending) => {
                    lexift_ui::PassiveWindowPreparation::Pending
                }
                Err(error) => {
                    tracing::warn!(%error, "passive window activation policy is unavailable");
                    lexift_ui::PassiveWindowPreparation::Failed
                }
            }
        },
        lexift_ui::WindowLifecycleCallbacks::new(
            |window, sink| match lexift_platform::enable_tool_window_interaction(
                &window.window_handle(),
                Box::new(move |event| sink(map_pointer_event(event))),
            ) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "tool window interaction could not be enabled");
                    false
                }
            },
            |window| match lexift_platform::activate_user_requested_window(&window.window_handle())
            {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "user-requested window activation failed");
                    false
                }
            },
            |window| match lexift_platform::begin_window_drag(&window.window_handle()) {
                Ok(started) => started,
                Err(error) => {
                    tracing::warn!(%error, "window drag failed");
                    false
                }
            },
            |window, edge, native_hit_test| {
                let platform_edge = popup_resize_platform_edge(edge);
                match lexift_platform::prepare_window_resize_tracking(
                    &window.window_handle(),
                    platform_edge,
                ) {
                    Ok(true) => {}
                    Ok(false) => return false,
                    Err(error) => {
                        tracing::warn!(%error, "popup resize tracking could not be prepared");
                        return false;
                    }
                }
                if native_hit_test {
                    // DefWindowProc will enter the sizing loop for the real HTTOP press.
                    return true;
                }
                let direction = popup_resize_direction(edge);
                match window.with_winit_window(|winit_window| {
                    winit_window.drag_resize_window(direction)
                }) {
                    Some(Ok(())) => true,
                    Some(Err(error)) => {
                        if let Err(cancel_error) =
                            lexift_platform::cancel_window_resize_tracking(&window.window_handle())
                        {
                            tracing::warn!(%cancel_error, "popup resize tracking could not be cancelled");
                        }
                        tracing::warn!(%error, "Winit could not start popup resize");
                        false
                    }
                    None => {
                        if let Err(error) =
                            lexift_platform::cancel_window_resize_tracking(&window.window_handle())
                        {
                            tracing::warn!(%error, "popup resize tracking could not be cancelled");
                        }
                        tracing::warn!("Winit window is unavailable for popup resize");
                        false
                    }
                }
            },
            |window, enabled| match lexift_platform::set_popup_dismissal(
                &window.window_handle(),
                enabled,
            ) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, enabled, "popup automatic dismissal could not be updated");
                    false
                }
            },
            |child, owner| match lexift_platform::attach_tool_window(
                &child.window_handle(),
                &owner.window_handle(),
            ) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "tool window owner could not be attached");
                    false
                }
            },
            || match lexift_platform::trim_process_working_set() {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "idle resident memory trim failed");
                    false
                }
            },
        )
        .with_clipboard_history_support(history_supported)
        .with_modal_parent_input(|window, enabled| {
            match lexift_platform::set_modal_parent_enabled(&window.window_handle(), enabled) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, enabled, "modal parent input could not be updated");
                    false
                }
            }
        })
        .with_screen_interaction(
            lexift_platform::with_screen_interaction_creation,
            |window, bounds, frame| {
                match window.with_winit_window(|native| lexift_platform::prepare_screen_interaction_window(native,bounds,frame)) {
                    Some(Ok(())) => lexift_ui::PassiveWindowPreparation::Ready,
                    None => lexift_ui::PassiveWindowPreparation::Pending,
                    Some(Err(error)) => { tracing::warn!(%error,"screen host preparation failed"); lexift_ui::PassiveWindowPreparation::Failed }
                }
            },
        )
        .with_screen_frame_handoff(
            |window| match lexift_platform::complete_screen_interaction_frame(&window.window_handle()) {
                Ok(ready) => ready,
                Err(error) => { tracing::warn!(%error,"region surface handoff failed"); false }
            },
        )
        .with_ocr_selection_dismissal(|window,enabled|lexift_platform::set_ocr_selection_dismissal(&window.window_handle(),enabled).is_ok())
        .with_clipboard_history_dismissal(|window,enabled| lexift_platform::set_clipboard_history_dismissal(&window.window_handle(),enabled).is_ok())
        .with_about_links(|link| match lexift_platform::open_web_link(link.url()) {
            Ok(()) => true,
            Err(error) => { tracing::warn!(%error, "About link could not be opened"); false }
        })
        .with_pinned_image_policy(|window,topmost,interactive,inset|lexift_platform::configure_pinned_image(&window.window_handle(),topmost,interactive,inset).is_ok())
        .with_pinned_passthrough_frame(|window,frame|lexift_platform::present_pinned_passthrough(&window.window_handle(),frame).is_ok())
        .with_pinned_image_preparation(|window| lexift_platform::prepare_pinned_image_window(&window.window_handle()).is_ok())
        .with_app_window_preparation(|window, role| {
            match window.with_winit_window(|native| lexift_platform::configure_window_shell_role(native, role == lexift_ui::WindowRole::Settings)) {
                Some(Ok(())) => lexift_ui::PassiveWindowPreparation::Ready,
                Some(Err(error)) => { tracing::warn!(%error, "application window Shell preparation failed"); lexift_ui::PassiveWindowPreparation::Failed }
                None => lexift_ui::PassiveWindowPreparation::Pending,
            }
        })
        .with_app_window_icon(|window| {
            match lexift_platform::configure_app_window_icon(&window.window_handle()) {
                Ok(()) => true,
                Err(error) => {
                    tracing::debug!(%error, "native application icon is not available yet");
                    false
                }
            }
        })
        .with_menu_window_preparation(|window| {
            match window.with_winit_window(lexift_platform::configure_menu_window) {
                Some(Ok(())) => true,
                Some(Err(error)) => {
                    tracing::warn!(%error, "menu taskbar policy could not be configured");
                    false
                }
                None => false,
            }
        })
        .with_tray_menu_cancelled(move || {
            if let Some(tray) = &tray_for_cancel { tray.menu_cancelled(); }
        })
        .with_llm_query(crate::llm_credentials::discovery_callback(
            services.runtime.handle().clone(), services.credential_store.clone(),
            Arc::new(lexift_translate::providers::llm::LlmService::new()?),
        ))
        .with_countdown_handoff(|windows,prepare|lexift_platform::countdown_handoff(windows,prepare).unwrap_or(false))
        .with_recording_preview_surface(lexift_platform::position_recording_preview_surface)
        .with_countdown_window(|window| window.with_winit_window(lexift_platform::configure_countdown_window).is_some_and(|r| r.is_ok()))
        .with_capture_view_exclusion(|window, excluded| window.with_winit_window(|native| lexift_platform::set_view_capture_exclusion(native, excluded)).is_some_and(|r| r.is_ok()))
        .with_stroke_motion_history(|window, enabled| {
            window.with_winit_window(|native| lexift_platform::set_stroke_motion_history(native, enabled));
        })
        .with_hint_window(|window| window.with_winit_window(lexift_platform::configure_hint_window).is_some_and(|result| result.is_ok()))
        .with_popup_work_area(move |point| {
            screen_for_popup
                .as_ref()?
                .work_area_for_point(point)
                .ok()
        })
        .with_screenshot_displays(|| lexift_platform::screenshot_display_metrics().unwrap_or_default())
        .with_window_pin_presentation(|window| lexift_platform::confirm_window_pin_presentation(&window.window_handle()))
        .with_screenshot_refresh_presentation(|windows,presented| lexift_platform::complete_screenshot_refresh(windows,presented).unwrap_or(false))
        .with_screenshot_refresh_order(|windows,active| lexift_platform::order_screenshot_refresh_views(windows,active).is_ok())
        .with_annotation_canvas(
            move || screen_for_annotation.as_ref().and_then(|screen| screen.displays().ok()).unwrap_or_default(),
            |window, enabled| match lexift_platform::set_annotation_click_through(&window.window_handle(), enabled) {
                Ok(()) => true,
                Err(error) => { tracing::warn!(%error, "annotation canvas input mode could not be changed"); false }
            },
            |window, rgba, width, height| {
                match lexift_platform::present_annotation_frame(
                    &window.window_handle(), rgba, width, height,
                ) {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::warn!(%error, "annotation canvas frame could not be presented");
                        false
                    }
                }
            },
        )
        .with_annotation_magnifier(move |views, windows| {
            let Some(port) = &magnifier_for_annotation else { return views.is_empty() };
            let overlays = windows.iter()
                .filter_map(|window| lexift_platform::annotation_window_token(&window.window_handle()))
                .collect::<Vec<_>>();
            match port.sync(views, &overlays) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "annotation magnifier could not be synchronized");
                    false
                }
            }
        }, move || {
            let Some(port) = &magnifier_for_refresh else { return false };
            match port.refresh() {
                Ok(()) => true,
                Err(error) => { tracing::warn!(%error, "annotation magnifier refresh failed"); false }
            }
        })
        .with_annotation_screen_capture(screen_capture_for_annotation)
        .with_annotation_export_support(lexift_platform::annotation_save_port().is_some_and(|p| p.is_available()) && lexift_platform::annotation_screen_capture_port().is_some_and(|p| p.is_available()))
        .with_annotation_renderer(renderer_for_annotation)
        .with_pin_window_budget(software_renderer.then_some((8192, 16_000_000)))
        .with_annotation_window_token(|window| {
            lexift_platform::annotation_window_token(&window.window_handle())
        })
        .with_annotation_foreground(lexift_platform::annotation_foreground_token)
        .with_screenshot_focus_return(lexift_platform::screenshot_focus_return)
        .with_screenshot_double_click_interval(lexift_platform::screenshot_double_click_interval)
        .with_annotation_brush_cursor(|window, diameter| {
            lexift_platform::set_annotation_brush_cursor(&window.window_handle(), diameter).is_ok()
        })
        .with_image_pan_cursor(|window, closed| {
            lexift_platform::set_image_pan_cursor(&window.window_handle(),closed).is_ok()
        })
        .with_annotation_corner_cursor(|window, active| {
            match lexift_platform::set_annotation_corner_cursor(&window.window_handle(), active) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "annotation corner cursor could not be changed");
                    false
                }
            }
        })
        .with_toolbar_cursor_position(move || {
            screen_for_toolbar.as_ref()?.cursor_position().ok()
        })
        .with_screenshot_cursor_position(|point| lexift_platform::set_screenshot_cursor_position(point).is_ok())
        .with_window_interaction_cancellation(|window| lexift_platform::cancel_window_interaction(&window.window_handle()).is_ok())
        .with_toolbar_drag_cancellation(|window| {
            lexift_platform::cancel_toolbar_drag_on_escape(&window.window_handle())
        })
        .with_toolbar_target_current({
            let selection = services.selection.clone();
            move |target| selection.as_ref().is_some_and(|port| port.passive_target() == Some(target))
        })
        .with_passive_toolbar_interaction(|window, sink| {
            match lexift_platform::enable_passive_tool_window_interaction(
                &window.window_handle(),
                Box::new(move |event| sink(map_pointer_event(event))),
            ) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "selection toolbar interaction could not be enabled");
                    false
                }
            }
        })
        .with_resize_background(move |window, color_rgb| {
            if !software_renderer {
                return true;
            }
            match lexift_platform::configure_resize_background(&window.window_handle(), color_rgb) {
                Ok(()) => true,
                Err(error) => {
                    tracing::debug!(%error, "software resize background fill could not be installed");
                    false
                }
            }
        })
        .with_capture_feedback(|window| lexift_platform::configure_capture_feedback(&window.window_handle()).is_ok())
        .with_recording_windows(|window,role|lexift_platform::configure_recording_window(&window.window_handle(),match role {
            lexift_ui::RecordingWindowRole::Interaction=>lexift_platform::RecordingWindowRole::Interaction,
            lexift_ui::RecordingWindowRole::Feedback=>lexift_platform::RecordingWindowRole::Feedback,
            lexift_ui::RecordingWindowRole::Control=>lexift_platform::RecordingWindowRole::Control,
        }).is_ok())
        .with_window_paint_repair(move |window, repair| {
            if !software_renderer {
                return true;
            }
            match lexift_platform::configure_window_geometry_repair(
                &window.window_handle(),
                Box::new(move || repair()),
            ) {
                Ok(()) => true,
                Err(error) => {
                    tracing::debug!(%error, "software window paint repair could not be installed");
                    false
                }
            }
        })
        .with_translation_popup_corners(|window| {
            match lexift_platform::configure_translation_popup_corners(&window.window_handle()) {
                lexift_platform::PopupCornerMode::NativeRounded => {
                    lexift_ui::PopupCornerMode::NativeDwm
                }
                lexift_platform::PopupCornerMode::OpaqueSquare => {
                    lexift_ui::PopupCornerMode::OpaqueSquare
                }
                lexift_platform::PopupCornerMode::SlintRounded => {
                    lexift_ui::PopupCornerMode::SlintRounded
                }
            }
        }),
    )?;
    let controller = Arc::new(
        AppController::new(
            services.runtime.handle().clone(),
            Arc::clone(&services.state),
            services.selection.clone(),
            services.screen.clone(),
            Arc::clone(&services.translator),
            Arc::clone(&services.settings_store),
            Arc::new(ui.handle()),
        )
        .with_runtime_manager(Arc::clone(&services.runtime_manager))
        .with_credential_management(
            Arc::clone(&services.credential_store),
            Arc::clone(&services.credential_reference),
            services.clipboard.clone(),
        )
        .with_speech(services.speech.clone())
        .with_history(history_runtime)
        .with_screenshot(
            lexift_platform::annotation_save_port()
                .zip(services.clipboard.clone())
                .map(|(save, clipboard)| {
                    Arc::new(crate::screenshot::ScreenshotRuntime::new(
                        lexift_platform::annotation_screen_capture_port,
                        save,
                        Arc::new(lexift_ui::SoftwareExportRenderer),
                        clipboard,
                    ))
                }),
        )
        .with_annotation_export(lexift_platform::annotation_save_port().map(|save| {
            Arc::new(crate::annotation_export::ExportRuntime::new(
                lexift_platform::annotation_screen_capture_port,
                save,
                Arc::new(lexift_ui::SoftwareExportRenderer),
            ))
        }))
        .with_ocr(
            lexift_platform::local_ocr_port()
                .ok()
                .zip(lexift_platform::annotation_screen_capture_port())
                .map(|(port, capture)| Arc::new(crate::ocr::OcrRuntime::new(port, capture))),
        ),
    );
    if let Some(speech) = &services.speech {
        use lexift_core::ports::speech::SpeechEventHandler;
        let controller_for_speech = Arc::downgrade(&controller);
        let handler: SpeechEventHandler = Arc::new(move |event| {
            if let Some(controller) = controller_for_speech.upgrade() {
                controller.dispatch(lexift_core::AppEvent::PopupSpeechStateChanged {
                    session_id: event.session_id,
                    source: event.source,
                    speaking: event.speaking,
                    error: event.error,
                });
            }
        });
        speech.set_event_handler(handler);
    }
    if let Some(instance) = &instance {
        // Drain second-launch notifications without opening a view or transferring focus.
        if let Err(error) = instance.set_activation_handler(Arc::new(|| {
            tracing::debug!("second launch kept the existing instance in the background");
        })) {
            tracing::warn!(%error, "second-launch notification handler is unavailable");
        }
    }
    ui.on_event(
        {
            let controller = Arc::clone(&controller);
            move |event| controller.dispatch(event)
        },
        {
            let screen = services.screen.clone();
            move || {
                let screen = screen.as_ref()?;
                let cursor = screen.cursor_position().ok()?;
                let work_area = screen.work_area_for_point(cursor).ok()?;
                Some((cursor, work_area))
            }
        },
    );
    controller.start_history();
    controller.dispatch(lexift_core::AppEvent::Ocr(
        lexift_core::domain::ocr::OcrEvent::RefreshResources,
    ));
    #[cfg(not(feature = "m1-demo"))]
    {
        let weak = Arc::downgrade(&controller);
        let selection_for_target = services.selection.clone();
        if let Err(error) = lexift_platform::start_selection_monitor(Arc::new(move |gesture| {
            if let Some(controller) = weak.upgrade() {
                if !controller.selection_toolbar_enabled() {
                    return;
                }
                let event = match gesture {
                    lexift_platform::SelectionGesture::Started => {
                        lexift_core::AppEvent::SelectionInteractionStarted
                    }
                    lexift_platform::SelectionGesture::Completed { start, end: anchor } => {
                        lexift_core::AppEvent::SelectionGestureCompleted {
                            start,
                            anchor,
                            target: selection_for_target
                                .as_ref()
                                .and_then(|port| port.passive_target()),
                        }
                    }
                };
                controller.dispatch(event);
            }
        })) {
            tracing::warn!(%error, "selection toolbar mouse monitor is unavailable");
        }
    }
    if let Err(error) = services
        .runtime_manager
        .start_hotkey(controller.translate_hotkey_handler())
    {
        tracing::warn!(%error, "global translate hotkey is unavailable");
    }
    if let Err(error) = services.runtime_manager.reconcile_autostart() {
        tracing::warn!(%error, "launch-at-login registration could not be reconciled");
    }
    let ocr_ui = ui.handle();
    if let Err(error) = services
        .runtime_manager
        .start_ocr_hotkey(Arc::new(move || ocr_ui.request_ocr()))
    {
        tracing::warn!(%error,"OCR shortcut registration failed");
    }
    let annotation_ui = ui.handle();
    let annotation_result = services
        .runtime_manager
        .start_annotation_hotkey(Arc::new(move || {
            annotation_ui.toggle_annotation_toolbar();
        }));
    ui.handle()
        .set_annotation_hotkey_status(match annotation_result {
            Ok(()) => "Registered".into(),
            Err(error) => {
                tracing::warn!(%error, "annotation preview shortcut is unavailable");
                format!("Unavailable: {error}")
            }
        });
    let screenshot_controller = Arc::downgrade(&controller);
    let screenshot_screen = services.screen.clone();
    if let Err(error) = services
        .runtime_manager
        .start_screenshot_hotkey(Arc::new(move || {
            if let Some(controller) = screenshot_controller.upgrade() {
                let metadata = {
                    let s = controller.state.lock().unwrap_or_else(|p| p.into_inner());
                    (lexift_core::domain::screenshot::delay_available(&s), s.screenshot.phase,
                        s.pinned_images.values().any(|p| p.busy), s.pinned_images.values().any(|p| p.editing.is_some()),
                        s.annotation_export.request.is_some(), s.ocr.phase)
                };
                tracing::debug!(eligible=metadata.0, phase=?metadata.1, pin_busy=metadata.2, pin_editing=metadata.3,
                    exporting=metadata.4, ocr=?metadata.5, "Screenshot shortcut input");
                let trigger = lexift_core::domain::screenshot::ShortcutTrigger {
                    foreground: lexift_platform::annotation_foreground_token(),
                    point: screenshot_screen
                        .as_ref()
                        .and_then(|screen| screen.cursor_position().ok()),
                };
                controller.dispatch(lexift_core::AppEvent::Screenshot(
                    lexift_core::domain::screenshot::ScreenshotEvent::ShortcutRequested(trigger),
                ));
            }
        }))
    {
        tracing::warn!(%error, "screenshot shortcut registration failed");
    }
    if let Some(port) = services.runtime_manager.hotkey_port() {
        let custom_ui = ui.handle();
        if let Err(error) = port.register_custom_screenshot_hotkey(Arc::new(move || {
            custom_ui.request_custom_screenshot();
        })) {
            tracing::warn!(%error, "custom screenshot shortcut registration failed");
        }
    }
    controller.dispatch(lexift_core::AppEvent::HotkeyRegistrationsChanged(
        services.runtime_manager.hotkey_registrations(),
    ));
    if let Some(tray) = &services.tray {
        let menu_ui = ui.handle();
        tray.set_menu_handler(Arc::new(move |request| {
            tracing::debug!(request_id = request.request_id, "Dispatch tray menu intent");
            menu_ui.show_tray_menu(request);
        }));
    }
    let tray_registered = register_tray(services.tray.as_ref(), controller.tray_handler());
    ui.set_background_mode(tray_registered);
    controller.dispatch(lexift_core::AppEvent::Started);
    #[cfg(all(test, debug_assertions, target_os = "windows"))]
    let native_pin_result = if std::env::var_os("LEXIFT_NATIVE_PIN_REPRO").is_some() {
        Some(lexift_ui::start_native_pin_repro(std::rc::Rc::new(
            |window, label, click| {
                lexift_platform::diagnose_pin_hit(&window.window_handle(), label, click)
            },
        )))
    } else {
        None
    };

    let result = ui.run(!tray_registered).map_err(Into::into);
    tracing::debug!("UI event loop and window registries retired");

    lexift_platform::stop_selection_monitor();

    drop(controller);
    drop(ui);
    drop(services);
    tracing::debug!("App services retired");
    lifecycle::on_exit();
    #[cfg(all(test, debug_assertions, target_os = "windows"))]
    if let Some(result) = native_pin_result {
        assert!(
            result.get() && lexift_platform::pin_diagnostic_windows_destroyed(),
            "native screenshot roundtrip failed; inspect PIN_NATIVE diagnostics"
        );
    }

    result
}

fn map_pointer_event(event: lexift_platform::PopupPointerEvent) -> lexift_ui::PopupPointerInput {
    match event {
        lexift_platform::PopupPointerEvent::NativeMoveFinished => {
            lexift_ui::PopupPointerInput::NativeMoveFinished
        }
        lexift_platform::PopupPointerEvent::FramePresented => {
            lexift_ui::PopupPointerInput::FramePresented
        }
        lexift_platform::PopupPointerEvent::FeedbackFramePresented => {
            lexift_ui::PopupPointerInput::FeedbackFramePresented
        }
        lexift_platform::PopupPointerEvent::LeftCancelled { x, y } => {
            lexift_ui::PopupPointerInput::LeftCancelled { x, y }
        }
        lexift_platform::PopupPointerEvent::Moved { x, y } => {
            lexift_ui::PopupPointerInput::Moved { x, y }
        }
        lexift_platform::PopupPointerEvent::Exited => lexift_ui::PopupPointerInput::Exited,
        lexift_platform::PopupPointerEvent::MiddlePressed { x, y } => {
            lexift_ui::PopupPointerInput::MiddlePressed { x, y }
        }
        lexift_platform::PopupPointerEvent::RightPressed { x, y } => {
            lexift_ui::PopupPointerInput::RightPressed { x, y }
        }
        lexift_platform::PopupPointerEvent::RightReleased { x, y } => {
            lexift_ui::PopupPointerInput::RightReleased { x, y }
        }
        lexift_platform::PopupPointerEvent::LeftPressed { x, y } => {
            lexift_ui::PopupPointerInput::LeftPressed { x, y }
        }
        lexift_platform::PopupPointerEvent::LeftReleased { x, y } => {
            lexift_ui::PopupPointerInput::LeftReleased { x, y }
        }
        lexift_platform::PopupPointerEvent::Scrolled {
            x,
            y,
            delta_x,
            delta_y,
            message_ms,
        } => lexift_ui::PopupPointerInput::Scrolled {
            x,
            y,
            delta_x,
            delta_y,
            message_ms,
        },
        lexift_platform::PopupPointerEvent::DismissRequested { cause } => {
            lexift_ui::PopupPointerInput::DismissRequested {
                cause: match cause {
                    lexift_platform::PopupDismissCause::Escape => {
                        lexift_ui::PopupDismissCause::Escape
                    }
                    lexift_platform::PopupDismissCause::PointerOutside => {
                        lexift_ui::PopupDismissCause::PointerOutside
                    }
                    lexift_platform::PopupDismissCause::ForegroundChanged => {
                        lexift_ui::PopupDismissCause::ForegroundChanged
                    }
                },
            }
        }
        lexift_platform::PopupPointerEvent::NativeTopResizeRequested => {
            lexift_ui::PopupPointerInput::NativeTopResizeRequested
        }
        lexift_platform::PopupPointerEvent::Resized { width, height } => {
            lexift_ui::PopupPointerInput::Resized { width, height }
        }
        lexift_platform::PopupPointerEvent::ResizeFinished { width, height } => {
            lexift_ui::PopupPointerInput::ResizeFinished { width, height }
        }
    }
}

fn register_tray(tray: Option<&Arc<dyn TrayPort>>, handler: TrayHandler) -> bool {
    let Some(tray) = tray else {
        return false;
    };
    match tray.register(handler) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "system tray is unavailable; closing the main window will exit");
            false
        }
    }
}

fn popup_resize_platform_edge(
    edge: lexift_ui::PopupResizeEdge,
) -> lexift_platform::PopupResizeEdge {
    match edge {
        lexift_ui::PopupResizeEdge::Left => lexift_platform::PopupResizeEdge::Left,
        lexift_ui::PopupResizeEdge::Right => lexift_platform::PopupResizeEdge::Right,
        lexift_ui::PopupResizeEdge::Top => lexift_platform::PopupResizeEdge::Top,
        lexift_ui::PopupResizeEdge::Bottom => lexift_platform::PopupResizeEdge::Bottom,
        lexift_ui::PopupResizeEdge::TopLeft => lexift_platform::PopupResizeEdge::TopLeft,
        lexift_ui::PopupResizeEdge::TopRight => lexift_platform::PopupResizeEdge::TopRight,
        lexift_ui::PopupResizeEdge::BottomLeft => lexift_platform::PopupResizeEdge::BottomLeft,
        lexift_ui::PopupResizeEdge::BottomRight => lexift_platform::PopupResizeEdge::BottomRight,
    }
}

fn popup_resize_direction(edge: lexift_ui::PopupResizeEdge) -> ResizeDirection {
    match edge {
        lexift_ui::PopupResizeEdge::Left => ResizeDirection::West,
        lexift_ui::PopupResizeEdge::Right => ResizeDirection::East,
        lexift_ui::PopupResizeEdge::Top => ResizeDirection::North,
        lexift_ui::PopupResizeEdge::Bottom => ResizeDirection::South,
        lexift_ui::PopupResizeEdge::TopLeft => ResizeDirection::NorthWest,
        lexift_ui::PopupResizeEdge::TopRight => ResizeDirection::NorthEast,
        lexift_ui::PopupResizeEdge::BottomLeft => ResizeDirection::SouthWest,
        lexift_ui::PopupResizeEdge::BottomRight => ResizeDirection::SouthEast,
    }
}

#[cfg(test)]
mod tests {
    use lexift_core::{Error, Result};

    use super::*;

    struct FailingTray;

    impl TrayPort for FailingTray {
        fn register(&self, _handler: TrayHandler) -> Result<()> {
            Err(Error::new("tray unavailable"))
        }
    }

    #[test]
    fn tray_registration_failure_keeps_background_mode_disabled() {
        let tray: Arc<dyn TrayPort> = Arc::new(FailingTray);
        assert!(!register_tray(Some(&tray), Arc::new(|_| {})));
        assert!(!register_tray(None, Arc::new(|_| {})));
    }

    #[test]
    fn popup_dismissal_mapping_preserves_the_native_reason() {
        for (native, expected) in [
            (
                lexift_platform::PopupDismissCause::PointerOutside,
                lexift_ui::PopupDismissCause::PointerOutside,
            ),
            (
                lexift_platform::PopupDismissCause::ForegroundChanged,
                lexift_ui::PopupDismissCause::ForegroundChanged,
            ),
        ] {
            assert_eq!(
                map_pointer_event(lexift_platform::PopupPointerEvent::DismissRequested {
                    cause: native
                }),
                lexift_ui::PopupPointerInput::DismissRequested { cause: expected }
            );
        }
    }

    #[test]
    fn popup_resize_edges_map_to_winit_directions() {
        use ResizeDirection as Direction;
        use lexift_ui::PopupResizeEdge as Edge;

        for (edge, expected) in [
            (Edge::Left, Direction::West),
            (Edge::Right, Direction::East),
            (Edge::Top, Direction::North),
            (Edge::Bottom, Direction::South),
            (Edge::TopLeft, Direction::NorthWest),
            (Edge::TopRight, Direction::NorthEast),
            (Edge::BottomLeft, Direction::SouthWest),
            (Edge::BottomRight, Direction::SouthEast),
        ] {
            assert_eq!(popup_resize_direction(edge), expected);
        }
    }
}

#[cfg(all(test, debug_assertions, target_os = "windows"))]
#[test]
#[ignore = "opens the real App; moves the pointer over owned pins; no clipboard output"]
fn native_pin_roundtrip_exact_effects_sequence() {
    run().unwrap();
}

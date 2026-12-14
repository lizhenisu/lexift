//! Actual Slint overlay pixels at both supported test scales.
use crate::OcrSelectionWindow;
use slint::{
    ComponentHandle, Model,
    platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::{cell::RefCell, rc::Rc};
struct TestPlatform(Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>);
impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        *self.0.borrow_mut() = Some(w.clone());
        Ok(w)
    }
}

#[test]
fn live_mask_dimming_matches_full_canvas_before_and_after_clipping() {
    use crate::screen_interaction::selection::live_mask_shade;
    use lexift_core::domain::geometry::Rect;
    use std::fmt::Write;
    let slot = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform(slot.clone()))).unwrap();
    let view = OcrSelectionWindow::new().unwrap();
    view.set_screenshot_mode(true);
    view.set_multi_mode(true);
    view.set_mask_copy_mode(true);
    view.set_frozen_image(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(&[214, 131, 68, 255], 1, 1),
    ));
    view.show().unwrap();
    let window = slot.borrow().as_ref().unwrap().clone();
    let screen = Rect {
        left: -136,
        top: -17,
        right: 264,
        bottom: 283,
    };
    let masks = [
        vec![],
        vec![Rect {
            left: 70,
            top: 40,
            right: 71,
            bottom: 41,
        }],
        vec![
            Rect {
                left: -140,
                top: 11,
                right: 21,
                bottom: 77,
            },
            Rect {
                left: 21,
                top: 65,
                right: 98,
                bottom: 204,
            },
            Rect {
                left: 128,
                top: 165,
                right: 280,
                bottom: 292,
            },
        ],
        vec![Rect {
            left: 500,
            top: 40,
            right: 545,
            bottom: 41,
        }],
    ];
    for scale in [1., 1.25] {
        view.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        view.window().set_size(slint::PhysicalSize::new(400, 300));
        let render = || {
            let mut pixels = vec![slint::Rgb8Pixel::default(); 400 * 300];
            window.request_redraw();
            window.draw_if_needed(|renderer| {
                renderer.render(&mut pixels, 400);
            });
            pixels
        };
        for mask in &masks {
            let mut full = String::new();
            for rect in mask
                .iter()
                .filter_map(|&rect| crate::annotation::path::intersect(screen, rect))
            {
                let x = (rect.left - screen.left) as f32 / scale;
                let y = (rect.top - screen.top) as f32 / scale;
                let right = (rect.right - screen.left) as f32 / scale;
                let bottom = (rect.bottom - screen.top) as f32 / scale;
                write!(full, "M{x} {y}V{bottom}H{right}V{y}Z").unwrap();
            }
            view.set_mask_holes(full.into());
            view.set_stroke_shade_visible(false);
            let reference = render();
            view.set_stroke_shade(live_mask_shade(mask, screen, scale));
            view.set_stroke_shade_visible(true);
            let actual = render();
            let first = actual.iter().zip(&reference).position(|(a, b)| a != b);
            assert!(
                first.is_none(),
                "{scale} {mask:?} first different physical pixel {first:?}"
            );
        }
    }
}
#[test]
fn frozen_pixels_remain_clear_inside_selection_and_dim_outside_at_both_dpis() {
    let slot = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform(slot.clone()))).unwrap();
    let view = OcrSelectionWindow::new().unwrap();
    view.set_frozen_image(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(&vec![255u8; 400 * 300 * 4], 400, 300),
    ));
    view.set_selecting(true);
    view.set_selection_left(100.);
    view.set_selection_top(100.);
    view.set_selection_width(200.);
    view.set_selection_height(120.);
    view.show().unwrap();
    let window = slot.borrow().as_ref().unwrap().clone();
    for scale in [1., 1.25] {
        view.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        view.window().set_size(slint::LogicalSize::new(400., 300.));
        let size = window.size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut pixels, size.width as usize);
        });
        let at = |x: f32, y: f32| {
            pixels[(y * scale) as usize * size.width as usize + (x * scale) as usize]
        };
        assert_eq!(at(150., 150.), slint::Rgb8Pixel::new(255, 255, 255));
        assert!(at(40., 150.).r < 150);
        assert!(at(320., 150.).r < 150);
        assert!(at(150., 250.).r < 150);
    }
}

#[test]
fn live_outline_preserves_stroke_pixels_with_a_local_viewport() {
    use crate::screen_interaction::selection::live_outline;
    use lexift_core::domain::geometry::Rect;
    use std::fmt::Write;
    let slot = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform(slot.clone()))).unwrap();
    let view = OcrSelectionWindow::new().unwrap();
    view.set_screenshot_mode(true);
    view.set_multi_mode(true);
    view.set_mask_copy_mode(true);
    view.set_polygon_mode(true);
    view.set_freehand_mode(true);
    view.set_frozen_image(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(&[214, 131, 68, 255], 1, 1),
    ));
    view.show().unwrap();
    let window = slot.borrow().as_ref().unwrap().clone();
    let screen = Rect {
        left: -136,
        top: -17,
        right: 264,
        bottom: 283,
    };
    let traces: &[&[(f64, f64)]] = &[
        &[(-48., 82.), (91., 158.), (93., 155.), (42., 149.)],
        &[(-163., 50.), (-108., 54.), (-90., 81.13), (-29.27, 44.)],
        &[(-180., 30.), (-150., 54.)],
    ];
    for scale in [1., 1.25] {
        view.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        view.window().set_size(slint::PhysicalSize::new(400, 300));
        let render = || {
            let mut pixels = vec![slint::Rgb8Pixel::default(); 400 * 300];
            window.request_redraw();
            window.draw_if_needed(|renderer| {
                renderer.render(&mut pixels, 400);
            });
            pixels
        };
        for trace in traces {
            let mut path = String::new();
            for (i, &(x, y)) in trace.iter().enumerate() {
                let x = (x - f64::from(screen.left)) / f64::from(scale);
                let y = (y - f64::from(screen.top)) / f64::from(scale);
                write!(path, "{}{x} {y}", if i == 0 { 'M' } else { 'L' }).unwrap();
            }
            view.set_live_outline(crate::LiveOutline::default());
            view.set_polygon_path(path.into());
            let reference = render();
            view.set_polygon_path("".into());
            view.set_live_outline(live_outline(trace, screen, scale));
            let actual = render();
            let mismatch = actual.iter().zip(&reference).position(|(a, b)| a != b);
            assert!(
                mismatch.is_none(),
                "{scale} {trace:?} first different physical pixel {mismatch:?}"
            );
        }
    }
}

#[test]
fn screenshot_selection_info_and_output_toolbar_follow_confirmed_contour() {
    use lexift_core::domain::{settings::ThemePreference, ui_language::UiLanguage};
    let slot = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform(slot.clone()))).unwrap();
    let view = OcrSelectionWindow::new().unwrap();
    view.set_screenshot_mode(true);
    view.set_multi_mode(true);
    view.set_multi_controls(true);
    view.set_mask_copy_mode(true);
    view.set_mask_copy_enabled(true);
    view.set_polygon_mode(true);
    view.set_polygon_closed(true);
    view.set_multi_can_save(true);
    view.set_multi_can_delete(true);
    view.set_selection_dock_anchored(true);
    view.set_selection_dock_left(120.);
    view.set_selection_dock_right(600.);
    view.set_selection_dock_top(100.);
    view.set_selection_dock_bottom(170.);
    view.set_selection_details("480 × 70 px".into());
    view.set_shape_adjustment_available(true);
    view.set_mask_holes("M120 100V170H600V100Z".into());
    let image = slint::SharedPixelBuffer::clone_from_slice(&[255u8; 4], 1, 1);
    view.set_frozen_image(slint::Image::from_rgba8(image));
    view.show().unwrap();
    let window = slot.borrow().as_ref().unwrap().clone();
    for (language, theme, scale) in [
        (UiLanguage::SimplifiedChinese, ThemePreference::Light, 1.),
        (UiLanguage::German, ThemePreference::Dark, 1.25),
    ] {
        crate::i18n::select(language);
        crate::theme::set_current(theme);
        crate::theme::apply(&view);
        view.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        let width = if scale == 1. { 960. } else { 640. };
        view.window().set_size(slint::LogicalSize::new(width, 320.));
        // The size label is read-only; the add and subtract controls live in the dock.
        assert!(!view.invoke_controls_contain(140., 75.));
        assert!(view.invoke_controls_contain(580., 200.));
        assert!(!view.invoke_controls_contain(38., 36.));
        assert!(!view.invoke_controls_contain(150., 150.));

        let hit_row = || {
            (0..width as i32)
                .map(|x| view.invoke_controls_contain(x as f32, 200.))
                .collect::<Vec<_>>()
        };
        let polygon = hit_row();
        view.set_freehand_mode(true);
        assert_eq!(hit_row(), polygon);
        view.set_freehand_mode(false);
        view.set_polygon_mode(false);
        view.set_window_mode(true);
        assert_eq!(hit_row(), polygon);
        view.set_window_mode(false);
        view.set_polygon_mode(true);

        view.set_selection_dock_anchored(false);
        view.set_multi_feedback("Invalid contour".into());
        assert!(!view.invoke_controls_contain(38., 36.));
        assert!(!hit_row().into_iter().any(|hit| hit));
        view.set_multi_feedback("".into());
        view.set_selection_dock_anchored(true);

        let size = window.size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        window.request_redraw();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, size.width as usize);
        });
        let at = |x: f32, y: f32| {
            pixels[(y * scale) as usize * size.width as usize + (x * scale) as usize]
        };
        assert_eq!(at(150., 150.), slint::Rgb8Pixel::new(255, 255, 255));
        assert!(at(30., 150.).r < 200);
        if let Ok(directory) = std::env::var("LEXIFT_SELECTION_RENDER") {
            crate::i18n::write_test_bitmap(
                &directory,
                &format!("toolbar-{}-{scale}", language.code()),
                size.width,
                size.height,
                pixels.iter().map(|pixel| [pixel.r, pixel.g, pixel.b, 255]),
            );
        }
    }
    view.set_mode_picker(4);
    assert!(!view.invoke_controls_contain(140., 75.));
    assert!(!view.invoke_controls_contain(580., 200.));
}

#[test]
fn screenshot_mode_cards_keep_equal_widths_and_click_targets_in_all_locales() {
    use lexift_core::domain::ui_language::UiLanguage;
    use slint::platform::{PointerEventButton, WindowEvent};

    let slot = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform(slot.clone()))).unwrap();
    let view = OcrSelectionWindow::new().unwrap();
    view.set_mode_windows_available(true);
    let chosen = Rc::new(std::cell::Cell::new(-1));
    let seen = chosen.clone();
    view.on_mode_action(move |mode| seen.set(mode));
    view.show().unwrap();
    let surface = slot.borrow().as_ref().unwrap().clone();
    let evidence = std::env::var("LEXIFT_MODE_PICKER_RENDER").ok();

    for language in UiLanguage::ALL {
        crate::i18n::select(language);
        for (width, scale) in [(720., 1.), (420., 1.25)] {
            view.window()
                .dispatch_event(WindowEvent::ScaleFactorChanged {
                    scale_factor: scale,
                });
            view.window().set_size(slint::LogicalSize::new(width, 320.));
            let panel_width = 488_f32.min(width - 32.);
            let panel_height = if width < 520. { 88. } else { 80. };
            let left = (width - panel_width) / 2.;
            let top = 320. - panel_height - 320. * 0.055;
            let card_width = (panel_width - 40.) / 4.;
            for dark in [false, true] {
                view.global::<crate::Colors>()
                    .set_preference(i32::from(dark));
                let highlight = if dark { [41, 63, 96] } else { [232, 240, 254] };
                let size = surface.size();
                let mut pixels =
                    vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
                for (index, action) in [0, 4, 2, 1].into_iter().enumerate() {
                    view.set_mode_picker(action);
                    surface.request_redraw();
                    surface.draw_if_needed(|renderer| {
                        renderer.render(&mut pixels, size.width as usize);
                    });
                    let row = ((top + 14.) * scale) as usize * size.width as usize;
                    let scanline = &pixels[row..row + size.width as usize];
                    let is_highlight =
                        |pixel: &slint::Rgb8Pixel| [pixel.r, pixel.g, pixel.b] == highlight;
                    let start = scanline.iter().position(is_highlight).unwrap();
                    let end = scanline.iter().rposition(is_highlight).unwrap();
                    let selected_width = end - start + 1;
                    assert!(
                        (selected_width as f32 - card_width * scale).abs() <= 4.,
                        "{} / {width} / {scale} / {action}: {selected_width}",
                        language.code()
                    );
                    let position = slint::LogicalPosition::new(
                        left + 8. + index as f32 * (card_width + 8.) + card_width / 2.,
                        top + panel_height / 2.,
                    );
                    chosen.set(-1);
                    view.window().dispatch_event(WindowEvent::PointerPressed {
                        position,
                        button: PointerEventButton::Left,
                    });
                    view.window().dispatch_event(WindowEvent::PointerReleased {
                        position,
                        button: PointerEventButton::Left,
                    });
                    assert_eq!(chosen.get(), action);
                }
                if let Some(directory) = &evidence {
                    crate::i18n::write_test_bitmap(
                        directory,
                        &format!("mode-picker-{}-{scale}-{dark}", language.code()),
                        size.width,
                        size.height,
                        pixels.iter().map(|pixel| [pixel.r, pixel.g, pixel.b, 255]),
                    );
                }
            }
        }
    }
}

#[test]
fn provider_resource_page_is_separate_and_renders_all_locales() {
    use crate::SettingsWindow;
    use lexift_core::{
        AppEvent, AppState,
        domain::{
            ocr::ResourceOperation, service_provider::ServiceProviderId, settings::SettingsChange,
            ui_language::UiLanguage,
        },
    };
    let slot = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform(slot.clone()))).unwrap();
    let view = SettingsWindow::new().unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let sent = events.clone();
    crate::llm_settings::wire(
        &view,
        Default::default(),
        None,
        Rc::new(move |e| sent.borrow_mut().push(e)),
    );
    let sent = events.clone();
    crate::ocr::provider::wire_settings(&view, Rc::new(move |event| sent.borrow_mut().push(event)));
    view.set_provider_detail_index(1);
    view.set_llm_service_index(0);
    view.invoke_llm_service_selected(1);
    view.set_llm_base_url("http://unsaved.example/v1".into());
    view.invoke_llm_base_edited();
    view.set_provider_detail_index(4);
    view.invoke_llm_service_selected(4);
    view.set_active_category(5);
    let mut state = AppState::default();
    state.reduce(AppEvent::Ocr(
        lexift_core::domain::ocr::OcrEvent::ManageResources(ResourceOperation::Check),
    ));
    crate::ocr::provider::apply_settings(&view, &state);
    assert_eq!(view.get_ocr_language_index(), 0);
    state.desired_settings.ocr_language = None;
    crate::ocr::provider::apply_settings(&view, &state);
    assert_eq!(view.get_ocr_language_index(), 1);
    state.desired_settings.ocr_language = Some("auto".into());
    crate::ocr::provider::apply_settings(&view, &state);
    assert_eq!(view.get_provider_detail_id(), "paddleocr");
    assert!(!view.get_llm_connection_dirty());
    view.invoke_llm_enable_requested(false);
    let id = events
        .borrow()
        .iter()
        .find_map(|e| match e {
            AppEvent::SettingsChangeRequested {
                change:
                    SettingsChange::ProviderEnabled {
                        request_id,
                        provider: ServiceProviderId::PaddleOcr,
                        enabled: false,
                    },
            } => Some(*request_id),
            _ => None,
        })
        .unwrap();
    assert!(view.get_llm_enable_saving());
    assert!(
        view.get_ocr_provider_enabled(),
        "green dot follows persisted state until save succeeds"
    );
    assert!(!crate::llm_settings::enable_completed(
        &view,
        id + 1,
        ServiceProviderId::PaddleOcr,
        true
    ));
    assert!(crate::llm_settings::enable_completed(
        &view,
        id,
        ServiceProviderId::PaddleOcr,
        false
    ));
    assert!(view.get_llm_enabled());
    state.reduce(AppEvent::Ocr(
        lexift_core::domain::ocr::OcrEvent::ResourceCompleted {
            request_id: state.ocr.resources.request_id,
            result: Ok(lexift_core::ports::ocr::OcrResources {
                ready: true,
                status: lexift_core::ports::ocr::OcrResourceStatus::Ready,
                version: "v1".into(),
                download_bytes: 28579850,
                installed_bytes: 41213107,
                korean: Some(Box::new(lexift_core::ports::ocr::OcrResources {
                    ready: true,
                    status: lexift_core::ports::ocr::OcrResourceStatus::Ready,
                    version: "korean-v1".into(),
                    download_bytes: 8332170,
                    installed_bytes: 13467974,
                    entries: vec![],
                    korean: None,
                })),
                entries: [
                    ("det.onnx", 4748769),
                    ("universal.onnx", 21154056),
                    ("onnxruntime.dll", 14855240),
                ]
                .into_iter()
                .map(|(id, bytes)| lexift_core::ports::ocr::OcrResourceEntry {
                    id: id.into(),
                    bytes,
                })
                .collect(),
            }),
        },
    ));
    crate::ocr::provider::apply_settings(&view, &state);
    assert!(view.get_ocr_resource_ready());
    assert_eq!(view.get_ocr_download_size_compact(), "27.3 MiB");
    assert!(view.get_ocr_download_size().contains("28579850 bytes"));
    assert_eq!(view.get_ocr_model_rows().row_count(), 3);
    assert!(view.get_ocr_korean_ready());
    assert!(!view.get_ocr_korean_auto());
    assert!(view.get_ocr_korean_auto_enabled());
    view.invoke_ocr_korean_auto_toggled(true);
    assert!(events.borrow().iter().any(|event| matches!(
        event,
        AppEvent::SettingsChangeRequested {
            change: SettingsChange::OcrKoreanAuto(true)
        }
    )));
    view.invoke_ocr_korean_download_requested();
    assert!(events.borrow().iter().any(|event| matches!(
        event,
        AppEvent::Ocr(lexift_core::domain::ocr::OcrEvent::ManageResources(
            ResourceOperation::DownloadKorean
        ))
    )));
    view.show().unwrap();
    let surface = slot.borrow().as_ref().unwrap().clone();
    crate::i18n::select(UiLanguage::SimplifiedChinese);
    view.window().set_size(slint::LogicalSize::new(960., 1400.));
    // Exercise the relocated control through actual input, including its focus
    // and disabled behavior, rather than only invoking the bridge callback.
    for scale in [1., 1.25] {
        use slint::platform::{PointerEventButton, WindowEvent};
        view.window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        WindowAdapter::set_size(
            surface.as_ref(),
            slint::LogicalSize::new(960., 1400.).into(),
        );
        crate::ocr::provider::apply_settings(&view, &state);
        surface.request_redraw();
        let size = surface.size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        surface.draw_if_needed(|r| {
            r.render(&mut pixels, size.width as usize);
        });
        events.borrow_mut().clear();
        let help_position = slint::LogicalPosition::new(518., 835.);
        view.window().dispatch_event(WindowEvent::PointerMoved {
            position: help_position,
        });
        view.window().dispatch_event(WindowEvent::PointerPressed {
            position: help_position,
            button: PointerEventButton::Left,
        });
        view.window().dispatch_event(WindowEvent::PointerReleased {
            position: help_position,
            button: PointerEventButton::Left,
        });
        assert!(events.borrow().is_empty(), "help must not save the setting");
        let click = || {
            let position = slint::LogicalPosition::new(890., 835.);
            view.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
            view.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        };
        click();
        assert!(matches!(
            events.borrow().last(),
            Some(AppEvent::SettingsChangeRequested {
                change: SettingsChange::OcrKoreanAuto(true)
            })
        ));
        view.set_ocr_korean_auto(true);
        view.window()
            .dispatch_event(WindowEvent::KeyPressed { text: " ".into() });
        view.window()
            .dispatch_event(WindowEvent::KeyReleased { text: " ".into() });
        assert!(matches!(
            events.borrow().last(),
            Some(AppEvent::SettingsChangeRequested {
                change: SettingsChange::OcrKoreanAuto(false)
            })
        ));
        view.set_ocr_korean_auto_enabled(false);
        events.borrow_mut().clear();
        click();
        assert!(
            events.borrow().is_empty(),
            "disabled extension switch ignores clicks"
        );
        view.window().dispatch_event(WindowEvent::PointerMoved {
            position: help_position,
        });
        assert!(
            events.borrow().is_empty(),
            "hovering the disabled extension control does not change settings"
        );
    }
    crate::ocr::provider::apply_settings(&view, &state);
    view.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(200., 100.),
        });
    view.invoke_clear_settings_hint();
    let directory = std::env::var("LEXIFT_OCR_PROVIDER_SNAPSHOT_DIR").ok();
    for language in UiLanguage::ALL {
        crate::i18n::select(language);
        crate::ocr::provider::apply_settings(&view, &state);
        for (scale, width) in [(1., 960.), (1.25, 700.)] {
            view.window()
                .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                    scale_factor: scale,
                });
            // Keep the extension and its automatic-detection control in the render.
            WindowAdapter::set_size(
                surface.as_ref(),
                slint::LogicalSize::new(width, 1400.).into(),
            );
            for dark in [false, true] {
                view.global::<crate::Colors>()
                    .set_preference(i32::from(dark));
                surface.request_redraw();
                let size = surface.size();
                let mut pixels =
                    vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
                surface.draw_if_needed(|r| {
                    r.render(&mut pixels, size.width as usize);
                });
                assert!(
                    pixels.iter().any(|p| p.b > p.r),
                    "provider has rendered content"
                );
                if let Some(directory) = &directory {
                    crate::i18n::write_test_bitmap(
                        directory,
                        &format!("provider-{}-{}-{}", language.code(), scale, dark),
                        size.width,
                        size.height,
                        pixels.iter().map(|p| [p.r, p.g, p.b, 255]),
                    );
                }
            }
        }
    }
    // Render every management state, including a long download failure, without network access.
    crate::i18n::select(UiLanguage::SimplifiedChinese);
    crate::ocr::provider::apply_settings(&view, &state);
    view.global::<crate::Colors>().set_preference(0);
    view.window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 1. });
    WindowAdapter::set_size(
        surface.as_ref(),
        slint::LogicalSize::new(960., 1400.).into(),
    );
    view.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(518., 835.),
        });
    surface.request_redraw();
    let mut hint_pixels = vec![slint::Rgb8Pixel::default(); 960 * 1400];
    surface.draw_if_needed(|r| {
        r.render(&mut hint_pixels, 960);
    });
    if let Some(directory) = &directory {
        crate::i18n::write_test_bitmap(
            directory,
            "korean-help",
            960,
            1400,
            hint_pixels.iter().map(|p| [p.r, p.g, p.b, 255]),
        );
    }
    view.window().set_size(slint::LogicalSize::new(960., 960.));
    use lexift_core::ports::ocr::OcrResourceStatus;
    for (name, status, operation, error) in [
        ("absent", OcrResourceStatus::NotInstalled, None, ""),
        (
            "checking",
            OcrResourceStatus::Ready,
            Some(ResourceOperation::Check),
            "",
        ),
        (
            "downloading",
            OcrResourceStatus::NotInstalled,
            Some(ResourceOperation::Download),
            "",
        ),
        ("damaged", OcrResourceStatus::Damaged, None, ""),
        (
            "deleting",
            OcrResourceStatus::Ready,
            Some(ResourceOperation::Remove),
            "",
        ),
        ("pending", OcrResourceStatus::PendingRemoval, None, ""),
        (
            "failure",
            OcrResourceStatus::NotInstalled,
            None,
            "OCR resources: HTTP status client error (404 Not Found) for url (https://github.com/lizhenisu/lexift/releases/download/ocr-v2/lexift-ocr-v2-windows-x86_64.zip)",
        ),
    ] {
        let mut sample = state.clone();
        let info = sample.ocr.resources.info.as_mut().unwrap();
        info.status = status;
        info.ready = status == OcrResourceStatus::Ready;
        if status == OcrResourceStatus::NotInstalled {
            info.installed_bytes = 0;
        }
        sample.ocr.resources.busy = operation;
        sample.ocr.resources.received = 14289925;
        sample.ocr.resources.error = error.into();
        crate::ocr::provider::apply_settings(&view, &sample);
        if operation == Some(ResourceOperation::Download) {
            assert!((view.get_ocr_download_progress() - 0.5).abs() < 0.001);
        }
        assert_eq!(view.get_ocr_resource_note_error(), !error.is_empty());
        surface.request_redraw();
        let size = surface.size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        surface.draw_if_needed(|r| {
            r.render(&mut pixels, size.width as usize);
        });
        if let Some(directory) = &directory {
            crate::i18n::write_test_bitmap(
                directory,
                &format!("ocr-state-{name}"),
                size.width,
                size.height,
                pixels.iter().map(|p| [p.r, p.g, p.b, 255]),
            );
        }
    }
    let mut completed = state.clone();
    completed.ocr.error.clear();
    crate::ocr::provider::apply_settings(&view, &completed);
    assert!(view.get_ocr_resource_note().is_empty());
    assert!(!view.get_ocr_resource_note_error());
    crate::ocr::provider::apply_settings(&view, &state);
    crate::i18n::select(UiLanguage::EnglishUs);
    view.global::<crate::Colors>().set_preference(0);
    view.set_provider_detail_index(1);
    view.set_llm_service_index(0);
    view.invoke_llm_service_selected(1);
    assert_eq!(view.get_llm_base_url(), "http://unsaved.example/v1");
    assert!(view.get_llm_connection_dirty());
    if let Some(directory) = directory {
        surface.request_redraw();
        let size = surface.size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        surface.draw_if_needed(|r| {
            r.render(&mut pixels, size.width as usize);
        });
        crate::i18n::write_test_bitmap(
            &directory,
            "llm-after-ocr",
            size.width,
            size.height,
            pixels.iter().map(|p| [p.r, p.g, p.b, 255]),
        );
    }
}

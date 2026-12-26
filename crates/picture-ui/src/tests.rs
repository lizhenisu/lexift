use super::*;
use gpui_kit::{AnyWindowHandle, TestAppContext, base::Root, px, size, test::TestWindowExt as _};
use lexift_capture::{Image, Rect};
use lexift_picture::{Origin, Pins, Placement, image_transform::Action as Turn};
use lexift_ui::{Accent, Language, Mode};
use std::{cell::RefCell, rc::Rc};
fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default()
            .with_language(Language::English)
            .install(cx);
    })
}
fn document() -> Document {
    let mut pixels = Vec::new();
    for y in 0..120 {
        for x in 0..196 {
            pixels.extend_from_slice(&[x, y, 9, 255]);
        }
    }
    Document::from_image(
        Image::new(Rect::new(-45, 20, 151, 140), pixels).unwrap(),
        Origin::Clipboard,
    )
    .unwrap()
}
struct Fixture {
    handle: AnyWindowHandle,
    owner: Entity<PictureEditor>,
    events: Rc<RefCell<Vec<PictureEvent>>>,
}
impl Fixture {
    fn open(width: f32, as_pin: bool, cx: &mut TestAppContext) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut owner = None;
        let handle = cx.open_window(size(px(width), px(510.)), |window, cx| {
            let document = document();
            let view = cx.new(|cx| {
                if as_pin {
                    let mut pins = Pins::new();
                    let area = Screen::new(Rect::new(-800, 0, 0, 640), 1.);
                    let pos = Placement::fit(document.size(), area).unwrap();
                    let id = pins.insert(document.clone(), pos).unwrap();
                    PictureEditor::pin(id, document, pins.get(id).unwrap().state(), window, cx)
                } else {
                    PictureEditor::new(document, window, cx)
                }
            });
            let log = events.clone();
            window
                .subscribe(&view, cx, move |_, event: &PictureEvent, _, _| {
                    log.borrow_mut().push(event.clone())
                })
                .detach();
            view.focus_handle(cx).focus(window, cx);
            window.activate_window();
            owner = Some(view.clone());
            Root::new(view, window, cx)
        });
        cx.run_until_parked();
        let fixture = Self {
            owner: owner.unwrap(),
            handle: handle.into(),
            events,
        };
        fixture.frame(cx, |_, _| {});
        assert!(cx.update(|cx| fixture.owner.read(cx).ready()));
        fixture
    }
    fn frame(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.handle, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| w.click(id.to_owned(), cx));
    }
    fn press(&self, key: &str, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| w.press(key, cx));
    }
    fn modify(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut PictureEditor, &mut Window, &mut Context<PictureEditor>),
    ) {
        self.frame(cx, |w, cx| self.owner.update(cx, |v, cx| f(v, w, cx)));
    }
    fn last_output(&self) -> Output {
        self.events
            .borrow()
            .iter()
            .rev()
            .find_map(|e| {
                if let PictureEvent::Output(request) = e {
                    Some(request.clone())
                } else {
                    None
                }
            })
            .unwrap()
    }
}
#[gpui_kit::test]
fn narrow_toolbar_and_bilingual_action_names(cx: &mut TestAppContext) {
    init(cx);
    for (index, (width, accent)) in [
        (440., Accent::Lavender),
        (528., Accent::Lake),
        (596., Accent::Amber),
        (668., Accent::Rose),
        (780., Accent::Graphite),
        (980., Accent::Teal),
    ]
    .into_iter()
    .enumerate()
    {
        let lang = if index % 2 == 0 {
            Language::English
        } else {
            Language::SimplifiedChinese
        };
        let mode = if index % 2 == 0 {
            Mode::Light
        } else {
            Mode::Dark
        };
        cx.update(|cx| {
            Appearance::default()
                .with_mode(mode)
                .with_language(lang)
                .with_accent(accent)
                .install(cx)
        });
        let fixture = Fixture::open(width, false, cx);
        fixture.frame(cx, |w, _| {
            assert_eq!(
                w.find("picture-save").label(),
                Some(lang.text("保存", "Save"))
            );
            let mut edge = px(0.);
            for id in [
                "picture-undo",
                "picture-redo",
                "picture-annotate",
                "picture-crop",
                "picture-more",
                "picture-save",
                "picture-quick-options",
            ] {
                let rect = w.find(id).bounds();
                assert!(
                    rect.left() >= edge && rect.right() <= px(width) && rect.size.width >= px(22.),
                    "{id} {width} {rect:?}"
                );
                edge = rect.right();
            }
        });
    }
}
#[gpui_kit::test]
fn viewport_toolbar_undo_redo_and_real_output_orientation(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(1000., false, cx);
    fixture.click("picture-zoom-in", cx);
    assert!(cx.update(|cx| fixture.owner.read(cx).scale() > 1.));
    fixture.press("ctrl-0", cx);
    fixture.click("picture-rotate-right", cx);
    fixture.modify(cx, |editor, _, _| {
        assert!(editor.dirty());
        assert_eq!(editor.document().size(), [120, 196]);
    });
    fixture.press("ctrl-z", cx);
    fixture.modify(cx, |editor, _, _| {
        assert!(!editor.dirty());
        assert_eq!(editor.document().size(), [196, 120]);
    });
    fixture.press("ctrl-y", cx);
    fixture.press("ctrl-c", cx);
    let request = fixture.last_output();
    let output = request.render().unwrap();
    assert_eq!(request.kind, OutputKind::Copy);
    assert_eq!([output.width(), output.height()], [120, 196]);
    assert_eq!(&output.pixels[..4], &[0, 119, 9, 255]);
    fixture.modify(cx, |editor, w, cx| {
        assert!(!editor.output(OutputKind::Copy, cx));
        assert!(!editor.finish_output(request.id + 12, Outcome::Done, w, cx));
        assert!(editor.finish_output(request.id, Outcome::Done, w, cx));
        assert!(editor.dirty());
    });
}
#[gpui_kit::test]
fn close_cancels_output_and_failed_save_keeps_dirty_document(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(860., false, cx);
    f.click("picture-rotate-left", cx);
    f.click("picture-save", cx);
    let first = f.last_output();
    f.modify(cx, |editor, w, cx| editor.request_close(w, cx));
    assert!(first.cancelled());
    assert!(cx.update(|cx| f.owner.read(cx).pending_close()));
    f.click("picture-save-close", cx);
    let second = f.last_output();
    assert_ne!(first.id, second.id);
    f.modify(cx, |editor, w, cx| {
        assert!(!editor.finish_output(first.id, Outcome::Cancelled, w, cx));
        assert!(editor.finish_output(second.id, Outcome::Failed(Error::Write), w, cx));
        assert!(editor.dirty());
        assert!(!editor.busy());
    });
    assert!(
        !f.events
            .borrow()
            .iter()
            .any(|e| matches!(e, PictureEvent::Close))
    );
}
#[gpui_kit::test]
fn draft_hides_ink_handles_without_clearing_the_selected_object(cx: &mut TestAppContext) {
    init(cx);
    for pin in [false, true] {
        let f = Fixture::open(920., pin, cx);
        f.modify(cx, |e, w, cx| {
            if pin {
                e.set_editing(true, w, cx)
            } else {
                e.toggle_tools(cx)
            }
            e.set_tool(Tool::Rectangle, cx);
            e.canvas.update(cx, |canvas, cx| {
                assert!(canvas.begin((-20., 40.), 1., cx));
                assert!(canvas.finish((59., 78.), false, cx));
            });
        });
        f.modify(cx, |e, _, cx| {
            assert!(!e.handles(cx).is_empty());
        });
        for action in ["picture-crop", "picture-resize"] {
            f.click(action, cx);
            f.modify(cx, |e, _, cx| {
                assert!(e.draft.is_some());
                assert!(e.handles(cx).is_empty());
                assert!(e.canvas.read(cx).editor().selected().is_some());
            });
            f.press("escape", cx);
            f.modify(cx, |e, _, cx| {
                assert!(e.draft.is_none());
                assert!(!e.handles(cx).is_empty());
            });
        }
    }
}

#[test]
fn initial_size_leaves_the_normal_ink_strip_outside_small_images_where_space_permits() {
    let large = Rect::new(-1920, -330, 0, 710);
    for dpi in [1., 1.25] {
        for height in [120, 240, 348] {
            let [_, outer] = editor_size([400, height], large, dpi);
            let available =
                (outer as f32 - height as f32) / dpi - geometry::HEADER - geometry::FOOTER;
            let below = available / 2. - Toolbar::STANDARD_HEIGHT_DIP - 14.;
            assert!(below >= 9.);
        }
    }
    assert_eq!(
        editor_size([400, 240], Rect::new(-640, 0, 0, 536), 1.25),
        [576, 482]
    );
}

#[test]
fn default_strip_clears_the_rotated_image_in_the_previous_client_height() {
    let strip = Toolbar::STANDARD_HEIGHT_DIP;
    let y = geometry::toolbar_top(468., 274, 1., strip);
    assert!(y > 371. && y + strip < 468.);
    for dpi in [1., 1.25] {
        let [_, height] = editor_size([400, 240], Rect::new(-1600, 0, 0, 840), dpi);
        let stage = f64::from(height) - f64::from((geometry::HEADER + geometry::FOOTER + 8.) * dpi);
        let top = geometry::toolbar_top(stage, 274, dpi, strip);
        let bottom = ((stage + 274.) / 2.).ceil() as f32 / dpi;
        assert!(top - bottom >= 6.);
        for pixels in 90..=920 {
            let limit = (pixels as f32 / dpi - strip).max(0.);
            let y = geometry::toolbar_top(f64::from(pixels), 274, dpi, strip);
            let image_end = ((pixels + 274) as f32 / 2.).ceil() / dpi;
            assert!((0.0..=limit).contains(&y));
            if image_end <= limit {
                assert!(y >= image_end, "{pixels} at {dpi}x");
            }
        }
    }
}

#[gpui_kit::test]
fn dragged_strip_keeps_its_origin_across_zoom_and_rotation(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(860., false, cx);
    f.click("picture-annotate", cx);
    f.modify(cx, |e, w, cx| {
        let [x, y, _, _] = e.toolbar_bounds(cx);
        e.on_toolbar(
            ToolbarEvent::MoveBy(gpui_kit::point(px(7.), px(-20.))),
            w,
            cx,
        );
        let [moved_x, moved_y, _, _] = e.toolbar_bounds(cx);
        assert_eq!([moved_x, moved_y], [x + 7., y - 20.]);
        assert!(e.layout.zoom(2.));
        assert_eq!(e.toolbar_bounds(cx)[..2], [moved_x, moved_y]);
        assert!(e.change(Change::Rotate(Turn::Right), cx));
        assert_eq!(e.toolbar_bounds(cx)[..2], [moved_x, moved_y]);
    });
}

#[gpui_kit::test]
fn crop_and_resize_are_transactions(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(920., false, cx);
    f.click("picture-crop", cx);
    f.modify(cx, |e, _, cx| {
        assert!(matches!(e.draft, Some(Draft::Crop { .. })));
        assert!(!e.output(OutputKind::Pin, cx));
    });
    f.press("escape", cx);
    f.click("picture-resize", cx);
    f.press("ctrl-a", cx);
    f.press("9", cx);
    f.press("8", cx);
    f.modify(cx, |e, _, cx| {
        let Some(Draft::Resize(form)) = &e.draft else {
            panic!()
        };
        assert_eq!(form.width.read(cx).value().as_ref(), "98");
        assert_eq!(form.height.read(cx).value().as_ref(), "60");
        assert_eq!(form.model.size().unwrap(), [98, 60]);
    });
    f.click("picture-size-apply", cx);
    assert_eq!(cx.update(|cx| f.owner.read(cx).document().size()), [98, 60]);
    f.press("ctrl-z", cx);
    assert_eq!(
        cx.update(|cx| f.owner.read(cx).document().size()),
        [196, 120]
    );
}
#[gpui_kit::test]
fn pin_policy_and_nested_surface_geometry(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(420., true, cx);
    fixture.modify(cx, |editor, w, cx| {
        let mut state = editor.pin_state.unwrap();
        state.policy.locked = true;
        editor.set_pin_state(state, cx);
        editor.menu_action(PinCommand::Rotate(Turn::Right), w, cx);
        assert!(!editor.busy());
        assert_eq!(editor.document().size(), [196, 120]);
        state.policy.locked = false;
        editor.set_pin_state(state, cx);
        editor.menu_action(PinCommand::Crop, w, cx);
        editor.set_editing(true, w, cx);
        assert!(editor.editing());
        assert!(matches!(editor.draft, Some(Draft::Crop { .. })));
    });
    assert!(
        fixture
            .events
            .borrow()
            .iter()
            .any(|e| matches!(e, PictureEvent::BeginEdit))
    );
    let area = Rect::new(-1600, -870, 0, 50);
    for x in [-1600, -900, -2] {
        for y in [-870, -620, 48] {
            let rect = pin_menu_bounds(lexift_capture::Point { x, y }, area, 1.25);
            assert!(
                rect.left >= area.left
                    && rect.right <= area.right
                    && rect.top >= area.top
                    && rect.bottom <= area.bottom
            );
        }
    }
}

#[gpui_kit::test]
fn pin_manager_keyboard_uses_identity_and_confirmed_live_close(cx: &mut TestAppContext) {
    init(cx);
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut controller = None;
    let window = cx.open_window(size(px(448.), px(320.)), |w, cx| {
        let first = PinRow::text(17, "A".into(), false, true);
        let mut live = PinRow::text(28, "B".into(), false, true);
        live.live = true;
        let view = cx.new(|cx| PinManager::new(vec![first, live], cx));
        let events = log.clone();
        w.subscribe(&view, cx, move |_, e: &Manage, _, _| {
            events.borrow_mut().push(*e)
        })
        .detach();
        view.focus_handle(cx).focus(w, cx);
        w.activate_window();
        controller = Some(view.clone());
        Root::new(view, w, cx)
    });
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    press("down", cx);
    press("delete", cx);
    assert!(log.borrow().is_empty());
    press("escape", cx);
    press("enter", cx);
    assert!(matches!(log.borrow().last(), Some(Manage::Locate(28))));
    press("delete", cx);
    press("enter", cx);
    assert!(matches!(log.borrow().last(), Some(Manage::Close(28, true))));
    controller.unwrap().update(cx, |v, cx| {
        v.update_rows(vec![PinRow::text(17, "A".into(), false, true)], cx)
    });
    press("space", cx);
    assert!(matches!(
        log.borrow().last(),
        Some(Manage::Visibility(17, true))
    ));
}
#[gpui_kit::test]
fn text_pin_shortcuts_keep_crlf_and_suppress_stale_completion(cx: &mut TestAppContext) {
    init(cx);
    let text = "  Lexift\r\n中英 🚀\r\nLine 3  ";
    let mut controller = None;
    let log = Rc::new(RefCell::new(Vec::new()));
    let window = cx.open_window(size(px(380.), px(270.)), |w, cx| {
        let view =
            cx.new(|cx| TextPin::new(lexift_picture::PinnedText::new(text.into()).unwrap(), w, cx));
        let events = log.clone();
        w.subscribe(&view, cx, move |_, e: &TextCommand, _, _| {
            events.borrow_mut().push(*e)
        })
        .detach();
        view.focus_handle(cx).focus(w, cx);
        w.activate_window();
        controller = Some(view.clone());
        Root::new(view, w, cx)
    });
    cx.run_until_parked();
    let view = controller.unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.press("ctrl-a", cx);
        w.press("ctrl-c", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let first = match log.borrow().last() {
        Some(TextCommand::Copy(id)) => *id,
        _ => panic!("copy not captured"),
    };
    view.update(cx, |v, cx| {
        assert_eq!(v.pending(first).as_deref(), Some(text));
        v.finish(first + 1, false, cx);
        assert!(v.pending(first).is_some());
        v.finish(first, false, cx);
        assert!(v.pending(first).is_none());
    });
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("picture-text-copy", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(matches!(log.borrow().last(),Some(TextCommand::Copy(id)) if *id!=first));
}

#[gpui_kit::test]
fn freezing_discards_queued_content_and_rejects_late_delivery(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(440., true, cx);
    let frame =
        |n| LiveFrame::new(u64::from(n), 196, 120, [n, 31, 7, 255].repeat(196 * 120)).unwrap();
    fixture.modify(cx, |v, w, cx| {
        assert!(v.start_live(frame(1), cx));
        assert!(!v.output(OutputKind::Copy, cx));
        assert!(v.push_frame(frame(2), cx));
        assert!(v.push_frame(frame(7), cx));
        assert!(!v.push_frame(frame(3), cx));
        let shown = v.stop_live(cx).unwrap();
        assert!(!v.push_frame(frame(10), cx));
        let document = shown.document(Origin::Pin).unwrap();
        assert_eq!(
            &document
                .snapshot()
                .render(&AtomicBool::new(false))
                .unwrap()
                .pixels[..4],
            &[7, 31, 1, 255]
        );
        assert!(v.freeze_live(document, v.pin_state.unwrap(), w, cx));
        assert!(!v.is_live());
        assert!(!v.push_frame(frame(9), cx));
        assert!(v.output(OutputKind::Copy, cx));
    });
    let image = fixture.last_output().render().unwrap();
    assert_eq!(&image.pixels[..4], &[7, 31, 1, 255]);
}

#[gpui_kit::test]
fn locked_menu_disables_geometry_for_keyboard_mouse_and_accessibility(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(400., true, cx);
    fixture.modify(cx, |editor, _, cx| {
        let mut pin = editor.pin_state.unwrap();
        pin.policy.locked = true;
        editor.set_pin_state(pin, cx);
    });
    let mut owner = None;
    let events = Rc::new(RefCell::new(Vec::new()));
    let window = cx.open_window(size(px(272.), px(520.)), |window, cx| {
        let menu = cx.new(|cx| PinMenu::new(fixture.owner.clone(), window, cx));
        let log = events.clone();
        window
            .subscribe(&menu, cx, move |_, event: &PinMenuEvent, _, _| {
                log.borrow_mut().push(*event)
            })
            .detach();
        owner = Some(menu.clone());
        menu.focus_handle(cx).focus(window, cx);
        window.activate_window();
        Root::new(menu, window, cx)
    });
    cx.run_until_parked();
    let handle: AnyWindowHandle = window.into();
    for id in [
        "picture-menu-zoom",
        "picture-menu-direction",
        "picture-menu-crop",
        "picture-menu-resize",
    ] {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find(id).disabled(), Some(true), "{id}");
            w.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(events.borrow().is_empty());
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_ne!(w.find("picture-menu-color").disabled(), Some(true));
        w.click("picture-menu-color", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        events
            .borrow()
            .iter()
            .any(|event| matches!(event, PinMenuEvent::Size(_)))
    );
    assert!(owner.is_some());
}

#[gpui_kit::test]
fn editor_context_menu_holds_focus_and_consumes_its_own_escape(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(880., false, cx);
    for key in ["shift-f10", "menu"] {
        fixture.press(key, cx);
        fixture.frame(cx, |w, cx| {
            assert!(w.focused(cx).is_some());
            assert!(!fixture.owner.read(cx).focus.is_focused(w));
        });
        fixture.press("down", cx);
        fixture.press("escape", cx);
        fixture.frame(cx, |w, cx| {
            assert!(fixture.owner.read(cx).focus.is_focused(w));
        });
        assert!(
            !fixture
                .events
                .borrow()
                .iter()
                .any(|e| matches!(e, PictureEvent::Close))
        );
    }
}

#[gpui_kit::test]
fn editor_and_pin_keep_separate_zoom_steps_and_limits(cx: &mut TestAppContext) {
    init(cx);
    for pin in [false, true] {
        let fixture = Fixture::open(860., pin, cx);
        if pin {
            fixture.modify(cx, |editor, w, cx| editor.set_editing(true, w, cx));
        }
        fixture.click("picture-zoom-in", cx);
        fixture.modify(cx, |editor, _, cx| {
            assert_eq!(editor.scale(), if pin { 1.1 } else { 1.15 });
            editor.zoom(21., cx);
            assert_eq!(editor.scale(), if pin { 21. } else { 10. });
        });
        fixture.frame(cx, |w, _| {
            assert_eq!(w.find("picture-zoom-in").disabled() == Some(true), !pin);
        });
        fixture.modify(cx, |editor, _, cx| {
            editor.zoom(0.0005, cx);
            assert_eq!(editor.scale(), if pin { 0.0005 } else { 0.001 });
            assert!(!editor.dirty());
        });
        fixture.frame(cx, |w, _| {
            if !pin {
                assert_eq!(w.find("picture-zoom-reset").label(), Some("0.1%"));
            }
        });
    }
}

#[gpui_kit::test]
fn editing_menu_uses_current_client_coordinates(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(400., true, cx);
    let mut dpi = 0.;
    fixture.modify(cx, |editor, w, cx| {
        dpi = w.scale_factor();
        editor.set_editing(true, w, cx);
    });
    fixture.press("shift-f10", cx);
    let at = fixture
        .events
        .borrow()
        .iter()
        .find_map(|event| match event {
            PictureEvent::Menu { client } => Some(*client),
            _ => None,
        });
    // A 48 DIP title bar and 42 DIP footer leave the stage center 3 DIP
    // below the client's center. The pin's saved origin is on another screen.
    assert!(dpi > 0.);
    assert_eq!(
        at,
        Some(lexift_capture::Point {
            x: (200. * dpi).round() as i32,
            y: (258. * dpi).round() as i32,
        })
    );
}

#[gpui_kit::test]
fn pin_menu_rejects_oversized_zoom_before_dispatch(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(400., true, cx);
    fixture.modify(cx, |editor, _, cx| {
        let mut pin = editor.pin_state.unwrap();
        let mut screen = pin.placement.screen();
        screen.max_pixels = 80_000;
        pin.placement = pin.placement.rehome(screen).unwrap();
        editor.set_pin_state(pin, cx);
    });
    let events = Rc::new(RefCell::new(Vec::new()));
    let window = cx.open_window(size(px(272.), px(520.)), |window, cx| {
        let menu = cx.new(|cx| PinMenu::new(fixture.owner.clone(), window, cx));
        let log = events.clone();
        window
            .subscribe(&menu, cx, move |_, event: &PinMenuEvent, _, _| {
                log.borrow_mut().push(*event);
            })
            .detach();
        menu.focus_handle(cx).focus(window, cx);
        window.activate_window();
        Root::new(menu, window, cx)
    });
    let handle: AnyWindowHandle = window.into();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("picture-menu-zoom", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_ne!(w.find("picture-menu-zoom-150").disabled(), Some(true));
        assert_eq!(w.find("picture-menu-zoom-200").disabled(), Some(true));
        w.click("picture-menu-zoom-200", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        events
            .borrow()
            .iter()
            .all(|e| matches!(e, PinMenuEvent::Size(_)))
    );
    for key in ["end", "up", "enter"] {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(
        events.borrow().last(),
        Some(&PinMenuEvent::Choose(PinCommand::Window(
            PinAction::Preset(150)
        ),))
    );
}

#[gpui_kit::test]
fn mixed_manager_height_and_navigation_stay_on_whole_rows(cx: &mut TestAppContext) {
    init(cx);
    assert_eq!(PinManager::preferred_height(0), 154);
    assert_eq!(PinManager::preferred_height(1), 154);
    assert_eq!(PinManager::preferred_height(2), 194);
    assert_eq!(PinManager::preferred_height(7), 524);
    assert_eq!(PinManager::preferred_height(usize::MAX), 524);
    let events = Rc::new(RefCell::new(Vec::new()));
    let handle = cx.open_window(
        size(px(448.), px(PinManager::preferred_height(21) as f32)),
        |window, cx| {
            let rows = (1..=21)
                .map(|id| PinRow::text(id, "row".into(), false, true))
                .collect();
            let manager = cx.new(|cx| PinManager::new(rows, cx));
            let log = events.clone();
            window
                .subscribe(&manager, cx, move |_, event: &Manage, _, _| {
                    log.borrow_mut().push(*event)
                })
                .detach();
            manager.focus_handle(cx).focus(window, cx);
            window.activate_window();
            Root::new(manager, window, cx)
        },
    );
    let handle: AnyWindowHandle = handle.into();
    for (key, expected) in [
        ("end", 21),
        ("enter", 21),
        ("up", 20),
        ("enter", 20),
        ("home", 1),
        ("enter", 1),
    ] {
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let id = format!("picture-row-{expected}");
            let row = w.find(id).bounds();
            assert!(
                row.top() >= px(48.) && row.bottom() <= px(524.),
                "{key}: {row:?}"
            );
            assert_eq!(row.size.height, px(62.));
        })
        .unwrap();
    }
    cx.run_until_parked();
    assert_eq!(
        &*events.borrow(),
        &[Manage::Locate(21), Manage::Locate(20), Manage::Locate(1)]
    );
}

mod copy;
mod dimensions;
mod fit;
mod language;
mod manager_list;
mod menu_language;
mod recognition;

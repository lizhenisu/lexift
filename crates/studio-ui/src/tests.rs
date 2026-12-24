use super::{
    Action, Appearance, Arc, Board, Event, FrameUpdate, Frozen, Key, Mode, Physical, Rect,
    SampleOptions, Scene, Tool,
};
use gpui_kit::{AppContext, Entity, TestAppContext};
use lexift_capture::Frame;
use std::{cell::RefCell, rc::Rc};

const LEFT: Rect = Rect::new(-100, 0, 0, 96);
const RIGHT: Rect = Rect::new(0, 0, 128, 96);
const SEAM: Rect = Rect::new(-48, 14, 60, 72);

fn source(id: u64, other_layout: bool) -> Scene {
    let bitmap = |r: Rect, dpi| {
        Frame::new(
            r,
            dpi,
            Arc::new([id as u8, 50, 200, 255].repeat((r.width() * r.height()) as usize)),
        )
        .unwrap()
    };
    let frozen = Frozen::new(vec![
        bitmap(LEFT, 96),
        bitmap(RIGHT, if other_layout { 144 } else { 120 }),
    ])
    .unwrap();
    Scene {
        id,
        frozen,
        point: Physical { x: -91, y: 8 },
        layers: Vec::new(),
        windows: Vec::new(),
        elements: None,
        cursor: None,
        sample: SampleOptions::default(),
    }
}
pub(super) fn setup(cx: &mut TestAppContext) -> Entity<Board> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().install(cx);
        cx.new(|cx| {
            let mut b = Board::new(source(1, false), &Default::default(), cx);
            b.arm(cx);
            b
        })
    })
}

#[gpui_kit::test]
fn refresh_commits_both_displays_and_keeps_ink_history(cx: &mut TestAppContext) {
    let view = setup(cx);
    view.update(cx, |b, cx| {
        assert!(b.selection.select(SEAM));
        b.canvas.update(cx, |c, cx| {
            c.set_tool(Tool::Rectangle, cx);
            c.begin((-41., 24.), 1., cx);
            c.finish((48., 52.), false, cx);
        });
        assert!(!b.reframe(source(2, false), FrameUpdate::Refresh, cx));
        b.pause(cx);
        assert!(!b.reframe(source(2, true), FrameUpdate::Refresh, cx));
        assert!(
            b.selection
                .frozen()
                .frames()
                .iter()
                .all(|f| f.rgba()[0] == 1)
        );
        assert!(b.reframe(source(3, false), FrameUpdate::Refresh, cx));
        b.arm(cx);
        assert_eq!(b.selection.confirmed(), Some(SEAM));
        assert!(
            b.selection
                .frozen()
                .frames()
                .iter()
                .all(|f| f.rgba()[0] == 3)
        );
        assert_eq!(b.canvas.read(cx).tool(), Tool::Rectangle);
        assert!(b.canvas.read(cx).has_content());
        assert!(b.canvas.update(cx, |c, cx| c.key(Key::Undo, cx)));
        assert!(!b.canvas.read(cx).has_content());
        assert!(b.canvas.update(cx, |c, cx| c.key(Key::Redo, cx)));
        assert!(b.canvas.read(cx).has_content());
    });
}

#[gpui_kit::test]
fn replay_blocks_live_operations_and_releases_geometry_on_return(cx: &mut TestAppContext) {
    let view = setup(cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let _listen =
        cx.update(|cx| cx.subscribe(&view, move |_, e: &Event, _| sink.borrow_mut().push(*e)));
    view.update(cx, |b, cx| {
        b.pause(cx);
        assert!(b.reframe(
            source(6, false),
            FrameUpdate::Recall {
                bounds: SEAM,
                mask: None,
                mode: Mode::Rectangle,
                show_cursor: false
            },
            cx
        ));
        b.arm(cx);
        for action in [Action::Record, Action::Scroll, Action::Refresh] {
            b.request(action, cx);
        }
        let out = b.begin_output(cx).unwrap();
        assert!(!b.can_change_frame(cx));
        assert_eq!(out.image().unwrap().pixels[0], 6);
        b.selection.cancel_output();
        assert!(!b.finish_output(&out, true, cx));
        b.pause(cx);
        assert!(b.reframe(source(1, false), FrameUpdate::Live, cx));
        b.arm(cx);
        assert!(b.selection.bounds().is_none());
        assert!(b.active());
    });
    assert!(events.borrow().is_empty());
}

#[gpui_kit::test]
fn a_small_pin_or_ink_reset_requires_a_separate_decision(cx: &mut TestAppContext) {
    let view = setup(cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let _listen =
        cx.update(|cx| cx.subscribe(&view, move |_, e: &Event, _| sink.borrow_mut().push(*e)));
    view.update(cx, |b, cx| {
        b.selection.select(Rect::new(5, 3, 110, 26));
        b.request(Action::Pin, cx);
        assert!(b.confirm_reset);
        b.decide(false, cx);
        assert!(b.selection.confirmed().is_some());
        b.request(Action::Pin, cx);
        b.decide(true, cx);
        b.selection.select(Rect::new(5, 3, 110, 27));
        b.request(Action::Pin, cx);
        assert!(!b.confirm_reset);
    });
    assert_eq!(
        events.borrow().as_slice(),
        [Event::Requested(Action::Pin); 2]
    );
}

#[gpui_kit::test]
fn release_monitor_owns_cross_seam_drag_and_color_modes_do_not_modify_rgba(
    cx: &mut TestAppContext,
) {
    let view = setup(cx);
    view.update(cx, |b, cx| {
        assert_eq!(b.host(), 0);
        b.press(Physical { x: -85, y: 4 }, 1., false, cx);
        let end = Physical { x: 65, y: 85 };
        b.motion(end, Default::default(), cx);
        b.release(end, Default::default(), cx);
        assert_eq!(b.host(), 1);
        assert_eq!(b.selection.confirmed(), Some(Rect::new(-85, 4, 66, 86)));
        b.sample.rgb = true;
        assert_eq!(b.sample_string(false).as_deref(), Some("rgb(1, 50, 200)"));
        b.pointer = Physical { x: -17, y: 40 };
        assert_eq!(b.sample_string(true).as_deref(), Some("-17, 40"));
        b.sample.local = true;
        assert_eq!(b.sample_string(true).as_deref(), Some("83, 40"));
    });
}

#[gpui_kit::test]
fn mask_buttons_do_not_deliver_an_outside_press_to_the_frozen_plane(cx: &mut TestAppContext) {
    use gpui_kit::{base::Root, px, size, test::TestWindowExt};
    use lexift_capture::combine;
    use lexift_screen_ui::Surface;

    let view = setup(cx);
    let f = Frame::new(
        Rect::new(0, 0, 1120, 690),
        96,
        Arc::new([40, 90, 126, 255].repeat(1120 * 690)),
    )
    .unwrap();
    let surface = Surface::from_frame(&f).unwrap();
    let trace = |board: &mut Board, r: Rect| {
        let point = |x, y| Physical { x, y };
        let start = point(r.left, r.top);
        let s = &mut board.selection;
        assert!(s.begin(start, None, 1.));
        for end in [
            point(r.right, r.top),
            point(r.right, r.bottom),
            point(r.left, r.bottom),
            start,
        ] {
            s.update(end, Default::default());
        }
        assert!(s.finish(start).unwrap());
    };
    view.update(cx, |board, cx| {
        let mut scene = source(4, false);
        scene.frozen = Frozen::new(vec![f]).unwrap();
        scene.point = Physical { x: 430, y: 211 };
        *board = Board::new(scene, &Default::default(), cx);
        board.arm(cx);
        board.set_mode(Mode::Freehand, cx);
        trace(board, Rect::new(230, 129, 652, 401));
    });
    let window = cx.open_window(size(px(1120.), px(690.)), |w, cx| {
        let viewport = cx.new(|cx| super::Viewport::new(0, view.clone(), surface, w, cx));
        w.activate_window();
        Root::new(viewport, w, cx)
    });
    let hole = Physical { x: 362, y: 261 };
    for (control, operation, area) in [
        (
            "capture-remove",
            combine::Mode::Remove,
            Rect::new(296, 187, 422, 316),
        ),
        (
            "capture-add",
            combine::Mode::Add,
            Rect::new(725, 178, 843, 300),
        ),
    ] {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            let bounds = w.find(control).bounds();
            let center = bounds.center();
            let hit = Physical {
                x: (center.x.as_f32() * w.scale_factor()).round() as i32,
                y: (center.y.as_f32() * w.scale_factor()).round() as i32,
            };
            assert!(
                !view.read(cx).selection.confirmed().unwrap().contains(hit),
                "{control} {bounds:?} scale {} region {:?}",
                w.scale_factor(),
                view.read(cx).selection.confirmed()
            );
            w.click(control, cx);
        })
        .unwrap();
        cx.run_until_parked();
        view.update(cx, |board, cx| {
            assert!(board.selection.adjustment() == Some(operation));
            trace(board, area);
            assert!(!board.selection.filled(hole));
            assert!(board.selection.filled(Physical { x: 540, y: 270 }));
            cx.notify();
        });
    }
    cx.update_window(window.into(), |_, w, _| w.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn tab_is_scoped_to_the_focused_unconfirmed_capture_surface(cx: &mut TestAppContext) {
    use gpui_kit::{base::Root, px, size, test::TestWindowExt};
    use lexift_screen_ui::Surface;

    let view = setup(cx);
    let f = Frame::new(
        Rect::new(0, 0, 1120, 690),
        96,
        Arc::new([40, 90, 126, 255].repeat(1120 * 690)),
    )
    .unwrap();
    let surface = Surface::from_frame(&f).unwrap();
    view.update(cx, |b, cx| {
        let mut scene = source(7, false);
        scene.frozen = Frozen::new(vec![f]).unwrap();
        scene.point = Physical { x: 120, y: 170 };
        *b = Board::new(scene, &Default::default(), cx);
        b.arm(cx);
    });
    let window = cx.open_window(size(px(1120.), px(690.)), |w, cx| {
        let viewport = cx.new(|cx| super::Viewport::new(0, view.clone(), surface, w, cx));
        w.activate_window();
        Root::new(viewport, w, cx)
    });
    for expected in [true, false] {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.press("tab", cx);
            assert_eq!(view.read(cx).targets.windows_only, expected);
        })
        .unwrap();
    }
    view.update(cx, |b, cx| {
        assert!(b.selection.select(Rect::new(182, 140, 732, 480)));
        cx.notify();
    });
    cx.run_until_parked();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.press("tab", cx);
        assert!(!view.read(cx).targets.windows_only);
        w.remove_window();
    })
    .unwrap();
}

fn capture_window(cx: &mut TestAppContext) -> (Entity<Board>, gpui_kit::AnyWindowHandle) {
    use gpui_kit::{base::Root, px, size};
    use lexift_screen_ui::Surface;

    let view = setup(cx);
    let frame = Frame::new(
        Rect::new(0, 0, 1120, 690),
        96,
        Arc::new([40, 90, 126, 255].repeat(1120 * 690)),
    )
    .unwrap();
    let surface = Surface::from_frame(&frame).unwrap();
    view.update(cx, |b, cx| {
        let mut scene = source(8, false);
        scene.frozen = Frozen::new(vec![frame]).unwrap();
        scene.point = Physical { x: 120, y: 170 };
        *b = Board::new(scene, &Default::default(), cx);
        b.arm(cx);
    });
    let window = cx.open_window(size(px(1120.), px(690.)), |w, cx| {
        let viewport = cx.new(|cx| super::Viewport::new(0, view.clone(), surface, w, cx));
        w.activate_window();
        Root::new(viewport, w, cx)
    });
    (view, window.into())
}

#[gpui_kit::test]
fn selection_size_stays_clear_of_the_toolbar_at_the_edges(cx: &mut TestAppContext) {
    use gpui_kit::{px, test::TestWindowExt};
    let (view, window) = capture_window(cx);
    for r in [
        Rect::new(240, 350, 845, 685),
        Rect::new(460, 350, 1020, 685),
        Rect::new(0, 360, 1120, 690),
        Rect::new(0, 0, 1120, 220),
        Rect::new(150, 0, 920, 684),
        Rect::new(0, 0, 1120, 690),
    ] {
        view.update(cx, |b, cx| {
            assert!(b.selection.select(r));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let label = w.find("capture-size").bounds();
            let bar = w.find("annotation-toolbar").bounds();
            assert!(!label.intersects(&bar), "{label:?} overlaps {bar:?}");
            assert!(label.left() >= px(0.) && label.right() <= px(1120.));
            assert!(label.top() >= px(0.) && label.bottom() <= px(690.));
            if r.left == 460 {
                let edge = px(r.left as f32 / w.scale_factor());
                assert_eq!(edge - label.right(), px(8.));
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn status_message_stays_clear_of_measurement_and_annotation_controls(cx: &mut TestAppContext) {
    use gpui_kit::{px, test::TestWindowExt};

    const LONG: &str = "Recording requires Windows media support. Check the Media Feature Pack.";
    let (view, window) = capture_window(cx);
    for (r, notice) in [
        (Rect::new(8, 4, 420, 240), LONG),
        (
            Rect::new(110, 4, 592, 400),
            "录屏需要 Windows 媒体组件，请检查媒体功能包",
        ),
        (Rect::new(480, 4, 1100, 508), LONG),
        (Rect::new(0, 131, 1120, 688), LONG),
        (Rect::new(340, 60, 910, 684), LONG),
        (Rect::new(0, 0, 1120, 690), LONG),
    ] {
        view.update(cx, |board, cx| {
            assert!(board.selection.select(r));
            board.note(notice, notice, cx);
        });
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let status = w.find("capture-feedback").bounds();
            let label = w.find("capture-size").bounds();
            let tools = w.find("annotation-toolbar").bounds();
            assert!(status.size.width > px(60.) && status.size.height > px(12.));
            assert!(status.left() >= px(8.) && status.right() <= px(1112.));
            assert!(status.top() >= px(8.) && status.bottom() <= px(682.));
            for reserved in [label, tools] {
                assert!(
                    !status.dilate(px(7.)).intersects(&reserved),
                    "{status:?} covers {reserved:?}"
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn inline_keyboard_completion_returns_tool_keys_to_the_capture(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt;
    let (view, window) = capture_window(cx);
    let canvas = view.update(cx, |b, cx| {
        assert!(b.selection.select(Rect::new(128, 80, 756, 398)));
        cx.notify();
        b.canvas.clone()
    });
    for (i, key) in ["ctrl-enter", "escape"].into_iter().enumerate() {
        canvas.update(cx, |c, cx| {
            assert!(c.set_tool(Tool::Text, cx));
        });
        cx.run_until_parked();
        canvas.update(cx, |c, cx| {
            let point = (198., 135. + i as f32 * 92.);
            assert!(c.begin(point, 1., cx));
            assert!(c.finish(point, false, cx));
        });
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("input-state").focused(), Some(true));
            w.input("test", cx);
            w.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("anno-text-input").is_none());
            assert_eq!(canvas.read(cx).snapshot().objects.len(), 1);
            w.press("shift-1", cx);
            assert_eq!(canvas.read(cx).tool(), Tool::Rectangle);
        })
        .unwrap();
    }
    // Closing an editor from another command must not undo a subsequent
    // focus change in the same window.
    canvas.update(cx, |c, cx| {
        assert!(c.set_tool(Tool::Text, cx));
        assert!(c.begin((411., 185.), 1., cx));
        assert!(c.finish((411., 185.), false, cx));
    });
    cx.run_until_parked();
    let later = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("input-state").focused(), Some(true));
            let later = cx.focus_handle();
            later.focus(w, cx);
            later
        })
        .unwrap();
    canvas.update(cx, |c, cx| assert!(c.cancel(cx)));
    cx.run_until_parked();
    cx.update_window(window, |_, w, _| assert!(later.is_focused(w)))
        .unwrap();
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
}

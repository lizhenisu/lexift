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
fn setup(cx: &mut TestAppContext) -> Entity<Board> {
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

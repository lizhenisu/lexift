use crate::{Action, Event, Key, Physical, Rect, Tool};
use gpui_kit::{KeyDownEvent, Keystroke, Modifiers, TestAppContext};
use std::{cell::RefCell, rc::Rc};

const START: Physical = Physical { x: 12, y: 14 };
const END: Physical = Physical { x: 93, y: 39 };
const LATE: Physical = Physical { x: 12, y: 64 };
const BOUNDS: Rect = Rect::new(0, 0, 116, 86);

fn command(key: &str) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke {
            key: if key == "quick" { "s" } else { key }.into(),
            key_char: None,
            modifiers: Modifiers {
                control: key != "enter",
                shift: key == "quick",
                ..Default::default()
            },
        },
        is_held: false,
        prefer_character_input: false,
    }
}

const OUTPUTS: [(&str, Action); 5] = [
    ("enter", Action::Copy),
    ("c", Action::Copy),
    ("s", Action::Save),
    ("quick", Action::QuickSave),
    ("t", Action::Pin),
];

#[gpui_kit::test]
fn held_stroke_is_resolved_before_dispatch_and_cannot_reappear_on_retry(cx: &mut TestAppContext) {
    for (key, action) in OUTPUTS {
        let view = crate::tests::setup(cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let _listen =
            cx.update(|cx| cx.subscribe(&view, move |_, e: &Event, _| sink.borrow_mut().push(*e)));
        view.update(cx, |b, cx| {
            assert!(b.selection.select(BOUNDS));
            b.canvas.update(cx, |c, cx| c.set_tool(Tool::Pencil, cx));
            b.press(START, 1., false, cx);
            b.motion(END, Default::default(), cx);
            assert!(b.canvas.read(cx).dragging());
            b.key(&command(key), false, cx);
            assert!(!b.canvas.read(cx).editor().has_draft());
            let first = b.begin_output(cx).unwrap();
            let snapshot = b.export_snapshot(action == Action::Pin, cx);
            assert_eq!(snapshot.objects.len(), usize::from(action == Action::Pin));
            b.key(&command(key), false, cx);
            b.release(LATE, Default::default(), cx);
            assert!(b.finish_output(&first, false, cx));
            assert_eq!(
                b.export_snapshot(false, cx).objects.len(),
                snapshot.objects.len()
            );
            b.key(&command(key), false, cx);
            assert_eq!(
                b.canvas.update(cx, |c, cx| c.key(Key::Undo, cx)),
                action == Action::Pin
            );
            assert!(!b.canvas.read(cx).has_content());
        });
        assert_eq!(events.take(), [Event::Requested(action); 2]);
    }
}

#[gpui_kit::test]
fn even_enter_exports_only_confirmed_polyline_nodes(cx: &mut TestAppContext) {
    for (key, action) in OUTPUTS {
        let view = crate::tests::setup(cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let _listen =
            cx.update(|cx| cx.subscribe(&view, move |_, e: &Event, _| sink.borrow_mut().push(*e)));
        view.update(cx, |b, cx| {
            assert!(b.selection.select(BOUNDS));
            b.canvas.update(cx, |c, cx| c.set_tool(Tool::Polyline, cx));
            for p in [START, END] {
                b.press(p, 1., false, cx);
                b.release(p, Default::default(), cx);
            }
            b.motion(LATE, Default::default(), cx);
            b.key(&command(key), false, cx);
            assert!(!b.canvas.read(cx).editor().has_draft());
            let snapshot = b.export_snapshot(action == Action::Pin, cx);
            assert_eq!(snapshot.objects.len(), 1);
            assert_eq!(snapshot.objects[0].points, [(12., 14.), (93., 39.)]);
            assert!(b.canvas.update(cx, |c, cx| c.key(Key::Undo, cx)));
            assert!(!b.canvas.read(cx).has_content());
        });
        assert_eq!(events.take(), [Event::Requested(action)]);
    }
}

#[gpui_kit::test]
fn right_click_keeps_the_last_drawn_point_and_releases_once(cx: &mut TestAppContext) {
    let view = crate::tests::setup(cx);
    view.update(cx, |b, cx| {
        assert!(b.selection.select(BOUNDS));
        b.canvas.update(cx, |c, cx| c.set_tool(Tool::Pencil, cx));
        b.press(START, 1., false, cx);
        b.motion(END, Default::default(), cx);
        b.secondary(LATE, cx);
        b.release(LATE, Default::default(), cx);
        assert_eq!(b.selection.confirmed(), Some(BOUNDS));
        let snapshot = b.export_snapshot(false, cx);
        assert_eq!(snapshot.objects.len(), 1);
        assert_eq!(snapshot.objects[0].points.last(), Some(&(93., 39.)));
        assert!(b.canvas.update(cx, |c, cx| c.key(Key::Undo, cx)));
        assert!(!b.canvas.update(cx, |c, cx| c.key(Key::Undo, cx)));
        assert!(!b.canvas.read(cx).has_content());
    });
}

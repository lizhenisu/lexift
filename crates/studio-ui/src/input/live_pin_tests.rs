use crate::{Action, Event, Mode, Physical, Rect, Selection};
use gpui_kit::{KeyDownEvent, Keystroke, Modifiers, TestAppContext};
use lexift_capture::{Layer, WindowCandidate, WindowToken};
use std::{cell::RefCell, rc::Rc};

const FIRST: Physical = Physical { x: 11, y: 11 };
const SECOND: Physical = Physical { x: 106, y: 26 };
const THIRD: Physical = Physical { x: 82, y: 78 };

fn alt_w(cx: &mut TestAppContext, prepare: impl FnOnce(&mut Selection)) -> Vec<Event> {
    let view = crate::tests::setup(cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let _listen =
        cx.update(|cx| cx.subscribe(&view, move |_, e: &Event, _| sink.borrow_mut().push(*e)));
    view.update(cx, |board, cx| {
        prepare(&mut board.selection);
        let key = KeyDownEvent {
            keystroke: Keystroke {
                key: "w".to_owned(),
                key_char: None,
                modifiers: Modifiers::alt(),
            },
            is_held: false,
            prefer_character_input: false,
        };
        board.key(&key, false, cx);
    });
    events.take()
}

#[gpui_kit::test]
fn live_pin_discards_an_unfinished_polygon(cx: &mut TestAppContext) {
    let sent = alt_w(cx, |s| {
        assert!(s.set_mode(Mode::Polygon));
        for p in [FIRST, SECOND] {
            assert!(s.begin(p, None, 1.));
            s.finish(p).unwrap();
        }
        assert_eq!(s.contour().len(), 2);
        assert!(s.confirmed().is_none());
    });
    assert_eq!(sent, [Event::Cancel]);
}

#[gpui_kit::test]
fn live_pin_cancels_an_active_freehand_trace(cx: &mut TestAppContext) {
    let sent = alt_w(cx, |s| {
        assert!(s.set_mode(Mode::Freehand));
        assert!(s.begin(FIRST, None, 1.));
        s.update(SECOND, Default::default());
        assert!(s.dragging());
    });
    assert_eq!(sent, [Event::Cancel]);
}

#[gpui_kit::test]
fn live_pin_retains_a_finished_outline(cx: &mut TestAppContext) {
    let sent = alt_w(cx, |s| {
        assert!(s.set_mode(Mode::Polygon));
        for p in [FIRST, SECOND, THIRD] {
            assert!(s.begin(p, None, 1.));
            s.finish(p).unwrap();
        }
        assert!(s.close_polygon().unwrap());
        assert!(s.confirmed().is_some());
    });
    assert_eq!(sent, [Event::Requested(Action::LivePin)]);
}

#[gpui_kit::test]
fn live_pin_can_target_a_hovered_window(cx: &mut TestAppContext) {
    let sent = alt_w(cx, |s| {
        let bounds = Rect::new(-98, 0, -4, 90);
        assert!(s.set_layers(vec![Layer {
            candidate: WindowCandidate {
                window: WindowToken(1),
                process_id: 0,
                bounds,
                order: 0,
            },
            coverage: vec![bounds],
            selectable: true,
        }]));
        assert!(s.set_mode(Mode::Windows));
        assert!(s.confirmed().is_none());
    });
    assert_eq!(sent, [Event::Requested(Action::LivePin)]);
}

#[gpui_kit::test]
fn live_pin_does_not_interrupt_a_rectangle_drag(cx: &mut TestAppContext) {
    let sent = alt_w(cx, |s| {
        assert!(s.begin(FIRST, None, 1.));
        s.update(SECOND, Default::default());
        assert!(s.dragging());
    });
    assert!(sent.is_empty());
}

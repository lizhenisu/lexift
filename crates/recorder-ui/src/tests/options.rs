use super::*;
use gpui_kit::{InputEvent, MouseButton, MouseDownEvent, MouseUpEvent};
use lexift_ui::{Language, Mode};

#[gpui_kit::test]
fn option_rows_fill_the_strip_without_reusing_the_opening_double_click(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        super::super::init(cx);
    });
    for (language, theme) in [
        (Language::English, Mode::Dark),
        (Language::SimplifiedChinese, Mode::Light),
    ] {
        cx.update(|cx| {
            Appearance::default()
                .with_language(language)
                .with_mode(theme)
                .install(cx)
        });
        for width in [420., 500., 620.] {
            let events = Rc::new(RefCell::new(Vec::new()));
            let log = events.clone();
            let window: AnyWindowHandle = cx
                .open_window(size(px(width), px(60.)), |w, cx| {
                    let view = cx.new(|cx| Toolbar::new(presentation(Phase::Ready), cx));
                    view.focus_handle(cx).focus(w, cx);
                    App::subscribe(cx, &view, move |_, event: &ToolbarEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                    .detach();
                    Root::new(view, w, cx)
                })
                .into();
            for (entry, ids) in [
                (
                    "record-audio",
                    &[
                        "record-silent",
                        "record-system",
                        "record-mic",
                        "record-mixed",
                    ][..],
                ),
                (
                    "record-video",
                    &["record-30", "record-60", "record-standard", "record-high"][..],
                ),
                ("record-timer", &["delay-3", "delay-5", "delay-10"][..]),
            ] {
                cx.update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    let trigger = w.find(entry).bounds().center();
                    w.click(entry, cx);
                    w.render_frame(cx);
                    let mut previous = w.find("record-back").bounds().right();
                    for &id in ids {
                        let choice = w.find(id);
                        let b = choice.bounds();
                        assert!(
                            choice.visible()
                                && b.left() >= previous
                                && b.right() <= px(width)
                                && b.size.width >= px(43.)
                                && b.size.height >= px(30.)
                                && b.top() >= px(0.)
                                && b.bottom() <= px(60.),
                            "option outside the toolbar {id} at {width}, {b:?}"
                        );
                        previous = b.right();
                    }
                    assert!(
                        previous >= px(width - 18.),
                        "unused trailing space for {entry}"
                    );
                    if entry == "record-timer" {
                        let middle = w.find("delay-5").bounds();
                        assert!(
                            middle.contains(&trigger),
                            "timer distant from choices: {trigger:?} {middle:?}"
                        );
                        let modifiers = w.modifiers();
                        let button = MouseButton::Left;
                        w.dispatch_event(
                            MouseDownEvent {
                                position: trigger,
                                button,
                                modifiers,
                                click_count: 2,
                                first_mouse: false,
                            }
                            .to_platform_input(),
                            cx,
                        );
                        w.render_frame(cx);
                        w.dispatch_event(
                            MouseUpEvent {
                                position: trigger,
                                button,
                                modifiers,
                                click_count: 2,
                            }
                            .to_platform_input(),
                            cx,
                        );
                        w.render_frame(cx);
                        assert!(w.find("delay-5").visible());
                    }
                    w.press("escape", cx);
                    w.render_frame(cx);
                    assert!(w.find("record-start").visible());
                })
                .unwrap();
                cx.run_until_parked();
                assert_eq!(
                    events.borrow().as_slice(),
                    &[
                        ToolbarEvent::ControlsOpen(true),
                        ToolbarEvent::ControlsOpen(false)
                    ]
                );
                events.borrow_mut().clear();
            }
            cx.update_window(window, |_, w, _| w.remove_window())
                .unwrap();
        }
    }
}

use super::{Action, Axis, EntryMode, Mode, Notice, Output, Phase, State, Trim, shortcut};

fn state(phase: Phase) -> State {
    State {
        entry: EntryMode::Manual,
        axis: Axis::Horizontal,
        locked: false,
        phase,
        automatic: Mode::Manual,
        dimensions: [160, 96],
        can_trim: [false, false],
        auto_trim: false,
        shortcuts: true,
        confirm_clear: true,
        notice: Notice::Normal,
    }
}

#[test]
fn shortcuts_keep_new_capture_clear_and_export_distinct() {
    let waiting = state(Phase::Waiting);
    let running = state(Phase::Running);
    let paused = state(Phase::Paused);
    assert_eq!(
        shortcut("l", false, false, waiting),
        Some(Action::Start { automatic: false })
    );
    assert_eq!(
        shortcut("l", false, false, running),
        Some(Action::Clear { remember: false })
    );
    assert!(!paused.permits(Action::Start { automatic: true }));
    for (key, ctrl, shift, output) in [
        ("c", true, false, Output::Copy),
        ("c", false, true, Output::Ocr),
        ("s", true, false, Output::Save),
        ("s", true, true, Output::Quick),
        ("e", false, false, Output::Edit),
        ("t", true, false, Output::Pin),
    ] {
        let action = shortcut(key, ctrl, shift, running).unwrap();
        assert_eq!(action, Action::Finish(output));
        assert!(!waiting.permits(action));
        assert!(running.permits(action) && paused.permits(action));
        assert!(!state(Phase::Busy).permits(action));
    }
}

#[test]
fn axis_lock_and_modifiers_reject_stale_input() {
    let mut s = state(Phase::Running);
    assert!(s.permits(Action::ChangeAxis));
    s.locked = true;
    assert!(!s.permits(Action::ChangeAxis));
    s.automatic = Mode::Running;
    assert_eq!(shortcut("a", false, false, s), Some(Action::StopAutomatic));
    assert_eq!(
        shortcut("j", false, false, s),
        Some(Action::Trim(Trim::Above))
    );
    assert_eq!(
        shortcut("k", false, false, s),
        Some(Action::Trim(Trim::Below))
    );
    for key in ["a", "l", "e", "j", "k"] {
        assert!(shortcut(key, true, false, s).is_none());
        assert!(shortcut(key, false, true, s).is_none());
    }
}

#[gpui_kit::test]
fn compact_controls_dispatch_shortcuts_only_while_enabled(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{AppContext as _, base::Root, px, size, test::TestWindowExt as _};
    use lexift_ui::{Appearance, Language};
    use std::{cell::RefCell, rc::Rc};

    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default()
            .with_language(Language::English)
            .install(cx);
    });
    for width in [394., 488.] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut owner = None;
        let window = cx.open_window(size(px(width), px(super::HEIGHT as f32)), |w, cx| {
            let view = cx.new(|cx| super::Controls::new(state(Phase::Running), w, cx));
            let queue = events.clone();
            w.subscribe(&view, cx, move |_, action: &Action, _, _| {
                queue.borrow_mut().push(*action)
            })
            .detach();
            w.activate_window();
            owner = Some(view.clone());
            Root::new(view, w, cx)
        });
        cx.run_until_parked();
        let view = owner.unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            let mut edge = px(0.);
            for id in [
                "clear", "axis", "auto", "pause", "crop", "edit", "ocr", "pin", "save", "options",
                "copy", "close",
            ] {
                let rect = w.find(format!("capture-scroll-{id}")).bounds();
                assert!(
                    rect.left() >= edge && rect.right() <= px(width) && rect.size.width >= px(24.),
                    "{id} {width} {rect:?}"
                );
                edge = rect.right();
            }
            w.click("capture-scroll-copy", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(events.borrow().as_slice(), &[Action::Finish(Output::Copy)]);
        view.update(cx, |bar, cx| {
            bar.update_state(
                State {
                    shortcuts: false,
                    ..state(Phase::Running)
                },
                cx,
            )
        });
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.press("escape", cx);
            w.press("ctrl-w", cx);
            w.press("a", cx);
            w.press("ctrl-c", cx);
            w.click("capture-scroll-clear", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(events.borrow().len(), 1);
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("capture-scroll-remember", cx);
            w.render_frame(cx);
            w.click("capture-scroll-confirm", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            events.borrow().last(),
            Some(&Action::Clear { remember: true })
        );
        cx.update_window(window.into(), |_, w, _| w.remove_window())
            .unwrap();
    }
}

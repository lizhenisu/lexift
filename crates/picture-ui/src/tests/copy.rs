use super::*;
use std::time::Duration;

#[gpui_kit::test]
fn passive_copy_defers_feedback_and_never_reuses_a_cancel_command(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(400., true, cx);
    f.modify(cx, |e, _, cx| assert!(e.output(OutputKind::Copy, cx)));
    let first = f.last_output();
    cx.executor().advance_clock(Duration::from_millis(120));
    f.frame(cx, |w, _| {
        assert!(w.try_find("picture-pin-copying").is_none())
    });
    f.modify(cx, |e, w, cx| {
        assert!(e.finish_output(first.id, Outcome::Done, w, cx));
        assert!(e.copy_delay.is_none());
        assert!(e.output(OutputKind::Copy, cx));
    });
    let second = f.last_output();
    cx.executor().advance_clock(Duration::from_millis(120));
    f.frame(cx, |w, _| {
        assert!(w.try_find("picture-pin-copying").is_none())
    });
    cx.executor().advance_clock(Duration::from_millis(100));
    f.frame(cx, |w, _| {
        assert_eq!(
            w.find("picture-pin-copying").label(),
            Some("Copying image…")
        );
    });
    f.modify(cx, |e, w, cx| {
        e.menu_action(PinCommand::CancelCopy(first.id), w, cx);
        assert_eq!(e.passive_copy(), Some(second.id));
        assert!(!second.cancelled());
        e.menu_action(PinCommand::CancelCopy(second.id), w, cx);
        assert!(second.cancelled());
        assert!(!e.finish_output(second.id, Outcome::Done, w, cx));
        assert!(!e.busy());
    });
    f.frame(cx, |w, _| {
        assert!(w.try_find("picture-pin-copying").is_none())
    });
}

#[gpui_kit::test]
fn active_pin_copy_menu_closes_on_completion_before_the_first_item_can_change(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(400., true, cx);
    f.modify(cx, |e, _, cx| assert!(e.output(OutputKind::Copy, cx)));
    let job = f.last_output();
    let log = Rc::new(RefCell::new(Vec::new()));
    let handle = cx.open_window(size(px(272.), px(84.)), |w, cx| {
        let menu = cx.new(|cx| PinMenu::new(f.owner.clone(), w, cx));
        let log = log.clone();
        w.subscribe(&menu, cx, move |_, event: &PinMenuEvent, _, _| {
            log.borrow_mut().push(*event);
        })
        .detach();
        menu.focus_handle(cx).focus(w, cx);
        w.activate_window();
        Root::new(menu, w, cx)
    });
    let handle: AnyWindowHandle = handle.into();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("picture-menu-cancel-copy").is_some());
        assert!(w.try_find("picture-menu-close").is_some());
        for blocked in [
            "picture-menu-copy",
            "picture-menu-save",
            "picture-menu-edit",
        ] {
            assert!(w.try_find(blocked).is_none());
        }
    })
    .unwrap();
    f.modify(cx, |e, w, cx| {
        assert!(e.finish_output(job.id, Outcome::Done, w, cx));
    });
    assert!(log.borrow().contains(&PinMenuEvent::Dismiss));
    cx.update_window(handle, |_, w, cx| w.press("enter", cx))
        .unwrap();
    cx.run_until_parked();
    assert!(
        log.borrow()
            .iter()
            .all(|e| !matches!(e, PinMenuEvent::Choose(_)))
    );
}

#[gpui_kit::test]
fn editor_copy_conflict_leaves_a_retry_and_keeps_the_original_document(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(780., false, cx);
    f.press("ctrl-c", cx);
    let first = f.last_output();
    f.modify(cx, |e, w, cx| {
        assert!(e.finish_output(first.id, Outcome::Failed(Error::Conflict), w, cx));
        assert!(e.document.current(&first.snapshot));
    });
    f.frame(cx, |w, _| {
        assert_eq!(
            w.find("picture-feedback").label(),
            Some("Clipboard or focus changed. Try again.")
        );
    });
    f.click("picture-retry", cx);
    let retry = f.last_output();
    assert_ne!(first.id, retry.id);
    f.modify(cx, |e, w, cx| {
        assert!(!e.finish_output(first.id, Outcome::Done, w, cx));
        assert!(e.copy_delay.is_some());
        assert!(e.finish_output(retry.id, Outcome::Failed(Error::Write), w, cx));
    });
    f.frame(cx, |w, _| {
        assert_eq!(
            w.find("picture-feedback").label(),
            Some(Language::English.label(lexift_ui::Msg::CopyFailed))
        );
    });
    f.click("picture-retry", cx);
    let last = f.last_output();
    f.press("escape", cx);
    assert!(last.cancelled());
    cx.executor().advance_clock(Duration::from_millis(400));
    f.frame(cx, |w, _| assert!(w.try_find("picture-feedback").is_none()));
}

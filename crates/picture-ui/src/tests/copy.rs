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

#[gpui_kit::test]
fn pin_menu_copy_uses_one_request_without_an_extra_output_event(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(400., true, cx);
    f.modify(cx, |e, w, cx| {
        let first = e.begin_menu_output(OutputKind::Copy, w, cx).unwrap().id;
        let job = e.pending_output(first).unwrap();
        assert_eq!(job.kind, OutputKind::Copy);
        assert!(e.begin_menu_output(OutputKind::Copy, w, cx).is_none());
        assert!(!e.output(OutputKind::Copy, cx));
        e.menu_action(PinCommand::CancelCopy(first), w, cx);
        assert!(job.cancelled());
        assert!(e.pending_output(first).is_none());
        let next = e.begin_menu_output(OutputKind::Copy, w, cx).unwrap().id;
        assert_ne!(first, next);
        e.menu_action(PinCommand::CloseCopy(first), w, cx);
        assert!(e.pending_output(next).is_some());
        assert!(!e.finish_output(first, Outcome::Done, w, cx));
        assert!(e.finish_output(next, Outcome::Done, w, cx));
        assert!(e.copy_delay.is_none());
    });
    assert!(
        !f.events
            .borrow()
            .iter()
            .any(|v| matches!(v, PictureEvent::Output(_)))
    );
    let editor = Fixture::open(780., false, cx);
    editor.modify(cx, |e, w, cx| {
        assert!(e.begin_menu_output(OutputKind::Copy, w, cx).is_none())
    });
    editor.press("ctrl-c", cx);
    assert_eq!(editor.last_output().kind, OutputKind::Copy);
}

#[gpui_kit::test]
fn pin_menu_save_preserves_the_entry_request_and_accepts_a_fresh_retry(cx: &mut TestAppContext) {
    init(cx);
    for editing in [false, true] {
        let f = Fixture::open(780., true, cx);
        f.modify(cx, |editor, w, cx| {
            editor.set_editing(editing, w, cx);
            let first = editor.begin_menu_output(OutputKind::Save, w, cx).unwrap();
            assert!(editor.begin_menu_output(OutputKind::Save, w, cx).is_none());
            editor.stop_output(cx);
            assert!(first.cancelled());
            let second = editor.begin_menu_output(OutputKind::Save, w, cx).unwrap();
            assert_ne!(first.id, second.id);
            assert!(!editor.finish_output(first.id, Outcome::Failed(Error::Write), w, cx));
            assert!(editor.pending_output(second.id).is_some());
            assert!(editor.finish_output(second.id, Outcome::Cancelled, w, cx));
            assert!(!editor.busy());
            assert_eq!(editor.editing(), editing);
            assert!(editor.document.current(&second.snapshot));
        });
        assert!(!f.events.borrow().iter().any(|e| matches!(
            e,
            PictureEvent::Output(_) | PictureEvent::Close | PictureEvent::EndEdit
        )));
    }
}

#[gpui_kit::test]
fn bulk_visibility_rejects_drag_edit_ocr_save_and_copy_without_queuing(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(400., true, cx);
    f.modify(cx, |e, w, cx| {
        assert!(e.can_change_pin_visibility());
        e.gesture = Some(crate::interaction::Gesture::Move { start: [20., 24.] });
        assert!(!e.can_change_pin_visibility());
        e.release_gesture(cx);
        assert!(e.can_change_pin_visibility());
        for kind in [OutputKind::Ocr, OutputKind::SaveAs, OutputKind::Copy] {
            e.set_output_enabled(kind, true, cx);
            assert!(e.output(kind, cx));
            let job = e.pending.as_ref().unwrap().clone();
            assert!(!e.can_change_pin_visibility());
            e.stop_output(cx);
            assert!(job.cancelled());
            assert!(!e.finish_output(job.id, Outcome::Done, w, cx));
            assert!(e.can_change_pin_visibility());
        }
        e.set_editing(true, w, cx);
        assert!(!e.can_change_pin_visibility());
    });
    assert!(!f.events.borrow().iter().any(|v| matches!(
        v,
        PictureEvent::PinAction(
            lexift_picture::PinAction::Hidden(_) | lexift_picture::PinAction::CaptureHidden(_)
        )
    )));
}

#[gpui_kit::test]
fn pin_cancel_and_close_revoke_pending_writes_before_desktop_dispatch(cx: &mut TestAppContext) {
    init(cx);
    for (kind, control) in [
        (OutputKind::Copy, "picture-menu-cancel-copy"),
        (OutputKind::Ocr, "picture-menu-cancel-ocr"),
        (OutputKind::ViewText, "picture-menu-cancel-ocr"),
    ] {
        for close in [false, true] {
            let f = Fixture::open(400., true, cx);
            f.modify(cx, |view, _, cx| assert!(view.output(kind, cx)));
            let job = f.last_output();
            // Intentionally install no subscriber on PinMenuEvent. A delayed
            // or saturated desktop receiver cannot be required for safety.
            let menu: AnyWindowHandle = cx
                .open_window(size(px(272.), px(260.)), |w, cx| {
                    let menu = cx.new(|cx| PinMenu::new(f.owner.clone(), w, cx));
                    menu.focus_handle(cx).focus(w, cx);
                    w.activate_window();
                    Root::new(menu, w, cx)
                })
                .into();
            cx.run_until_parked();
            cx.update_window(menu, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.try_find(control).is_some());
                if close {
                    w.press("end", cx);
                }
                w.press("enter", cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert!(job.cancelled());
            assert!(
                f.events
                    .borrow()
                    .iter()
                    .any(|v| { matches!(v, PictureEvent::CancelOutput(id) if *id == job.id) })
            );
            f.modify(cx, |editor, w, cx| {
                assert!(!editor.busy());
                assert!(!editor.finish_output(job.id, Outcome::Done, w, cx));
            });
        }
    }
}

use super::*;
use lexift_picture::{ImageScale, image_color::Action as Tone};

#[gpui_kit::test]
fn picture_recognition_preserves_canvas_and_history_while_ending_pan(cx: &mut TestAppContext) {
    init(cx);
    for pin in [false, true] {
        let f = Fixture::open(1000., pin, cx);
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
        for change in [
            Change::Crop(Rect::new(-30, 29, 81, 101)),
            Change::Rotate(Turn::Right),
            Change::Color(Tone::Invert),
        ] {
            f.modify(cx, |e, _, cx| assert!(e.change(change, cx)));
        }
        f.click("picture-ocr", cx);
        let job = f.last_output();
        assert_eq!(job.kind, OutputKind::Ocr);
        assert!(!job.include_annotations);
        assert_eq!(job.snapshot.session().objects.len(), 1);
        let pixels = job.render().unwrap();
        assert_eq!([pixels.width(), pixels.height()], [72, 111]);
        // The top left maps to the original (15,80), before color inversion.
        for (i, pixel) in pixels.pixels.as_chunks::<4>().0.iter().enumerate() {
            let x = 15 + (i / 72) as u8;
            let y = 80 - (i % 72) as u8;
            assert_eq!(*pixel, [255 - x, 255 - y, 246, 255]);
        }
        assert_ne!(job.snapshot.render(&job.cancel).unwrap(), pixels);
        f.press("ctrl-z", cx);
        f.press("ctrl-c", cx);
        f.press("ctrl-s", cx);
        f.press("ctrl-0", cx);
        f.click("picture-zoom-in", cx);
        f.modify(cx, |e, w, cx| {
            let before = e.layout.view.offset;
            let zoom = e.scale();
            assert!(zoom > 1.);
            assert!(e.recognizing());
            assert!(!e.request_recognition(OutputKind::ViewText, w, cx));
            assert!(!e.output(OutputKind::Ocr, cx));
            assert!(!e.change(Change::Undo, cx));
            e.start_crop(cx);
            assert!(e.draft.is_none());
            e.start_pan(e.layout.center());
            assert!(e.finish_output(job.id, Outcome::Done, w, cx));
            assert!(!e.recognizing());
            assert!(e.browsing_during_ocr());
            assert!(e.busy());
            assert!(!e.output(OutputKind::Save, cx));
            e.release_gesture(cx);
            assert!(!e.busy());
            assert!(!e.browsing_during_ocr());
            assert!(e.document.current(&job.snapshot));
            assert!(e.document.session().can_undo());
            assert!(e.dirty());
            assert_eq!(e.layout.view.offset, before);
            assert_eq!(e.scale(), zoom);
            assert_eq!(e.canvas.read(cx).tool(), Tool::Rectangle);
            assert!(e.tools);
        });
        assert_eq!(
            f.events
                .borrow()
                .iter()
                .filter(|e| matches!(e, PictureEvent::Output(_)))
                .count(),
            1
        );
        f.press("ctrl-z", cx);
        assert!(cx.update(|cx| f.owner.read(cx).document.session().can_redo()));
    }
}

#[gpui_kit::test]
fn picture_recognition_cancel_reopen_and_stale_completion_do_not_mutate_the_new_request(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(905., false, cx);
    f.click("picture-crop", cx);
    f.modify(cx, |e, w, cx| {
        assert!(!e.request_recognition(OutputKind::Ocr, w, cx))
    });
    f.press("escape", cx);
    f.modify(cx, |e, _, cx| {
        assert!(e.change(Change::Resize(ImageScale::new(1, 2).unwrap()), cx))
    });
    f.click("picture-ocr", cx);
    let first = f.last_output();
    let output = first.render().unwrap();
    assert_eq!([output.width(), output.height()], [98, 60]);
    f.press("escape", cx);
    assert!(first.cancelled());
    assert_eq!(first.render(), Err(Error::Cancelled));
    assert!(
        !f.events
            .borrow()
            .iter()
            .any(|e| matches!(e, PictureEvent::Close))
    );
    f.modify(cx, |e, w, cx| {
        assert!(!e.pending_close());
        assert!(e.request_recognition(OutputKind::ViewText, w, cx));
        assert!(!e.finish_output(first.id, Outcome::Failed(Error::Write), w, cx));
        assert!(e.recognizing());
        assert!(e.error.is_none());
    });
    let second = f.last_output();
    assert_ne!(second.id, first.id);
    assert_eq!(second.kind, OutputKind::ViewText);
    assert_eq!(second.render().unwrap(), output);
    f.click("picture-output-cancel", cx);
    assert!(second.cancelled());
    f.modify(cx, |e, w, cx| {
        assert!(e.output(OutputKind::Copy, cx));
        assert!(!e.request_recognition(OutputKind::Ocr, w, cx));
        e.stop_output(cx);
        e.set_output_enabled(OutputKind::Ocr, false, cx);
        assert!(!e.request_recognition(OutputKind::Ocr, w, cx));
        assert!(!e.request_recognition(OutputKind::ViewText, w, cx));
        assert!(e.document.current(&second.snapshot));
    });
}

#[gpui_kit::test]
fn picture_recognition_passive_pin_keeps_browser_actions_and_cancels_when_closed(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(420., true, cx);
    f.modify(cx, |e, w, cx| {
        e.menu_action(PinCommand::Output(OutputKind::Ocr), w, cx);
        e.menu_action(PinCommand::Output(OutputKind::Ocr), w, cx);
        e.menu_action(PinCommand::Window(PinAction::Fit), w, cx);
        e.menu_action(PinCommand::Window(PinAction::Shadow(false)), w, cx);
        e.menu_action(PinCommand::Rotate(Turn::Right), w, cx);
        e.menu_action(PinCommand::BeginEdit, w, cx);
        assert!(!e.editing());
        assert!(e.recognizing());
    });
    let first = f.last_output();
    assert_eq!(first.render().unwrap().width(), 196);
    {
        let events = f.events.borrow();
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, PictureEvent::Output(_)))
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, PictureEvent::PinAction(_)))
                .count(),
            2
        );
        assert!(!events.iter().any(|e| matches!(e, PictureEvent::BeginEdit)));
    }
    f.modify(cx, |e, w, cx| {
        e.menu_action(PinCommand::CancelRecognition(first.id), w, cx);
        assert!(first.cancelled());
        assert!(e.request_recognition(OutputKind::Ocr, w, cx));
    });
    let actual = f.last_output();
    f.modify(cx, |e, w, cx| {
        e.menu_action(PinCommand::Close, w, cx);
        assert!(actual.cancelled());
        assert!(!e.finish_output(actual.id, Outcome::Done, w, cx));
        assert!(e.document.current(&first.snapshot));
    });
    assert!(
        f.events
            .borrow()
            .iter()
            .any(|e| matches!(e, PictureEvent::Close))
    );
}

#[gpui_kit::test]
fn menu_recognition_has_one_request_and_keeps_newer_work_and_drafts(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(420., true, cx);
    f.modify(cx, |e, w, cx| {
        let first = e.begin_menu_output(OutputKind::Ocr, w, cx).unwrap();
        assert!(e.begin_menu_output(OutputKind::ViewText, w, cx).is_none());
        assert!(!first.include_annotations);
        e.menu_action(PinCommand::CancelRecognition(first.id), w, cx);
        assert!(first.cancelled());

        let next = e.begin_menu_output(OutputKind::ViewText, w, cx).unwrap();
        e.menu_action(PinCommand::CancelRecognition(first.id), w, cx);
        e.menu_action(PinCommand::CloseRecognition(first.id), w, cx);
        assert_eq!(e.recognition_request(), Some(next.id));
        assert!(!next.cancelled());
        assert!(!e.finish_output(first.id, Outcome::Done, w, cx));
        assert!(e.finish_output(next.id, Outcome::Cancelled, w, cx));

        e.set_editing(true, w, cx);
        e.start_crop(cx);
        assert!(e.draft.is_some());
        assert!(e.begin_menu_output(OutputKind::Ocr, w, cx).is_none());
        assert!(e.draft.is_some());
    });
    assert!(
        !f.events
            .borrow()
            .iter()
            .any(|e| matches!(e, PictureEvent::Output(_) | PictureEvent::Close))
    );
}

use lexift_picture::{
    Change, Document, Error, Image, Opacity, Origin, PinAction as A, PinId, PinTask, Pins,
    Placement, PreciseViewport, Rect, Screen, ZOOM_PRESETS, image_color, image_transform,
    raster_view,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn fixture(w: u32, h: u32) -> Document {
    let bounds = Rect::new(0, 0, w as i32, h as i32);
    let image = Image::new(bounds, [65, 118, 204, 178].repeat((w * h) as usize)).unwrap();
    Document::from_image(image, Origin::Screenshot).unwrap()
}
fn screen() -> Screen {
    Screen::new(Rect::new(-1920, -33, 0, 1027), 1.25)
}
fn insert(pins: &mut Pins, doc: Document) -> PinId {
    let placed = Placement::fit(doc.size(), screen()).unwrap();
    pins.insert(doc, placed).unwrap()
}
fn apply(pins: &mut Pins, id: PinId, command: A) {
    if let Some(request) = pins.request(id, command).unwrap() {
        assert!(pins.ack(&request, true));
        assert!(!pins.ack(&request, false));
    }
}

#[test]
fn presets_wheel_anchors_and_drag_leave_a_visible_grip_without_orientation_drift() {
    let area = screen();
    let mut pins = Pins::new();
    let id = insert(&mut pins, fixture(101, 206));
    let original = pins.get(id).unwrap().state().placement;
    assert_eq!(original.zoom(), 1.);
    let anchor = [original.center()[0] + 13., original.center()[1] + 40.];
    for preset in ZOOM_PRESETS {
        apply(&mut pins, id, A::Preset(preset));
        let next = pins.get(id).unwrap().state().placement;
        assert_eq!(next.zoom(), f64::from(preset) / 100.);
        assert_eq!(next.center(), original.center());
    }
    apply(&mut pins, id, A::Fit);
    for _ in 0..5 {
        assert!(
            pins.request(
                id,
                A::Wheel {
                    point: anchor,
                    delta: 10.
                }
            )
            .unwrap()
            .is_none()
        );
    }
    apply(
        &mut pins,
        id,
        A::Wheel {
            point: anchor,
            delta: 10.,
        },
    );
    let next = pins.get(id).unwrap().state().placement;
    assert!((next.zoom() - 1.1).abs() < 1e-10);
    for (axis, a) in anchor.iter().enumerate() {
        assert!(((a - next.center()[axis]) / 1.1 - (a - original.center()[axis])).abs() < 1e-9);
    }
    apply(&mut pins, id, A::Fit);
    for _ in 0..8 {
        let change = pins
            .propose(id, Change::Rotate(image_transform::Action::Right))
            .unwrap()
            .unwrap();
        let ready = change.render(&AtomicBool::new(false)).unwrap();
        pins.commit(id, ready).unwrap();
    }
    assert_eq!(pins.get(id).unwrap().state().placement, original);
    let mut limited = area;
    limited.max_edge = 250;
    assert!(
        Placement::fit([101, 206], limited)
            .unwrap()
            .preset(200)
            .is_err()
    );
    let start = pins.begin_drag(id).unwrap();
    let outside = pins.drag_to(id, -100_000, 80_000, area).unwrap();
    assert!(outside.bounds().intersection(area.area).is_some());
    assert_eq!(pins.finish_drag(id, None), Ok(start));
    assert_eq!(pins.finish_drag(id, Some(outside)), Err(Error::Stale));
    assert_eq!(pins.get(id).unwrap().state().placement, start);
}
#[test]
fn every_opacity_and_window_decoration_is_local_to_its_acknowledged_pin() {
    let mut pins = Pins::new();
    let doc = fixture(101, 120);
    let a = insert(&mut pins, doc.clone());
    let b = insert(&mut pins, doc);
    let original = pins.get(a).unwrap().state();
    assert!(original.topmost && original.shadow);
    assert_eq!(original.policy.opacity, Opacity::Full);
    assert_eq!(pins.get(b).unwrap().state(), original);
    assert_eq!(Opacity::ALL.map(Opacity::percent), [100, 80, 60, 40, 20]);
    for n in -1..=101 {
        let expected = [20, 40, 60, 80, 100].contains(&n).then_some(n);
        assert_eq!(
            Opacity::from_percent(n).map(|level| i32::from(level.percent())),
            expected
        );
    }
    apply(&mut pins, b, A::Shadow(false));
    assert!(pins.get(b).unwrap().state().topmost);
    apply(&mut pins, b, A::Topmost(false));
    let before = pins.get(b).unwrap().state();
    assert!(!before.topmost && !before.shadow);
    // Visit all five as changes, including a return to fully opaque.
    for opacity in Opacity::ALL.into_iter().rev() {
        let previous = pins.get(b).unwrap().state();
        let denied = pins.request(b, A::Opacity(opacity)).unwrap().unwrap();
        assert_eq!(pins.get(b).unwrap().state(), previous);
        assert!(pins.ack(&denied, false));
        assert_eq!(pins.get(b).unwrap().state(), previous);
        let retry = pins.request(b, A::Opacity(opacity)).unwrap().unwrap();
        assert!(!pins.ack(&denied, true));
        assert!(pins.ack(&retry, true));
        let mut expected = before;
        expected.policy.opacity = opacity;
        assert_eq!(pins.get(b).unwrap().state(), expected);
        assert!(pins.request(b, A::Opacity(opacity)).unwrap().is_none());
        assert_eq!(pins.get(a).unwrap().state(), original);
    }
    apply(&mut pins, b, A::Shadow(true));
    assert!(!pins.get(b).unwrap().state().topmost);
    apply(&mut pins, b, A::Topmost(true));
    assert_eq!(pins.get(b).unwrap().state(), original);
}

#[test]
fn restoring_input_disarms_late_enables_and_partial_failures_keep_unrelated_state() {
    let doc = fixture(125, 80);
    let mut pins = Pins::new();
    let a = insert(&mut pins, doc.clone());
    let b = insert(&mut pins, doc);
    apply(&mut pins, b, A::Lock(true));
    apply(&mut pins, b, A::Opacity(Opacity::Sixty));
    apply(&mut pins, b, A::Shadow(false));
    apply(&mut pins, b, A::Passthrough(true));
    let pending = pins.request(a, A::Passthrough(true)).unwrap().unwrap();
    let reset = pins.recover_input(None);
    assert_eq!(reset.len(), 2);
    assert!(!pins.ack(&pending, true));
    for change in reset {
        assert!(pins.ack(&change, change.id() == a));
    }
    assert!(!pins.get(a).unwrap().state().policy.passthrough);
    let state = pins.get(b).unwrap().state();
    assert!(state.policy.passthrough && state.policy.locked && !state.shadow);
    assert_eq!(state.policy.opacity, Opacity::Sixty);
    assert!(matches!(
        pins.request(b, A::Opacity(Opacity::Full)),
        Err(Error::InvalidAction)
    ));
    let recovered = pins.recover_input(Some(b)).pop().unwrap();
    assert!(pins.ack(&recovered, true));
    assert!(pins.get(b).unwrap().state().interactive());
    let initial = pins.get(a).unwrap().state();
    let failed = pins.request(a, A::Topmost(false)).unwrap().unwrap();
    assert!(pins.ack(&failed, false));
    assert_eq!(pins.get(a).unwrap().state(), initial);
}
#[test]
fn hidden_and_suspended_are_distinct_and_a_single_edit_owns_the_session() {
    let mut pins = Pins::new();
    let a = insert(&mut pins, fixture(31, 27));
    let b = insert(&mut pins, fixture(20, 33));
    assert!(
        pins.get(b)
            .unwrap()
            .state()
            .placement
            .requires_small_pin_confirmation()
    );
    pins.begin_edit(a).unwrap();
    assert!(matches!(pins.begin_edit(b), Err(Error::Busy)));
    assert!(matches!(pins.visibility(true, false), Err(Error::Busy)));
    assert!(matches!(
        pins.request(a, A::Passthrough(true)),
        Err(Error::Busy)
    ));
    assert!(matches!(
        pins.request(a, A::Opacity(Opacity::Eighty)),
        Err(Error::Busy)
    ));
    assert!(pins.end_edit(a));
    apply(&mut pins, a, A::Hidden(true));
    for t in pins.visibility(true, true).unwrap() {
        assert!(pins.ack(&t, true));
    }
    assert!(pins.iter().all(|(_, p)| !p.state().visible()));
    for t in pins.visibility(false, true).unwrap() {
        assert!(pins.ack(&t, true));
    }
    assert!(!pins.get(a).unwrap().state().visible());
    assert!(pins.get(b).unwrap().state().visible());
    let active = pins.begin_output(b, PinTask::Copy).unwrap();
    assert!(matches!(pins.visibility(true, false), Err(Error::Busy)));
    assert!(pins.finish_output(&active));
    let requests = pins.visibility(true, false).unwrap();
    let c = insert(&mut pins, fixture(81, 73));
    for t in requests {
        assert!(pins.ack(&t, true));
    }
    assert!(pins.get(c).unwrap().state().visible());
    assert_eq!(pins.iter().map(|(id, _)| id).collect::<Vec<_>>(), [a, b, c]);
}
#[test]
fn square_rotations_and_geometry_undo_respect_the_lock_but_color_and_output_remain_available() {
    let mut pins = Pins::new();
    let doc = fixture(67, 67);
    let a = insert(&mut pins, doc.clone());
    let b = insert(&mut pins, doc);
    let c = AtomicBool::new(false);
    let rotation = Change::Rotate(image_transform::Action::Right);
    let propose = |pins: &Pins, id, change| {
        pins.propose(id, change)
            .unwrap()
            .unwrap()
            .render(&c)
            .unwrap()
    };
    assert_eq!(
        pins.commit(b, propose(&pins, a, rotation)),
        Err(Error::Stale)
    );
    pins.commit(a, propose(&pins, a, rotation)).unwrap();
    let late = propose(&pins, a, rotation);
    apply(&mut pins, a, A::Lock(true));
    assert_eq!(pins.commit(a, late), Err(Error::Locked));
    for op in [
        rotation,
        Change::Undo,
        Change::Crop(Rect::new(0, 0, 12, 18)),
    ] {
        assert!(matches!(pins.propose(a, op), Err(Error::Locked)));
    }
    assert_eq!(pins.begin_drag(a), Err(Error::Locked));
    assert!(matches!(
        pins.request(a, A::Preset(150)),
        Err(Error::Locked)
    ));
    pins.commit(
        a,
        propose(&pins, a, Change::Color(image_color::Action::Invert)),
    )
    .unwrap();
    pins.commit(a, propose(&pins, a, Change::Undo)).unwrap();
    apply(&mut pins, a, A::Opacity(Opacity::Twenty));
    let output = pins.begin_output(a, PinTask::Ocr).unwrap();
    let pixels = output.render().unwrap();
    assert_eq!(pixels.pixels[3], 178);
    assert!(pins.finish_output(&output));
    apply(&mut pins, a, A::Lock(false));
    pins.commit(a, propose(&pins, a, Change::Undo)).unwrap();
}

#[test]
fn restore_follows_the_saved_physical_area_until_it_is_unreachable() {
    let mut pins = Pins::new();
    let id = insert(&mut pins, fixture(405, 237));
    let original = screen();
    let pointer = Screen::new(Rect::new(0, 0, 1920, 1040), 1.);
    apply(&mut pins, id, A::Preset(150));
    let previous = pins.get(id).unwrap().state().placement;
    assert!(pins.close(id));
    let mut updated = original;
    updated.scale = 1.5;
    updated.area.bottom -= 24;
    let available = pins
        .prepare_restore_across([pointer, updated], pointer)
        .unwrap();
    assert_eq!(available.state().placement.screen(), updated);
    assert_eq!(available.state().placement.bounds(), previous.bounds());
    assert_eq!(available.state().placement.zoom(), previous.zoom());
    drop(available);
    let moved = pins.prepare_restore_across([pointer], pointer).unwrap();
    assert_eq!(moved.state().placement.screen(), pointer);
    assert_eq!(moved.state().placement.zoom(), previous.zoom());
    assert!(pointer.area.contains_rect(moved.state().placement.bounds()));
    assert_eq!(moved.state().placement.center(), [960., 520.]);
    assert!(pins.commit_restore(moved).is_ok());
    assert!(!pins.can_restore());
}

#[test]
fn repeated_close_restore_consumes_one_record_and_shutdown_releases_all_frames() {
    let mut pins = Pins::new();
    let doc = fixture(181, 121);
    let weak = Arc::downgrade(&doc.frozen().frames()[0].shared_rgba());
    let mut id = insert(&mut pins, doc);
    apply(&mut pins, id, A::Preset(150));
    apply(&mut pins, id, A::Topmost(false));
    apply(&mut pins, id, A::Shadow(false));
    apply(&mut pins, id, A::Lock(true));
    apply(&mut pins, id, A::Opacity(Opacity::Eighty));
    let first = pins.resident_bytes();
    for _ in 0..32 {
        apply(&mut pins, id, A::Passthrough(true));
        assert!(pins.close(id));
        assert!(pins.is_empty() && pins.can_restore());
        let cancelled = pins.prepare_restore(screen()).unwrap();
        drop(cancelled);
        let duplicate = pins.prepare_restore(screen()).unwrap();
        let next = pins.restore(screen()).unwrap();
        assert_eq!(pins.commit_restore(duplicate), Err(Error::Stale));
        assert_ne!(id, next);
        id = next;
        let state = pins.get(id).unwrap().state();
        assert_eq!(state.placement.zoom(), 1.5);
        assert!(
            !state.policy.passthrough && state.policy.locked && !state.shadow && !state.topmost
        );
        assert_eq!(state.policy.opacity, Opacity::Eighty);
        assert_eq!(pins.resident_bytes(), first);
    }
    let active = pins.begin_output(id, PinTask::Save).unwrap();
    assert!(pins.close(id));
    assert!(active.cancelled().load(Ordering::Acquire));
    assert!(matches!(active.render(), Err(Error::Cancelled)));
    assert!(!pins.finish_output(&active));
    drop(active);
    let other = insert(&mut pins, fixture(127, 48));
    let late = pins.request(other, A::Shadow(false)).unwrap().unwrap();
    pins.shutdown();
    assert!(!pins.ack(&late, true));
    assert_eq!(pins.resident_bytes(), 0);
    assert!(!pins.can_restore() && weak.upgrade().is_none());
}
#[test]
fn large_zoom_is_sampled_only_at_viewport_extent() {
    let image = fixture(180, 125)
        .snapshot()
        .render(&AtomicBool::new(false))
        .unwrap();
    let mut view = PreciseViewport::new([0., 0., 180., 125.], [80., 65.]);
    assert!(view.zoom_at([40., 32.], 120.));
    let crop = raster_view(&image, &view, [0., 0.], &AtomicBool::new(false)).unwrap();
    assert_eq!(crop.pixels.len(), 80 * 65 * 4);
    assert_eq!(&crop.pixels[..4], &[65, 118, 204, 178]);
    view.size = [40_000., 40_000.];
    assert!(raster_view(&image, &view, [0., 0.], &AtomicBool::new(false)).is_err());
}

#[test]
fn live_pin_changes_size_in_place_and_freezes_only_once() {
    let mut pins = Pins::new();
    let old = insert(&mut pins, fixture(360, 180));
    assert!(pins.close(old));
    let source = fixture(400, 240).fork(Origin::LiveFrame);
    let original = insert(&mut pins, source.clone());
    assert!(pins.get(original).unwrap().is_live());
    assert!(matches!(pins.can_insert(&source), Err(Error::Busy)));
    assert!(matches!(
        pins.begin_edit(original),
        Err(Error::InvalidAction)
    ));
    assert!(matches!(
        pins.begin_output(original, PinTask::Copy),
        Err(Error::InvalidAction)
    ));
    apply(&mut pins, original, A::Preset(50));
    apply(&mut pins, original, A::Topmost(false));
    let proposed = pins.live_size(original, [480, 300]).unwrap().unwrap();
    assert_eq!(proposed.after().placement.bounds().width(), 240);
    assert!(pins.ack(&proposed, true));
    let final_document = fixture(480, 300).fork(Origin::Pin);
    let delivered = pins.freeze(original, final_document.clone()).unwrap();
    assert_eq!(delivered.placement.bounds().height(), 150);
    assert!(!delivered.topmost);
    assert!(!pins.get(original).unwrap().is_live());
    assert_eq!(
        pins.freeze(original, final_document).unwrap_err(),
        Error::Stale
    );
    assert!(pins.begin_edit(original).is_ok());
    pins.end_edit(original);
    let new_stream = insert(&mut pins, source);
    assert!(!pins.close(new_stream));
    assert!(pins.get(new_stream).is_none());
    let prior = pins.restore(screen()).unwrap();
    assert_eq!(pins.get(prior).unwrap().document().size(), [360, 180]);
}

#[test]
fn history_pin_uses_saved_output_until_edited_and_keeps_the_original() {
    let source = fixture(320, 190);
    let frame = Arc::new(
        Image::new(
            Rect::new(0, 0, 206, 171),
            [19, 114, 92, 255].repeat(206 * 171),
        )
        .unwrap(),
    );
    let held = Arc::downgrade(&frame);
    let mut pins = Pins::new();
    let document = source
        .snapshot()
        .reopen(Origin::History)
        .unwrap()
        .with_published_image(frame.clone(), false)
        .unwrap();
    assert_eq!(document.pin_projection(false).unwrap().size, [206, 171]);
    assert_eq!(document.pin_projection(true).unwrap().size, [320, 190]);
    assert_eq!(document.size(), [320, 190]);
    let wrong = Placement::fit(document.size(), screen()).unwrap();
    assert_eq!(
        pins.insert(document.clone(), wrong),
        Err(Error::InvalidSize)
    );
    let initial = Placement::fit(document.pin_size(), screen()).unwrap();
    let id = pins.insert(document, initial).unwrap();
    let stored = pins.resident_bytes();
    assert!(stored >= 320 * 190 * 4 + frame.pixels.len());
    let output = pins.begin_output(id, PinTask::Copy).unwrap();
    assert_eq!(output.render().unwrap(), *frame);
    assert!(pins.finish_output(&output));
    drop(output);
    let ocr = pins.begin_output(id, PinTask::Ocr).unwrap();
    let text = ocr.render().unwrap();
    assert_eq!((text.width(), text.height()), (320, 190));
    assert!(pins.finish_output(&ocr));
    drop(ocr);
    assert!(pins.close(id));
    let restored = pins.restore(screen()).unwrap();
    let original = pins.begin_edit(restored).unwrap();
    assert_eq!(original.size(), [320, 190]);
    assert!(pins.end_edit(restored));
    let prior = pins.begin_output(restored, PinTask::Save).unwrap();
    assert_eq!(prior.render().unwrap(), *frame);
    assert!(pins.finish_output(&prior));
    drop(prior);
    drop(frame);
    let proposal = pins
        .propose(restored, Change::Rotate(image_transform::Action::Right))
        .unwrap()
        .unwrap();
    let change = proposal.render(&AtomicBool::new(false)).unwrap();
    let installed = pins.commit(restored, change).unwrap();
    assert_eq!((installed.width(), installed.height()), (190, 320));
    let pin = pins.get(restored).unwrap();
    assert!(pin.document().published_image(false).is_none());
    assert_eq!(pin.state().placement.source_size(), [190, 320]);
    assert!(held.upgrade().is_none());
    assert!(pins.resident_bytes() < stored);
}

#[test]
fn shared_history_raster_is_counted_once_and_cancellation_rejects_output() {
    let source = fixture(120, 96);
    let published = Arc::new(
        Image::new(
            Rect::new(0, 0, 640, 220),
            [41, 42, 43, 255].repeat(640 * 220),
        )
        .unwrap(),
    );
    let restored = source
        .snapshot()
        .reopen(Origin::History)
        .unwrap()
        .with_published_image(published.clone(), true)
        .unwrap();
    let mut pins = Pins::new();
    let p = Placement::fit(restored.pin_size(), screen()).unwrap();
    let id = pins.insert(restored.clone(), p).unwrap();
    let first = pins.resident_bytes();
    pins.insert(restored, p).unwrap();
    assert!(pins.resident_bytes() - first < published.pixels.len());
    apply(&mut pins, id, A::HideMarks(true));
    let task = pins.begin_output(id, PinTask::Copy).unwrap();
    assert!(pins.cancel_output(id));
    assert_eq!(task.render(), Err(Error::Cancelled));
}

#[test]
fn open_and_restorable_pins_count_shared_mask_storage_until_the_last_owner_retires() {
    let doc = fixture(120, 80);
    let make = |parts: Arc<Vec<Rect>>| {
        let mut session = doc.session().clone();
        session.image_mask = Some(Arc::new(lexift_capture::Mask::from(parts)));
        Document::from_session(doc.frozen().clone(), session, Origin::Screenshot).unwrap()
    };
    let allocation = || {
        let mut parts = Vec::with_capacity(512);
        parts.push(doc.frozen().bounds());
        Arc::new(parts)
    };
    let parts = allocation();
    let bytes = parts.capacity() * size_of::<Rect>();
    let weak = Arc::downgrade(&parts);
    let mut pins = Pins::new();
    let first = insert(&mut pins, make(parts.clone()));
    let one = pins.resident_bytes();
    let second = insert(&mut pins, make(parts));
    let two = pins.resident_bytes();
    let mut separate = Pins::new();
    insert(&mut separate, make(allocation()));
    insert(&mut separate, make(allocation()));
    assert_eq!(two + bytes, separate.resident_bytes());
    assert!(pins.close(first));
    assert_eq!(pins.resident_bytes(), two);
    let restored = pins.restore(screen()).unwrap();
    assert_eq!(pins.resident_bytes(), two);
    assert!(pins.close(restored) && pins.close(second));
    assert!(weak.upgrade().is_some());
    assert_eq!(pins.resident_bytes(), one);
    pins.shutdown();
    assert!(weak.upgrade().is_none());
    assert_eq!(pins.resident_bytes(), 0);
}

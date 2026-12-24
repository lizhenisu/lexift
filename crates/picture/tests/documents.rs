use lexift_annotation::{Editor, Tool};
use lexift_picture::{
    Axis, Change, Document, Error, Image, ImageScale, Origin, PreviewCache, PreviewQueue, Rect,
    Snapshot, image_color, image_transform,
};
use std::sync::{Arc, atomic::AtomicBool};
fn fixture() -> Document {
    let bounds = Rect::new(-56, 7, 65, 84);
    let mut pixels = Vec::new();
    for y in bounds.top..bounds.bottom {
        for x in bounds.left..bounds.right {
            pixels.extend_from_slice(&[x as u8, y as u8, 86, if x < 0 { 124 } else { 255 }]);
        }
    }
    Document::from_image(Image::new(bounds, pixels).unwrap(), Origin::Screenshot).unwrap()
}
fn add_mark(doc: &mut Document) {
    let baseline = doc.snapshot();
    let mut editor = Editor::from_session(doc.session().clone());
    editor.set_tool(Tool::Rectangle);
    editor.settings_mut().style.fill = true;
    editor.settings_mut().style.rounding = 0.;
    editor.settings_mut().style.color = [250, 83, 102];
    assert!(editor.begin((-37., 18.), 1.));
    assert!(editor.finish((41., 59.), false));
    doc.accept_annotations(&baseline, editor.session().clone())
        .unwrap();
}
fn image(doc: &Document) -> Image {
    doc.snapshot().render(&AtomicBool::new(false)).unwrap()
}

#[test]
fn crop_orientation_color_resize_and_marks_share_one_reversible_timeline() {
    let mut doc = fixture();
    let mut outputs = vec![image(&doc)];
    add_mark(&mut doc);
    outputs.push(image(&doc));
    assert_ne!(outputs[0], outputs[1]);
    assert!(doc.crop(Rect::new(-25, 11, 61, 67)).unwrap());
    outputs.push(image(&doc));
    assert!(!doc.crop(Rect::new(-25, 11, 61, 67)).unwrap());
    assert!(doc.rotate(image_transform::Action::Right));
    outputs.push(image(&doc));
    assert!(doc.color(image_color::Action::Grayscale));
    outputs.push(image(&doc));
    assert!(doc.resize(ImageScale::new(7, 5).unwrap()).unwrap());
    outputs.push(image(&doc));
    assert_eq!(doc.size(), [78, 120]);
    let confirmed = doc.snapshot();
    let clean = confirmed.ocr(&AtomicBool::new(false)).unwrap();
    assert_eq!((clean.width(), clean.height()), (78, 120));
    assert_ne!(clean, *outputs.last().unwrap());
    for prior in outputs.iter().rev().skip(1) {
        assert!(doc.undo());
        assert_eq!(&image(&doc), prior);
    }
    assert!(!doc.undo());
    for later in outputs.iter().skip(1) {
        assert!(doc.redo());
        assert_eq!(&image(&doc), later);
    }
    assert!(!doc.redo());
    assert_eq!(doc.session().objects.len(), 1);
    assert!(doc.crop(doc.full()).unwrap());
    assert_eq!(doc.size(), [108, 169]);
    let restored = confirmed.reopen(Origin::History).unwrap();
    assert!(!restored.session().can_undo());
    assert_eq!(image(&restored), *outputs.last().unwrap());
    assert_eq!(
        restored.session().objects[0].id,
        doc.session().objects[0].id
    );
}

#[test]
fn proposal_identity_checked_after_rollback_and_across_editor_instances() {
    let mut doc = fixture();
    let change = Change::Color(image_color::Action::Invert);
    let c = AtomicBool::new(false);
    let before = image(&doc);
    let pending = doc.propose(change).unwrap().unwrap();
    assert_eq!(image(&doc), before);
    let result = pending.render(&c).unwrap();
    assert!(doc.rotate(image_transform::Action::Left));
    assert!(doc.undo());
    assert_eq!(doc.commit(result), Err(Error::Stale));
    assert_eq!(image(&doc), before);
    let mut other = doc.fork(Origin::Pin);
    let other_result = doc.propose(change).unwrap().unwrap().render(&c).unwrap();
    assert_eq!(other.commit(other_result), Err(Error::Stale));
    let cancelled = doc
        .propose(change)
        .unwrap()
        .unwrap()
        .render(&AtomicBool::new(true));
    assert!(matches!(cancelled, Err(Error::Cancelled)));
    let new = doc.propose(change).unwrap().unwrap().render(&c).unwrap();
    let installed = doc.commit(new).unwrap();
    assert_eq!(*installed, image(&doc));
    assert!(!doc.session().can_redo());
}
#[test]
fn projected_negative_origin_maps_round_trip_for_all_orientations_and_rounded_dimensions() {
    use image_transform::Action::*;
    let mut doc = fixture();
    doc.crop(Rect::new(-31, 23, 61, 73)).unwrap();
    doc.resize(ImageScale::new(4, 7).unwrap()).unwrap();
    for op in [Right, Right, Right, Right, Horizontal, Right, Right, Right] {
        doc.rotate(op);
        let projection = doc.projection().unwrap();
        for at in [[-31., 23.], [-12.5, 68.], [5., 66.], [61., 73.]] {
            let restored = projection.inverse(projection.forward(at));
            assert!((restored[0] - at[0]).abs() < 1e-8 && (restored[1] - at[1]).abs() < 1e-8);
        }
        let mut fields = doc.resize_draft();
        let before = fields.scale();
        let [w, h] = fields.size().unwrap();
        assert_eq!(fields.input(Axis::Width, &w.to_string()), Ok([w, h]));
        assert_eq!(fields.scale(), before);
        for invalid in ["", "0", "-1", "1.2", "0x10", "9999999999999", "一"] {
            assert!(fields.input(Axis::Height, invalid).is_err());
        }
        assert_eq!(fields.scale(), before);
        assert!(!fields.apply(&mut doc).unwrap());
    }
    let mut pending = doc.resize_draft();
    pending.input(Axis::Width, "15").unwrap();
    doc.color(image_color::Action::Invert);
    assert_eq!(pending.apply(&mut doc), Err(Error::Stale));
}

#[test]
fn previews_keep_only_the_latest_candidate_and_count_shared_resources_once() {
    let mut doc = fixture();
    let first = doc.snapshot();
    let copy = first.clone();
    let same = Snapshot::unique_bytes([&first, &copy]);
    assert_eq!(same, first.resident_bytes());
    let c = AtomicBool::new(false);
    let mut cache = PreviewCache::default();
    let mut queue = PreviewQueue::default();
    assert!(queue.submit(first.clone(), true));
    let active = queue.begin().unwrap();
    let pixels = active.render(&mut cache).unwrap();
    assert!(Arc::ptr_eq(
        &cache.render(&first, true, &c).unwrap(),
        &pixels
    ));
    for i in 0..100 {
        doc.color(if i % 2 == 0 {
            image_color::Action::Invert
        } else {
            image_color::Action::Grayscale
        });
        queue.submit(doc.snapshot(), true);
    }
    assert!(queue.begin().is_none());
    assert!(!active.cancelled());
    assert!(!queue.complete(&active));
    let last = queue.begin().unwrap();
    assert_eq!(last.revision(), doc.revision());
    assert!(!queue.complete(&active));
    assert!(queue.complete(&last));
    assert!(!queue.pending());
    let other = doc.snapshot();
    let combined = Snapshot::unique_bytes([&other, &first]);
    assert!(combined < other.resident_bytes() + first.resident_bytes());
    queue.submit(other, false);
    let abandoned = queue.begin().unwrap();
    queue.close();
    assert!(abandoned.cancelled());
    assert_eq!(abandoned.render(&mut cache), Err(Error::Cancelled));
    assert!(!queue.submit(copy, true));
    cache.clear();
    assert_eq!(cache.bytes(), 0);
}

#[test]
fn decorated_images_become_a_padded_baseline_once_ordinary_marks_stay_editable() {
    use lexift_capture::{Decoration, decoration};
    let mut doc = fixture();
    add_mark(&mut doc);
    let plain = doc.snapshot();
    assert_eq!(
        plain
            .reopen(Origin::History)
            .unwrap()
            .session()
            .objects
            .len(),
        1
    );
    let mut session = doc.session().clone();
    session.image_corner_radius = 9;
    session.screenshot_decoration = Some(Decoration {
        kind: decoration::Kind::Border,
        strength: 4,
        rgb: [34, 47, 80],
    });
    let snapshot =
        Snapshot::from_session(doc.frozen().clone(), session.clone(), Origin::Screenshot).unwrap();
    let composed = snapshot.render(&AtomicBool::new(false)).unwrap();
    assert_eq!((composed.width(), composed.height()), (129, 85));
    for origin in [Origin::History, Origin::Pin] {
        let restored = snapshot.reopen(origin).unwrap();
        assert_eq!(restored.size(), [129, 85]);
        assert_eq!(image(&restored), composed);
        assert!(restored.session().screenshot_decoration.is_none());
        assert!(restored.session().objects.is_empty());
        assert_eq!(
            image(&restored.snapshot().reopen(origin).unwrap()),
            composed
        );
        assert_eq!(
            image(&Document::from_session(doc.frozen().clone(), session.clone(), origin).unwrap()),
            composed
        );
    }
}

#[test]
fn direct_frozen_sampling_matches_full_composition_for_crops_and_transforms() {
    use lexift_picture::{PreciseViewport, raster_snapshot, raster_view};
    let stop = AtomicBool::new(false);
    let mut document = fixture();
    for step in 0..5 {
        match step {
            0 => {}
            1 => assert!(document.crop(Rect::new(-35, 9, 52, 74)).unwrap()),
            2 => add_mark(&mut document),
            3 => assert!(document.rotate(image_transform::Action::Left)),
            _ => assert!(document.color(image_color::Action::Invert)),
        }
        let snapshot = document.snapshot();
        let [w, h] = document.size();
        let mut view = PreciseViewport::new([0., 0., w.into(), h.into()], [141., 113.]);
        for scale in [0.35, 1., 1.65, 8.25] {
            assert!(view.zoom_at([90., 35.], scale));
            for marks in [false, true] {
                let full = snapshot.render_visible(marks, &stop).unwrap();
                let expected = raster_view(&full, &view, [0., 0.], &stop).unwrap();
                assert_eq!(
                    raster_snapshot(&snapshot, marks, &view, &stop).unwrap(),
                    expected
                );
                assert_eq!(
                    raster_snapshot(&snapshot, marks, &view, &AtomicBool::new(true)),
                    Err(Error::Cancelled)
                );
            }
        }
    }
}

#[test]
fn dimensions_accept_whole_width_digits_without_losing_the_fraction() {
    let mut doc = fixture();
    let mut form = doc.resize_draft();
    assert_eq!(form.input(Axis::Width, " ２4０ "), Ok([240, 153]));
    let old = form.scale();
    assert_eq!(old, ImageScale::new(240, 121).unwrap());
    assert!(form.matches_fields("２4０", "１５３"));
    assert_eq!(form.input(Axis::Height, "１５３"), Ok([240, 153]));
    assert_eq!(form.scale(), old);
    for invalid in [
        "0",
        "０",
        "-1",
        "−３",
        "1.2",
        "１．２",
        "1。2",
        "3e7",
        "١",
        " 2 4 ",
        "2,4",
        "2\r\n4",
        "2\t4",
        "\n１２",
        "１２\0",
        "1_000",
        "123px",
    ] {
        assert_eq!(form.input(Axis::Width, invalid), Err(Error::InvalidSize));
        assert!(!form.matches_fields(invalid, "153"));
        assert_eq!(form.scale(), old);
    }
    assert_eq!(form.input(Axis::Width, "4294967296"), Err(Error::TooLarge));
    assert_eq!(form.input(Axis::Width, "40000001"), Err(Error::TooLarge));
    assert_eq!(
        form.input(Axis::Width, &"0".repeat(65)),
        Err(Error::InvalidSize)
    );
    assert_eq!(form.scale(), old);
    assert_eq!(form.input(Axis::Width, "１"), Ok([1, 1]));
    form.reset();
    assert!(form.matches_fields("121", "77"));
    assert!(!form.apply(&mut doc).unwrap());
    assert!(!doc.session().can_undo());
}

#[test]
fn history_and_pins_charge_shared_mask_buffers_once_even_with_distinct_wrappers() {
    use lexift_capture::Mask;
    let doc = fixture();
    let bounds = doc.frozen().bounds();
    let mut buffers = Vec::with_capacity(100);
    buffers.push(bounds);
    let bytes = buffers.capacity() * size_of::<Rect>();
    let buffers = Arc::new(buffers);
    let make = |parts| {
        let mut session = doc.session().clone();
        session.image_mask = Some(Arc::new(Mask::from(parts)));
        Snapshot::from_session(doc.frozen().clone(), session, Origin::Screenshot).unwrap()
    };
    let a = make(buffers.clone());
    let b = make(buffers.clone());
    let mut copy = Vec::with_capacity(100);
    copy.extend_from_slice(&buffers);
    let c = make(Arc::new(copy));
    assert_eq!(b.resident_bytes(), c.resident_bytes());
    let shared = Snapshot::unique_bytes([&a, &b]);
    let separate = Snapshot::unique_bytes([&a, &c]);
    assert_eq!(shared + bytes, separate);
    assert_eq!(Snapshot::unique_bytes([&b, &a, &a]), shared);
}

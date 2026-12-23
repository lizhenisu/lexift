use super::*;
use lexift_annotation::{Extra, Object, Session};
use lexift_capture::{Bounds, Frame, Frozen, Mask, Point, Rect};
static LIVE: AtomicBool = AtomicBool::new(false);
fn source(bounds: Rect, rgba: [u8; 4], dpi: u32) -> Frame {
    Frame::new(
        bounds,
        dpi,
        Arc::new(rgba.repeat(bounds.pixel_bytes().unwrap() / 4)),
    )
    .unwrap()
}

fn asset() -> Prepared {
    let img = Image::new(Rect::new(-1, -2, 1, 1), [10, 50, 244, 128].repeat(6)).unwrap();
    let document = Document::from_image(img.clone(), Source::File)
        .unwrap()
        .snapshot();
    Prepared::new(Kind::Imported, document, Arc::new(img), false, &LIVE).unwrap()
}

#[test]
fn a_delayed_clear_cannot_erase_new_successes_or_invalidate_newer_jobs() {
    let mut h = History::new();
    assert!(h.snapshot().confirm_clear().is_none());
    let source = h.origin().unwrap();
    let original = h.begin(source).unwrap();
    assert_eq!(h.complete(original, asset()), Admission::Accepted);
    let first = h.snapshot().confirm_clear().unwrap();
    let mut unrelated = History::new();
    let origin = unrelated.origin().unwrap();
    let other = unrelated.begin(origin).unwrap();
    assert_eq!(unrelated.complete(other, asset()), Admission::Accepted);
    assert!(!unrelated.clear_confirmed(first));
    assert!(unrelated.get(other).is_some());
    let updated = h.begin(source).unwrap();
    assert_eq!(h.complete(updated, asset()), Admission::Accepted);
    assert!(!h.clear_confirmed(first));
    assert!(h.get(updated).is_some());
    let old_job = h.begin(source).unwrap();
    let latest = h.snapshot().confirm_clear().unwrap();
    let new_job = h.begin(source).unwrap();
    assert!(h.clear_confirmed(latest));
    assert!(!h.clear_confirmed(latest));
    assert!(h.entries().is_empty());
    assert_eq!(h.retained_bytes(), 0);
    assert_eq!(h.complete(old_job, asset()), Admission::Stale);
    assert_eq!(h.complete(new_job, asset()), Admission::Accepted);
    assert!(h.get(new_job).is_some());
}

#[test]
fn pending_output_versions_are_bounded_and_deletion_rejects_late_results() {
    let mut h = History::new();
    let id = h.origin().unwrap();
    let a = h.begin(id).unwrap();
    let b = h.begin(id).unwrap();
    assert_eq!(h.complete(b, asset()), Admission::Accepted);
    assert_eq!(h.complete(a, asset()), Admission::Stale);
    assert!(!h.delete(a));
    let original = h.retained_bytes();
    let c = h.begin(id).unwrap();
    assert_eq!(h.admit(c, asset(), original - 1), Admission::TooLarge);
    assert_eq!(h.entries()[0].ticket(), b);
    let next = h.begin(id).unwrap();
    assert!(h.delete(b));
    assert_eq!(h.complete(next, asset()), Admission::Stale);
    let old = h.begin(id).unwrap();
    h.clear();
    assert_eq!(h.complete(old, asset()), Admission::Stale);
    for _ in 0..MAX_PENDING {
        assert!(h.begin(id).is_some())
    }
    assert!(h.begin(id).is_none());
    assert!(History::new().begin(id).is_none());
}

#[test]
fn direct_output_and_editable_copy_survive_eviction_but_history_releases_its_ownership() {
    let mut h = History::new();
    let first = h.origin().unwrap();
    let ticket = h.begin(first).unwrap();
    let image = asset();
    let weak = Arc::downgrade(image.output());
    h.complete(ticket, image.clone());
    let cost = h.retained_bytes();
    assert!(
        cost >= image.document().resident_bytes()
            + image.output().pixels.len()
            + image.preview.charge()
    );
    let duplicate = h.origin().unwrap();
    let version = h.begin(duplicate).unwrap();
    h.complete(version, image.clone());
    assert_eq!(h.retained_bytes(), cost);
    let waiting = h.begin(first).unwrap();
    let independent = image.reopen().unwrap();
    let view = h.snapshot();
    for _ in 0..MAX_ENTRIES {
        let id = h.origin().unwrap();
        let ticket = h.begin(id).unwrap();
        assert_eq!(h.complete(ticket, asset()), Admission::Accepted);
    }
    assert_eq!(h.entries().len(), MAX_ENTRIES);
    assert_eq!(h.complete(waiting, image.clone()), Admission::Stale);
    assert!(view.get(ticket).is_some());
    drop(image);
    assert!(weak.upgrade().is_none());
    assert_eq!(independent.size(), [2, 3]);
}

#[test]
fn actual_byte_quota_rejects_a_large_allocation_without_losing_the_last_good_image() {
    assert_eq!(MAX_ENTRIES, 20);
    assert_eq!(MAX_BYTES, 512 * 1024 * 1024);
    let mut history = History::new();
    let origin = history.origin().unwrap();
    let original = history.begin(origin).unwrap();
    let normal = asset();
    let old = Arc::downgrade(normal.output());
    assert_eq!(
        history.complete(original, normal.clone()),
        Admission::Accepted
    );
    let bytes = history.retained_bytes();
    let revision = history.snapshot().revision();

    // A real retained allocation, without decoding a huge file or writing
    // the unused pages. The ledger must charge capacity, not just length.
    let mut allocation = Vec::new();
    allocation.try_reserve_exact(MAX_BYTES).unwrap();
    allocation.extend_from_slice(&normal.output().pixels);
    let inflated = Arc::new(Image::new(normal.output().bounds, allocation).unwrap());
    let weak = Arc::downgrade(&inflated);
    let inflated = Prepared::new(
        Kind::Imported,
        normal.document().clone(),
        inflated,
        false,
        &LIVE,
    )
    .unwrap();
    let pending = history.begin(origin).unwrap();
    let replacement = history.begin(origin).unwrap();
    let other = history.origin().unwrap();
    let first = history.begin(other).unwrap();
    assert_eq!(
        history.complete(first, inflated.clone()),
        Admission::TooLarge
    );
    #[cfg(feature = "native-tests")]
    {
        let too_high = history.begin(other).unwrap();
        assert_eq!(
            history.complete_with_test_limit(too_high, inflated.clone(), usize::MAX),
            Admission::TooLarge
        );
    }
    assert_eq!(history.complete(replacement, inflated), Admission::TooLarge);
    assert!(weak.upgrade().is_none());
    assert_eq!(history.retained_bytes(), bytes);
    assert_eq!(history.snapshot().revision(), revision);
    assert_eq!(history.entries().len(), 1);
    let retained = history.get(original).unwrap().asset();
    assert!(Arc::ptr_eq(retained.output(), &old.upgrade().unwrap()));
    assert_eq!(history.complete(pending, normal), Admission::Accepted);
    assert!(history.get(original).is_none());
    assert!(history.get(pending).is_some());
    history.clear();
    assert!(old.upgrade().is_none());
}

#[test]
fn growing_a_same_origin_asset_must_not_discard_the_previous_version_on_rejection() {
    let mut history = History::new();
    let origin = history.origin().unwrap();
    let current = history.begin(origin).unwrap();
    let bounds = Rect::new(0, 0, 400, 240);
    let source = Image::new(bounds, [31, 211, 129, 255].repeat(400 * 240)).unwrap();
    let document = Document::from_image(source.clone(), Source::File)
        .unwrap()
        .snapshot();
    let make = |image| {
        Prepared::new(
            Kind::Imported,
            document.clone(),
            Arc::new(image),
            false,
            &LIVE,
        )
        .unwrap()
    };
    let limit = 2 * 1024 * 1024;
    assert_eq!(
        history.admit(current, make(source), limit),
        Admission::Accepted
    );
    for (w, h, expected) in [
        (560, 336, Admission::TooLarge),
        (200, 120, Admission::Accepted),
    ] {
        let previous = history.retained_bytes();
        let output = Image::new(
            Rect::new(0, 0, w, h),
            [100, 73, 20, 255].repeat((w * h) as usize),
        )
        .unwrap();
        let ticket = history.begin(origin).unwrap();
        assert_eq!(history.admit(ticket, make(output), limit), expected);
        assert_eq!(history.entries().len(), 1);
        let entry = &history.entries()[0];
        assert_eq!(entry.asset().document().visible(), bounds);
        if expected == Admission::TooLarge {
            assert_eq!(entry.ticket(), current);
            assert_eq!(history.retained_bytes(), previous);
        } else {
            assert_eq!(entry.ticket(), ticket);
            assert!(history.retained_bytes() < previous);
        }
    }
}

#[test]
fn preview_does_not_discard_straight_rgb_from_original_or_bleed_through_alpha() {
    let image = Image::new(Rect::new(0, 0, 2, 1), vec![255, 2, 2, 0, 4, 8, 255, 255]).unwrap();
    let scaled = preview::prepare(&image, &LIVE).unwrap();
    assert!(scaled.has_transparency());
    assert_eq!(&scaled.large_bgra().as_raw()[4..], [255, 8, 4, 255]);
    assert_eq!(image.pixels[0], 255);
    let canceled = AtomicBool::new(true);
    assert!(matches!(
        preview::prepare(&image, &canceled),
        Err(Error::Cancelled)
    ));
}

#[test]
fn grid_tracks_the_displayed_alpha_after_resampling() {
    for (alpha, grid) in [(255, false), (254, true), (0, true)] {
        let input = Image::new(
            Rect::new(0, 0, 2, 1),
            vec![130, 62, 5, 255, 41, 7, 100, alpha],
        )
        .unwrap();
        assert_eq!(
            preview::prepare(&input, &LIVE).unwrap().has_transparency(),
            grid
        );
    }
    let mut pixels = [9, 3, 17, 255].repeat(1920);
    // The first pair rounds to fully opaque at 960 × 1.
    pixels[3] = 254;
    let input = Image::new(Rect::new(0, 0, 1920, 1), pixels).unwrap();
    assert!(!preview::prepare(&input, &LIVE).unwrap().has_transparency());
}

#[test]
fn decorated_history_and_pin_reopen_exactly_once_and_release_the_desktop() {
    use lexift_capture::decoration::{Decoration, Kind as Effect};
    let area = Rect::new(-42, -5, 18, 26);
    for effect in [None, Some(Effect::Border), Some(Effect::Shadow)] {
        let desktop = Frozen::new(vec![source(
            Rect::new(-200, -120, 180, 160),
            [48, 127, 214, 255],
            120,
        )])
        .unwrap();
        let weak = Arc::downgrade(&desktop.frames()[0].shared_rgba());
        let mut session = Session::new();
        session.image_source = Some(area);
        session.image_corner_radius = 8;
        session.screenshot_decoration = effect.map(|kind| Decoration {
            kind,
            strength: 9,
            rgb: [27, 39, 56],
        });
        let expected = session
            .screenshot_decoration
            .map_or(area, |e| e.bounds(area).unwrap());
        let pixels = Arc::new(lexift_annotation::render(&session, &desktop, area, &LIVE).unwrap());
        assert_eq!(pixels.bounds, expected);
        let unrounded = desktop.crop(area).unwrap();
        let snapshot =
            DocumentSnapshot::from_session(desktop, session, Source::Screenshot).unwrap();
        let asset =
            Prepared::new(Kind::Screenshot, snapshot, pixels.clone(), false, &LIVE).unwrap();
        assert!(weak.upgrade().is_none());
        for reopened in [
            asset.reopen().unwrap(),
            asset.document().reopen(Source::Screenshot).unwrap(),
        ] {
            assert_eq!(reopened.full(), expected);
            assert!(reopened.session().screenshot_decoration.is_none());
            assert_eq!(
                reopened.session().image_corner_radius,
                if effect.is_some() { 0 } else { 8 }
            );
            assert_eq!(reopened.snapshot().render(&LIVE).unwrap(), *pixels);
            let ocr = reopened.snapshot().ocr(&LIVE).unwrap();
            if effect.is_some() {
                assert_eq!(ocr, *pixels);
            } else {
                assert_ne!(ocr, *pixels);
                assert_eq!(ocr, unrounded);
            }
        }
    }
}

#[test]
fn masked_screen_retains_only_the_published_area_at_negative_origins() {
    let full = Rect::new(-80, -44, 20, 40);
    let area = Rect::new(-46, -12, -8, 4);
    let source = Frozen::new(vec![source(full, [11, 19, 201, 255], 120)]).unwrap();
    let weak = Arc::downgrade(&source.frames()[0].shared_rgba());
    let mut s = Session::new();
    s.image_source = Some(area);
    s.image_mask = Some(Arc::new(Mask::from(vec![
        Rect::new(-46, -12, -8, -9),
        Rect::new(-46, 1, -8, 4),
    ])));
    let original = DocumentSnapshot::from_session(source, s, Source::Screenshot).unwrap();
    let pixels = Arc::new(original.render(&LIVE).unwrap());
    let item = Prepared::new(Kind::Screenshot, original, pixels.clone(), false, &LIVE).unwrap();
    assert!(weak.upgrade().is_none());
    assert_eq!(item.document().frozen().bounds(), area);
    assert_eq!(item.document().frozen().frames()[0].dpi(), 120);
    assert_eq!(item.document().render(&LIVE).unwrap(), *pixels);
    assert_eq!(pixels.pixels[area.width() as usize * 6 * 4 + 3], 0);
    let restored = item.reopen().unwrap();
    assert_eq!(restored.full(), area);
    assert!(restored.session().image_mask.is_some());
    assert_eq!(restored.snapshot().ocr(&LIVE).unwrap(), *pixels);
}

#[test]
fn l_shaped_monitor_layout_retains_white_gaps_and_dpi() {
    let left = Rect::new(-50, 10, 0, 90);
    let right = Rect::new(0, -10, 75, 90);
    let area = Rect::new(-15, -6, 25, 3);
    let mosaic = Frozen::new(vec![
        source(left, [19, 41, 12, 255], 96),
        source(right, [13, 35, 73, 255], 120),
    ])
    .unwrap();
    let mut s = Session::new();
    s.image_source = Some(area);
    let original = DocumentSnapshot::from_session(mosaic, s, Source::Screenshot).unwrap();
    let before = original.render(&LIVE).unwrap();
    let clipped = compact::capture(&original, &LIVE).unwrap();
    assert_eq!(clipped.render(&LIVE).unwrap(), before);
    assert_eq!(&before.pixels[..4], [255; 4]);
    assert!(clipped.frozen().frames().iter().any(|f| f.dpi() == 120));
}

fn detached_magnifier(sample: Rect, output: Rect) -> Object {
    let bounds = |r: Rect| {
        Bounds::from_corners(
            (r.left as f32, r.top as f32),
            (r.right as f32, r.bottom as f32),
        )
    };
    Object {
        image_basis: Default::default(),
        erased: Vec::new(),
        id: Default::default(),
        kind: lexift_annotation::Kind::Magnifier,
        bounds: bounds(sample),
        points: Vec::new(),
        style: Default::default(),
        extra: Extra::Magnifier {
            output: bounds(output),
            zoom: 2.,
            ellipse: false,
            antialias: false,
            erase_annotations: false,
            shadow: false,
            connector: lexift_annotation::MagnifierConnector::None,
        },
    }
}

#[test]
fn detached_magnifier_sample_survives_without_retaining_its_surroundings() {
    let full = Rect::new(-64, -40, 96, 120);
    let sample = Rect::new(-20, -10, -12, -2);
    let area = Rect::new(0, 0, 40, 35);
    let frames = Frozen::new(vec![
        source(full, [0, 23, 44, 255], 96),
        source(sample, [245, 166, 14, 255], 96),
    ])
    .unwrap();
    let mut s = Session::new();
    s.image_source = Some(area);
    s.objects
        .push(detached_magnifier(sample, Rect::new(4, 4, 20, 20)));
    let original = DocumentSnapshot::from_session(frames, s, Source::Screenshot).unwrap();
    let before = original.render(&LIVE).unwrap();
    let clipped = compact::capture(&original, &LIVE).unwrap();
    assert_eq!(clipped.render(&LIVE).unwrap(), before);
    assert_eq!(
        clipped.frozen().pixel(Point { x: -18, y: -8 }),
        Some([245, 166, 14, 255])
    );
    assert_eq!(clipped.frozen().pixel(Point { x: -52, y: -24 }), None);
    assert_eq!(
        clipped.session().objects[0].id,
        original.session().objects[0].id
    );
    assert_eq!(clipped.session().history_bytes(), 0);
}

#[test]
fn packing_detached_samples_never_retains_the_desktop_between_them() {
    // A 120 DPI screen provides disjoint samples for a 96 DPI selection.
    // All source pixels, including the private space between samples, are
    // opaque and position-dependent. Nothing comes from the live desktop.
    fn color(x: i32, y: i32) -> [u8; 4] {
        [(x + 144) as u8, (y + 144) as u8, 91, 255]
    }
    let monitor = Rect::new(-144, -144, 0, 0);
    let visible = Rect::new(8, -92, 172, 72);
    let base = [15, 51, 127, 255];
    // The published rectangle is one additional piece. The 63rd piece
    // switches to per-monitor packing, leaving room for two gap corners.
    for (count, expected_frames) in [(61, 62), (62, 2)] {
        let pixels = (-144..0)
            .flat_map(|y| (-144..0).flat_map(move |x| color(x, y)))
            .collect();
        let frames = Frozen::new(vec![
            Frame::new(monitor, 120, Arc::new(pixels)).unwrap(),
            source(Rect::new(0, -100, 180, 80), base, 96),
        ])
        .unwrap();
        let desktops = frames
            .frames()
            .iter()
            .map(|f| Arc::downgrade(&f.shared_rgba()))
            .collect::<Vec<_>>();
        let mut session = Session::new();
        session.image_source = Some(visible);
        let mut samples = Vec::new();
        for i in 0..count {
            let (column, row) = (i % 8, i / 8);
            let (x, y) = (-136 + column * 16, -136 + row * 16);
            let sample = Rect::new(x, y, x + 8, y + 8);
            samples.push(sample);
            let (x, y) = (12 + column * 20, -88 + row * 20);
            session
                .objects
                .push(detached_magnifier(sample, Rect::new(x, y, x + 16, y + 16)));
        }
        let original = DocumentSnapshot::from_session(frames, session, Source::Screenshot).unwrap();
        let output = Arc::new(original.render(&LIVE).unwrap());
        let item = Prepared::new(Kind::Screenshot, original, output.clone(), false, &LIVE).unwrap();
        assert!(desktops.iter().all(|frame| frame.upgrade().is_none()));
        let restored = item.reopen().unwrap().snapshot();
        assert_eq!(restored.visible(), visible);
        assert_eq!(restored.session().objects.len(), samples.len());
        assert_eq!(restored.frozen().frames().len(), expected_frames);
        assert!(restored.render(&LIVE).unwrap() == *output);

        // Inspect every stored channel. An alpha-only mask or a visually
        // correct export with an uncropped source must fail this check.
        let mut kept = 0;
        let mut gaps = 0;
        for frame in restored.frozen().frames() {
            let r = frame.bounds();
            if r == visible {
                assert_eq!(frame.dpi(), 96);
                let (pixels, trailing) = frame.rgba().as_chunks::<4>();
                assert!(trailing.is_empty());
                assert!(pixels.iter().all(|&rgba| rgba == base));
                continue;
            }
            assert!(monitor.contains_rect(r));
            assert_eq!(frame.dpi(), 120);
            for y in r.top..r.bottom {
                for x in r.left..r.right {
                    let point = Point { x, y };
                    let expected = if samples.iter().any(|sample| sample.contains(point)) {
                        kept += 1;
                        color(x, y)
                    } else {
                        gaps += 1;
                        [0; 4]
                    };
                    assert!(
                        frame.pixel(point) == Some(expected),
                        "sample {count} at {x},{y}"
                    );
                }
            }
        }
        assert_eq!(kept, count * 64);
        assert_eq!(gaps, if count == 61 { 0 } else { 120 * 120 - kept });
    }
}

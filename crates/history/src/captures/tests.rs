use super::*;
use lexift_capture::{Frame, Point, WindowToken};
const A: Rect = Rect::new(-8, 0, 0, 8);
const B: Rect = Rect::new(0, 0, 10, 8);
fn frozen(order: &[Rect], dpi: u32, color: u8) -> Frozen {
    Frozen::new(
        order
            .iter()
            .map(|r| Frame::new(*r, dpi, Arc::new(vec![color; r.pixel_bytes().unwrap()])).unwrap())
            .collect(),
    )
    .unwrap()
}
fn candidate() -> WindowCandidate {
    WindowCandidate {
        window: WindowToken(24),
        process_id: 9,
        bounds: A,
        order: 0,
    }
}
#[test]
fn geometry_uses_the_live_layout_while_frames_retain_prior_pixels_and_occlusion() {
    let mut history = History::default();
    let first = history.record(
        Capture::new(frozen(&[A, B], 96, 1), Region::rectangle(A)).with_windows(vec![candidate()]),
    );
    history.record(Capture::new(frozen(&[B], 120, 2), Region::rectangle(B)));
    let last = history.record(Capture::new(frozen(&[B, A], 120, 3), Region::rectangle(B)));
    assert_eq!(
        history.region(None, false, &[A, B]).unwrap().0,
        last.region.unwrap()
    );
    assert_eq!(
        history.region(last.region, false, &[B, A]).unwrap().0,
        first.region.unwrap()
    );
    assert_eq!(
        history.region(first.region, true, &[A, B]).unwrap().0,
        last.region.unwrap()
    );
    assert!(history.region(first.region, false, &[A, B]).is_none());
    assert!(history.region(last.region, true, &[A, B]).is_none());
    let Step::Frame(id, frame) = history.frame(last.frame, false, &[A, B]) else {
        panic!()
    };
    assert_eq!(Some(id), first.frame);
    assert_eq!(frame.source().pixel(Point { x: -2, y: 4 }), Some([1; 4]));
    assert_eq!(frame.windows(), [candidate()]);
    assert!(matches!(
        history.frame(first.frame, false, &[A, B]),
        Step::Boundary
    ));
    assert!(matches!(
        history.frame(last.frame, true, &[B, A]),
        Step::Live
    ));
    assert!(matches!(
        history.frame(last.frame, true, &[B]),
        Step::Boundary
    ));
    history.clear();
    history.record(Capture::new(frozen(&[A, B], 96, 4), Region::rectangle(A)));
    assert!(matches!(
        history.frame(first.frame, true, &[A, B]),
        Step::Boundary
    ));
}
#[test]
fn all_mask_modes_keep_holes_and_deduplicate_only_consecutive_geometry() {
    let mut history = History::default();
    let mask = Arc::new(Mask::from(vec![
        Rect::new(-8, 0, 0, 1),
        Rect::new(-8, 7, 0, 8),
        Rect::new(-8, 1, -7, 7),
        Rect::new(-1, 1, 0, 7),
    ]));
    for mode in [Mode::Polygon, Mode::Freehand, Mode::Windows] {
        let region = Region {
            bounds: A,
            mask: Some(mask.clone()),
            mode,
        };
        let capture = Capture::new(frozen(&[A], 96, 9), region.clone());
        let first = history.record(capture.clone());
        let second = history.record(capture);
        assert_eq!(first.region, second.region);
        assert_ne!(first.frame, second.frame);
        assert!(history.region(None, false, &[A]).unwrap().1 == &region);
    }
    assert_eq!(history.region_count(), 3);
    assert_eq!(history.frame_count(), 6);
    assert_eq!(
        history.region_bytes(),
        mask.owned_bytes() + 3 * size_of::<Rect>()
    );
}
#[test]
fn admission_keeps_independent_budgets_and_shared_pixels_release_on_eviction() {
    let mut history = History::new();
    let frozen = frozen(&[A], 96, 3);
    let weak = Arc::downgrade(&frozen.frames()[0].shared_rgba());
    let sample = Capture::new(frozen.clone(), Region::rectangle(A)).with_raw(frozen);
    let full = history.record(sample.clone());
    let first = history.frame_bytes();
    assert_eq!(first, A.pixel_bytes().unwrap() + size_of::<Rect>());
    history.record(sample.clone());
    assert_eq!(history.frame_bytes(), first + size_of::<Rect>());
    let mut changed = sample.clone();
    changed.region.bounds = Rect::new(-7, 0, 0, 8);
    let only_region = history.admit(changed, MAX_REGION_BYTES, first - 1);
    assert!(only_region.region.is_some() && only_region.frame.is_none());
    let only_frame = history.admit(sample.clone(), 1, MAX_FRAME_BYTES);
    assert!(only_frame.frame.is_some() && only_frame.region.is_none());
    for _ in 0..MAX_ITEMS {
        history.record(sample.clone());
    }
    assert_eq!(history.frame_count(), MAX_ITEMS);
    assert!(matches!(
        history.frame(full.frame, false, &[A]),
        Step::Boundary
    ));
    drop(sample);
    assert!(weak.upgrade().is_some());
    history.clear();
    assert!(weak.upgrade().is_none());
    assert_eq!(history.frame_bytes() + history.region_bytes(), 0);
}
#[test]
fn malformed_geometry_and_mismatched_raw_frames_are_never_replayed() {
    let mut h = History::default();
    let source = frozen(&[B], 96, 2);
    let mismatch = Region {
        bounds: B,
        mode: Mode::Polygon,
        mask: Some(Arc::new(Mask::from(vec![A]))),
    };
    for region in [Region::rectangle(A), mismatch] {
        assert_eq!(
            h.record(Capture::new(source.clone(), region)),
            Recorded::default()
        );
    }
    let partial =
        h.record(Capture::new(source, Region::rectangle(B)).with_raw(frozen(&[A], 96, 3)));
    assert!(partial.region.is_some() && partial.frame.is_none());
}

#[test]
fn shared_mask_buffers_do_not_evict_earlier_selections() {
    let source = frozen(&[A], 96, 7);
    let mut parts = Vec::with_capacity(512);
    parts.extend([Rect::new(-8, 0, -5, 8), Rect::new(-3, 0, 0, 8)]);
    let parts = Arc::new(parts);
    let bytes = parts.capacity() * size_of::<Rect>();
    let region_budget = bytes + 2 * size_of::<Rect>();
    let frame_budget = region_budget + A.pixel_bytes().unwrap();
    let mut history = History::new();
    let mut first = None;
    for mode in [Mode::Windows, Mode::Polygon] {
        let region = Region {
            mode,
            bounds: A,
            mask: Some(Arc::new(Mask::from(parts.clone()))),
        };
        let recorded = history.admit(
            Capture::new(source.clone(), region),
            region_budget,
            frame_budget,
        );
        assert!(recorded.frame.is_some() && recorded.region.is_some());
        first.get_or_insert(recorded);
    }
    assert_eq!(history.region_count(), 2);
    assert_eq!(history.frame_count(), 2);
    assert_eq!(history.region_bytes(), region_budget);
    assert_eq!(history.frame_bytes(), frame_budget);

    // Another allocation with equal values still consumes the whole budget.
    let mut separate = Vec::with_capacity(512);
    separate.extend_from_slice(&parts);
    let other = Region {
        mode: Mode::Freehand,
        bounds: A,
        mask: Some(Arc::new(Mask::from(separate))),
    };
    history.admit(Capture::new(source, other), region_budget, frame_budget);
    assert_eq!(history.region_count(), 1);
    assert_eq!(history.frame_count(), 1);
    let old = first.unwrap();
    assert!(history.region(old.region, true, &[A]).is_none());
    assert!(matches!(
        history.frame(old.frame, true, &[A]),
        Step::Boundary
    ));
    assert_eq!(Arc::strong_count(&parts), 1);
}

#[test]
fn real_region_and_frame_budgets_count_spare_capacity_and_retire_independently() {
    assert_eq!(MAX_REGION_BYTES, 32 << 20);
    assert_eq!(MAX_FRAME_BYTES, 512 << 20);
    assert_eq!(MAX_ITEMS, 100);
    let mut history = History::new();
    let accepted = history.record(Capture::new(frozen(&[A], 96, 7), Region::rectangle(A)));
    let mut parts = Vec::new();
    parts
        .try_reserve_exact(MAX_REGION_BYTES / size_of::<Rect>())
        .unwrap();
    parts.push(A);
    let region = Region {
        mode: Mode::Polygon,
        bounds: A,
        mask: Some(Arc::new(Mask::from(parts))),
    };
    let large = history.record(Capture::new(frozen(&[A], 96, 9), region));
    assert!(large.region.is_none() && large.frame.is_some());
    assert_eq!(history.region_count(), 1);
    assert_eq!(
        history.region(None, false, &[A]).map(|p| p.0),
        accepted.region
    );
    assert_eq!(history.frame_count(), 2);
    let before = history.frame_bytes();
    let mut pixels = Vec::new();
    // Reserve real backing storage, touching only the tiny declared image.
    pixels.try_reserve_exact(MAX_FRAME_BYTES).unwrap();
    pixels.resize(A.pixel_bytes().unwrap(), 4);
    let owner = Arc::new(pixels);
    let weak = Arc::downgrade(&owner);
    let frame = Frame::new(A, 96, owner).unwrap();
    let bounds = Rect::new(-7, 0, 0, 8);
    let over = history.record(Capture::new(
        Frozen::new(vec![frame]).unwrap(),
        Region::rectangle(bounds),
    ));
    assert!(over.region.is_some() && over.frame.is_none());
    assert!(weak.upgrade().is_none());
    assert_eq!(history.frame_bytes(), before);
    assert_eq!(history.frame_count(), 2);
    assert_eq!(history.region(None, false, &[A]).unwrap().1.bounds, bounds);
    assert!(matches!(history.frame(None,false,&[A]),Step::Frame(id,_) if Some(id)==large.frame));
    history.clear();
    assert_eq!(history.region_bytes() + history.frame_bytes(), 0);
}

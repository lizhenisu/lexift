use lexift_capture::{
    Frame, Frozen, Image, Layer, Mode, Point, Rect, RegionDragKeys, RegionNudge, Selection,
    WindowCandidate, WindowToken, combine,
};
use std::sync::{Arc, atomic::Ordering};

fn frame(b: Rect, dpi: u32, base: u8) -> Frame {
    let mut rgba = Vec::new();
    for y in b.top..b.bottom {
        for x in b.left..b.right {
            rgba.extend_from_slice(&[x as u8, y as u8, base, 255]);
        }
    }
    Frame::new(b, dpi, Arc::new(rgba)).unwrap()
}
fn pair(color: u8) -> Frozen {
    Frozen::new(vec![
        frame(Rect::new(-160, -40, 0, 120), 96, color),
        frame(Rect::new(0, 0, 160, 120), 120, color),
    ])
    .unwrap()
}
fn p(x: i32, y: i32) -> Point {
    Point { x, y }
}
fn read(img: &Image, x: i32, y: i32) -> [u8; 4] {
    let index =
        ((y - img.bounds.top) as usize * img.width() as usize + (x - img.bounds.left) as usize) * 4;
    img.pixels[index..index + 4].try_into().unwrap()
}
fn layer(i: u32, b: Rect, selectable: bool) -> Layer {
    Layer {
        candidate: WindowCandidate {
            window: WindowToken(i as isize + 10),
            process_id: 17,
            order: i,
            bounds: b,
        },
        coverage: vec![b],
        selectable,
    }
}
fn click(s: &mut Selection, pos: Point) -> bool {
    assert!(s.begin(pos, None, 1.));
    s.finish(pos).unwrap()
}
fn ring(s: &mut Selection, b: Rect) {
    let points = [
        p(b.left, b.top),
        p(b.right, b.top),
        p(b.right, b.bottom),
        p(b.left, b.bottom),
    ];
    match s.mode() {
        Mode::Freehand => {
            assert!(s.begin(points[0], None, 1.));
            for &point in &points[1..] {
                s.update(point, RegionDragKeys::default());
            }
            assert!(s.finish(points[0]).unwrap());
        }
        Mode::Polygon => {
            for point in points {
                assert!(!click(s, point));
            }
            assert!(s.close_polygon().unwrap());
        }
        _ => panic!("contour mode required"),
    }
}
#[test]
fn shared_frames_retain_native_pixels_across_the_seam_and_clip_missing_samples() {
    let frozen = pair(31);
    let weak = Arc::downgrade(&frozen.frames()[0].shared_rgba());
    assert_eq!(frozen.monitors()[1].1, 1.25);
    let sample = frozen.sample(p(-1, -1)).unwrap();
    assert_eq!(sample.color.hex(), "#FFFF1F");
    assert_eq!(sample.grid[4 * 15 + 8], None);
    assert_eq!(sample.grid[5 * 15 + 8].unwrap().hex(), "#00001F");
    let crop = frozen.crop(Rect::new(-2, -2, 3, 2)).unwrap();
    assert_eq!(read(&crop, -2, -2), [254, 254, 31, 255]);
    assert_eq!(read(&crop, 2, -1), [255; 4]);
    assert_eq!(read(&crop, 2, 0), [2, 0, 31, 255]);
    assert!(frozen.crop(Rect::new(1, -2, 3, -1)).is_err());
    drop(frozen);
    assert!(weak.upgrade().is_none());
}
#[test]
fn invalid_and_oversized_sources_are_rejected_before_allocation() {
    assert!(Frozen::new(vec![]).is_err());
    for bounds in [
        Rect::default(),
        Rect::new(0, 0, 40000001, 1),
        Rect::new(i32::MIN, 1, i32::MAX, 3),
    ] {
        assert!(bounds.pixel_bytes().is_err());
    }
    assert!(Frame::new(Rect::new(0, 0, 2, 2), 96, Arc::new(vec![0; 12])).is_err());
    assert!(Frame::new(Rect::new(0, 0, 1, 1), 0, Arc::new(vec![0; 4])).is_err());
    assert!(Image::new(Rect::new(0, 0, 1, 1), vec![0; 7]).is_err());
}
#[test]
fn frozen_candidate_keyboard_and_refresh_are_distinct_transactions() {
    let mut s = Selection::new(&pair(20));
    assert!(!s.set_mode(Mode::Windows));
    let candidate = Rect::new(-45, 4, 84, 63);
    assert!(s.begin(p(0, 12), Some(candidate), 1.25));
    assert!(s.finish(p(2, 12)).unwrap());
    assert_eq!(s.confirmed(), Some(candidate));
    assert!(!s.set_mode(Mode::Polygon));
    for _ in 0..5 {
        assert!(s.nudge(RegionNudge::Move { dx: 1, dy: 0 }));
    }
    assert!(s.cancel_keyboard());
    assert_eq!(s.confirmed(), Some(candidate));
    assert!(!s.refresh(
        &Frozen::new(vec![frame(Rect::new(-160, -40, 160, 120), 96, 60)]).unwrap(),
        vec![]
    ));
    assert!(s.refresh(&pair(60), vec![]));
    let job = s.begin_output().unwrap();
    assert!(!s.refresh(&pair(75), vec![]));
    assert_eq!(read(&job.image().unwrap(), 0, 12), [0, 12, 60, 255]);
    assert!(s.complete(&job, true));
    assert_eq!(s.confirmed(), None);
}
#[test]
fn retries_are_bound_to_the_exact_operation_and_owner_across_modes() {
    for mode in Mode::ALL {
        let mut s = Selection::new(&pair(20));
        let bounds = Rect::new(-80, 4, 80, 105);
        s.set_layers(vec![layer(1, bounds, true)]);
        s.set_mode(mode);
        match mode {
            Mode::Rectangle => assert!(s.select(bounds)),
            Mode::Windows => assert!(click(&mut s, p(8, 16))),
            _ => ring(&mut s, bounds),
        }
        let before = s.confirmed().unwrap();
        let first = s.begin_output().unwrap();
        assert!(s.begin_output().is_none());
        assert!(!s.begin(p(4, 4), None, 1.));
        assert!(s.cancel_output());
        assert!(first.image().is_err());
        let second = s.begin_output().unwrap();
        assert!(!s.complete(&first, true));
        assert!(s.complete(&second, false));
        assert_eq!(s.confirmed(), Some(before));
        let third = s.begin_output().unwrap();
        assert!(!s.complete(&second, true));
        assert!(!Selection::new(&pair(30)).accepts(&third));
        assert!(s.accepts(&third));
        drop(s);
        assert!(third.cancelled().load(Ordering::Acquire));
    }
}
#[test]
fn occlusion_holes_block_middle_click_but_allow_dragging_the_shape() {
    let mut s = Selection::new(&pair(43));
    let top = Rect::new(-20, 20, 20, 80);
    let base = Rect::new(-60, 5, 60, 110);
    assert!(s.set_layers(vec![layer(0, top, false), layer(1, base, true)]));
    assert!(s.set_mode(Mode::Windows));
    assert!(!click(&mut s, p(4, 34)));
    assert!(click(&mut s, p(40, 35)));
    assert!(!s.filled(p(4, 34)));
    let job = s.begin_output().unwrap();
    let before = job.image().unwrap();
    assert_eq!(read(&before, 0, 32), [0; 4]);
    assert_eq!(read(&before, -30, 32), [226, 32, 43, 255]);
    assert!(s.complete(&job, false));
    assert!(s.begin(p(0, 35), None, 1.));
    assert!(s.finish(p(35, 35)).unwrap());
    let after = s.begin_output().unwrap().image().unwrap();
    assert_eq!(read(&after, 35, 32), [0; 4]);
    assert_eq!(read(&after, 0, 32), [0, 32, 43, 255]);
}
#[test]
fn contour_replacement_distinguishes_focus_loss_invalid_input_and_explicit_cancel() {
    for mode in [Mode::Freehand, Mode::Polygon] {
        let mut s = Selection::new(&pair(20));
        s.set_mode(mode);
        ring(&mut s, Rect::new(-65, 10, 65, 101));
        let base = s.mask().unwrap();
        assert!(s.adjust(combine::Mode::Remove));
        assert!(s.begin(p(-21, 30), None, 1.));
        assert!(s.cancel());
        assert_eq!(s.mask().as_deref(), Some(&*base));
        if mode == Mode::Polygon {
            assert!(!s.begin(p(144, 43), None, 1.));
            assert_eq!(s.mask().as_deref(), Some(&*base));
        } else {
            assert!(s.begin(p(144, 43), None, 1.));
            assert!(s.finish(p(145, 43)).is_err());
            assert_eq!(s.mask().as_deref(), Some(&*base));
            assert!(click(&mut s, p(144, 43)));
            assert_eq!(s.mask().unwrap().len(), 2);
            assert!(s.adjust(combine::Mode::Remove));
            assert!(s.begin(p(-21, 30), None, 1.));
            assert!(s.cancel_held_adjustment());
            assert_eq!(s.confirmed(), None);
            assert_eq!(s.mode(), Mode::Freehand);
        }
    }
}

#[test]
fn freehand_hole_survives_a_disjoint_union_drag_and_keyboard_move() {
    let bounds = Rect::new(0, 0, 800, 600);
    let source = Frozen::new(vec![frame(bounds, 120, 41)]).unwrap();
    let mut selection = Selection::new(&source);
    selection.set_mode(Mode::Freehand);
    let trace = |selection: &mut Selection, x: i32, y: i32, w: i32, h: i32| {
        let first = p(x, y);
        assert!(selection.begin(first, None, 1.25));
        let mut start = first;
        for end in [p(x + w, y), p(x + w, y + h), p(x, y + h), first] {
            for step in 1..=10 {
                let px = start.x + ((end.x - start.x) as f64 * step as f64 / 10.).round() as i32;
                let py = start.y + ((end.y - start.y) as f64 * step as f64 / 10.).round() as i32;
                selection.update(p(px, py), Default::default());
            }
            start = end
        }
        assert!(selection.finish(first).unwrap());
    };
    trace(&mut selection, 240, 236, 290, 205);
    let hole = p(340, 326);
    assert!(selection.filled(hole));
    assert!(selection.adjust(combine::Mode::Remove));
    trace(&mut selection, 300, 280, 90, 98);
    assert!(!selection.filled(hole), "subtraction");
    assert!(selection.adjust(combine::Mode::Add));
    trace(&mut selection, 572, 271, 82, 104);
    assert!(!selection.filled(hole), "re-adding a separate island");
    assert!(selection.begin(p(282, 330), None, 1.25));
    assert!(selection.finish(p(303, 349)).unwrap());
    assert!(selection.nudge(RegionNudge::Move { dx: 1, dy: 0 }));
    selection.finish_keyboard();
    let output = selection.begin_output().unwrap().image().unwrap();
    assert_eq!(read(&output, 362, 345)[3], 0);
    assert_eq!(read(&output, 337, 268)[3], 255);
    assert_eq!(read(&output, 637, 332)[3], 255);
}

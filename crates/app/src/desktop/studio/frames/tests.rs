//! Synthetic desktop frames only. This never enters the refresh path or
//! changes the active Windows display arrangement.
use super::{Plan, PreparedFrame};
use lexift_capture::{Mask, Mode, Point, Rect, WindowCandidate, WindowToken};
use lexift_desktop_capture::Scene;
use lexift_history::captures::{Capture, History, Region, Step};
use lexift_platform::{Rect as PhysicalRect, freeze};
use std::sync::{Arc, atomic::AtomicBool};

const LEFT: Rect = Rect::new(-8, -4, 0, 5);
const RIGHT: Rect = Rect::new(0, 0, 9, 9);
const INK: [u8; 4] = [30, 110, 193, 255];
const GOLD: [u8; 4] = [245, 154, 58, 255];
const CURRENT_LEFT: [u8; 4] = [9, 110, 91, 255];
const CURRENT_RIGHT: [u8; 4] = [6, 67, 101, 255];

fn desktop<const N: usize>(layout: [(Rect, u32, [u8; 4]); N]) -> Arc<Scene> {
    let frames = layout
        .into_iter()
        .map(|(r, dpi, pixel)| {
            let bounds = PhysicalRect::new(r.left, r.top, r.width() as i32, r.height() as i32);
            freeze::Frame::with_dpi(bounds, dpi, pixel.repeat((r.width() * r.height()) as usize))
                .unwrap()
        })
        .collect();
    Arc::new(Scene::from_desktop(
        freeze::Desktop::from_frames(frames).unwrap(),
    ))
}

fn past() -> History {
    let source = desktop([(LEFT, 96, INK), (RIGHT, 120, GOLD)])
        .frozen()
        .unwrap();
    let region = Region {
        bounds: source.bounds(),
        mask: Some(Arc::new(Mask::from(vec![LEFT, RIGHT]))),
        mode: Mode::Windows,
    };
    let target = WindowCandidate {
        window: WindowToken(42),
        process_id: 77,
        bounds: LEFT,
        order: 0,
    };
    let mut history = History::new();
    let saved = history.record(Capture::new(source, region).with_windows(vec![target]));
    assert!(saved.frame.is_some() && saved.region.is_some());
    history
}

#[test]
fn replay_uses_old_pixels_by_bounds_and_current_dpi_and_surface_order() {
    let history = past();
    let live = desktop([(RIGHT, 96, CURRENT_RIGHT), (LEFT, 120, CURRENT_LEFT)]);
    let current = live.frozen().unwrap();
    let layout = current.layout();
    let (_, region) = history.region(None, false, &layout).unwrap();
    let Step::Frame(id, prior) = history.frame(None, false, &layout) else {
        panic!("the same physical screens should still match")
    };
    assert!(region == prior.region());
    assert!(!current.same_layout(prior.source()));
    let old = Arc::downgrade(&prior.source().frames()[0].shared_rgba());
    let run = |plan| PreparedFrame::run(plan, live.clone(), &AtomicBool::new(false), None).unwrap();
    let replay = run(Plan::Replay(Some((id, prior.clone()))));
    let prepared = &replay.prepared;
    assert!(prepared.desktop.is_none());
    assert!(Arc::ptr_eq(&prepared.scene, &live));
    assert!(prepared.frozen.same_layout(&current));
    assert_eq!(prepared.surfaces.len(), 2);
    for (i, expected) in current.frames().iter().enumerate() {
        assert_eq!(prepared.surfaces[i].bounds(), expected.bounds());
        assert_eq!(prepared.surfaces[i].scale(), expected.scale());
        let retained = prepared.frozen.frames()[i].shared_rgba();
        assert!(Arc::ptr_eq(
            &retained,
            &prior.source().frames()[1 - i].shared_rgba()
        ));
        assert!(!Arc::ptr_eq(&retained, &expected.shared_rgba()));
    }
    let a = Point { x: -7, y: 2 };
    let b = Point { x: 2, y: 2 };
    assert_eq!(prepared.frozen.pixel(a), Some(INK));
    assert_eq!(prepared.frozen.pixel(b), Some(GOLD));
    assert_eq!(prepared.frozen.pixel(Point { x: 1, y: -2 }), None);
    let Plan::Replay(Some((retained_id, saved))) = &replay.plan else {
        panic!("missing replay identity")
    };
    assert_eq!(id, *retained_id);
    assert_eq!(saved.windows(), prior.windows());
    assert_eq!(saved.windows()[0].bounds, LEFT);
    assert!(matches!(history.frame(Some(id), true, &layout), Step::Live));

    let restored = run(Plan::Replay(None));
    assert!(restored.prepared.desktop.is_none());
    assert_eq!(restored.prepared.frozen.pixel(a), Some(CURRENT_LEFT));
    assert_eq!(restored.prepared.frozen.pixel(b), Some(CURRENT_RIGHT));
    assert!(matches!(restored.plan, Plan::Replay(None)));
    drop(history);
    assert!(old.upgrade().is_some());
    drop(replay);
    assert!(old.upgrade().is_none());
}

#[test]
fn replay_rejects_moved_or_missing_displays_and_drops_cancelled_work() {
    let history = past();
    let Step::Frame(id, prior) = history.frame(None, false, &[LEFT, RIGHT]) else {
        panic!("expected a saved capture")
    };
    let moved = Rect::new(-9, -4, -1, 5);
    let shifted = desktop([(RIGHT, 96, GOLD), (moved, 120, INK)]);
    let missing = desktop([(RIGHT, 120, GOLD)]);
    for scene in [&shifted, &missing] {
        let bounds = scene.frozen().unwrap().layout();
        assert!(history.region(None, false, &bounds).is_none());
        assert!(matches!(
            history.frame(None, false, &bounds),
            Step::Boundary
        ));
    }
    let recall = || Plan::Replay(Some((id, prior.clone())));
    let ready = AtomicBool::new(false);
    assert!(PreparedFrame::run(recall(), shifted, &ready, None).is_none());

    let cancelled = AtomicBool::new(true);
    let valid = desktop([(RIGHT, 120, GOLD), (LEFT, 96, INK)]);
    for plan in [recall(), Plan::Replay(None)] {
        assert!(PreparedFrame::run(plan, valid.clone(), &cancelled, None).is_none());
    }
    assert!(PreparedFrame::run(recall(), valid, &ready, None).is_some());
    assert_eq!(history.frame_count(), 1);
    assert_eq!(history.region_count(), 1);
}

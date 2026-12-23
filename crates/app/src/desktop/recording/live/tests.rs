//! Controlled colors only. Tests never access a real cursor or window.
use super::{Paint, Plan, Worker};
use lexift_annotation::{Bounds, Extra, Kind, Object, Session, Style};
use lexift_capture::{Cursor, Rect, cursor::Pixels};
use lexift_recorder::{Error, FrameLayer, Identity, LayerOutput, LayerSample};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

const AREA: Rect = Rect::new(-80, -60, 80, 60);
const PIXELS: usize = 160 * 120;
const RED: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
static LIVE: AtomicBool = AtomicBool::new(false);

fn document(marked: bool) -> Arc<Session> {
    let mut document = Session::new();
    document.displays = vec![AREA];
    if marked {
        assert!(document.add(Object {
            bounds: Bounds::from_corners((-36., -36.), (36., 36.)),
            kind: Kind::Rectangle,
            style: Style {
                fill: true,
                color: [0, 255, 0],
                rounding: 0.,
                outline: false,
                ..Default::default()
            },
            id: Default::default(),
            image_basis: Default::default(),
            points: Vec::new(),
            extra: Extra::None,
            erased: Vec::new(),
        }));
    }
    Arc::new(document)
}

fn fixture() -> (Worker, async_channel::Receiver<Paint>, LayerSample) {
    let owner = Identity {
        session: 15,
        operation: 11,
        request: 7,
    };
    let plan = Arc::new(Mutex::new(Plan {
        revision: 0,
        document: Some(document(false)),
    }));
    let (paints, receive) = async_channel::bounded(1);
    let worker = Worker {
        owner,
        plan,
        desktop: None,
        area: AREA,
        scale: 1.,
        paints,
        cursor: Box::new(|_| None),
        preview_changed: false,
        previous: None,
        scene: None,
        last: None,
        last_grant: None,
    };
    let sample = LayerSample {
        owner,
        region: AREA,
        window_epoch: 5,
        source_100ns: 77,
        changed: true,
        finishing: false,
        preview_only: false,
    };
    (worker, receive, sample)
}

fn center(frame: &[u8]) -> &[u8] {
    let index = (60 * 160 + 80) * 4;
    &frame[index..index + 4]
}

#[test]
fn paused_edits_suppress_pointer_reads_but_still_replace_identical_final_pixels() {
    let (mut worker, receive, mut sample) = fixture();
    let src = RED.repeat(PIXELS);
    let mut out = vec![0; src.len()];
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Ok(LayerOutput::Source)
    );
    let observed = Arc::new(AtomicBool::new(false));
    let seen = observed.clone();
    worker.cursor = Box::new(move |_| {
        seen.store(true, Ordering::Release);
        None
    });
    *worker.plan.lock().unwrap() = Plan {
        revision: 1,
        document: Some(document(true)),
    };
    sample.changed = false;
    sample.preview_only = true;
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Ok(LayerOutput::Unchanged)
    );
    assert!(!observed.load(Ordering::Acquire));
    assert_eq!(receive.len(), 1);
    assert_eq!(receive.try_recv().unwrap().revision, 1);
    sample.preview_only = false;
    sample.finishing = true;
    sample.source_100ns += 1;
    sample.owner.request += 1;
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Ok(LayerOutput::Composed)
    );
    assert!(observed.load(Ordering::Acquire));
    assert_eq!(center(&out), GREEN);
    assert_eq!(center(&src), RED);
}

#[test]
fn cursor_is_composed_once_above_ink_and_disappearance_restores_the_mark() {
    let (mut worker, _receive, mut sample) = fixture();
    worker.desktop = Some(document(true));
    let src = RED.repeat(PIXELS);
    let mut out = vec![0; src.len()];
    worker.cursor = Box::new(|_| {
        Some(Cursor {
            bounds: Rect::new(0, 0, 1, 1),
            hotspot: lexift_capture::Point { x: 0, y: 0 },
            pixels: Pixels::Alpha(vec![0, 0, 255, 255]),
        })
    });
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Ok(LayerOutput::Composed)
    );
    assert_eq!(center(&out), [255, 0, 0, 255]);
    sample.changed = false;
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Ok(LayerOutput::Unchanged)
    );
    worker.cursor = Box::new(|_| None);
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Ok(LayerOutput::Composed)
    );
    assert_eq!(center(&out), GREEN);
}

#[test]
fn a_cancelled_or_superseded_document_cannot_publish_a_bitmap_or_unmasked_frame() {
    let (mut worker, receive, sample) = fixture();
    let src = RED.repeat(PIXELS);
    let mut out = vec![0; src.len()];
    let plan = worker.plan.clone();
    worker.cursor = Box::new(move |_| {
        *plan.lock().unwrap() = Plan {
            revision: 1,
            document: None,
        };
        None
    });
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Ok(LayerOutput::Superseded)
    );
    assert!(receive.is_empty());
    assert_eq!(
        worker.compose(sample, &src, &mut out, &LIVE),
        Err(Error::SourceLost)
    );
    assert!(
        worker
            .compose(sample, &src, &mut out, &AtomicBool::new(true))
            .is_err()
    );
    assert!(receive.is_empty());
    assert_eq!(center(&src), RED);
}

#[test]
fn reject_wrong_window_operation_region_and_clock_before_sampling() {
    let (mut worker, _receive, sample) = fixture();
    worker.last_grant = Some((
        sample.owner.request,
        sample.window_epoch,
        sample.source_100ns,
    ));
    let src = RED.repeat(PIXELS);
    let mut out = vec![0; src.len()];
    worker.cursor = Box::new(|_| panic!("invalid pointer sample"));
    for variant in 0..7 {
        let mut bad = sample;
        match variant {
            0 => bad.owner.session += 1,
            1 => bad.owner.operation += 1,
            2 => bad.owner.request -= 1,
            3 => bad.region.left -= 1,
            4 => bad.window_epoch -= 1,
            5 => bad.source_100ns -= 1,
            _ => {
                bad.preview_only = true;
                bad.finishing = true;
            }
        }
        assert_eq!(
            worker.compose(bad, &src, &mut out, &LIVE),
            Err(Error::Stale)
        );
    }
}

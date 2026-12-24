//! Exercise only the retained frame. No desktop, codec or native resource.
use super::*;
use crate::{FrameLayer, LayerOutput, LayerSample};
use lexift_capture::Rect;
use std::sync::atomic::AtomicBool;

struct Paint(Result<LayerOutput>);
impl FrameLayer for Paint {
    fn compose(
        &mut self,
        _: LayerSample,
        _: &[u8],
        output: &mut [u8],
        _: &AtomicBool,
    ) -> Result<LayerOutput> {
        for p in output.as_chunks_mut::<4>().0 {
            *p = [255, 0, 0, 255];
        }
        self.0
    }
}

fn first() -> (Job, Mutex<Gate>) {
    let identity = Identity {
        session: 2,
        operation: 3,
        request: 5,
    };
    let bounds = Rect::new(0, 0, 2, 2);
    let request = Prepare {
        identity,
        bounds,
        monitor_bounds: bounds,
        video: Default::default(),
        excluded_windows: vec![],
    };
    let mut job = Job::prepare(request, Arc::new(|_| panic!()), PathBuf::new());
    job.allocate_frames(2, 2);
    job.current.copy_from_slice(&[0, 0, 255, 255].repeat(4));
    job.source_time = 13;
    job.phase = Phase::Recording;
    let gate = Mutex::new(Gate::default());
    gate.lock().unwrap().latest = Some(identity);
    let update = job.resolve_frame(&gate).unwrap().unwrap();
    job.write_pixels(update).unwrap();
    assert_eq!(job.pending, [63, 63, 63, 63, 102, 240]);
    (job, gate)
}

#[test]
fn static_repeats_and_tail_replacement_reuse_the_same_allocation() {
    let (mut job, gate) = first();
    let slot = job.pending.as_ptr();
    let next = job.resolve_frame(&gate).unwrap().unwrap();
    assert!(matches!(next, Update::Repeat));
    job.install(next);
    assert_eq!(job.pending, [63, 63, 63, 63, 102, 240]);
    assert_eq!(job.diagnostics.content_updates, 1);
    job.phase = Phase::Finishing;
    job.layer = Some(crate::layer::Active::new(Box::new(Paint(Ok(
        LayerOutput::Composed,
    )))));
    let next = job.resolve_frame(&gate).unwrap().unwrap();
    // Resolving a new layer never overwrites the still-pending sample.
    assert_eq!(job.pending, [63, 63, 63, 63, 102, 240]);
    job.install(next);
    assert_eq!(job.pending, [32, 32, 32, 32, 240, 118]);
    assert_eq!(job.current, [0, 0, 255, 255].repeat(4));
    assert_eq!(job.pending.as_ptr(), slot);
    assert_eq!(job.frames, 1);
    assert_eq!(job.diagnostics.content_updates, 2);
}

#[test]
fn stale_cancelled_and_failed_layers_leave_the_last_accepted_frame_intact() {
    let (mut job, gate) = first();
    job.layer = Some(crate::layer::Active::new(Box::new(Paint(Ok(
        LayerOutput::Superseded,
    )))));
    assert!(job.resolve_frame(&gate).unwrap().is_none());
    assert!(job.changed);
    job.layer = Some(crate::layer::Active::new(Box::new(Paint(Err(
        Error::SourceLost,
    )))));
    assert!(matches!(job.resolve_frame(&gate), Err(Error::SourceLost)));
    gate.lock().unwrap().cancelling = true;
    assert!(job.resolve_frame(&gate).unwrap().is_none());
    assert_eq!(job.pending, [63, 63, 63, 63, 102, 240]);
    assert_eq!(job.frames, 1);
    assert_eq!(job.diagnostics.content_updates, 1);
}

#[test]
fn admission_still_includes_a_spare_nv12_slot_that_is_not_allocated() {
    let (mut job, _) = first();
    let bounds = Rect::new(0, 0, 1920, 1080);
    job.allocate_frames(1920, 1080);
    let mapping = bounds.pixel_bytes().unwrap();
    let retained = mapping + job.current.capacity() + job.next.capacity() + job.pending.capacity();
    assert_eq!(retained, 27_993_600);
    assert_eq!(
        crate::capture_bytes(bounds).unwrap(),
        retained as u64 + 3_110_400
    );
}

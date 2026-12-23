//! Bounded exchange between the recording document and its protected stream.
//! The UI never sees a raw recording buffer. A painted result holds only
//! sparse annotation tiles and is owned by this exact overlay.
use super::*;
use lexift_annotation::{
    Session as Drawing,
    recording::{Frame, Scene},
};
use lexift_annotation_ui::{CanvasEvent, RecordingFrame};
use lexift_capture::Cursor;
use lexift_recorder::{FrameLayer, LayerOutput, LayerSample};
use std::sync::Mutex;

struct Plan {
    revision: u64,
    document: Option<Arc<Drawing>>,
}

impl Plan {
    fn read(canvas: &Canvas) -> Self {
        Self {
            revision: canvas.revision(),
            document: canvas.editor().try_recording_preview().ok().map(Arc::new),
        }
    }
}

struct Paint {
    revision: u64,
    frame: Arc<Frame>,
}

pub(super) struct Tracking {
    plan: Arc<Mutex<Plan>>,
    desktop: Option<Arc<Drawing>>,
    area: Region,
    scale: f32,
    paints: async_channel::Sender<Paint>,
    _observe: Subscription,
    _present: Task<()>,
}

impl Tracking {
    pub(super) fn attach(
        session: &Session,
        canvas: &Entity<Canvas>,
        ink: Handle,
        desktop: Option<Arc<Drawing>>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Self> {
        let area = session.state.source;
        let scale = session.monitor.dpi() as f32 / 96.;
        let owner = session.state.identity;
        let recorder = Arc::downgrade(&session.recorder);
        let plan = Arc::new(Mutex::new(cx.update(|cx| Plan::read(canvas.read(cx)))));
        let updates = plan.clone();
        let observe = cx.update(|cx| {
            cx.subscribe(canvas, move |view, event: &CanvasEvent, cx| {
                if matches!(event, CanvasEvent::Changed { .. }) {
                    let next = Plan::read(view.read(cx));
                    *updates.lock().unwrap() = next;
                    if let Some(backend) = recorder.upgrade() {
                        backend.refresh_layer(owner);
                    }
                }
            })
        });
        let display = super::controls::child::<AnnotationView>(ink, cx)?.downgrade();
        let (paints, stream) = async_channel::bounded::<Paint>(1);
        let present = cx.spawn(async move |cx| {
            let mut last: Option<RecordingFrame> = None;
            while let Ok(next) = stream.recv().await {
                let revision = next.revision;
                // Keep one preparation in progress, with one replaceable
                // pending frame. Never dispatch one GPU upload per source tick.
                let result = cx
                    .background_spawn(
                        async move { RecordingFrame::prepare(next.frame, last.as_ref()) },
                    )
                    .await;
                let Ok(prepared) = result else {
                    let _ = display.update(cx, |view, cx| view.recording_failed(revision, cx));
                    break;
                };
                if display
                    .update(cx, |view, cx| {
                        view.present_recording(revision, &prepared, cx)
                    })
                    .is_err()
                {
                    break;
                }
                last = Some(prepared);
            }
        });
        Ok(Self {
            plan,
            desktop,
            area,
            scale,
            paints,
            _observe: observe,
            _present: present,
        })
    }

    pub(super) fn worker(&self, owner: Identity) -> Box<dyn FrameLayer> {
        let mut pointer = lexift_desktop_capture::RecordingCursor::new();
        Box::new(Worker {
            owner,
            plan: self.plan.clone(),
            desktop: self.desktop.clone(),
            area: self.area,
            scale: self.scale,
            paints: self.paints.clone(),
            cursor: Box::new(move |area| pointer.sample(area)),
            preview_changed: false,
            previous: None,
            scene: None,
            last: None,
            last_grant: None,
        })
    }
}

struct Worker {
    owner: Identity,
    plan: Arc<Mutex<Plan>>,
    desktop: Option<Arc<Drawing>>,
    area: Region,
    scale: f32,
    paints: async_channel::Sender<Paint>,
    cursor: Box<dyn FnMut(Region) -> Option<Cursor> + Send>,
    preview_changed: bool,
    previous: Option<Cursor>,
    scene: Option<(u64, Scene)>,
    last: Option<Arc<Frame>>,
    last_grant: Option<(u64, u64, i64)>,
}

impl Worker {
    fn checked(&self, sample: LayerSample) -> bool {
        let id = sample.owner;
        let grant = (id.request, sample.window_epoch, sample.source_100ns);
        id.session == self.owner.session
            && id.operation == self.owner.operation
            && id.request >= self.owner.request
            && self.area == sample.region
            && sample.source_100ns > 0
            && sample.window_epoch != 0
            && !(sample.preview_only && sample.finishing)
            && self.last_grant.is_none_or(|(request, epoch, time)| {
                grant.0 >= request && grant.1 >= epoch && grant.2 >= time
            })
    }

    fn paint(&mut self, source: &[u8], cancel: &AtomicBool) -> Result<Paint, Error> {
        let (revision, doc) = {
            let plan = self.plan.lock().unwrap();
            (
                plan.revision,
                plan.document.clone().ok_or(Error::SourceLost)?,
            )
        };
        if self.scene.as_ref().map(|(r, _)| *r) != Some(revision) {
            let scene = Scene::new(self.desktop.clone(), doc, self.area, self.scale)
                .map_err(|_| Error::SourceLost)?;
            self.scene = Some((revision, scene));
        }
        let (_, scene) = self.scene.as_mut().ok_or(Error::Stale)?;
        let frame = scene
            .render(source, cancel)
            .map_err(|_| Error::SourceLost)?;
        Ok(Paint { revision, frame })
    }
}

impl FrameLayer for Worker {
    fn compose(
        &mut self,
        sample: LayerSample,
        source: &[u8],
        scratch: &mut [u8],
        cancel: &AtomicBool,
    ) -> Result<LayerOutput, Error> {
        if !self.checked(sample) || cancel.load(Ordering::Acquire) {
            return Err(Error::Stale);
        }
        let paint = self.paint(source, cancel)?;
        let different = self
            .last
            .as_ref()
            .is_none_or(|f| !Arc::ptr_eq(f, &paint.frame));
        let cursor = if sample.preview_only {
            None
        } else {
            (self.cursor)(self.area)
        };
        let output = if sample.preview_only
            || (!sample.changed && !self.preview_changed && !different && cursor == self.previous)
        {
            LayerOutput::Unchanged
        } else if paint.frame.tiles().is_empty() && cursor.is_none() {
            LayerOutput::Source
        } else {
            scratch.copy_from_slice(source);
            paint
                .frame
                .composite_bgra(scratch)
                .map_err(|_| Error::SourceLost)?;
            if let Some(pointer) = &cursor {
                pointer.compose_bgra(self.area, scratch);
            }
            LayerOutput::Composed
        };
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if self.plan.lock().unwrap().revision != paint.revision {
            return Ok(LayerOutput::Superseded);
        }
        if sample.preview_only {
            self.preview_changed |= different;
        } else {
            self.preview_changed = false;
            self.previous = cursor;
            self.last_grant = Some((
                sample.owner.request,
                sample.window_epoch,
                sample.source_100ns,
            ));
        }
        if different {
            self.last = Some(paint.frame.clone());
            self.paints
                .force_send(paint)
                .map_err(|_| Error::SourceLost)?;
        }
        Ok(output)
    }
}

#[cfg(all(windows, feature = "pointer-proof"))]
mod pointer;
#[cfg(all(windows, feature = "pointer-proof"))]
pub(crate) use pointer::run_pointer_proof;
#[cfg(test)]
mod tests;

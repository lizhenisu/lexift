//! CPU composition is sequential per view. Pan/zoom reuses the installed image.
//! At most one superseding request can wait for the active calculation.
use super::*;
use gpui_kit::RenderImage;
use lexift_picture::{
    Candidate, Image, PREVIEW_CACHE_BYTES, Ready, Result, raster_snapshot, raster_view,
};

#[derive(Clone)]
pub(super) enum Backing {
    Document(Snapshot, bool),
    Gesture(lexift_capture::Frozen, Arc<Session>),
    Published(Arc<Image>),
}
impl Backing {
    fn full(&self, cancel: &AtomicBool) -> Result<Image> {
        match self {
            Self::Document(document, marks) => document.render_visible(*marks, cancel),
            Self::Published(frame) => Ok((**frame).clone()),
            Self::Gesture(source, session) => {
                let b = session
                    .image_crop
                    .or(session.image_source)
                    .ok_or(Error::InvalidSource)?;
                lexift_annotation::render(session, source, b, cancel).map_err(|_| Error::Render)
            }
        }
    }
    fn sample(&self, layout: &Layout, cancel: &AtomicBool) -> Result<Image> {
        match self {
            Self::Document(snapshot, marks) => {
                raster_snapshot(snapshot, *marks, &layout.view, cancel)
            }
            Self::Published(frame) => raster_view(frame, &layout.view, [0., 0.], cancel),
            Self::Gesture(..) => raster_view(&self.full(cancel)?, &layout.view, [0., 0.], cancel),
        }
    }
}

enum Source {
    Scene(Backing),
    Change(Box<Candidate>, bool),
    Viewport(Backing),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stream {
    Viewport,
    Drawing,
    Document,
}
impl Source {
    fn stream(&self) -> Stream {
        match self {
            Source::Viewport(_) => Stream::Viewport,
            Source::Scene(Backing::Gesture(..)) => Stream::Drawing,
            _ => Stream::Document,
        }
    }
}
pub(super) struct Job {
    source: Source,
    layout: Layout,
    provisional: bool,
}
pub(super) struct Running {
    cancel: Arc<AtomicBool>,
    #[cfg(feature = "native-tests")]
    epoch: u64,
    stream: Stream,
    _task: gpui_kit::Task<()>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub(super) struct Installed {
    pub bitmap: Arc<RenderImage>,
    /// Retain an immutable source reference for large images. A composed
    /// oversized full frame is never retained as a second preview cache.
    pub backing: Option<Backing>,
    pub provisional: bool,
}
struct Batch {
    frame: Installed,
    candidate: Option<Ready>,
    layout: Layout,
}

impl Job {
    fn run(self, cancel: &AtomicBool) -> Result<Batch> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let [width, height] = self.layout.projection.size;
        let sampled = width > 8192
            || height > 8192
            || u64::from(width) * u64::from(height) * 4 > PREVIEW_CACHE_BYTES as u64;
        let (mut copy, backing, candidate) = match self.source {
            Source::Scene(scene) if !sampled => (scene.full(cancel)?, None, None),
            Source::Scene(scene) | Source::Viewport(scene) => {
                (scene.sample(&self.layout, cancel)?, Some(scene), None)
            }
            Source::Change(proposal, visible) => {
                let from = sampled.then(|| Backing::Document(proposal.snapshot(), visible));
                let ready = proposal.render_visible(visible, cancel)?;
                let frame = if sampled {
                    raster_view(ready.image(), &self.layout.view, [0., 0.], cancel)?
                } else {
                    (**ready.image()).clone()
                };
                (frame, from, Some(ready))
            }
        };
        for row in copy.pixels.chunks_mut(64 * 1024) {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            for pixel in row.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        let buffer = image::RgbaImage::from_raw(copy.width(), copy.height(), copy.pixels)
            .ok_or(Error::Render)?;
        let frame = Installed {
            bitmap: Arc::new(RenderImage::new([image::Frame::new(buffer)])),
            backing,
            provisional: self.provisional,
        };
        Ok(Batch {
            frame,
            layout: self.layout,
            candidate,
        })
    }
}
impl PictureEditor {
    pub(super) fn drop_pixels(&mut self, cx: &mut App) {
        if let Some(frame) = self.installed.take() {
            cx.drop_image(frame.bitmap, None);
        }
    }
    pub(super) fn stop_rendering(&mut self) {
        #[cfg(feature = "native-tests")]
        {
            if let Some(active) = self
                .running
                .as_ref()
                .filter(|task| !task.cancel.load(Ordering::Acquire))
            {
                self.probe.mark(active.epoch, "cancel");
            }
            if self.queued.is_some() {
                self.probe.mark(self.render_epoch, "superseded");
            }
            self.pending_paint = None;
        }
        self.render_epoch = self.render_epoch.wrapping_add(1);
        self.queued = None;
        self.running = None;
        self.proposed = false;
    }
    pub(super) fn request_frame(&mut self, cx: &mut Context<Self>) {
        if self.proposed {
            return;
        }
        self.schedule(
            Job {
                source: Source::Scene(
                    self.passive_state()
                        .and_then(|_| self.document.published_image(self.hide_marks).cloned())
                        .map_or_else(
                            || Backing::Document(self.snapshot(), !self.hide_marks),
                            Backing::Published,
                        ),
                ),
                layout: self.layout.clone(),
                provisional: false,
            },
            cx,
        );
    }
    pub(super) fn request_drawing(&mut self, cx: &mut Context<Self>) {
        if self.proposed || self.hide_marks {
            return;
        }
        let session = self.canvas.read(cx).preview();
        self.schedule(
            Job {
                source: Source::Scene(Backing::Gesture(
                    self.document.frozen().clone(),
                    Arc::new(session),
                )),
                layout: self.layout.clone(),
                provisional: true,
            },
            cx,
        );
    }
    pub(super) fn show_full_crop(&mut self, cx: &mut Context<Self>) {
        let mut session = self.document.session().restored_image();
        session.image_crop = None;
        session.image_scale = Default::default();
        let Ok(full) = Snapshot::from_session(
            self.document.frozen().clone(),
            session,
            self.document.origin(),
        ) else {
            self.fail(Error::InvalidSource, cx);
            return;
        };
        let Ok(projection) = full.projection() else {
            self.fail(Error::InvalidSize, cx);
            return;
        };
        self.layout.reset_projection(projection);
        self.layout.fit();
        self.schedule(
            Job {
                source: Source::Scene(Backing::Document(full, !self.hide_marks)),
                layout: self.layout.clone(),
                provisional: true,
            },
            cx,
        );
    }
    pub(super) fn change(&mut self, op: Change, cx: &mut Context<Self>) -> bool {
        if self.blocked() || self.canvas.read(cx).editor().has_draft() {
            return false;
        }
        self.sync_document(cx);
        if self.locked() && self.document.changes_geometry(op) {
            self.fail(Error::Locked, cx);
            return false;
        }
        let proposal = match self.document.propose(op) {
            Ok(Some(value)) => value,
            Ok(None) => return false,
            Err(error) => {
                self.fail(error, cx);
                return false;
            }
        };
        let mut layout = self.layout.clone();
        let Ok(projection) = proposal.snapshot().projection() else {
            self.fail(Error::InvalidSize, cx);
            return false;
        };
        layout.reset_projection(projection);
        self.proposed = true;
        self.schedule(
            Job {
                source: Source::Change(Box::new(proposal), !self.hide_marks),
                layout,
                provisional: false,
            },
            cx,
        );
        true
    }
    pub(super) fn update_viewport(&mut self, cx: &mut Context<Self>) {
        // A delayed render belongs to the current content. Sampling its
        // predecessor must never cancel it. Resample the result at install.
        if let Some(queued) = self.queued.as_mut()
            && !matches!(queued.source, Source::Viewport(_))
        {
            if !self.proposed {
                queued.layout = self.layout.clone();
            }
            cx.notify();
            return;
        }
        if self
            .running
            .as_ref()
            .is_some_and(|job| job.stream != Stream::Viewport)
        {
            cx.notify();
            return;
        }
        if !self.proposed
            && let Some(frame) = &self.installed
            && let Some(image) = &frame.backing
        {
            self.schedule(
                Job {
                    source: Source::Viewport(image.clone()),
                    layout: self.layout.clone(),
                    provisional: frame.provisional,
                },
                cx,
            );
        }
        cx.notify();
    }
    pub(super) fn resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = Layout::new(&self.document, window, self.pin_state, self.editing);
        if self.layout.view.size == next.view.size && self.layout.dpi == next.dpi {
            return;
        }
        if self.passive_state().is_some() {
            self.layout = next;
        } else {
            if matches!(self.gesture, Some(Gesture::Pan { .. })) {
                self.release_gesture(cx);
            }
            self.layout.resize_client(next.view.size, next.dpi);
            if let Some(Draft::Crop { before, .. }) = &mut self.draft {
                before.resize_client(next.view.size, next.dpi);
            }
        }
        self.adjust_toolbar(cx);
        self.update_viewport(cx);
    }
    fn schedule(&mut self, job: Job, cx: &mut Context<Self>) {
        #[cfg(feature = "native-tests")]
        if self.queued.is_some() {
            self.probe.mark(self.render_epoch, "superseded");
        }
        self.render_epoch = self.render_epoch.wrapping_add(1);
        #[cfg(feature = "native-tests")]
        self.probe.mark(
            self.render_epoch,
            match &job.source {
                Source::Change(..) => "change",
                Source::Viewport(..) => "viewport",
                Source::Scene(Backing::Gesture(..)) => "drawing",
                _ => "scene",
            },
        );
        self.error = None;
        if let Some(active) = &self.running {
            // Keep one visible update progressing during sustained panning
            // or pencil motion. A different operation invalidates it at once.
            if active.stream == Stream::Document || active.stream != job.source.stream() {
                #[cfg(feature = "native-tests")]
                if !active.cancel.load(Ordering::Acquire) {
                    self.probe.mark(active.epoch, "cancel");
                }
                active.cancel.store(true, Ordering::Release);
            }
            self.queued = Some(job);
        } else {
            self.start(job, cx);
        }
        cx.notify();
    }
    fn start(&mut self, job: Job, cx: &mut Context<Self>) {
        let epoch = self.render_epoch;
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        let completed = cancel.clone();
        let stream = job.source.stream();
        #[cfg(feature = "native-tests")]
        let probe = self.probe.clone();
        let task = cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    #[cfg(feature = "native-tests")]
                    {
                        probe.mark(epoch, "compute");
                        if matches!(&job.source, Source::Change(..)) {
                            probe.pause(epoch, &token);
                        }
                    }
                    let result = job.run(&token);
                    lexift_annotation::clear_render_cache();
                    #[cfg(feature = "native-tests")]
                    probe.mark(
                        epoch,
                        if token.load(Ordering::Acquire) {
                            "cancelled"
                        } else if result.is_err() {
                            "failed"
                        } else {
                            "computed"
                        },
                    );
                    result
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                let Some(active) = this
                    .running
                    .take_if(|task| Arc::ptr_eq(&task.cancel, &completed))
                else {
                    return;
                };
                if let Some(next) = this.queued.take() {
                    if !active.cancel.load(Ordering::Acquire)
                        && stream != Stream::Document
                        && stream == next.source.stream()
                        && let Ok(batch) = result
                    {
                        this.drop_pixels(cx);
                        this.installed = Some(batch.frame);
                        #[cfg(feature = "native-tests")]
                        {
                            this.pending_paint = Some(epoch);
                            this.probe.mark(epoch, "install");
                        }
                        cx.notify();
                    }
                    this.start(next, cx);
                    return;
                }
                if epoch != this.render_epoch {
                    return;
                }
                this.proposed = false;
                match result {
                    Ok(output) => this.install(output, cx),
                    Err(error) => this.fail(error, cx),
                }
            });
        });
        self.running = Some(Running {
            cancel,
            #[cfg(feature = "native-tests")]
            epoch,
            stream,
            _task: task,
        });
    }
    fn install(&mut self, batch: Batch, cx: &mut Context<Self>) {
        if let Some(ready) = batch.candidate {
            if let Err(error) = self.document.commit(ready) {
                self.fail(error, cx);
                return;
            }
            self.draft = None;
            self.layout.reset_projection(batch.layout.projection);
            self.restore_canvas(cx);
            self.committed(cx);
        }
        let resized = self.layout.view.size != batch.layout.view.size
            || self.layout.dpi != batch.layout.dpi
            || self.layout.view.offset != batch.layout.view.offset
            || self.layout.view.scale != batch.layout.view.scale;
        self.drop_pixels(cx);
        self.installed = Some(batch.frame);
        #[cfg(feature = "native-tests")]
        {
            self.pending_paint = Some(self.render_epoch);
            self.probe.mark(self.render_epoch, "install");
        }
        if resized
            && self
                .installed
                .as_ref()
                .is_some_and(|frame| frame.backing.is_some())
        {
            self.update_viewport(cx);
            return;
        }
        cx.emit(PictureEvent::Ready {
            revision: self.document.revision(),
            size: self.document.size(),
        });
        cx.notify();
    }
}

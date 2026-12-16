//! CPU composition is sequential per view. Pan/zoom reuses the installed image.
//! At most one superseding request can wait for the active calculation.
use super::*;
use gpui_kit::RenderImage;
use lexift_picture::{Candidate, Image, PREVIEW_CACHE_BYTES, Ready, Result, raster_view};

enum Source {
    Document(Snapshot, bool),
    Gesture(lexift_capture::Frozen, Box<Session>),
    Change(Box<Candidate>, bool),
    Viewport(Arc<Image>),
}
pub(super) struct Job {
    source: Source,
    layout: Layout,
    provisional: bool,
}
pub(super) struct Running {
    cancel: Arc<AtomicBool>,
    sampling: bool,
    _task: gpui_kit::Task<()>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub(super) struct Installed {
    pub bitmap: Arc<RenderImage>,
    pub original: Option<Arc<Image>>,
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
        let mut candidate = None;
        let pixels = match self.source {
            Source::Document(snapshot, marks) => Arc::new(snapshot.render_visible(marks, cancel)?),
            Source::Gesture(source, session) => {
                let b = session
                    .image_crop
                    .or(session.image_source)
                    .ok_or(Error::InvalidSource)?;
                Arc::new(
                    lexift_annotation::render(&session, &source, b, cancel)
                        .map_err(|_| Error::Render)?,
                )
            }
            Source::Viewport(frame) => frame,
            Source::Change(proposal, visible) => {
                let ready = proposal.render_visible(visible, cancel)?;
                let image = ready.image().clone();
                candidate = Some(ready);
                image
            }
        };
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let sampled = pixels.width() > 8192
            || pixels.height() > 8192
            || pixels.pixels.len() > PREVIEW_CACHE_BYTES;
        let (mut copy, original) = if sampled {
            (
                raster_view(&pixels, &self.layout.view, [0., 0.], cancel)?,
                Some(pixels),
            )
        } else {
            (Arc::unwrap_or_clone(pixels), None)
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
            original,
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
                source: Source::Document(self.snapshot(), !self.hide_marks),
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
                source: Source::Gesture(self.document.frozen().clone(), Box::new(session)),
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
                source: Source::Document(full, !self.hide_marks),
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
        if self.running.as_ref().is_some_and(|job| !job.sampling) {
            cx.notify();
            return;
        }
        if !self.proposed
            && let Some(frame) = &self.installed
            && let Some(image) = &frame.original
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
        let mut next = Layout::new(&self.document, window, self.passive_state());
        if self.layout.view.size == next.view.size && self.layout.dpi == next.dpi {
            return;
        }
        if self.passive_state().is_none() {
            let size = next.view.size;
            next.projection = self.layout.projection;
            next.view = self.layout.view.clone();
            next.view.resize(size);
        }
        self.layout = next;
        self.adjust_toolbar(cx);
        self.update_viewport(cx);
    }
    fn schedule(&mut self, job: Job, cx: &mut Context<Self>) {
        self.render_epoch = self.render_epoch.wrapping_add(1);
        self.error = None;
        if let Some(active) = &self.running {
            active.cancel.store(true, Ordering::Release);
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
        let sampling = matches!(job.source, Source::Viewport(_));
        let task = cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let result = job.run(&token);
                    lexift_annotation::clear_render_cache();
                    result
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                this.running = None;
                if let Some(next) = this.queued.take() {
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
            sampling,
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
        if resized
            && self
                .installed
                .as_ref()
                .is_some_and(|frame| frame.original.is_some())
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

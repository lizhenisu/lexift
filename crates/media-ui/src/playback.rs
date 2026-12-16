//! Keep decode, channel conversion and thumbnail work off the presentation
//! thread. A paused editor has no active timer. Only one presentation token
//! can exist, including stale tokens awaiting a discard acknowledgement.
use super::*;
use lexift_media::PreviewNotice;
use std::sync::atomic::{AtomicBool, Ordering};

enum Message {
    Frame(Frame),
    FailedFrame(u64, u64),
    State(PreviewNotice),
}
pub(super) struct Frame {
    pub request: u64,
    pub ticket: Option<u64>,
    pub image: Arc<RenderImage>,
    pub size: (u32, u32),
    pub index: u64,
    stamp: i64,
}
fn gpu_frame(mut image: image::RgbaImage) -> Arc<RenderImage> {
    for p in image.as_flat_samples_mut().samples.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(image)]))
}
fn message(event: PreviewNotice) -> Message {
    let PreviewNotice::Frame {
        request,
        serial,
        frame,
    } = event
    else {
        return Message::State(event);
    };
    let size = (frame.image.width(), frame.image.height());
    let Some(raw) = image::RgbaImage::from_raw(size.0, size.1, frame.image.pixels) else {
        return Message::FailedFrame(request, serial);
    };
    Message::Frame(Frame {
        request,
        ticket: Some(serial),
        image: gpu_frame(raw),
        size,
        index: frame.index,
        stamp: frame.pts_100ns,
    })
}

pub(super) struct Thumbnails {
    pub images: Vec<Arc<RenderImage>>,
    signal: Arc<AtomicBool>,
    _worker: Task<()>,
}
impl Drop for Thumbnails {
    fn drop(&mut self) {
        self.signal.store(true, Ordering::Release)
    }
}
impl Thumbnails {
    pub fn retire(mut self, cx: &mut App) {
        for image in self.images.drain(..) {
            cx.drop_image(image, None);
        }
    }
    fn begin(artifact: Artifact, cx: &mut Context<Editor>) -> Self {
        let signal = Arc::new(AtomicBool::new(false));
        let cancel = signal.clone();
        let worker = cx.spawn(async move |owner, cx| {
            let images = cx
                .background_spawn(async move {
                    let mut strips = Vec::new();
                    let result = artifact.visit_timeline(&cancel, |frame| {
                        let image = image::RgbaImage::from_raw(
                            frame.image.width(),
                            frame.image.height(),
                            frame.image.pixels,
                        )
                        .ok_or(Error::Decode)?;
                        let longest = image.width().max(image.height()).max(1);
                        let scaled =
                            |n: u32| (u64::from(n) * 128 / u64::from(longest)).clamp(1, 128) as u32;
                        let image = image::imageops::thumbnail(
                            &image,
                            scaled(image.width()),
                            scaled(image.height()),
                        );
                        strips.push(gpu_frame(image));
                        Ok(())
                    });
                    if result.is_ok() { strips } else { Vec::new() }
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                if let Some(thumbs) = &mut this.thumbs {
                    thumbs.images = images;
                    cx.notify();
                }
            });
        });
        Self {
            images: Vec::new(),
            signal,
            _worker: worker,
        }
    }
}
impl Editor {
    pub(super) fn connect(&mut self, cx: &mut Context<Self>) {
        self.stop();
        let (tx, rx) = async_channel::bounded(4);
        let notify = Arc::new(move |event| {
            // Only called by the private decoder thread. Dropping the editor
            // closes rx and unblocks a producer even under renderer failure.
            let _ = tx.send_blocking(message(event));
        });
        match Preview::new(self.artifact.clone(), notify) {
            Ok(player) => self.player = Some(player),
            Err(error) => {
                self.fail(error, cx);
                return;
            }
        }
        self.receiver = Some(cx.spawn(async move |owner, cx| {
            while let Ok(item) = rx.recv().await {
                if owner.update(cx, |this, cx| this.receive(item, cx)).is_err() {
                    break;
                }
            }
        }));
        self.request(cx)
    }
    fn ready(&mut self, cx: &mut Context<Self>) {
        if !self.ready {
            self.ready = true;
            cx.emit(Event::Ready);
        }
    }
    fn fail(&mut self, error: Error, cx: &mut Context<Self>) {
        self.retire_frame(cx);
        self.drag = None;
        self.draft = None;
        self.current = self.presentation.recover(self.current);
        self.ended = false;
        self.waiting = false;
        self.preview_error = Some(error);
        if !self.ready {
            self.ready = true;
            cx.emit(Event::PreviewFailed);
        }
        cx.notify();
    }
    pub(super) fn stop(&mut self) {
        self.receiver = None;
        if let Some(player) = self.player.take() {
            player.close();
        }
    }
    pub(super) fn retire_frame(&mut self, cx: &mut App) {
        if let Some(frame) = self.picture.take() {
            if let (Some(serial), Some(p)) = (frame.ticket, &self.player) {
                let _ = p.discard(serial);
            }
            cx.drop_image(frame.image, None);
        }
    }
    pub(super) fn request(&mut self, cx: &mut Context<Self>) {
        self.ended = false;
        self.save_error = None;
        self.current.request = self.current.request.wrapping_add(1);
        let mut proposal = self.current;
        proposal.edit.range = self.range();
        if self.draft.is_some() {
            proposal.edit.crop = None;
        }
        if let Some(player) = &self.player {
            if let Some(frame) = &mut self.picture
                && let Some(serial) = frame.ticket.take()
            {
                let _ = player.discard(serial);
            }
            if let Err(error) = player.request(proposal) {
                self.fail(error, cx);
                return;
            }
            self.waiting = true;
            self.preview_error = None;
        } else {
            self.fail(Error::Unavailable, cx);
            return;
        }
        cx.notify();
    }
    fn receive(&mut self, event: Message, cx: &mut Context<Self>) {
        let wanted = self.current.request;
        match event {
            Message::Frame(frame) if frame.request == wanted => {
                self.retire_frame(cx);
                self.picture = Some(frame);
                if !self.ready {
                    cx.emit(Event::Primed);
                }
                cx.notify();
            }
            Message::Frame(frame) => {
                if let (Some(p), Some(ticket)) = (&self.player, frame.ticket) {
                    let _ = p.discard(ticket);
                }
            }
            Message::FailedFrame(request, serial) => {
                if let Some(p) = &self.player {
                    let _ = p.discard(serial);
                }
                if request == wanted {
                    self.fail(Error::Decode, cx)
                }
            }
            Message::State(PreviewNotice::Presented {
                request,
                index,
                playing,
            }) if request == wanted => {
                let Some(frame) = &self.picture else { return };
                if frame.request != request || frame.index != index || frame.ticket.is_some() {
                    return;
                }
                let receipt = Receipt {
                    request,
                    playing,
                    index,
                    pts: frame.stamp,
                };
                if !self.presentation.accept(
                    self.current,
                    receipt,
                    self.drag.is_some() || self.draft.is_some(),
                ) {
                    return;
                }
                self.waiting = false;
                self.current.index = index;
                self.ready(cx);
                if self.thumbs.is_none() {
                    self.thumbs = Some(Thumbnails::begin(self.artifact.clone(), cx));
                }
                cx.notify();
            }
            Message::State(PreviewNotice::Ended { request, index }) if request == wanted => {
                self.current.playing = false;
                self.current.index = index;
                self.ended = true;
                cx.notify();
            }
            Message::State(PreviewNotice::Failed { request, error }) if request == wanted => {
                self.fail(error, cx)
            }
            _ => {}
        }
    }
    pub(super) fn painted(&mut self, request: u64, ticket: u64, ok: bool, cx: &mut Context<Self>) {
        let Some(frame) = &mut self.picture else {
            return;
        };
        if frame.request != request || frame.ticket != Some(ticket) {
            return;
        }
        frame.ticket = None;
        let Some(player) = &self.player else { return };
        if !ok || request != self.current.request {
            let _ = player.discard(ticket);
            if request == self.current.request {
                self.fail(Error::Decode, cx);
            }
        } else if player.presented(ticket).is_err() {
            self.fail(Error::Stale, cx);
        }
    }
}

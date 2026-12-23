//! Transparent screen tiles with one running request and one superseding revision.
use crate::{Canvas, CanvasEvent};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    RenderImage, Styled as _, Subscription, Task, Window, div, img, px,
};
use lexift_annotation::{DesktopInk, ObjectId, PreviewLayer, Session, damage};
use lexift_capture::{Error, Frozen, Rect, Result};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod text;
const TILE: i32 = 512;
const MAX_TILES: usize = 512;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingLayer {
    Ink,
    Controls,
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum ViewEvent {
    Ready { revision: u64 },
    Failed { revision: u64 },
    FrameRequired { revision: u64 },
}

#[derive(Clone, Copy, PartialEq)]
struct Viewport {
    display: Rect,
    clip: Option<Rect>,
    scale: f32,
    recording: Option<RecordingLayer>,
}
impl Viewport {
    fn visible(self) -> Option<Rect> {
        match self.clip {
            None => Some(self.display),
            Some(crop) => self.display.intersection(crop),
        }
    }
    fn tiles(self) -> Result<Vec<Rect>> {
        self.display.pixel_bytes()?;
        let Some(visible) = self.visible() else {
            return Ok(Vec::new());
        };
        let mut step = TILE;
        while u64::from(visible.width().div_ceil(step as u32))
            * u64::from(visible.height().div_ceil(step as u32))
            > MAX_TILES as u64
        {
            step = step
                .checked_mul(2)
                .ok_or(Error::new("Invalid tile layout"))?;
        }
        let mut tiles = Vec::new();
        for y in (visible.top..visible.bottom).step_by(step as usize) {
            for x in (visible.left..visible.right).step_by(step as usize) {
                tiles.push(Rect::new(
                    x,
                    y,
                    x.saturating_add(step).min(visible.right),
                    y.saturating_add(step).min(visible.bottom),
                ));
            }
        }
        Ok(tiles)
    }
}

#[derive(Clone)]
struct Frame {
    revision: u64,
    source_epoch: u64,
    viewport: Viewport,
    session: Arc<Session>,
    hovered: Option<ObjectId>,
}
impl Frame {
    fn changes(&self, previous: Option<&Self>) -> Option<Rect> {
        let visible = self.viewport.visible()?;
        let Some(previous) = previous else {
            return Some(visible);
        };
        if previous.source_epoch != self.source_epoch
            || self.viewport != previous.viewport
            || self.hovered != previous.hovered
        {
            return Some(visible);
        }
        damage(
            &previous.session,
            &self.session,
            visible,
            self.viewport.scale,
        )
    }
}

type Tile = (Rect, Option<Arc<RenderImage>>);
type Bitmaps = BTreeMap<(i32, i32), (Rect, Arc<RenderImage>)>;
fn produce(
    request: &Frame,
    previous: Option<&Frame>,
    source: Option<Frozen>,
    cancel: &AtomicBool,
) -> Result<Vec<Tile>> {
    let Some(dirty) = request.changes(previous) else {
        return Ok(Vec::new());
    };
    let layer = PreviewLayer::new(
        request.session.clone(),
        source.as_ref(),
        request.viewport.display,
        cancel,
    )?;
    render_tiles(&layer, request.viewport, dirty, request.hovered, cancel)
}

fn backdrop(ink: &DesktopInk, viewport: Viewport, cancel: &AtomicBool) -> Result<Bitmaps> {
    if viewport.recording != Some(RecordingLayer::Ink) {
        return Err(Error::new("Invalid desktop ink surface"));
    }
    let layer = ink.in_region(viewport.display, viewport.scale, cancel)?;
    Ok(
        render_tiles(&layer, viewport, viewport.display, None, cancel)?
            .into_iter()
            .filter_map(|(area, bitmap)| Some(((area.left, area.top), (area, bitmap?))))
            .collect(),
    )
}

fn render_tiles(
    layer: &PreviewLayer,
    viewport: Viewport,
    dirty: Rect,
    hovered: Option<ObjectId>,
    cancel: &AtomicBool,
) -> Result<Vec<Tile>> {
    let tiles = viewport.tiles()?;
    let mut ready = Vec::new();
    for tile in tiles {
        if tile.intersection(dirty).is_none() {
            continue;
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::new("Preview superseded"));
        }
        let image = match viewport.recording {
            None => layer.tile(tile, viewport.scale, hovered, cancel)?,
            Some(RecordingLayer::Ink) => layer.ink(tile, viewport.scale, cancel)?,
            Some(RecordingLayer::Controls) => {
                layer.controls(tile, viewport.scale, hovered, cancel)?
            }
        };
        let bitmap = if let Some(mut pixels) = image {
            for pixel in pixels.pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2)
            }
            let bgra = image::RgbaImage::from_raw(tile.width(), tile.height(), pixels.pixels)
                .ok_or(Error::new("Invalid tile size"))?;
            Some(Arc::new(RenderImage::new([image::Frame::new(bgra)])))
        } else {
            None
        };
        ready.push((tile, bitmap));
    }
    Ok(ready)
}

struct Running {
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

pub struct AnnotationView {
    canvas: Entity<Canvas>,
    viewport: Viewport,
    epoch: u64,
    shown: Option<Frame>,
    tiles: Bitmaps,
    desktop: Option<Arc<DesktopInk>>,
    backdrop: Option<Bitmaps>,
    current: Option<Running>,
    inline: Option<text::Inline>,
    paused: bool,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<ViewEvent> for AnnotationView {}

impl AnnotationView {
    pub fn new(
        canvas: Entity<Canvas>,
        viewport: Rect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let changed = cx.subscribe_in(
            &canvas,
            window,
            |this, _, event: &CanvasEvent, window, cx| {
                if this.viewport.recording != Some(RecordingLayer::Ink)
                    && matches!(event, CanvasEvent::TextEditing(_))
                {
                    this.edit_text(window, cx);
                }
                if matches!(event, CanvasEvent::Changed { .. }) {
                    this.request(cx);
                }
            },
        );
        let accept = cx.subscribe_in(
            &canvas,
            window,
            |this, canvas, request: &crate::canvas::CommitInline, _, cx| {
                if this.inline.is_some() && canvas.read(cx).revision() == request.0 {
                    this.commit_input(cx);
                }
            },
        );
        let released = cx.on_release(|this, cx| {
            this.current = None;
            this.desktop = None;
            this.clear_tiles(cx);
            this.clear_backdrop(cx);
        });
        let mut this = Self {
            canvas,
            viewport: Viewport {
                display: viewport,
                clip: None,
                scale: window.scale_factor(),
                recording: None,
            },
            epoch: 0,
            shown: None,
            tiles: BTreeMap::new(),
            desktop: None,
            backdrop: None,
            current: None,
            inline: None,
            paused: false,
            _subscriptions: vec![changed, released, accept],
        };
        this.request(cx);
        this
    }
    pub fn set_viewport(&mut self, display: Rect, cx: &mut Context<Self>) {
        if self.viewport.display == display {
            return;
        }
        self.viewport.display = display;
        self.reset(cx);
    }
    /// Attach one half of the recording overlay. Other hosts retain the
    /// original complete tile pipeline.
    pub fn set_recording_layer(&mut self, mode: RecordingLayer, cx: &mut Context<Self>) {
        if self.viewport.recording == Some(mode) {
            return;
        }
        self.viewport.recording = Some(mode);
        self.desktop = None;
        if mode == RecordingLayer::Ink {
            self.inline = None;
        }
        self.reset(cx);
    }
    /// Draw the suspended desktop behind recording edits. It never enters
    /// the recording editor, its undo history or the excluded input plane.
    pub fn set_desktop_ink(&mut self, ink: Arc<DesktopInk>, cx: &mut Context<Self>) {
        if self.viewport.recording == Some(RecordingLayer::Ink) {
            self.desktop = Some(ink);
            self.reset(cx);
        }
    }
    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if !(0.25..=16.).contains(&scale) || scale == self.viewport.scale {
            return;
        }
        self.viewport.scale = scale;
        self.reset(cx);
    }
    pub fn set_clip(&mut self, clip: Option<Rect>, cx: &mut Context<Self>) {
        if self.viewport.clip == clip {
            return;
        }
        self.viewport.clip = clip;
        self.reset(cx);
    }
    pub fn revision(&self) -> Option<u64> {
        self.shown.as_ref().map(|s| s.revision)
    }
    pub fn pixel_count(&self) -> u64 {
        self.bitmaps()
            .map(|(b, _)| u64::from(b.width()) * u64::from(b.height()))
            .sum()
    }
    fn bitmaps(&self) -> impl Iterator<Item = &(Rect, Arc<RenderImage>)> {
        self.backdrop
            .iter()
            .flat_map(|tiles| tiles.values())
            .chain(self.tiles.values())
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.paused = true;
        self.inline = None;
        self.reset(cx);
    }
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.paused = false;
        self.request(cx);
    }
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.clear_tiles(cx);
        self.clear_backdrop(cx);
        self.request(cx);
        cx.notify();
    }
    fn clear_backdrop(&mut self, cx: &mut App) {
        if let Some(tiles) = self.backdrop.take() {
            for (_, tile) in tiles.into_values() {
                cx.drop_image(tile, None);
            }
        }
    }
    fn clear_tiles(&mut self, cx: &mut App) {
        self.shown = None;
        for (_, (_, tile)) in std::mem::take(&mut self.tiles) {
            cx.drop_image(tile, None);
        }
    }
    fn request(&mut self, cx: &mut Context<Self>) {
        self.epoch = self.epoch.wrapping_add(1);
        if let Some(running) = &self.current {
            running.cancel.store(true, Ordering::Release);
            return;
        }
        self.start(cx);
    }
    fn start(&mut self, cx: &mut Context<Self>) {
        if self.paused {
            return;
        }
        let canvas = self.canvas.read(cx);
        let revision = canvas.revision();
        if canvas.requires_frame() && canvas.source.is_none() {
            cx.emit(ViewEvent::FrameRequired { revision });
            return;
        }
        let request = Frame {
            revision,
            source_epoch: canvas.source_epoch,
            viewport: self.viewport,
            session: Arc::new(canvas.preview()),
            hovered: canvas.hovered,
        };
        let desktop = self.desktop.clone().filter(|_| self.backdrop.is_none());
        if self.viewport.visible().is_none()
            || (desktop.is_none()
                && !request.session.has_content()
                && request.session.rectangle_erase_geometry().is_none())
        {
            self.clear_tiles(cx);
            self.shown = Some(request);
            cx.emit(ViewEvent::Ready { revision });
            cx.notify();
            return;
        }
        let source = canvas.source.clone();
        let previous = self.shown.clone();
        let epoch = self.epoch;
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let task = cx.spawn(async move |owner, cx| {
            let (request, tiles) = cx
                .background_spawn(async move {
                    // Publish both layers under the same frame fence. A stale
                    // or failed request must not admit a partially drawn scene.
                    let result = desktop
                        .as_deref()
                        .map(|ink| backdrop(ink, request.viewport, &signal))
                        .transpose()
                        .and_then(|base| {
                            produce(&request, previous.as_ref(), source, &signal)
                                .map(|batch| (base, batch))
                        });
                    lexift_annotation::clear_render_cache();
                    (request, result)
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                this.current = None;
                if this.epoch != epoch || this.canvas.read(cx).revision() != revision {
                    this.start(cx);
                    return;
                }
                match tiles {
                    Ok((base, batch)) => {
                        if base.is_some() {
                            this.backdrop = base;
                        }
                        for (bounds, next) in batch {
                            let key = (bounds.left, bounds.top);
                            if let Some((_, old)) = this.tiles.remove(&key) {
                                cx.drop_image(old, None);
                            }
                            if let Some(next) = next {
                                this.tiles.insert(key, (bounds, next));
                            }
                        }
                        this.shown = Some(request);
                        cx.emit(ViewEvent::Ready { revision });
                    }
                    Err(_) => cx.emit(ViewEvent::Failed { revision }),
                }
                cx.notify();
            });
        });
        self.current = Some(Running {
            cancel,
            _task: task,
        });
    }
}

impl Render for AnnotationView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let origin = self.viewport.display;
        let scale = self.viewport.scale;
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .children(self.bitmaps().map(|(area, bitmap)| {
                img(bitmap.clone())
                    .absolute()
                    .left(px((area.left - origin.left) as f32 / scale))
                    .top(px((area.top - origin.top) as f32 / scale))
                    .w(px(area.width() as f32 / scale))
                    .h(px(area.height() as f32 / scale))
            }))
            .children(if self.viewport.recording == Some(RecordingLayer::Ink) {
                Vec::new()
            } else {
                self.handles(cx)
            })
            .children(if self.viewport.recording == Some(RecordingLayer::Ink) {
                None
            } else {
                self.inline_editor(cx)
            })
    }
}

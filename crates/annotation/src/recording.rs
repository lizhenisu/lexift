//! Video ink over a single authorized, tightly packed BGRA rectangle.
//! No native handle, full desktop, pointer, history image or screen reader
//! is required. A scene is immutable except for its bounded sampling cache.
use crate::{
    Error, Image, Raster, Rect, Result, Session,
    annotation_render::{self, mosaic_worker as worker},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

mod frame;
mod samples;
pub use frame::Frame;

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::new("Recording ink cancelled"))
    } else {
        Ok(())
    }
}

/// A complete document revision for one physical recording area. Construct
/// a new scene on document changes, never for each camera frame.
pub struct Scene {
    desktop: Option<Arc<Session>>,
    ink: Arc<Session>,
    region: Rect,
    scale: f32,
    plan: samples::Plan,
    last: Option<Arc<Frame>>,
}

impl Scene {
    /// Supply only the suspended desktop document and the current recording
    /// editor's try_recording_preview(). Document-local indices never intermix.
    pub fn new(
        desktop: Option<Arc<Session>>,
        ink: Arc<Session>,
        region: Rect,
        scale: f32,
    ) -> Result<Self> {
        let desktop = desktop.filter(|session| session.has_content());
        let plan = samples::Plan::new(desktop.as_deref(), &ink, region, scale)?;
        Ok(Self {
            desktop,
            ink,
            region,
            scale,
            plan,
            last: None,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.plan.cells.is_empty()
    }

    /// Whether any output pixels depend on the visible source this revision.
    pub fn is_dynamic(&self) -> bool {
        !self.plan.capture.regions.is_empty()
    }

    /// The input is the unmarked opaque recording rectangle in physical
    /// pixels. As in the video encoder, the fourth BGRA byte is unused.
    /// It is never retained. Only effect subregions are sampled and compared.
    /// Discard the frame on any error, including cancellation.
    pub fn render(&mut self, bgra: &[u8], cancel: &AtomicBool) -> Result<Arc<Frame>> {
        check(cancel)?;
        if bgra.len() != self.region.pixel_bytes()? {
            return Err(Error::new("Invalid recording source dimensions"));
        }
        let result = self.refresh(bgra, cancel);
        // Sampling may have stopped after overwriting only part of a crop.
        // No cache hit may acknowledge a failed or incomplete refresh.
        if result.is_err() {
            self.last = None;
        }
        result
    }

    fn refresh(&mut self, bgra: &[u8], cancel: &AtomicBool) -> Result<Arc<Frame>> {
        if !self.plan.refresh(self.region, bgra, cancel)?
            && let Some(last) = &self.last
        {
            check(cancel)?;
            return Ok(last.clone());
        }
        let frame = if self.is_empty() {
            Frame::new(self.region, Vec::new())
        } else {
            self.paint(cancel)?
        };
        check(cancel)?;
        let frame = Arc::new(frame);
        self.last = Some(frame.clone());
        Ok(frame)
    }

    fn effects(
        &self,
        session: &Arc<Session>,
        peer: worker::Peer<'_>,
        cancel: &AtomicBool,
    ) -> Result<worker::Frame> {
        let job = worker::Job {
            session: session.clone(),
            provisional_index: None,
            monitors: vec![(self.region, self.scale)],
            capture: self.plan.capture.clone(),
        };
        worker::process_with_peer(&job, &|| cancel.load(Ordering::Acquire), Some(peer))
            .ok_or(Error::new("Incomplete recording privacy effect"))
    }

    fn paint(&self, cancel: &AtomicBool) -> Result<Frame> {
        let upper = if self.ink.has_content() {
            worker::Peer::Recording(&self.ink)
        } else {
            worker::Peer::Solo
        };
        let desktop = self
            .desktop
            .as_ref()
            .map(|doc| {
                self.effects(doc, upper, cancel)
                    .map(|effects| (doc, effects))
            })
            .transpose()?;
        let lower = desktop.as_ref().map_or(worker::Peer::Solo, |(doc, frame)| {
            worker::Peer::Desktop(doc, frame)
        });
        let ink = self.effects(&self.ink, lower, cancel)?;
        let mut tiles = Vec::new();
        for cell in &self.plan.cells {
            check(cancel)?;
            let tile = cell.bounds;
            let previous = self.last.as_ref().and_then(|frame| frame.tile(tile));
            if self.last.is_some() && !cell.dynamic {
                tiles.extend(previous.cloned());
                continue;
            }
            let draw = |document: &Session, effects: &worker::Frame, peer| {
                annotation_render::render_export(
                    document,
                    tile,
                    self.scale,
                    worker::View {
                        peer: Some(peer),
                        ..effects.into()
                    },
                    &self.plan.capture,
                )
                .ok_or(Error::new("Incomplete recording layer"))
            };
            let layer = if let Some((doc, effects)) = desktop.as_ref().filter(|_| cell.desktop) {
                let mut base = draw(doc, effects, upper)?;
                if cell.ink {
                    let top = draw(&self.ink, &ink, lower)?;
                    merge(&mut base, &top);
                }
                base
            } else {
                draw(&self.ink, &ink, lower)?
            };
            if !layer.pixels().iter().any(|p| p.alpha() != 0) {
                continue;
            }
            let image = Raster {
                bounds: tile,
                pixels: layer.take(),
            }
            .into_image()?;
            tiles.push(match previous {
                Some(old) if **old == image => old.clone(),
                _ => Arc::new(image),
            });
        }
        Ok(Frame::new(self.region, tiles))
    }
}

fn merge(base: &mut Pixmap, top: &Pixmap) {
    base.draw_pixmap(
        0,
        0,
        top.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

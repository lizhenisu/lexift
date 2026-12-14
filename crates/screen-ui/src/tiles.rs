use gpui_kit::*;
use lexift_capture::{Frame, Rect};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

const SIDE: usize = 1024;

struct Tile {
    image: Arc<RenderImage>,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

/// Convert once off the UI thread. The raw RGBA source belongs to the host
/// and is retained only until output. Textures are explicitly retired.
#[derive(Clone)]
pub struct Surface {
    bounds: Rect,
    scale: f32,
    tiles: Arc<[Tile]>,
    state: Arc<AtomicU8>,
}

impl Surface {
    pub fn from_frame(frame: &Frame) -> Option<Self> {
        let bounds = frame.bounds();
        let width = bounds.width() as usize;
        let height = bounds.height() as usize;
        let mut tiles = Vec::new();
        for y in (0..height).step_by(SIDE) {
            let h = (height - y).min(SIDE);
            for x in (0..width).step_by(SIDE) {
                let w = (width - x).min(SIDE);
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(w * h * 4).ok()?;
                for row in y..y + h {
                    let start = (row * width + x) * 4;
                    bytes.extend_from_slice(&frame.rgba()[start..start + w * 4]);
                }
                for pixel in bytes.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2)
                }
                let rgba = image::RgbaImage::from_raw(w as u32, h as u32, bytes)?;
                let image = Arc::new(RenderImage::new([image::Frame::new(rgba)]));
                tiles.push(Tile { image, x, y, w, h });
            }
        }
        Some(Self {
            bounds,
            scale: frame.scale(),
            tiles: tiles.into(),
            state: Arc::default(),
        })
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn scale(&self) -> f32 {
        self.scale
    }
    pub fn presented(&self) -> bool {
        self.state.load(Ordering::Acquire) == 1
    }
    pub(super) fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let scale = window.scale_factor();
        let pixels = |n: usize| px(n as f32 / scale);
        let mut ok = true;
        for tile in self.tiles.iter() {
            let area = Bounds::new(
                bounds.origin + point(pixels(tile.x), pixels(tile.y)),
                size(pixels(tile.w), pixels(tile.h)),
            );
            ok &= window
                .paint_image(area, area, Corners::default(), tile.image.clone(), 0, false)
                .is_ok();
        }
        self.state.store(if ok { 1 } else { 2 }, Ordering::Release);
    }
    pub(super) fn retire(&self, cx: &mut App) {
        for tile in self.tiles.iter() {
            cx.drop_image(tile.image.clone(), None);
        }
    }
}

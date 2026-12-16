//! A size-independent texture made with the same coverage, falloff and
//! rounding functions as the encoder. Straight edges are constant-colour
//! runs. Stretching one atlas texel would interpolate neighbouring texels.
use super::*;
use lexift_capture::Raster;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Shape {
    pub radius: u32,
    pub effect: Option<Decoration>,
}
impl Shape {
    pub fn new(b: &Board) -> Option<(Rect, Shape)> {
        if b.multiple.is_some()
            || b.picking
            || b.selection.mode() != Mode::Rectangle
            || b.selection.mask().is_some()
        {
            return None;
        }
        let content = b.selection.confirmed()?;
        let radius = b.style.radius.min(rounding::limit(content));
        let effect = b.style.effect();
        (radius > 0 || effect.is_some()).then_some((content, Self { radius, effect }))
    }
    fn margins(self) -> (i32, i32) {
        (
            self.radius as i32,
            self.effect.map_or(0, |e| e.strength.into()),
        )
    }
    fn raster(self, stop: &AtomicBool) -> Option<Raster> {
        let (r, p) = self.margins();
        let side = 2 * r + 1;
        let content = Rect::new(0, 0, side, side);
        let bounds = Rect::new(-p, -p, side + p, side + p);
        let n = bounds.width() as usize;
        let mut coverage = vec![0; n * n * 4];
        let mut dark = vec![0; n * n * 4];
        for y in p..p + side {
            if stop.load(Ordering::Acquire) {
                return None;
            }
            for x in p..p + side {
                let i = (y as usize * n + x as usize) * 4;
                coverage[i + 3] = 255;
                // Premultiplied representation of scene::Paint's 0x1010286c.
                dark[i..i + 4].copy_from_slice(&[7, 7, 17, 108]);
            }
        }
        let mut pixels = coverage.clone();
        if let Some(effect) = self.effect {
            effect
                .preview(&mut pixels, &dark, bounds, content, self.radius, stop)
                .ok()?;
        } else {
            rounding::apply(&mut pixels, bounds, content, self.radius, Some(&dark), stop).ok()?;
        }
        rounding::apply(&mut coverage, bounds, content, self.radius, None, stop).ok()?;
        // GPU will composite over the actual uncut selection. Remove the
        // selected black sample's opacity; its colour contribution was zero.
        for (out, mask) in pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(coverage.as_chunks::<4>().0)
        {
            out[3] = out[3].saturating_sub(mask[3]);
        }
        Some(Raster { bounds, pixels })
    }
    fn build(self, stop: &AtomicBool) -> Option<Tiles> {
        let mut image = self.raster(stop)?.into_image().ok()?;
        let mut pieces = Vec::with_capacity(4);
        let n = image.width() as usize;
        let mid = n / 2;
        let mut bands: Vec<(i32, i32, [u8; 4])> = vec![];
        let pixels = image.pixels.as_chunks::<4>().0;
        for row in 0..self.margins().1 {
            let color = pixels[row as usize * n + mid];
            if color[3] == 0 {
                continue;
            }
            if let Some((_, end, last)) = bands.last_mut()
                && *end == row
                && *last == color
            {
                *end += 1;
            } else {
                bands.push((row, row + 1, color));
            }
        }
        for rgba in image.pixels.as_chunks_mut::<4>().0 {
            rgba.swap(0, 2)
        }
        let offsets = [0, mid, mid + 1, n];
        for y in [0, 2] {
            for x in [0, 2] {
                if stop.load(Ordering::Acquire) {
                    return None;
                }
                let w = offsets[x + 1] - offsets[x];
                let h = offsets[y + 1] - offsets[y];
                let mut data = Vec::with_capacity(w * h * 4);
                for j in offsets[y]..offsets[y + 1] {
                    let i = 4 * (j * n + offsets[x]);
                    data.extend_from_slice(&image.pixels[i..i + 4 * w]);
                }
                if data.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                    continue;
                }
                let buffer = image::RgbaImage::from_raw(w as u32, h as u32, data)?;
                pieces.push((
                    x,
                    y,
                    Arc::new(RenderImage::new([image::Frame::new(buffer)])),
                ));
            }
        }
        Some(Tiles {
            shape: self,
            pieces,
            bands: bands.into(),
        })
    }
}
#[derive(Clone)]
pub(super) struct Tiles {
    shape: Shape,
    pieces: Vec<(usize, usize, Arc<RenderImage>)>,
    bands: Arc<[(i32, i32, [u8; 4])]>,
}
impl Tiles {
    fn retire(self, cx: &mut App) {
        for (_, _, texture) in self.pieces {
            cx.drop_image(texture, None)
        }
    }
    pub fn paint(&self, content: Rect, space: Space, w: &mut Window) {
        let (r, p) = self.shape.margins();
        let xs = [
            content.left.saturating_sub(p),
            content.left + r,
            content.right - r,
            content.right.saturating_add(p),
        ];
        let ys = [
            content.top.saturating_sub(p),
            content.top + r,
            content.bottom - r,
            content.bottom.saturating_add(p),
        ];
        for &(first, end, color) in self.bands.iter() {
            for part in [
                Rect::new(xs[0] + first, ys[1], xs[0] + end, ys[2]),
                Rect::new(xs[3] - end, ys[1], xs[3] - first, ys[2]),
                Rect::new(xs[1], ys[0] + first, xs[2], ys[0] + end),
                Rect::new(xs[1], ys[3] - end, xs[2], ys[3] - first),
            ] {
                if let Some(clip) = part.intersection(space.bounds) {
                    w.paint_quad(fill(space.area(clip), rgba(u32::from_be_bytes(color))));
                }
            }
        }
        for (x, y, texture) in &self.pieces {
            let part = Rect::new(xs[*x], ys[*y], xs[*x + 1], ys[*y + 1]);
            if let Some(clip) = part.intersection(space.bounds) {
                let _ = w.paint_image(
                    space.area(clip),
                    space.area(part),
                    Corners::default(),
                    texture.clone(),
                    0,
                    false,
                );
            }
        }
    }
}

struct Job {
    key: Shape,
    stop: Arc<AtomicBool>,
    _task: Task<()>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}
#[derive(Default)]
pub(super) struct Cache {
    next: Option<Shape>,
    tiles: Option<Tiles>,
    job: Option<Job>,
}
impl Cache {
    pub fn retire(&mut self, cx: &mut App) {
        if let Some(tiles) = self.tiles.take() {
            tiles.retire(cx)
        }
        self.job = None;
    }
    pub fn get(&self, key: Shape) -> Option<Tiles> {
        self.tiles
            .as_ref()
            .filter(|tiles| tiles.shape == key)
            .cloned()
    }
    pub fn refresh(&mut self, next: Option<Shape>, cx: &mut Context<Controls>) {
        self.next = next;
        if let Some(job) = &self.job {
            if Some(job.key) != next {
                job.stop.store(true, Ordering::Release)
            }
            return;
        }
        if self.tiles.as_ref().map(|t| t.shape) == next {
            return;
        }
        self.retire(cx);
        let Some(key) = next else { return };
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        let task = cx.spawn(async move |owner, cx| {
            let prepared = cx.background_spawn(async move { key.build(&worker) }).await;
            let _ = owner.update(cx, |view, cx| {
                let cache = &mut view.cache;
                let cancelled = cache
                    .job
                    .as_ref()
                    .is_some_and(|job| job.stop.load(Ordering::Acquire));
                cache.job = None;
                if Some(key) == cache.next && !cancelled {
                    cache.tiles = prepared;
                } else {
                    cache.refresh(cache.next, cx);
                }
                cx.notify();
            });
        });
        self.job = Some(Job {
            key,
            stop,
            _task: task,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{AtomicBool, Decoration, Shape};
    use lexift_capture::decoration::Kind;
    #[test]
    fn straight_border_has_one_unfiltered_full_opacity_run() {
        let key = Shape {
            radius: 5,
            effect: Some(Decoration {
                kind: Kind::Border,
                strength: 49,
                rgb: [48, 163, 213],
            }),
        };
        let pieces = key.build(&AtomicBool::new(false)).unwrap();
        assert_eq!(pieces.pieces.len(), 4);
        assert_eq!(pieces.bands.as_ref(), &[(0, 49, [48, 163, 213, 255])]);
    }
    #[test]
    fn physical_edges_are_bounded_and_the_center_stays_transparent() {
        for kind in [Kind::Border, Kind::Shadow] {
            let key = Shape {
                radius: 256,
                effect: Some(Decoration {
                    kind,
                    strength: 50,
                    rgb: [64, 71, 200],
                }),
            };
            let img = key.raster(&AtomicBool::new(false)).unwrap();
            assert_eq!(img.bounds.width(), 613);
            assert_eq!(img.pixels[(306 * 613 + 306) * 4 + 3], 0);
            assert!(img.pixels[(49 * 613 + 306) * 4 + 3] > 0);
            assert!(key.build(&AtomicBool::new(true)).is_none());
        }
    }
}

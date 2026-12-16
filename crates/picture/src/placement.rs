//! Physical content geometry. Shadow margins never affect hit testing, the
//! image-to-screen mapping or the center carried across odd/even transforms.
use crate::{Error, Image, PreciseViewport, Rect, Result, check};
use std::sync::atomic::AtomicBool;

pub const ZOOM_PRESETS: [u16; 6] = [25, 50, 75, 100, 150, 200];
pub const SMALL_PIN_EDGE: u32 = 24;
pub const MAX_VIEW_PIXELS: u64 = 16_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub area: Rect,
    pub scale: f64,
    pub inset: u32,
    pub max_edge: u32,
    pub max_pixels: u64,
}
impl Screen {
    pub fn new(area: Rect, scale: f64) -> Self {
        Self {
            area,
            scale,
            inset: 0,
            max_edge: 16_384,
            max_pixels: MAX_VIEW_PIXELS,
        }
    }
    fn valid(self) -> Result<()> {
        if !self.area.valid()
            || !(0.25..=16.).contains(&self.scale)
            || self.inset > 256
            || self.max_pixels == 0
            || self.max_edge == 0
            || [
                self.area.left,
                self.area.right,
                self.area.top,
                self.area.bottom,
            ]
            .iter()
            .any(|p| p.unsigned_abs() > (i32::MAX / 4) as u32)
        {
            return Err(Error::InvalidSize);
        }
        Ok(())
    }
    fn accepts(self, r: Rect) -> bool {
        let w = u64::from(r.width()) + u64::from(self.inset) * 2;
        let h = u64::from(r.height()) + u64::from(self.inset) * 2;
        w <= self.max_edge.into()
            && h <= self.max_edge.into()
            && w * h <= self.max_pixels.min(MAX_VIEW_PIXELS)
    }
    fn center(self) -> [f64; 2] {
        center(self.area)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    source: [u32; 2],
    bounds: Rect,
    center: [f64; 2],
    scale: f64,
    screen: Screen,
}
fn center(r: Rect) -> [f64; 2] {
    [
        f64::from(r.left) + f64::from(r.width()) / 2.,
        f64::from(r.top) + f64::from(r.height()) / 2.,
    ]
}
impl Placement {
    pub fn fit(size: [u32; 2], screen: Screen) -> Result<Self> {
        screen.valid()?;
        if size.contains(&0) || u64::from(size[0]) * u64::from(size[1]) > crate::MAX_PIXELS {
            return Err(Error::InvalidSize);
        }
        let margin = 2. * f64::from(screen.inset) + 16. * screen.scale;
        let scale = ((f64::from(screen.area.width()) - margin) / f64::from(size[0]))
            .min((f64::from(screen.area.height()) - margin) / f64::from(size[1]))
            .clamp(f64::MIN_POSITIVE, 1.);
        let mut zoom = scale;
        if Self::place(size, screen.center(), zoom, screen).is_err() {
            let (mut low, mut high) = (0., scale);
            for _ in 0..48 {
                let mid = (low + high) * 0.5;
                if Self::place(size, screen.center(), mid, screen).is_ok() {
                    low = mid
                } else {
                    high = mid
                }
            }
            zoom = low;
        }
        Self::place(size, screen.center(), zoom, screen)
    }
    fn place(size: [u32; 2], mut at: [f64; 2], scale: f64, screen: Screen) -> Result<Self> {
        screen.valid()?;
        if size.contains(&0)
            || !scale.is_finite()
            || scale <= 0.
            || at.iter().any(|x| !x.is_finite())
        {
            return Err(Error::InvalidSize);
        }
        let scale = scale.max(1. / f64::from(size[0].max(size[1])));
        let extent = size.map(|side| (f64::from(side) * scale).round().max(1.));
        if extent.iter().any(|n| *n > f64::from(i32::MAX / 4)) {
            return Err(Error::TooLarge);
        }
        let work = [screen.area.width(), screen.area.height()].map(f64::from);
        let origin = [screen.area.left, screen.area.top].map(f64::from);
        let mut left_top = [0i32; 2];
        for i in 0..2 {
            let grip = (64. * screen.scale)
                .round()
                .max(1.)
                .min(work[i])
                .min(extent[i]);
            let pos = (at[i] - extent[i] / 2.).round();
            let next = pos.clamp(origin[i] - extent[i] + grip, origin[i] + work[i] - grip);
            if pos != next {
                at[i] = next + extent[i] / 2.;
            }
            left_top[i] = next as i32;
        }
        let [x, y] = left_top;
        let bounds = Rect::new(x, y, x + extent[0] as i32, y + extent[1] as i32);
        if !screen.accepts(bounds) {
            return Err(Error::OutOfMemory);
        }
        Ok(Self {
            source: size,
            bounds,
            center: at,
            scale,
            screen,
        })
    }
    pub fn bounds(self) -> Rect {
        self.bounds
    }
    pub fn zoom(self) -> f64 {
        self.scale
    }
    pub fn center(self) -> [f64; 2] {
        self.center
    }
    pub fn screen(self) -> Screen {
        self.screen
    }
    pub fn source_size(self) -> [u32; 2] {
        self.source
    }
    pub fn requires_small_pin_confirmation(self) -> bool {
        self.source.into_iter().min().unwrap_or(0) < SMALL_PIN_EDGE
    }
    pub fn preset(self, percent: u16) -> Result<Self> {
        if !ZOOM_PRESETS.contains(&percent) {
            return Err(Error::InvalidSize);
        }
        Self::place(
            self.source,
            self.center,
            f64::from(percent) / 100.,
            self.screen,
        )
    }
    pub fn wheel(self, point: [f64; 2], steps: i32) -> Result<Self> {
        if steps == 0 {
            return Ok(self);
        }
        let ratio = 1.1_f64.powi(steps.clamp(-128, 128));
        let desired = self.scale * ratio;
        let at = std::array::from_fn(|i| point[i] + (self.center[i] - point[i]) * ratio);
        Self::place(self.source, at, desired, self.screen)
    }
    pub fn moved(self, dx: i32, dy: i32, screen: Screen) -> Result<Self> {
        Self::place(
            self.source,
            [
                self.center[0] + f64::from(dx),
                self.center[1] + f64::from(dy),
            ],
            self.scale,
            screen,
        )
    }
    pub fn rehome(self, screen: Screen) -> Result<Self> {
        if self.bounds.intersection(screen.area).is_none() {
            return Self::place(self.source, screen.center(), self.scale, screen)
                .or_else(|_| Self::fit(self.source, screen));
        }
        Self::place(self.source, self.center, self.scale, screen)
            .or_else(|_| Self::fit(self.source, screen))
    }
    pub(crate) fn reframe(self, size: [u32; 2], keep_origin: bool) -> Result<Self> {
        let at = if keep_origin {
            [
                f64::from(self.bounds.left)
                    + (f64::from(size[0]) * self.scale).round().max(1.) / 2.,
                f64::from(self.bounds.top) + (f64::from(size[1]) * self.scale).round().max(1.) / 2.,
            ]
        } else {
            self.center
        };
        Self::place(size, at, self.scale, self.screen)
    }
}

/// A high-resolution wheel may contribute less than one full step.
#[derive(Clone, Copy, Default)]
pub struct Wheel(f64);
impl Wheel {
    pub fn add_delta(&mut self, delta: f64) -> i32 {
        if !delta.is_finite() {
            return 0;
        }
        self.0 += delta.clamp(-7680., 7680.);
        let steps = (self.0 / 60.).trunc().clamp(-128., 128.);
        self.0 -= steps * 60.;
        steps as i32
    }
    pub fn reset(&mut self) {
        self.0 = 0.
    }
}

/// Sample visible physical points directly. Never allocate a bitmap at the
/// magnified source resolution, even on a very long pin.
pub fn raster_view(
    image: &Image,
    view: &PreciseViewport,
    origin: [f64; 2],
    cancel: &AtomicBool,
) -> Result<Image> {
    check(cancel)?;
    image.validate().map_err(|_| Error::InvalidSource)?;
    sample(
        &image.pixels,
        image.width() as usize,
        [image.width(), image.height()],
        view,
        origin,
        cancel,
    )
}

/// For a plain image or a plain crop, read the frozen rows directly. Large
/// transformed documents are recomposed transiently. No full-size preview
/// allocation survives the request.
pub fn raster_snapshot(
    snapshot: &crate::Snapshot,
    marks: bool,
    view: &PreciseViewport,
    cancel: &AtomicBool,
) -> Result<Image> {
    check(cancel)?;
    let session = snapshot.session();
    let rect = snapshot.visible();
    if let [frame] = snapshot.frozen().frames()
        && frame.bounds().contains_rect(rect)
        && (!marks || !session.has_content())
        && session.image_cursor.is_none()
        && session.image_mask.is_none()
        && session.image_corner_radius == 0
        && session.screenshot_decoration.is_none()
        && session.image_orientation == crate::Orientation::identity()
        && session.image_color == Default::default()
        && session.image_scale == Default::default()
    {
        let stride = frame.bounds().width() as usize;
        let skip = (rect.top - frame.bounds().top) as usize * stride
            + (rect.left - frame.bounds().left) as usize;
        return sample(
            &frame.rgba()[skip * 4..],
            stride,
            [rect.width(), rect.height()],
            view,
            [0., 0.],
            cancel,
        );
    }
    let rendered = snapshot.render_visible(marks, cancel)?;
    raster_view(&rendered, view, [0., 0.], cancel)
}

fn sample(
    source: &[u8],
    stride: usize,
    span: [u32; 2],
    view: &PreciseViewport,
    origin: [f64; 2],
    cancel: &AtomicBool,
) -> Result<Image> {
    let [w, h] = view.size.map(|s| s.round() as u32);
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > MAX_VIEW_PIXELS
        || !view.scale.is_finite()
        || view.scale <= 0.
        || view
            .offset
            .iter()
            .chain(&origin)
            .chain(&view.content)
            .any(|value| !value.is_finite())
    {
        return Err(Error::InvalidSize);
    }
    let bounds = Rect::new(0, 0, w as i32, h as i32);
    let mut pixels = vec![0; bounds.pixel_bytes().map_err(|_| Error::TooLarge)?];
    let axis = |n: u32, i: usize, span: u32| {
        let pos = (f64::from(n) + 0.5 - view.offset[i]) / view.scale;
        (pos >= view.content[i]
            && pos < view.content[i + 2]
            && pos >= origin[i]
            && pos < origin[i] + f64::from(span))
        .then(|| (pos - origin[i]).floor() as usize)
    };
    // Resolve a screen column once across every row. Keep extremely
    // narrow-by-tall or degenerate host sizes within a fixed table budget.
    let columns = (w <= 65536).then(|| (0..w).map(|x| axis(x, 0, span[0])).collect::<Vec<_>>());
    for y in 0..h {
        check(cancel)?;
        let Some(iy) = axis(y, 1, span[1]) else {
            continue;
        };
        for x in 0..w {
            if x % 16384 == 0 {
                check(cancel)?
            }
            let Some(ix) = columns
                .as_ref()
                .map_or_else(|| axis(x, 0, span[0]), |table| table[x as usize])
            else {
                continue;
            };
            let offset = (iy * stride + ix) * 4;
            let at = ((y * w + x) * 4) as usize;
            pixels[at..at + 4].copy_from_slice(&source[offset..offset + 4]);
        }
    }
    Ok(Image { bounds, pixels })
}

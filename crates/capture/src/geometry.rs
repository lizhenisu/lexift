/// A point in physical virtual-screen coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub fn offset(self, delta: Self) -> Self {
        Self {
            x: self.x.saturating_add(delta.x),
            y: self.y.saturating_add(delta.y),
        }
    }
}

/// A rectangle in physical virtual-screen coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
    pub fn width(self) -> u32 {
        self.right.saturating_sub(self.left).max(0) as u32
    }
    pub fn height(self) -> u32 {
        self.bottom.saturating_sub(self.top).max(0) as u32
    }
    pub fn valid(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }
    pub fn intersection(self, other: Self) -> Option<Self> {
        let b = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        b.valid().then_some(b)
    }
    pub fn contains_rect(self, other: Self) -> bool {
        other.valid()
            && self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
    pub fn pixel_bytes(self) -> crate::Result<usize> {
        let pixels = u64::from(self.width()) * u64::from(self.height());
        if !(1..=crate::MAX_PIXELS).contains(&pixels) {
            return Err(crate::Error::new("Invalid image size"));
        }
        Ok((pixels * 4) as usize)
    }
    pub fn contains(self, point: Point) -> bool {
        self.left <= point.x && point.x < self.right && self.top <= point.y && point.y < self.bottom
    }

    pub fn offset(self, delta: Point) -> Self {
        Self {
            left: self.left.saturating_add(delta.x),
            top: self.top.saturating_add(delta.y),
            right: self.right.saturating_add(delta.x),
            bottom: self.bottom.saturating_add(delta.y),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Bounds {
    pub fn from_corners(a: (f32, f32), b: (f32, f32)) -> Self {
        Self {
            left: a.0.min(b.0),
            top: a.1.min(b.1),
            right: a.0.max(b.0),
            bottom: a.1.max(b.1),
        }
    }

    pub fn width(self) -> f32 {
        self.right - self.left
    }
    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
    pub fn center(self) -> (f32, f32) {
        ((self.left + self.right) / 2., (self.top + self.bottom) / 2.)
    }
    pub fn moved(self, dx: f32, dy: f32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }
    pub fn resized(self, handle: usize, point: (f32, f32)) -> Self {
        let (mut l, mut t, mut r, mut b) = (self.left, self.top, self.right, self.bottom);
        if matches!(handle, 0 | 3 | 5) {
            l = point.0.min(r - 2.);
        }
        if matches!(handle, 2 | 4 | 7) {
            r = point.0.max(l + 2.);
        }
        if matches!(handle, 0..=2) {
            t = point.1.min(b - 2.);
        }
        if matches!(handle, 5..=7) {
            b = point.1.max(t + 2.);
        }
        Self {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }
    pub fn handles(self) -> [(f32, f32); 8] {
        let x = (self.left + self.right) / 2.;
        let y = (self.top + self.bottom) / 2.;
        [
            (self.left, self.top),
            (x, self.top),
            (self.right, self.top),
            (self.left, y),
            (self.right, y),
            (self.left, self.bottom),
            (x, self.bottom),
            (self.right, self.bottom),
        ]
    }
}

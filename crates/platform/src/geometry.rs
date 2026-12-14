/// Physical desktop bounds. The virtual desktop can extend left or above (0, 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn x(self) -> i32 {
        self.x
    }
    pub const fn y(self) -> i32 {
        self.y
    }
    pub const fn width(self) -> i32 {
        self.width
    }
    pub const fn height(self) -> i32 {
        self.height
    }
}

/// A snapshot, sampled afresh when a window is invoked. No OS handle is retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub(super) bounds: Rect,
    pub(super) work_area: Rect,
    pub(super) dpi: u32,
    pub(super) primary: bool,
}

impl Monitor {
    pub fn bounds(self) -> Rect {
        self.bounds
    }
    pub fn work_area(self) -> Rect {
        self.work_area
    }
    pub fn dpi(self) -> u32 {
        self.dpi
    }
    pub fn is_primary(self) -> bool {
        self.primary
    }

    /// Center a size in DIPs horizontally inside the physical work area.
    /// `top_ratio` measures the fraction of *unused* height above the window,
    /// from 0 (flush with top) through 0.5 (center) to 1 (flush with bottom).
    pub fn position(self, width_dip: i32, height_dip: i32, top_ratio: f32) -> Rect {
        let work = self.work_area;
        // Round once, after scaling dimensions. The desktop origin is already physical.
        let scaled = |dip: i32, available: i32| {
            let pixels = (i64::from(dip) * i64::from(self.dpi) + 48) / 96;
            pixels.clamp(1, i64::from(available)) as i32
        };
        let width = scaled(width_dip, work.width);
        let height = scaled(height_dip, work.height);
        let top = (f64::from(work.height - height) * f64::from(top_ratio.clamp(0., 1.))).round();
        Rect::new(
            work.x + (work.width - width) / 2,
            work.y + top as i32,
            width,
            height,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Monitor = Monitor {
        bounds: Rect::new(-1920, -140, 1920, 1080),
        work_area: Rect::new(-1880, -100, 1880, 1040),
        dpi: 120,
        primary: false,
    };

    #[test]
    fn scales_dimensions_only_and_avoids_top_and_left_taskbars() {
        assert_eq!(
            DISPLAY.position(640, 320, 0.25),
            Rect::new(-1340, 60, 800, 400)
        );
        let unscaled = Monitor { dpi: 96, ..DISPLAY };
        assert_eq!(
            unscaled.position(640, 320, 0.25),
            Rect::new(-1260, 80, 640, 320)
        );
    }

    #[test]
    fn clamps_oversized_surfaces_and_extreme_ratios() {
        assert_eq!(DISPLAY.position(i32::MAX, 1000, 0.5), DISPLAY.work_area());
        assert_eq!(DISPLAY.position(10, 10, -1.).y(), -100);
        let bottom = DISPLAY.position(10, 10, 2.);
        assert_eq!(bottom.height(), 13);
        assert_eq!(bottom.y() + bottom.height(), 940);
        assert_eq!(DISPLAY.position(0, -1, 0.).height(), 1);
    }
}

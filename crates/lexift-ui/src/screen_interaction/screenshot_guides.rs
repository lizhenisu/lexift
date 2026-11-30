//! Alignment feedback in physical desktop coordinates, shared by both screenshot hosts.
use lexift_core::domain::geometry::{Point, Rect};
use slint::winit_030::winit::{
    event::KeyEvent,
    keyboard::{Key, NamedKey},
};

pub(crate) struct ModifierTap<T>(Option<T>);

impl<T> Default for ModifierTap<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: PartialEq> ModifierTap<T> {
    /// Modified shortcuts and crop drags must not be interpreted as modifier taps.
    pub(crate) fn update(
        &mut self,
        event: &KeyEvent,
        modifier: NamedKey,
        context: impl FnOnce() -> Option<T>,
    ) -> bool {
        if event.logical_key != Key::Named(modifier) {
            if event.state.is_pressed() {
                self.0 = None;
            }
            return false;
        }
        if event.state.is_pressed() {
            if !event.repeat {
                self.0 = context();
            }
            false
        } else {
            self.0
                .take()
                .is_some_and(|pressed| context().as_ref() == Some(&pressed))
        }
    }
}

pub(crate) fn lines(host: Rect, point: Point, crop: Option<Rect>, centers: bool) -> Vec<Rect> {
    let mut lines = Vec::with_capacity(12);
    let mut clip = |line: Rect| {
        let r = Rect {
            left: line.left.max(host.left),
            top: line.top.max(host.top),
            right: line.right.min(host.right),
            bottom: line.bottom.min(host.bottom),
        };
        if r.left < r.right && r.top < r.bottom {
            lines.push(r);
        }
    };
    let vertical = |x: i32, top, bottom| Rect {
        left: x,
        top,
        right: x.saturating_add(1),
        bottom,
    };
    let horizontal = |y: i32, left, right| Rect {
        left,
        top: y,
        right,
        bottom: y.saturating_add(1),
    };
    if let Some(c) = crop.filter(|c| c.left < c.right && c.top < c.bottom) {
        for x in [c.left, c.right - 1] {
            if x != point.x {
                clip(vertical(x, host.top, c.top));
                clip(vertical(x, c.bottom, host.bottom));
            }
        }
        for y in [c.top, c.bottom - 1] {
            if y != point.y {
                clip(horizontal(y, host.left, c.left));
                clip(horizontal(y, c.right, host.right));
            }
        }
        if centers {
            let x = c.left.midpoint(c.right);
            let y = c.top.midpoint(c.bottom);
            if x != point.x {
                clip(vertical(x, c.top, c.bottom));
            }
            if y != point.y {
                clip(horizontal(y, c.left, c.right));
            }
        }
    }
    clip(vertical(point.x, host.top, host.bottom));
    clip(horizontal(point.y, host.left, host.right));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guides_project_across_displays_and_use_the_unclipped_crop_center() {
        let host = Rect {
            left: -200,
            top: -80,
            right: 0,
            bottom: 150,
        };
        let crop = Rect {
            left: -100,
            top: 0,
            right: 50,
            bottom: 100,
        };
        let point = Point { x: 12, y: 74 };
        let result = lines(host, point, Some(crop), true);
        assert!(result.contains(&Rect {
            left: -25,
            top: 0,
            right: -24,
            bottom: 100
        }));
        assert!(result.contains(&Rect {
            left: -100,
            top: -80,
            right: -99,
            bottom: 0
        }));
        assert!(result.contains(&Rect {
            left: -200,
            top: 74,
            right: 0,
            bottom: 75
        }));
        assert!(result.iter().all(|r| r.left >= host.left
            && r.top >= host.top
            && r.right <= host.right
            && r.bottom <= host.bottom));
        assert_eq!(
            lines(host, point, Some(crop), false).len(),
            result.len() - 2
        );
    }
}

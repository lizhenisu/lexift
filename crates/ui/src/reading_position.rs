//! Keep the reading position when a window crosses monitor boundaries.
use gpui_kit::{Pixels, ScrollHandle, Size, Window, point, px};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Anchor {
    #[default]
    Start,
    Offset(Pixels),
    End,
}

impl Anchor {
    // GPUI clamps to the previous frame's range. Windows can briefly
    // report a taller viewport during WM_DPICHANGED, including a frame
    // where everything fits. A clamped offset is not a new scroll intent.
    fn observed(self, from_top: Pixels, limit: Pixels) -> Self {
        let zero = Pixels::ZERO;
        if limit <= zero {
            return self;
        }
        let value = from_top.clamp(zero, limit);
        if let Self::Offset(wanted) = self
            && wanted > limit
            && value == limit
        {
            return self;
        }
        if value == zero {
            Self::Start
        } else if value == limit {
            Self::End
        } else {
            Self::Offset(value)
        }
    }
}

/// Owns the scroll handle for one independent reading surface. An outer
/// settings page cannot restore the offset of a nested scrolling region.
#[derive(Default)]
pub struct ReadingPosition {
    handle: ScrollHandle,
    anchor: Anchor,
    viewport: Option<(Size<Pixels>, f32, Pixels)>,
}

impl ReadingPosition {
    /// Forget a previous page's anchor and any pending scroll-to-end request
    /// before showing a different form or a validation error at the top.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Attach the returned handle to both the viewport and its scrollbar.
    /// Normal re-renders leave the current scroll gesture alone.
    pub fn before_layout(&mut self, window: &Window) -> &ScrollHandle {
        let size = (
            window.viewport_size(),
            window.scale_factor(),
            window.rem_size(),
        );
        if self.viewport.replace(size) == Some(size) {
            return &self.handle;
        }
        self.anchor = self
            .anchor
            .observed(-self.handle.offset().y, self.handle.max_offset().y);
        match self.anchor {
            Anchor::Start => {}
            Anchor::Offset(value) => self.handle.set_offset(point(px(0.), -value)),
            Anchor::End => self.handle.scroll_to_bottom(),
        }
        &self.handle
    }
}

#[cfg(test)]
mod tests {
    use super::{Anchor, px};

    #[test]
    fn moving_to_a_roomier_screen_and_back_keeps_the_end_in_view() {
        let end = Anchor::Start.observed(px(47.), px(47.));
        assert_eq!(end, Anchor::End);
        assert_eq!(end.observed(px(0.), px(0.)), end);
        assert_eq!(end.observed(px(25.), px(25.)), end);
        assert_eq!(end.observed(px(12.), px(25.)), Anchor::Offset(px(12.)));
        assert_eq!(end.observed(px(0.), px(25.)), Anchor::Start);
    }

    #[test]
    fn a_temporarily_clamped_middle_position_can_be_restored_or_replaced() {
        let middle = Anchor::Start.observed(px(42.), px(54.));
        assert_eq!(middle, Anchor::Offset(px(42.)));
        assert_eq!(middle.observed(px(0.), px(0.)), middle);
        assert_eq!(middle.observed(px(29.), px(29.)), middle);
        assert_eq!(middle.observed(px(14.), px(29.)), Anchor::Offset(px(14.)));
        assert_eq!(middle.observed(px(0.), px(29.)), Anchor::Start);
    }
}

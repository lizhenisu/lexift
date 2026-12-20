use super::Canvas;
use gpui_kit::CursorStyle;
use lexift_annotation::PointerRole;

impl Canvas {
    pub fn pointer_style(&self, at: (f32, f32), scale: f32) -> CursorStyle {
        pointer_style(self.editor().pointer_role(at, scale), self.dragging())
    }
}

pub fn pointer_style(role: PointerRole, held: bool) -> CursorStyle {
    use CursorStyle::*;
    match role {
        PointerRole::Idle => Arrow,
        PointerRole::Draw => Crosshair,
        PointerRole::Move if held => ClosedHand,
        PointerRole::Move => OpenHand,
        PointerRole::Action | PointerRole::Radius => PointingHand,
        PointerRole::Resize([0, _]) => ResizeUpDown,
        PointerRole::Resize([_, 0]) => ResizeLeftRight,
        PointerRole::Resize([x, y]) if x.signum() == y.signum() => ResizeUpLeftDownRight,
        PointerRole::Resize(_) => ResizeUpRightDownLeft,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_annotation::image_transform::Orientation;
    #[test]
    fn cursor_follows_displayed_crop_edges_and_mirrors() {
        for view in Orientation::ALL {
            let [a, b, c, d] = view.matrix();
            for x in -1_i8..=1 {
                for y in -1_i8..=1 {
                    let role = PointerRole::axes(Some([x, y])).oriented(view);
                    let (u, v) = (i32::from(x), i32::from(y));
                    let screen = match (a * u + b * v, c * u + d * v) {
                        (0, 0) => CursorStyle::ClosedHand,
                        (0, _) => CursorStyle::ResizeUpDown,
                        (_, 0) => CursorStyle::ResizeLeftRight,
                        (dx, dy) if dx == dy => CursorStyle::ResizeUpLeftDownRight,
                        _ => CursorStyle::ResizeUpRightDownLeft,
                    };
                    assert_eq!(pointer_style(role, true), screen);
                }
            }
        }
        assert_eq!(
            pointer_style(PointerRole::Move, false),
            CursorStyle::OpenHand
        );
        assert_eq!(
            pointer_style(PointerRole::Draw, false),
            CursorStyle::Crosshair
        );
    }
}

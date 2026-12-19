//! Hit testing and drag feedback share the same document, tool filter and
//! pointer capture. No mutation or rasterization is needed for a cursor.
use super::{Capture, Editor, Extra, Hit, Kind, Object, Position, Tool, valid};
use crate::{annotation_erase::RectangleEraseHit, image_transform::Orientation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerRole {
    Idle,
    Draw,
    Move,
    Resize([i8; 2]),
    Action,
    Radius,
}

impl PointerRole {
    pub fn axes(axes: Option<[i8; 2]>) -> Self {
        match axes {
            None => Self::Draw,
            Some([0, 0]) => Self::Move,
            Some(xy) => Self::Resize(xy),
        }
    }

    /// Apply the same orthogonal transform as the image renderer.
    pub fn oriented(self, view: Orientation) -> Self {
        let Self::Resize([x, y]) = self else {
            return self;
        };
        let [a, b, c, d] = view.matrix();
        let (x, y) = (i32::from(x.signum()), i32::from(y.signum()));
        Self::Resize([(a * x + b * y) as i8, (c * x + d * y) as i8])
    }

    fn box_handle(index: usize) -> Self {
        Self::Resize(match index % 8 {
            0 | 7 => [1, 1],
            2 | 5 => [1, -1],
            1 | 6 => [0, 1],
            _ => [1, 0],
        })
    }

    fn erase(hit: Option<RectangleEraseHit>) -> Self {
        match hit {
            Some(RectangleEraseHit::Body) => Self::Move,
            Some(RectangleEraseHit::Handle(n)) if n >= 8 => Self::Radius,
            Some(RectangleEraseHit::Handle(n)) => Self::box_handle(n),
            None => Self::Draw,
        }
    }

    fn handle(object: &Object, index: usize) -> Self {
        match (object.kind, index) {
            (Kind::Text, 3) => {
                let Extra::Text(text) = &object.extra else {
                    return Self::Action;
                };
                // The lower-right size control rotates with upright glyphs.
                let steps = (text.rotation / std::f32::consts::FRAC_PI_4).round() as i32;
                let axes = match steps.rem_euclid(4) {
                    0 => [1, 1],
                    1 => [0, 1],
                    2 => [1, -1],
                    _ => [1, 0],
                };
                Self::Resize(axes).oriented(object.image_basis)
            }
            (Kind::Text, 5) | (Kind::Sequence, 6) | (Kind::HighlightLine | Kind::Arrow, _) => {
                Self::Resize([0, 1])
            }
            (Kind::Text, 4) | (Kind::Sequence, 5) | (Kind::Polyline, _) => Self::Move,
            (Kind::Text | Kind::Sequence, _) => Self::Action,
            (Kind::HighlightRectangle | Kind::MosaicArea | Kind::StickerArea, 8..) => Self::Radius,
            _ => Self::box_handle(index),
        }
    }
}

impl Editor {
    pub fn pointer_role(&self, at: Position, scale: f32) -> PointerRole {
        use PointerRole as Role;
        if let Some(pointer) = &self.pointer {
            return match &pointer.capture {
                Capture::Geometry {
                    baseline,
                    handle: Some(i),
                    ..
                } => Role::handle(baseline, *i),
                Capture::Geometry { handle: None, .. } => Role::Move,
                Capture::Erase(press) => Role::erase(press.edit_hit()),
                Capture::Click(_) => Role::Action,
                Capture::Pending | Capture::Text | Capture::Drawing(_) | Capture::PlaceSequence => {
                    Role::Draw
                }
            };
        }
        if self.tool() == Tool::Select
            || self.text.is_some()
            || !valid(at)
            || !(0.25..=16.).contains(&scale)
        {
            return Role::Idle;
        }
        if !self.pending.is_none() || self.tool() == Tool::EraserBrush {
            return Role::Draw;
        }
        if self.tool() == Tool::EraserRectangle {
            return Role::erase(
                self.session
                    .rectangle_erase_geometry()
                    .and_then(|g| g.hit(at, scale)),
            );
        }
        match self.session.hit(at, scale) {
            Some(Hit::Object(_)) => Role::Move,
            Some(Hit::Handle(i)) => self
                .selected()
                .map_or(Role::Draw, |obj| Role::handle(obj, i)),
            None => Role::Draw,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;
    use PointerRole::*;

    fn rectangle() -> Editor {
        let mut editor = Editor::new();
        assert!(editor.set_monitors(&[
            (Rect::new(-400, -80, 0, 320), 1.),
            (Rect::new(0, -80, 400, 320), 1.25)
        ]));
        editor.set_tool(Tool::Rectangle);
        editor.settings_mut().style.fill = true;
        assert!(editor.begin((-180., 12.), 1.));
        editor.update((140., 264.), false);
        editor.finish((140., 264.), false);
        editor
    }
    #[test]
    fn selected_handles_use_the_original_operation_until_release_or_cancel() {
        let mut editor = rectangle();
        let body = (-20., 138.);
        assert_eq!(editor.pointer_role(body, 1.), Move);
        assert!(editor.begin(body, 1.));
        assert_eq!(editor.pointer_role((199., 300.), 1.25), Move);
        editor.cancel();
        assert_eq!(editor.pointer_role((199., 300.), 1.25), Draw);
        if editor.selected().is_none() {
            editor.begin(body, 1.);
            editor.finish(body, false);
        }
        let handles = editor.selected().unwrap().edit_handles(1.);
        assert_eq!(handles.len(), 8);
        for (i, p) in handles.into_iter().enumerate() {
            assert_eq!(editor.pointer_role(p, 1.), PointerRole::box_handle(i));
        }
        assert!(editor.begin((-180., 12.), 1.));
        assert_eq!(editor.pointer_role((95., 160.), 1.25), Resize([1, 1]));
        editor.set_tool(Tool::Pencil);
        assert_eq!(editor.pointer_role(body, 1.), Draw);
        assert!(!editor.finish((80., 112.), false));
        assert_eq!(editor.session().objects.len(), 1);
        editor.toggle_tool(Tool::Pencil);
        assert_eq!(editor.pointer_role(body, 1.), Idle);
    }
    #[test]
    fn rectangle_eraser_resolves_body_edges_and_radius_during_an_edit() {
        let mut e = rectangle();
        e.set_tool(Tool::EraserRectangle);
        assert!(e.begin((-220., 25.), 1.25));
        e.update((117., 185.), false);
        e.finish((117., 185.), false);
        let shape = e.session().rectangle_erase_geometry().unwrap();
        for (i, at) in shape.handles(1.25).into_iter().enumerate() {
            assert_eq!(
                e.pointer_role(at, 1.25),
                if i < 8 {
                    PointerRole::box_handle(i)
                } else {
                    Radius
                }
            );
        }
        assert_eq!(e.pointer_role((-100., 104.), 1.), Move);
        assert!(e.begin((-100., 104.), 1.));
        assert_eq!(e.pointer_role((325., 165.), 1.25), Move);
        e.cancel();
        e.set_tool(Tool::EraserBrush);
        assert_eq!(e.pointer_role((-100., 104.), 1.), Draw);
    }
    #[test]
    fn rotated_and_mirrored_resize_axes_are_reversible() {
        for view in Orientation::ALL {
            for axes in [[0, 1], [1, 1], [-1, 1], [1, 0]] {
                let role = Resize(axes);
                assert_eq!(role.oriented(view).oriented(view.inverse()), role);
            }
            assert_eq!(Move.oriented(view), Move);
        }
    }
}

use lexift_annotation::{
    Editor, Session, Tool,
    image_resize::{ImageScale, Projection},
    image_transform::{Action, Orientation},
    render,
};
use lexift_capture::{Frame, Frozen, Rect};
use std::sync::{Arc, atomic::AtomicBool};

#[test]
fn rotated_text_keeps_its_foreground_color_across_pixel_phases() {
    let full = Rect::new(0, 0, 400, 240);
    let source = Frozen::new(vec![
        Frame::new(full, 96, Arc::new([59, 107, 216, 255].repeat(400 * 240))).unwrap(),
    ])
    .unwrap();
    // A one-pixel change in the output moves the paths by fractional
    // source pixels. The adjacent phases include both real DPI anchors.
    let mut session = Session::new();
    session.image_source = Some(full);
    session.image_pixel_parameters = true;
    session.displays = vec![full];
    session.image_orientation = Orientation::identity().action(Action::Right);
    session.image_scale = ImageScale::new(274, 400).unwrap();
    let projection =
        Projection::new(full, full, session.image_orientation, session.image_scale).unwrap();
    for x in 25..=27 {
        for y in 30..=34 {
            let p = projection.inverse([f64::from(x), f64::from(y)]);
            let at = (p[0] as f32, p[1] as f32);
            let mut editor = Editor::from_session(session.clone());
            assert!(editor.set_tool(Tool::Text));
            editor.settings_mut().text.font_family = "微软雅黑".into();
            assert!(editor.begin(at, 240. / 164.));
            editor.update(at, false);
            assert!(editor.finish(at, false));
            let request = editor.text_request().unwrap();
            let mut text = request.text.clone();
            text.content = "设置 123".into();
            assert!(editor.commit_text(&request, text));
            let image = render(editor.session(), &source, full, &AtomicBool::new(false)).unwrap();
            assert_eq!((image.width(), image.height()), (164, 274));
            // On the blue tile, infer the red pen's coverage from the red
            // channel alone. Check the green and blue channels independently.
            let mut coverage = 0.;
            let mut max_error = 0.0_f64;
            for &color in image.pixels.as_chunks::<4>().0 {
                if color == [59, 107, 216, 255] {
                    continue;
                }
                assert!((59..=217).contains(&color[0]));
                assert_eq!(color[3], 255);
                let area = (f64::from(color[0]) - 59.) / 158.;
                coverage += area;
                max_error = max_error
                    .max((f64::from(color[1]) - 107. + 36. * area).abs())
                    .max((f64::from(color[2]) - 216. + 173. * area).abs());
            }
            assert!(coverage > 0.);
            assert!(max_error <= 2.1, "error {max_error:.5} at ({x}, {y})");
        }
    }
}

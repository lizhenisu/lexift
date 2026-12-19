use crate::{
    Editor, Extra, Frozen, Key, Rect, Session, TextBackground, TextOutline, Tool, annotation_text,
    image_resize::{ImageScale, Projection},
    image_transform::Orientation,
};
use lexift_capture::Frame;
use std::sync::{Arc, atomic::AtomicBool};

const BOUNDS: Rect = Rect::new(-100, -60, 300, 180);

fn fixture(ratio: ImageScale, dpi: u32, orientation: Orientation) -> Editor {
    let mut session = Session::new();
    session.image_source = Some(BOUNDS);
    session.image_pixel_parameters = true;
    session.image_scale = ratio;
    session.image_orientation = orientation;
    let mut editor = Editor::from_session(session);
    assert!(editor.set_monitors(&[(BOUNDS, dpi as f32 / 96.)]));
    editor
}

fn scale(n: u32, d: u32) -> ImageScale {
    ImageScale::new(n, d).unwrap()
}

fn near(value: f32, expected: f32) {
    assert!((value - expected).abs() < 0.001, "{value} != {expected}");
}

#[test]
fn projected_pencil_uses_result_pixels_at_negative_origins_all_orientations_and_source_dpis() {
    for orientation in Orientation::ALL {
        for dpi in [96, 120] {
            let ratio = scale(137, 200);
            let mut editor = fixture(ratio, dpi, orientation);
            editor.set_tool(Tool::Pencil);
            let at = (20., 40.);
            let end = (168., 40.);
            assert!(editor.begin(at, 400. / 274.));
            assert!(editor.update(end, false));
            let draft_width = editor.draft().unwrap().style.width;
            near(draft_width * (137. / 200.) * (dpi as f32 / 96.), 12.);
            assert!(editor.finish(end, false));
            assert_eq!(editor.session().objects[0].style.width, draft_width);
            let frame = Frame::new(BOUNDS, dpi, Arc::new(vec![255; 400 * 240 * 4])).unwrap();
            let source = Frozen::new(vec![frame]).unwrap();
            let image =
                crate::render(editor.session(), &source, BOUNDS, &AtomicBool::new(false)).unwrap();
            let projection = Projection::new(BOUNDS, BOUNDS, orientation, ratio).unwrap();
            assert_eq!(projection.size, [image.width(), image.height()]);
            let [x, y] = projection.forward([94., 40.]).map(|p| p.floor() as i32);
            let mut weight = 0.;
            for n in -18..=18 {
                let (u, v) = if orientation.swaps_axes() {
                    (x + n, y)
                } else {
                    (x, y + n)
                };
                let alpha = 4 * (v as usize * image.width() as usize + u as usize);
                let g = image.pixels[alpha + 1];
                weight += (255. - f32::from(g)) / (255. - 71.);
            }
            assert!(
                (weight - 12.).abs() < 0.45,
                "{orientation:?} {dpi} {weight}"
            );
        }
    }
}

#[test]
fn projected_selected_style_tracks_document_changes_without_rewriting_existing_marks() {
    let mut editor = fixture(scale(1, 1), 120, Orientation::identity());
    editor.set_tool(Tool::Rectangle);
    let mut values = editor.active_settings();
    values.style.width = 10.;
    values.style.rounding = 18.;
    assert!(editor.set_parameters(values));
    assert!(editor.begin((0., 10.), 1.));
    assert!(editor.finish((160., 115.), false));
    let old = editor.selected().unwrap().clone();
    near(old.style.width, 8.);
    near(old.style.rounding, 14.4);
    assert!(editor.session_mut().resize_image(scale(1, 2)).unwrap());
    assert_eq!(editor.selected().unwrap(), &old);
    let mut display = editor.active_settings();
    near(display.style.width, 5.);
    near(display.style.rounding, 9.);
    display.style.color = [7, 41, 109];
    assert!(editor.set_parameters(display.clone()));
    assert_eq!(editor.selected().unwrap().style.width, old.style.width);
    assert_eq!(
        editor.selected().unwrap().style.rounding,
        old.style.rounding
    );
    display.style.width = 14.;
    display.style.rounding = 16.;
    assert!(editor.set_parameters(display));
    near(editor.selected().unwrap().style.width, 22.4);
    near(editor.selected().unwrap().style.rounding, 25.6);
    let remounted = editor.session().restored_image();
    editor.replay_picture(remounted);
    editor.set_tool(Tool::Rectangle);
    near(editor.settings().style.width, 14.);
    assert!(!editor.session().can_undo());
    assert!(editor.begin((190., 10.), 2.));
    assert!(editor.finish((270., 125.), false));
    near(editor.selected().unwrap().style.width, 22.4);
}

#[test]
fn projected_text_lengths_and_layout_anchor_survive_reflow_and_replay() {
    let mut editor = fixture(scale(1, 2), 96, Orientation::ALL[5]);
    editor.set_tool(Tool::Text);
    assert!(editor.begin((22., 34.), 2.));
    assert!(editor.finish((22., 34.), false));
    let request = editor.text_request().unwrap();
    let mut text = request.text.clone();
    text.content = "Sample".into();
    text.font_size = 26.;
    text.outline = Some(TextOutline {
        width: 4.,
        color: [10, 20, 30],
    });
    text.background = Some(TextBackground {
        padding: 12.,
        rounding: 18.,
        color: [40, 50, 60],
        opacity: 50,
    });
    assert!(editor.commit_text(&request, text));
    let item = editor.selected().unwrap();
    let id = item.id;
    let anchor = item.image_point((item.bounds.left, item.bounds.top));
    assert_eq!(item.image_basis, Orientation::ALL[5].inverse());
    near(annotation_text::object_scale(item), 2.);
    near(editor.active_settings().text.font_size, 26.);
    assert!(editor.session_mut().resize_image(scale(3, 4)).unwrap());
    let values = editor.active_settings();
    near(values.text.font_size, 39.);
    near(values.text.outline.unwrap().width, 6.);
    near(values.text.background.unwrap().rounding, 27.);
    assert!(editor.edit_text(id, 4. / 3.));
    let request = editor.text_request().unwrap();
    near(request.at.0, anchor.0);
    near(request.at.1, anchor.1);
    let mut text = request.text.clone();
    near(text.font_size, 39.);
    near(text.background.as_ref().unwrap().padding, 18.);
    text.content.push_str(" \u{4e2d}");
    assert!(editor.commit_text(&request, text));
    let item = editor.selected().unwrap();
    let after = item.image_point((item.bounds.left, item.bounds.top));
    near(after.0, anchor.0);
    near(after.1, anchor.1);
    near(editor.active_settings().text.font_size, 39.);
    assert!(editor.edit_text(id, 4. / 3.));
    let obsolete = editor.text_request().unwrap();
    editor.replay_picture(editor.session().restored_image());
    assert!(!editor.commit_text(&obsolete, obsolete.text.clone()));
}

#[test]
fn projected_new_sequence_brush_watermark_and_arrow_share_the_document_ratio() {
    let ratio = scale(2, 3);
    for tool in [
        Tool::Sequence,
        Tool::StickerBrush,
        Tool::MosaicBrush,
        Tool::Arrow,
    ] {
        let mut editor = fixture(ratio, 96, Orientation::identity());
        editor.set_tool(tool);
        assert!(editor.begin((0., 0.), 1.5));
        assert!(editor.finish((95., 35.), false));
        let item = &editor.session().objects[0];
        match &item.extra {
            Extra::Sequence(s) => {
                near(s.scale * s.size, 24.);
                near(editor.active_settings().text.font_size, 16.);
            }
            Extra::Sticker(s) => {
                near(s.texture_size, 18.);
                near(s.diameter, 18.);
            }
            Extra::Mosaic(m) => near(m.diameter, 18.),
            Extra::Arrow { .. } => {
                assert!(editor.arrow_wheel(2, std::time::Instant::now()));
                near(editor.active_settings().style.width, 6.);
                near(editor.selected().unwrap().style.width, 9.);
            }
            _ => unreachable!(),
        }
    }
    let editor = fixture(ratio, 120, Orientation::identity());
    near(editor.source_watermark_size(24.), 28.8);
    near(editor.watermark_font_size(28.8), 24.);
}

#[test]
fn projected_nudges_follow_the_rendered_axes_and_non_image_hosts_keep_their_input_units() {
    for orientation in Orientation::ALL {
        let mut editor = fixture(scale(1, 2), 96, orientation);
        editor.set_tool(Tool::Rectangle);
        editor.begin((0., 0.), 2.);
        editor.finish((70., 90.), false);
        assert!(editor.key(Key::Nudge(1, 0), false));
        let [a, _, c, _] = orientation.inverse().matrix();
        let bounds = editor.selected().unwrap().bounds;
        near(bounds.left, a as f32 * 2.);
        near(bounds.top, c as f32 * 2.);
    }
    let mut desktop = fixture(scale(1, 2), 120, Orientation::ALL[1]);
    desktop.session_mut().image_pixel_parameters = false;
    desktop.set_tool(Tool::Rectangle);
    desktop.begin((5., 10.), 1.25);
    desktop.finish((85., 60.), false);
    assert!(desktop.key(Key::Nudge(1, -1), false));
    let object = desktop.selected().unwrap();
    near(object.style.width, 4.);
    near(object.bounds.left, 6.);
    near(object.bounds.top, 9.);
    near(desktop.watermark_font_size(24.), 24.);
}

#[test]
fn projected_text_keeps_the_source_size_outside_the_input_range() {
    for (ratio, shown, inset) in [(scale(1, 8), 5., 3.), (scale(8, 1), 144., 100.)] {
        let mut editor = fixture(scale(1, 1), 96, Orientation::identity());
        editor.set_tool(Tool::Text);
        assert!(editor.begin((22., 34.), 1.));
        assert!(editor.finish((22., 34.), false));
        let request = editor.text_request().unwrap();
        let mut text = request.text.clone();
        text.content = "K".into();
        text.font_size = 22.;
        text.background = Some(TextBackground {
            padding: 24.,
            rounding: 8.,
            color: [40, 50, 60],
            opacity: 50,
        });
        assert!(editor.commit_text(&request, text));
        let id = editor.selected().unwrap().id;
        assert!(editor.session_mut().resize_image(ratio).unwrap());
        let mut values = editor.active_settings();
        near(values.text.font_size, shown);
        near(values.text.background.as_ref().unwrap().padding, inset);
        values.style.color = [10, 100, 210];
        assert!(editor.set_parameters(values));
        assert!(editor.edit_text(id, 1.));
        let update = editor.text_request().unwrap();
        let mut text = update.text.clone();
        text.content.push('1');
        assert!(editor.commit_text(&update, text));
        let Extra::Text(raw) = &editor.selected().unwrap().extra else {
            panic!("text disappeared")
        };
        near(raw.font_size, 22.);
        near(raw.background.as_ref().unwrap().padding, 24.);
    }
}

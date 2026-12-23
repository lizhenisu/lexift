use lexift_annotation::{Editor, Tool};
use lexift_capture::{Cursor, Decoration, Mask, Point, cursor, decoration};
use lexift_picture::{
    Document, Error, Image, ImageScale, Origin, Rect, Session, image_color, image_transform,
};
use std::sync::{Arc, atomic::AtomicBool};

fn card() -> Image {
    let mut pixels = [16, 43, 98, 255].repeat(96 * 64);
    pixels[0..4].copy_from_slice(&[252, 201, 55, 255]);
    let hole = (96 * 26 + 28) * 4;
    pixels[hole..hole + 4].fill(0);
    Image::new(Rect::new(-48, -32, 48, 32), pixels).unwrap()
}

fn screenshot(session: Session) -> Document {
    let source = Document::from_image(card(), Origin::Screenshot).unwrap();
    Document::from_session(source.frozen().clone(), session, Origin::Screenshot).unwrap()
}

#[test]
fn editable_pin_and_history_ocr_keep_original_corner_pixels() {
    let cancel = AtomicBool::new(false);
    let mut session = Session::new();
    session.image_corner_radius = 18;
    let shot = screenshot(session);
    let rounded = shot.snapshot().render(&cancel).unwrap();
    assert_eq!(rounded.pixels[3], 0);
    assert_eq!(card().pixels[3], 255);
    for doc in [
        shot.fork(Origin::Pin),
        shot.snapshot().reopen(Origin::History).unwrap(),
    ] {
        let view = doc.snapshot();
        assert_eq!(view.render_visible(false, &cancel).unwrap(), rounded);
        let original = view.ocr(&cancel).unwrap();
        assert_eq!(&original.pixels[..4], &[252, 201, 55, 255]);
        assert_eq!(original, card());
        assert_eq!(view.render(&cancel).unwrap(), rounded);
        assert_eq!(view.session().image_corner_radius, 18);
        assert!(matches!(
            view.ocr(&AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
    }
}

#[test]
fn only_presentation_is_removed_from_edited_ocr_input() {
    let cancel = AtomicBool::new(false);
    let mut session = Session::new();
    session.image_mask = Some(Arc::new(Mask::from(vec![
        Rect::new(-48, -32, -5, 32),
        Rect::new(5, -32, 48, 32),
    ])));
    session.image_cursor = Some(Arc::new(Cursor {
        bounds: Rect::new(-8, -8, 0, 0),
        hotspot: Point { x: 2, y: 2 },
        pixels: cursor::Pixels::Alpha([222, 4, 71, 255].repeat(64)),
    }));
    let mut expected = screenshot(session.clone());
    session.image_corner_radius = 12;
    let mut actual = screenshot(session).fork(Origin::Pin);
    let pixels = actual.snapshot().ocr(&cancel).unwrap().pixels;
    let at = |x: usize, y: usize| (y * 96 + x) * 4;
    assert_eq!(&pixels[at(41, 25)..at(42, 25)], &[222, 4, 71, 255]);
    assert_eq!(pixels[at(46, 25) + 3], 0);
    assert_eq!(pixels[at(28, 26) + 3], 0);
    let baseline = actual.snapshot();
    let mut editor = Editor::from_session(actual.session().clone());
    editor.set_tool(Tool::Rectangle);
    editor.settings_mut().style.fill = true;
    assert!(editor.begin((10., 0.), 1.));
    assert!(editor.finish((35., 21.), false));
    actual
        .accept_annotations(&baseline, editor.session().clone())
        .unwrap();
    for doc in [&mut expected, &mut actual] {
        assert!(doc.crop(Rect::new(-42, -30, 45, 29)).unwrap());
        assert!(doc.rotate(image_transform::Action::Right));
        assert!(doc.color(image_color::Action::Invert));
        assert!(doc.resize(ImageScale::new(3, 2).unwrap()).unwrap());
    }
    let view = actual.snapshot();
    let clean = expected.snapshot().render(&cancel).unwrap();
    assert_ne!(view.render(&cancel).unwrap(), clean);
    assert_ne!(view.render_visible(false, &cancel).unwrap(), clean);
    assert_eq!(view.ocr(&cancel).unwrap(), clean);
    assert_eq!(view.session().objects.len(), 1);
}

#[test]
fn opaque_padding_and_transparency_in_a_flattened_image_are_source_pixels() {
    let cancel = AtomicBool::new(false);
    let mut session = Session::new();
    session.image_corner_radius = 18;
    session.screenshot_decoration = Some(Decoration {
        kind: decoration::Kind::Border,
        strength: 4,
        rgb: [248, 210, 111],
    });
    let shot = screenshot(session).snapshot();
    let published = shot.render(&cancel).unwrap();
    assert_eq!((published.width(), published.height()), (104, 72));
    assert_eq!(published.pixels[3], 0);
    for origin in [Origin::History, Origin::Pin] {
        let flattened = shot.reopen(origin).unwrap().snapshot();
        assert_eq!(flattened.session().image_corner_radius, 0);
        assert_eq!(flattened.ocr(&cancel).unwrap(), published);
    }
    let rounded = Document::from_image(published.clone(), Origin::History).unwrap();
    assert_eq!(rounded.snapshot().ocr(&cancel).unwrap(), published);
}

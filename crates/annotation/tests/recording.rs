//! No native windows. BGRA camera fixtures are tightly cropped to AREA.
use lexift_annotation::{
    Bounds, Editor, Extra, Kind, MagnifierConnector, MosaicAnnotation, MosaicEffect, Object, Rect,
    Session, Style, Tool,
    annotation_erase::{EraseRegion, ErasedCoverage},
    recording::{Frame, Scene},
};
use std::sync::{Arc, atomic::AtomicBool};

const AREA: Rect = Rect::new(-240, -136, 400, 184);
const RED: [u8; 4] = [7, 13, 241, 255];
const BLUE: [u8; 4] = [199, 21, 9, 255];
const GREEN: [u8; 4] = [31, 173, 14, 255];
const PAPER: [u8; 4] = [253, 248, 251, 255];
static RUN: AtomicBool = AtomicBool::new(false);

fn camera(color: [u8; 4]) -> Vec<u8> {
    color.repeat(AREA.pixel_bytes().unwrap() / 4)
}
fn index(x: i32, y: i32) -> usize {
    ((y - AREA.top) as usize * AREA.width() as usize + (x - AREA.left) as usize) * 4
}
fn point(image: &[u8], x: i32, y: i32) -> [u8; 4] {
    let i = index(x, y);
    image[i..i + 4].try_into().unwrap()
}
fn render(frame: &Frame) -> Vec<u8> {
    assert_eq!(frame.bounds(), AREA);
    let mut dst = camera(PAPER);
    frame.composite_bgra(&mut dst).unwrap();
    dst
}
fn rect(l: i32, t: i32, r: i32, b: i32) -> Bounds {
    Bounds::from_corners((l as f32, t as f32), (r as f32, b as f32))
}
fn fill(bounds: Bounds, [b, g, r, _]: [u8; 4]) -> Object {
    Object {
        bounds,
        kind: Kind::Rectangle,
        style: Style {
            fill: true,
            color: [r, g, b],
            rounding: 0.,
            outline: false,
            ..Default::default()
        },
        id: Default::default(),
        image_basis: Default::default(),
        points: Vec::new(),
        extra: Extra::None,
        erased: Vec::new(),
    }
}
fn privacy(bounds: Bounds, effect: MosaicEffect, strength: u8) -> Object {
    Object {
        kind: Kind::MosaicArea,
        extra: Extra::Mosaic(MosaicAnnotation::new(effect, strength, 8., 1.)),
        ..fill(bounds, RED)
    }
}
fn lens(source: Bounds, output: Bounds, erase: bool) -> Object {
    Object {
        kind: Kind::Magnifier,
        extra: Extra::Magnifier {
            output,
            zoom: 2.,
            ellipse: false,
            antialias: false,
            erase_annotations: erase,
            shadow: false,
            connector: MagnifierConnector::None,
        },
        ..fill(source, RED)
    }
}
fn doc(objects: impl IntoIterator<Item = Object>) -> Arc<Session> {
    let mut session = Session::new();
    session.displays = vec![AREA];
    for obj in objects {
        assert!(session.add(obj));
    }
    Arc::new(session)
}

#[test]
fn no_marks_and_uncommitted_text_publish_no_pixels() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Text);
    assert!(editor.begin((128., 96.), 1.));
    editor.finish((128., 96.), false);
    assert!(editor.text_request().is_some());
    let mut scene = Scene::new(None, Arc::new(editor.recording_preview()), AREA, 1.).unwrap();
    assert!(scene.is_empty());
    assert!(!scene.is_dynamic());
    let first = scene.render(&camera(RED), &RUN).unwrap();
    assert!(first.tiles().is_empty());
    assert!(Arc::ptr_eq(
        &first,
        &scene.render(&camera(BLUE), &RUN).unwrap()
    ));
    assert!(scene.render(&[], &RUN).is_err());
    assert!(scene.render(&camera(RED), &AtomicBool::new(true)).is_err());
    let mut short = [8; 12];
    assert!(first.composite_bgra(&mut short).is_err());
    assert_eq!(short, [8; 12]);
    assert!(editor.text_request().is_some());
    assert!(Scene::new(None, doc([]), Rect::default(), 1.).is_err());
    assert!(Scene::new(None, doc([]), AREA, f32::NAN).is_err());
}

#[test]
fn static_layers_keep_order_across_tiles_and_never_draw_handles_or_change_history() {
    let desktop = doc([fill(rect(-116, -36, 150, 132), RED)]);
    let ink = doc([fill(rect(-44, -12, 52, 96), BLUE)]);
    assert_eq!(desktop.objects[0].id, ink.objects[0].id);
    let before = (desktop.objects.clone(), ink.objects.clone());
    let mut scene = Scene::new(Some(desktop.clone()), ink.clone(), AREA, 1.25).unwrap();
    assert!(!scene.is_empty());
    assert!(!scene.is_dynamic());
    let frame = scene.render(&camera(GREEN), &RUN).unwrap();
    assert!(frame.tiles().len() >= 2);
    for (i, tile) in frame.tiles().iter().enumerate() {
        assert!(AREA.contains_rect(tile.bounds));
        assert!(tile.pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        for other in &frame.tiles()[..i] {
            assert!(tile.bounds.intersection(other.bounds).is_none());
        }
    }
    let output = render(&frame);
    for y in AREA.top..AREA.bottom {
        for x in AREA.left..AREA.right {
            let expected = if (-44..52).contains(&x) && (-12..96).contains(&y) {
                BLUE
            } else if (-116..150).contains(&x) && (-36..132).contains(&y) {
                RED
            } else {
                PAPER
            };
            assert_eq!(point(&output, x, y), expected, "({x}, {y})");
        }
    }
    assert!(Arc::ptr_eq(
        &frame,
        &scene.render(&camera(PAPER), &RUN).unwrap()
    ));
    assert_eq!(before, (desktop.objects.clone(), ink.objects.clone()));
    assert_eq!((desktop.selected, ink.selected), (Some(0), Some(0)));
    assert!(desktop.can_undo() && ink.can_undo());
}

#[test]
fn fresh_frame_drives_mask_and_blur_at_negative_edges_and_reuses_distant_tiles() {
    for mode in [MosaicEffect::Pixelate, MosaicEffect::Blur] {
        let mut scene = Scene::new(
            None,
            doc([
                privacy(rect(-246, -141, -134, -50), mode, 35),
                fill(rect(311, 45, 362, 124), RED),
            ]),
            AREA,
            1.,
        )
        .unwrap();
        assert!(scene.is_dynamic());
        let mut source = camera(BLUE);
        let first = scene.render(&source, &RUN).unwrap();
        let second = render(&first);
        assert_eq!(point(&second, -236, -132), BLUE);
        assert_eq!(point(&second, -190, -88), BLUE);
        assert_eq!(point(&second, 120, -5), PAPER);
        assert_eq!(point(&second, 350, 66), RED);
        source[index(310, -66)] = 0;
        assert!(Arc::ptr_eq(&first, &scene.render(&source, &RUN).unwrap()));
        assert!(
            scene
                .render(&camera(GREEN), &AtomicBool::new(true))
                .is_err()
        );
        let next = scene.render(&camera(GREEN), &RUN).unwrap();
        assert!(!Arc::ptr_eq(&first, &next));
        assert!(Arc::ptr_eq(
            first.tiles().last().unwrap(),
            next.tiles().last().unwrap()
        ));
        assert_eq!(point(&render(&next), -190, -88), GREEN);
        assert_eq!(point(&render(&first), -190, -88), BLUE);
    }
}

#[test]
fn lens_changes_with_source_without_sampling_itself_or_clipped_outside_pixels() {
    let region = rect(-200, -112, -168, -80);
    let output = rect(-4, -54, 60, 10);
    let mut scene = Scene::new(None, doc([lens(region, output, true)]), AREA, 1.).unwrap();
    let mut source = camera(BLUE);
    for y in -112..-80 {
        for x in -200..-184 {
            let i = index(x, y);
            source[i..i + 4].copy_from_slice(&GREEN);
        }
    }
    let first = scene.render(&source, &RUN).unwrap();
    let image = render(&first);
    assert_eq!(point(&image, 12, -24), GREEN);
    assert_eq!(point(&image, 44, -24), BLUE);
    assert_eq!(point(&image, 15, -24), point(&image, 16, -24));
    let blank = scene.render(&camera(RED), &RUN).unwrap();
    assert_eq!(point(&render(&blank), 12, -24), RED);
    let beyond = rect(-253, -112, -221, -80);
    assert!(Scene::new(None, doc([lens(beyond, output, false)]), AREA, 1.).is_err());
    let offscreen = lens(beyond, rect(-404, 80, -340, 144), true);
    let unused = Scene::new(None, doc([offscreen]), AREA, 1.).unwrap();
    assert!(!unused.is_dynamic());
}

#[test]
fn lenses_include_ordinary_marks_across_both_documents_only_when_enabled() {
    let source = rect(-200, -112, -168, -80);
    let output = rect(70, 12, 134, 76);
    for erase in [false, true] {
        for on_desktop in [false, true] {
            let mut base = doc([fill(source, GREEN)]);
            let mut top = doc([lens(source, output, erase)]);
            if on_desktop {
                std::mem::swap(&mut base, &mut top);
            }
            let mut scene = Scene::new(Some(base), top, AREA, 1.).unwrap();
            let result = render(&scene.render(&camera(BLUE), &RUN).unwrap());
            assert_eq!(point(&result, 102, 44), if erase { BLUE } else { GREEN });
        }
    }
}

#[test]
fn recording_mosaic_filters_lower_desktop_marks_even_when_effect_ids_collide() {
    let base = doc([
        privacy(rect(200, 30, 260, 90), MosaicEffect::Pixelate, 20),
        fill(rect(-180, -102, -32, 38), GREEN),
    ]);
    let top = doc([privacy(
        rect(-152, -85, -42, 26),
        MosaicEffect::Pixelate,
        20,
    )]);
    assert_eq!(base.objects[0].id, top.objects[0].id);
    let mut scene = Scene::new(Some(base), top, AREA, 1.).unwrap();
    let result = render(&scene.render(&camera(BLUE), &RUN).unwrap());
    assert_eq!(point(&result, 225, 60), BLUE);
    assert_eq!(point(&result, -100, -40), GREEN);
}

#[test]
fn an_eraser_affects_only_its_own_document_and_never_the_camera() {
    let subject = rect(-132, -61, 131, 81);
    let desktop = doc([fill(subject, BLUE)]);
    let mut ink = doc([fill(subject, RED)]);
    let hole = EraseRegion::Rectangle(rect(-24, -16, 36, 17));
    Arc::get_mut(&mut ink).unwrap().objects[0]
        .erased
        .push(ErasedCoverage::new(hole));
    let mut scene = Scene::new(Some(desktop.clone()), ink, AREA, 1.).unwrap();
    let source = camera(GREEN);
    let frame = scene.render(&source, &RUN).unwrap();
    let mut dst = source.clone();
    frame.composite_bgra(&mut dst).unwrap();
    assert_eq!(point(&dst, 31, 0), BLUE);
    assert_eq!(point(&dst, -33, 0), RED);
    assert_eq!(point(&dst, 138, 0), GREEN);
    assert_eq!(point(&source, 31, 0), GREEN);
    assert!(desktop.objects[0].erased.is_empty());
}

#[test]
fn lenses_do_not_recursively_sample_other_lenses_across_documents() {
    let desktop = doc([lens(
        rect(-180, -110, -148, -78),
        rect(-32, -32, 32, 32),
        true,
    )]);
    let ink = doc([lens(rect(-16, -16, 16, 16), rect(64, 12, 128, 76), false)]);
    let mut scene = Scene::new(Some(desktop), ink, AREA, 1.).unwrap();
    let mut source = camera(BLUE);
    for y in -110..-78 {
        for x in -180..-148 {
            let i = index(x, y);
            source[i..i + 4].copy_from_slice(&GREEN);
        }
    }
    let dst = render(&scene.render(&source, &RUN).unwrap());
    assert_eq!(point(&dst, 0, 0), GREEN);
    assert_eq!(point(&dst, 96, 44), BLUE);
}

#[test]
fn privacy_on_a_checkerboard_replaces_interior_pixels_and_zero_strength_is_blank() {
    let mut raw = camera([0, 0, 0, 255]);
    for y in AREA.top..AREA.bottom {
        for x in AREA.left..AREA.right {
            if (x ^ y) & 1 == 0 {
                raw[index(x, y)..index(x, y) + 3].fill(255);
            }
        }
    }
    let bounds = rect(-110, -65, 126, 98);
    for effect in [MosaicEffect::Blur, MosaicEffect::Pixelate] {
        let mut scene = Scene::new(None, doc([privacy(bounds, effect, 40)]), AREA, 1.).unwrap();
        let mut observed = raw.clone();
        scene
            .render(&raw, &RUN)
            .unwrap()
            .composite_bgra(&mut observed)
            .unwrap();
        for y in -32..44 {
            for x in -29..64 {
                let [b, g, r, a] = point(&observed, x, y);
                assert!((120..=136).contains(&r));
                assert_eq!([b, g, a], [r, r, 255]);
            }
        }
        assert_eq!(point(&observed, -190, 115), point(&raw, -190, 115));
        let mut off = Scene::new(None, doc([privacy(bounds, effect, 0)]), AREA, 1.).unwrap();
        assert!(!off.is_dynamic());
        assert!(off.render(&raw, &RUN).unwrap().tiles().is_empty());
    }
}

#[test]
fn a_transient_pen_stroke_is_recordable_without_mutating_the_editor() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Pencil);
    assert!(editor.begin((-93., 13.), 1.));
    editor.update((93., 82.), false);
    let revision = editor.recording_preview();
    assert_eq!(revision.objects.len(), 1);
    assert!(revision.selected.is_none());
    assert!(!revision.can_undo());
    assert!(editor.session().objects.is_empty());
    let mut scene = Scene::new(None, Arc::new(revision), AREA, 1.).unwrap();
    assert!(!scene.render(&camera(RED), &RUN).unwrap().tiles().is_empty());
    assert!(editor.finish((93., 82.), false));
    assert_eq!(editor.session().objects.len(), 1);
}

#[test]
fn independent_source_markers_follow_local_effects_on_a_full_hd_recording() {
    use std::time::Instant;
    let region = Rect::new(0, 0, 1920, 1080);
    let mut raw = vec![255; region.pixel_bytes().unwrap()];
    let mut dst = raw.clone();
    let index = |x: usize, y: usize| (y * 1920 + x) * 4;
    for mode in [MosaicEffect::Pixelate, MosaicEffect::Blur] {
        let mut scene = Scene::new(
            Some(doc([fill(rect(1552, 820, 1674, 898), RED)])),
            doc([
                privacy(rect(300, 300, 460, 396), mode, 24),
                lens(rect(328, 318, 392, 358), rect(580, 300, 708, 380), true),
            ]),
            region,
            1.25,
        )
        .unwrap();
        let mut times = Vec::new();
        let mut previous = None;
        for step in 0..36 {
            let color = if step % 2 == 0 { BLUE } else { GREEN };
            for y in 248..450 {
                raw[index(240, y)..index(520, y)]
                    .as_chunks_mut::<4>()
                    .0
                    .fill(color);
            }
            let start = Instant::now();
            let frame = scene.render(&raw, &RUN).unwrap();
            dst.copy_from_slice(&raw);
            frame.composite_bgra(&mut dst).unwrap();
            let elapsed = start.elapsed();
            if step >= 4 {
                times.push(elapsed.as_micros());
            }
            assert_eq!(frame.tiles().len(), 3);
            if let Some(prior) = &previous {
                assert!(Arc::ptr_eq(prior, frame.tiles().last().unwrap()));
            }
            previous = frame.tiles().last().cloned();
            for (x, y, expected) in [
                (344, 332, color),
                (644, 340, color),
                (1624, 852, RED),
                (740, 355, [255; 4]),
            ] {
                let p = index(x, y);
                assert_eq!(&dst[p..p + 4], &expected);
            }
        }
        times.sort_unstable();
        eprintln!(
            "local {mode:?} and lens, 1080p copy + ink, 32 frames, p50={}us p95={}us",
            times[15], times[30]
        );
    }
}

#[test]
fn long_privacy_brush_uses_adjacent_global_and_local_cells_without_a_seam() {
    let mut brush = privacy(rect(0, 0, 1, 1), MosaicEffect::Pixelate, 28);
    brush.kind = Kind::MosaicBrush;
    brush.points = vec![(-236., 10.), (-46., 10.), (96., 10.), (394., 10.)];
    brush.refresh_bounds();
    let mut scene = Scene::new(Some(doc([brush])), doc([]), AREA, 1.25).unwrap();
    for source in [BLUE, RED, GREEN] {
        let frame = scene.render(&camera(source), &RUN).unwrap();
        let image = render(&frame);
        for x in -233..390 {
            assert_eq!(point(&image, x, 10), source);
            assert_eq!(point(&image, x, 16), PAPER);
        }
    }
}

#[test]
fn impossible_effects_are_refused_even_if_another_layer_would_render() {
    let base = doc([fill(rect(-10, 20, 30, 50), RED)]);
    let mut malformed = doc([privacy(rect(40, 10, 122, 62), MosaicEffect::Blur, 10)]);
    if let Extra::Mosaic(spec) = &mut Arc::get_mut(&mut malformed).unwrap().objects[0].extra {
        spec.id = 0;
    }
    assert!(Scene::new(Some(base.clone()), malformed, AREA, 1.).is_err());
    let huge = Rect::new(0, 0, 8192, 4096);
    assert!(Scene::new(Some(base.clone()), doc([]), huge, 1.).is_err());
    let mut invalid = fill(rect(10, 5, 24, 46), RED);
    invalid.bounds.top = f32::NAN;
    let mut bad = Session::new();
    bad.objects.push(invalid);
    assert!(Scene::new(Some(base), Arc::new(bad), AREA, 1.).is_err());
}

#[test]
fn oversized_effect_work_is_rejected_before_allocating_samples() {
    let region = Rect::new(-960, -540, 960, 540);
    let mask = privacy(rect(-960, -540, 960, 540), MosaicEffect::Blur, 100);
    let heavy = doc(std::iter::repeat_n(mask, 20));
    assert!(Scene::new(None, heavy, region, 1.).is_err());
    let outside = doc([fill(rect(-500, -300, -400, -280), RED)]);
    let mut empty = Scene::new(Some(outside), doc([]), AREA, 1.).unwrap();
    assert!(empty.is_empty());
    assert!(empty.render(&camera(RED), &RUN).unwrap().tiles().is_empty());
}

#[test]
fn the_first_privacy_stroke_is_admitted_atomically_or_rejected_at_capacity() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::MosaicArea);
    assert!(editor.begin((100., 48.), 1.));
    editor.update((158., 104.), false);
    let draft = editor.try_recording_preview().unwrap();
    assert_eq!(draft.objects.len(), 1);
    assert!(!draft.can_undo());
    let mut scene = Scene::new(None, Arc::new(draft), AREA, 1.).unwrap();
    let frame = scene.render(&camera(BLUE), &RUN).unwrap();
    assert_eq!(point(&render(&frame), 126, 72), BLUE);

    let mut full = Session::new();
    full.objects = vec![fill(rect(-150, -124, -120, -100), RED); lexift_annotation::MAX_OBJECTS];
    let mut blocked = Editor::from_session(full);
    blocked.set_tool(Tool::MosaicArea);
    assert!(blocked.begin((100., 48.), 1.));
    blocked.update((158., 104.), false);
    assert!(blocked.try_recording_preview().is_err());
    assert_eq!(
        blocked.session().objects.len(),
        lexift_annotation::MAX_OBJECTS
    );
}

#[test]
fn privacy_masks_cannot_be_bypassed_by_an_unused_camera_alpha_byte() {
    let mut source = camera([0, 0, 0, 0]);
    for y in -80..100 {
        for x in -108..120 {
            if (x ^ y) & 1 == 0 {
                let pos = index(x, y);
                source[pos..pos + 3].fill(255);
            }
        }
    }
    let mut scene = Scene::new(
        None,
        doc([privacy(rect(-72, -49, 106, 82), MosaicEffect::Pixelate, 37)]),
        AREA,
        1.,
    )
    .unwrap();
    let frame = scene.render(&source, &RUN).unwrap();
    let mut video = source.clone();
    frame.composite_bgra(&mut video).unwrap();
    for y in 15..40 {
        for x in -14..48 {
            let [b, g, r, a] = point(&video, x, y);
            assert!((120..=136).contains(&r), "unfiltered color exposed");
            assert_eq!([b, g, a], [r, r, 255]);
        }
    }
    for p in source.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    let opaque = scene.render(&source, &RUN).unwrap();
    assert!(Arc::ptr_eq(&frame, &opaque));
}

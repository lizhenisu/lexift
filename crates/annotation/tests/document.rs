use lexift_annotation::{
    Editor, Extra, Key, Kind, MAX_HISTORY_BYTES, MAX_HISTORY_STEPS, MAX_TEXT_BYTES, MosaicEffect,
    Session, TextAnnotation, Tool, Watermark, WatermarkPosition, has_coverage, render,
    render_with_cursor,
};
use lexift_capture::{Cursor, Frame, Frozen, Image, Mask, Point, Rect, cursor};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};
const CROP: Rect = Rect::new(-128, -64, 128, 110);
fn desktop() -> Frozen {
    let create = |b: Rect, dpi| {
        let mut pixels = Vec::new();
        for y in b.top..b.bottom {
            for x in b.left..b.right {
                let d = (y * 11 + x * 31) as u8;
                pixels.extend_from_slice(&[d, d ^ 0xb6, d.rotate_left(3), 255]);
            }
        }
        Frame::new(b, dpi, Arc::new(pixels)).unwrap()
    };
    Frozen::new(vec![
        create(Rect::new(-144, -72, 0, 127), 96),
        create(Rect::new(0, -72, 144, 127), 120),
    ])
    .unwrap()
}
fn pixels(session: &Session, source: &Frozen) -> Image {
    render(session, source, CROP, &AtomicBool::new(false)).unwrap()
}
fn setup(source: &Frozen, tool: Tool) -> Editor {
    let mut editor = Editor::new();
    assert!(editor.set_monitors(&source.monitors()));
    editor.set_tool(tool);
    editor
}
fn input(editor: &mut Editor, a: (f32, f32), b: (f32, f32), scale: f32) -> bool {
    assert!(editor.begin(a, scale));
    editor.update(b, false);
    editor.finish(b, false)
}
fn click(editor: &mut Editor, at: (f32, f32)) -> bool {
    input(editor, at, at, 1.)
}
fn text(editor: &mut Editor, at: (f32, f32), content: &str) {
    assert!(click(editor, at));
    let request = editor.text_request().unwrap();
    let mut values = request.text.clone();
    values.content = content.into();
    assert!(editor.commit_text(&request, values));
}
fn read(image: &Image, x: i32, y: i32) -> [u8; 4] {
    let index = ((y - image.bounds.top) as usize * image.width() as usize
        + (x - image.bounds.left) as usize)
        * 4;
    image.pixels[index..index + 4].try_into().unwrap()
}
#[test]
fn held_stroke_and_retained_pointer_follow_each_export_contract() {
    let source = desktop();
    let mut editor = setup(&source, Tool::Rectangle);
    assert!(editor.begin((-30., -22.), 1.));
    editor.update((50., 47.), false);
    assert!(editor.export_snapshot(false).objects.is_empty());
    let pinned = editor.export_snapshot(true);
    assert_eq!(pinned.objects.len(), 1);
    assert!(editor.finish((50., 47.), false));
    assert_eq!(editor.export_snapshot(false).objects.len(), 1);

    let mut session = editor.snapshot();
    let before = pixels(&session, &source);
    let old_charge = session.image_snapshot_bytes();
    let pointer = Cursor {
        bounds: Rect::new(-1, -1, 1, 1),
        hotspot: Point { x: 0, y: 0 },
        pixels: cursor::Pixels::Alpha([222, 4, 71, 255].repeat(4)),
    };
    let expected = render_with_cursor(
        &session,
        &source,
        CROP,
        Some(&pointer),
        &AtomicBool::new(false),
    )
    .unwrap();
    session.image_cursor = Some(Arc::new(pointer));
    let reopened = session.restored_image();
    assert!(reopened.image_snapshot_bytes() >= old_charge + 16);
    assert_ne!(before, expected);
    assert_eq!(pixels(&reopened, &source), expected);
    assert_eq!(
        source.sample(Point { x: 0, y: 0 }).unwrap().color,
        lexift_capture::Rgb(0, 182, 0)
    );
}

#[test]
fn all_sixteen_tools_render_real_pixels_and_round_trip_undo_on_mixed_dpi() {
    let source = desktop();
    let base = source.crop(CROP).unwrap();
    let mut completed = 0;
    for &tool in Tool::ALL {
        let Some(kind) = tool.kind() else { continue };
        let mut editor = setup(&source, tool);
        match tool {
            Tool::Text => text(&mut editor, (-65., -32.), "高度 42\nTest"),
            Tool::Polyline => {
                for at in [(-90., -33.), (-12., 52.), (87., -27.)] {
                    assert!(click(&mut editor, at));
                }
                editor.update((90., 101.), false);
                let snapshot = editor.snapshot();
                assert_eq!(snapshot.objects[0].points.len(), 3);
                assert_eq!(editor.preview().objects[0].points.len(), 4);
                assert!(editor.key(Key::Escape, true));
            }
            _ => assert!(
                input(&mut editor, (-58., -27.), (60., 66.), 1.25),
                "{kind:?}"
            ),
        }
        assert_eq!(editor.session().objects.len(), 1);
        assert_eq!(editor.session().objects[0].kind, kind);
        let result = pixels(&editor.snapshot(), &source);
        let changed = result
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(base.pixels.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 40, "{kind:?} changed {changed}");
        assert!(editor.undo(), "{kind:?}");
        assert!(editor.session().objects.is_empty());
        assert_eq!(pixels(&editor.snapshot(), &source), base);
        assert!(editor.redo());
        assert_eq!(pixels(&editor.snapshot(), &source), result, "{kind:?}");
        completed += 1;
    }
    assert_eq!(completed, 16);
}

#[test]
fn transparent_source_and_partial_coverage_never_leak_hidden_desktop_or_cursor() {
    let source = desktop();
    let mut editor = setup(&source, Tool::Rectangle);
    editor.session_mut().image_mask = Some(Arc::new(Mask::from(vec![
        Rect::new(-128, -64, -40, 110),
        Rect::new(40, -64, 128, 110),
    ])));
    let pointer = Cursor {
        bounds: Rect::new(-70, -10, 25, 10),
        hotspot: Point { x: 3, y: 5 },
        pixels: cursor::Pixels::Alpha([64, 77, 130, 255].repeat(95 * 20)),
    };
    let render_cursor = |e: &Editor| {
        render_with_cursor(
            e.session(),
            &source,
            CROP,
            Some(&pointer),
            &AtomicBool::new(false),
        )
        .unwrap()
    };
    let cut = render_cursor(&editor);
    assert_eq!(read(&cut, -60, 0), [64, 77, 130, 255]);
    assert_eq!(read(&cut, 1, 0), [0; 4]);
    editor.settings_mut().style.fill = true;
    editor.settings_mut().style.rounding = 0.;
    editor.settings_mut().style.color = [140, 12, 65];
    assert!(input(&mut editor, (-66., -8.), (9., 8.), 1.));
    let marked = render_cursor(&editor);
    assert_eq!(read(&marked, -60, 0), [140, 12, 65, 255]);
    assert_eq!(read(&marked, 1, 0), [140, 12, 65, 255]);
    assert_eq!(read(&marked, 13, 0), [0; 4]);
    let alpha = Image::new(Rect::new(0, 0, 2, 1), vec![247, 0, 0, 128, 10, 30, 40, 0]).unwrap();
    let frozen = Frozen::new(vec![
        Frame::new(alpha.bounds, 96, Arc::new(alpha.pixels.clone())).unwrap(),
    ])
    .unwrap();
    assert_eq!(
        render(
            &Session::new(),
            &frozen,
            alpha.bounds,
            &AtomicBool::new(false)
        )
        .unwrap(),
        alpha
    );
}

#[test]
fn clicking_a_sequence_caption_edits_it_but_a_drag_never_reopens_the_editor() {
    for scale in [1., 1.25] {
        let mut editor = setup(&desktop(), Tool::Sequence);
        let origin = (-92., 5.);
        assert!(input(&mut editor, origin, origin, scale));
        let id = editor.selected().unwrap().id;
        assert!(editor.edit_text(id, scale));
        let request = editor.text_request().unwrap();
        let mut caption = request.text.clone();
        caption.content = "Caption 1\n备注".to_owned();
        assert!(editor.commit_text(&request, caption));
        let item = editor.selected().unwrap().clone();
        let at = item.sequence_caption().unwrap().bounds.center();
        let jitter = (at.0 + 1., at.1);
        assert!(input(&mut editor, at, jitter, scale));
        let current = editor.text_request().expect("caption click should edit");
        assert_eq!(current.target, Some(id));
        assert_eq!(current.text.content, "Caption 1\n备注");
        assert_eq!(editor.session().next_sequence, 2);
        assert_eq!(editor.selected(), Some(&item));
        assert!(editor.cancel());
        let drag = (at.0 - 23., at.1 + 24.);
        assert!(editor.begin(at, scale));
        assert!(editor.update(drag, false));
        assert!(editor.finish(at, false));
        assert!(editor.text_request().is_none());
        assert!(input(&mut editor, at, drag, scale));
        assert!(editor.text_request().is_none());
        assert_ne!(editor.selected().unwrap().bounds, item.bounds);
        assert!(editor.undo());
        assert_eq!(editor.session().objects, [item]);
        assert!(editor.undo());
        assert!(
            editor.session().objects[0]
                .sequence_caption()
                .is_some_and(|label| matches!(label.extra, Extra::Text(t) if t.content.is_empty()))
        );
        assert_eq!(editor.session().next_sequence, 2);
    }
}

#[test]
fn toggling_tools_invalidates_callbacks_and_cancelled_number_placement_restores_counter() {
    let source = desktop();
    let mut editor = setup(&source, Tool::Sequence);
    assert!(editor.begin((0., 0.), 1.));
    assert_eq!(editor.session().next_sequence, 2);
    assert!(editor.set_tool(Tool::Text));
    assert_eq!(editor.session().next_sequence, 1);
    assert!(!editor.finish((10., 10.), false));
    assert!(click(&mut editor, (-48., -36.)));
    let stale = editor.text_request().unwrap();
    assert!(editor.key(Key::Escape, true));
    assert!(!editor.commit_text(
        &stale,
        TextAnnotation {
            content: "ignored".into(),
            ..Default::default()
        }
    ));
    text(&mut editor, (-48., -36.), "文字");
    let id = editor.selected().unwrap().id;
    assert!(editor.edit_text(id, 1.));
    let old = editor.text_request().unwrap();
    assert!(editor.cancel());
    assert!(editor.delete());
    assert!(!editor.commit_text(&old, old.text.clone()));
    assert!(editor.session().objects.is_empty());
    assert!(editor.undo());
    assert_eq!(editor.session().objects[0].id, id);
    assert!(editor.edit_text(id, 1.));
    let request = editor.text_request().unwrap();
    assert!(!editor.commit_text(&old, old.text.clone()));
    assert!(!editor.commit_text(
        &request,
        TextAnnotation {
            content: "x".repeat(MAX_TEXT_BYTES + 1),
            ..Default::default()
        }
    ));
    assert!(editor.commit_text(&request, request.text.clone()));
    assert!(editor.session().can_redo());
}

#[test]
fn arrow_wheel_groups_only_consecutive_ticks_inside_the_undo_gap() {
    let source = desktop();
    let mut editor = setup(&source, Tool::Arrow);
    assert!(input(&mut editor, (-92., 20.), (-20., 20.), 1.));
    let id = editor.selected().unwrap().id;
    let original = editor.selected().unwrap().style.width;
    let at = Instant::now() + Duration::from_secs(2);
    for delay in [0, 950, 1900, 2900, 3000] {
        assert!(editor.arrow_wheel(1, at + Duration::from_millis(delay)));
    }
    assert_eq!(editor.selected().unwrap().style.width, original + 5.);
    for width in [original + 3., original] {
        assert!(editor.undo());
        let item = editor
            .selected()
            .expect("undoing width must preserve the existing arrow");
        assert_eq!(item.id, id);
        assert_eq!(item.style.width, width);
    }
    assert!(editor.undo());
    assert!(editor.session().objects.is_empty());
    for width in [original, original + 3., original + 5.] {
        assert!(editor.redo());
        assert_eq!(editor.selected().unwrap().style.width, width);
    }
}

#[test]
fn arrow_click_preview_wheel_coalescing_and_drag_rollback_use_stable_ids() {
    let source = desktop();
    let mut editor = setup(&source, Tool::Arrow);
    assert!(editor.begin((-80., 0.), 1.));
    editor.update((121., 0.), false);
    assert!(editor.finish((-79., 1.), false));
    assert!(editor.session().objects.is_empty());
    editor.update((97., 0.), false);
    assert!(editor.draft().is_some());
    assert!(click(&mut editor, (60., 0.)));
    let id = editor.selected().unwrap().id;
    let now = Instant::now();
    assert!(editor.arrow_wheel(1, now));
    assert!(editor.arrow_wheel(2, now + Duration::from_millis(700)));
    editor.flush_width();
    assert_eq!(editor.selected().unwrap().style.width, 7.);
    let before = editor.selected().unwrap().clone();
    assert!(editor.begin((60., 0.), 1.));
    editor.update((65., 35.), false);
    assert!(editor.cancel());
    assert_eq!(editor.selected(), Some(&before));
    assert!(editor.undo());
    assert!(editor.session().objects.is_empty());
    assert!(editor.redo());
    assert_eq!(editor.selected().unwrap().id, id);
    assert_eq!(editor.selected().unwrap().style.width, 7.);
}

#[test]
fn undo_history_and_transient_text_caches_have_explicit_lifetimes() {
    let mut editor = setup(&desktop(), Tool::Pencil);
    for n in 0..MAX_HISTORY_STEPS + 8 {
        assert!(input(
            &mut editor,
            (-30., n as f32 - 50.),
            (35., n as f32 - 51.),
            1.
        ));
    }
    assert!(editor.session().history_bytes() <= MAX_HISTORY_BYTES);
    assert_eq!(
        std::iter::from_fn(|| editor.undo().then_some(())).count(),
        MAX_HISTORY_STEPS
    );
    assert_eq!(editor.session().objects.len(), 8);
    assert!(editor.key(Key::ShiftUndo, false));
    assert_eq!(editor.session().objects.len(), 9);
    assert!(editor.key(Key::ShiftUndo, true));
    assert!(
        !editor.session().has_content()
            && !editor.session().can_undo()
            && !editor.session().can_redo()
    );
    lexift_annotation::clear_render_cache();
}

#[test]
fn brush_eraser_sees_only_existing_ink_new_marks_survive_and_control_handles_do_not_export() {
    let source = desktop();
    for eraser in [Tool::EraserBrush, Tool::EraserRectangle] {
        let mut editor = setup(&source, Tool::Rectangle);
        editor.settings_mut().style.fill = true;
        editor.settings_mut().style.rounding = 0.;
        assert!(input(&mut editor, (-70., -30.), (70., 75.), 1.));
        let start = pixels(editor.session(), &source);
        editor.set_tool(eraser);
        editor.settings_mut().diameter = 35.;
        assert!(input(&mut editor, (-17., -16.), (20., 18.), 1.));
        assert!(has_coverage(editor.session()));
        let erased = pixels(editor.session(), &source);
        assert_eq!(
            read(&erased, 0, 0),
            source.pixel(Point { x: 0, y: 0 }).unwrap()
        );
        assert!(editor.undo());
        assert_eq!(pixels(editor.session(), &source), start);
        assert!(editor.redo());
        assert_eq!(pixels(editor.session(), &source), erased);
        editor.set_tool(Tool::Pencil);
        assert!(input(&mut editor, (-10., 0.), (10., 0.), 1.));
        assert_ne!(
            read(&pixels(editor.session(), &source), 0, 0),
            read(&erased, 0, 0)
        );
    }
}

#[test]
fn masked_and_layered_privacy_effects_cannot_succeed_on_cancelled_or_missing_frame() {
    let source = desktop();
    let mut editor = setup(&source, Tool::Rectangle);
    editor.settings_mut().style.fill = true;
    assert!(input(&mut editor, (-70., -44.), (2., 49.), 1.));
    let before = pixels(editor.session(), &source);
    editor.set_tool(Tool::MosaicArea);
    editor.settings_mut().effect = MosaicEffect::Blur;
    assert!(input(&mut editor, (-30., -39.), (64., 66.), 1.25));
    let blurred = pixels(editor.session(), &source);
    assert_ne!(read(&before, 0, 0), read(&blurred, 0, 0));
    assert_eq!(read(&before, -75, 0), read(&blurred, -75, 0));
    editor.set_tool(Tool::MosaicBrush);
    assert!(input(&mut editor, (-80., -15.), (65., 35.), 1.));
    let layered = pixels(editor.session(), &source);
    assert_ne!(layered, blurred);
    assert!(render(editor.session(), &source, CROP, &AtomicBool::new(true)).is_err());
    assert!(
        render(
            editor.session(),
            &source,
            Rect::new(-200, -100, 180, 168),
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert_eq!(layered, pixels(editor.session(), &source));
}
#[test]
fn keyboard_scope_and_fixed_watermark_template_avoid_unintended_commands() {
    let mut editor = Editor::new();
    for key in "1234567890-=".chars() {
        assert!(!editor.key(Key::Tool(key), false));
        assert!(editor.key(Key::Tool(key), true));
        assert!(editor.key(Key::Tool(key), true));
        assert_eq!(Some(editor.tool()), Tool::shortcut(key));
    }
    editor.set_tool(Tool::Text);
    assert!(click(&mut editor, (0., 0.)));
    assert!(!editor.key(Key::Tool('3'), true));
    assert!(editor.key(Key::Escape, true));
    let at = time::Date::from_calendar_date(2024, time::Month::February, 29)
        .unwrap()
        .with_hms_milli(0, 3, 7, 24)
        .unwrap()
        .assume_utc();
    assert_eq!(
        lexift_annotation::resolve_watermark_template("$yyyy-MM-dd EEEE hh:mm:ss.SSS a$ $$", at),
        "2024-02-29 Thursday 12:03:07.024 AM $"
    );
    editor
        .apply_watermark(Watermark {
            template: "$yyyy$: 示例".into(),
            content: "".into(),
            font_family: "Microsoft YaHei".into(),
            font_size: 24.,
            opacity: 85,
            color: [55, 65, 78],
            position: WatermarkPosition::Center,
        })
        .unwrap();
    let mark = editor.session().watermark.clone().unwrap();
    assert_eq!(mark.content.chars().count(), 8);
    assert!(editor.undo());
    assert!(editor.redo());
    assert_eq!(editor.session().watermark.as_ref(), Some(&mark));
    assert!(
        !editor
            .session()
            .objects
            .iter()
            .any(|item| item.kind == Kind::Text || matches!(&item.extra, Extra::Text(_)))
    );
}

#[test]
fn desktop_save_freezes_uncommitted_text_and_keeps_the_live_request_and_history() {
    let source = desktop();
    let mut doc = setup(&source, Tool::Text);
    let point = (-96., -34.);
    assert!(click(&mut doc, point));
    let pending = doc.text_request().unwrap();
    assert!(
        doc.snapshot_with_text(&pending, "")
            .unwrap()
            .objects
            .is_empty()
    );
    let frozen = doc.snapshot_with_text(&pending, "图层 A").unwrap();
    assert_eq!(frozen.objects.len(), 1);
    assert!(!frozen.can_undo());
    assert!(frozen.selected.is_none());
    assert!(!doc.session().has_content());
    assert!(!doc.session().can_undo());
    assert!(!doc.session().can_redo());
    let mut live = pending.text.clone();
    live.content = "图层 B".into();
    assert!(doc.commit_text(&pending, live));
    let id = doc.session().objects[0].id;
    assert!(doc.edit_text(id, 1.));
    assert!(doc.snapshot_with_text(&pending, "stale").is_none());
    let editing = doc.text_request().unwrap();
    assert!(
        doc.snapshot_with_text(&editing, &"x".repeat(MAX_TEXT_BYTES + 1))
            .is_none()
    );
    let frozen2 = doc.snapshot_with_text(&editing, "图层 C").unwrap();
    assert_eq!(frozen2.objects.len(), 1);
    assert_eq!(frozen2.objects[0].id, id);
    assert!(matches!(&frozen2.objects[0].extra, Extra::Text(t) if t.content == "图层 C"));
    assert!(
        doc.snapshot_with_text(&editing, "")
            .unwrap()
            .objects
            .is_empty()
    );
    assert!(matches!(&doc.session().objects[0].extra, Extra::Text(t) if t.content == "图层 B"));
    assert!(doc.cancel());
    assert!(doc.undo());
    assert!(doc.session().objects.is_empty());
    assert!(doc.redo());
    assert_eq!(doc.session().objects[0].id, id);
}

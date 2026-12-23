use super::*;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, Focusable, TestAppContext, Window, base::Root, px,
    size, test::TestWindowExt,
};
use lexift_annotation::{Extra, Kind};
use lexift_capture::{Frame, Frozen, Rect};
use lexift_ui::{Accent, Appearance, Language, Mode};
use std::sync::Arc;
mod fonts;
mod language;
mod watermark;

const BOUNDS: Rect = Rect::new(-600, -120, 600, 480);
struct Fixture {
    canvas: Entity<Canvas>,
    bar: Entity<Toolbar>,
    window: AnyWindowHandle,
}
fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default()
            .with_language(Language::English)
            .install(cx);
    });
}

impl Fixture {
    fn open(cx: &mut TestAppContext, host: Host, width: f32) -> Self {
        let mut state = None;
        let window = cx.open_window(size(px(width), px(530.)), |window, cx| {
            let canvas = cx.new(|cx| Canvas::new(vec![(BOUNDS, 1.)], host, cx));
            let bar = cx.new(|cx| Toolbar::new(canvas.clone(), window, cx));
            bar.update(cx, |bar, cx| bar.set_max_width(width, cx));
            bar.focus_handle(cx).focus(window, cx);
            window.activate_window();
            state = Some((canvas, bar.clone()));
            Root::new(bar, window, cx)
        });
        cx.run_until_parked();
        let (canvas, bar) = state.unwrap();
        let this = Self {
            canvas,
            bar,
            window: window.into(),
        };
        this.frame(cx, |_, _| {});
        this
    }
    fn frame(&self, cx: &mut TestAppContext, work: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            work(window, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    fn click(&self, cx: &mut TestAppContext, id: &str) {
        self.frame(cx, |w, cx| w.click(id.to_owned(), cx))
    }
    fn tool(&self, cx: &mut TestAppContext, tool: Tool) {
        self.canvas.update(cx, |c, cx| {
            c.set_tool(tool, cx);
        });
        cx.run_until_parked();
        self.frame(cx, |_, _| {});
    }
}
#[gpui_kit::test]
fn every_toolbar_command_is_localized_and_stays_inside_narrow_displays(cx: &mut TestAppContext) {
    init(cx);
    for width in [288., 384., 548., 776., 838.] {
        let f = Fixture::open(cx, Host::Screenshot, width);
        for (lang, mode) in [
            (Language::English, Mode::Light),
            (Language::SimplifiedChinese, Mode::Dark),
        ] {
            cx.update(|cx| {
                Appearance::default()
                    .with_language(lang)
                    .with_mode(mode)
                    .install(cx)
            });
            f.frame(cx, |w, cx| {
                assert_eq!(
                    w.find("anno-arrow").label(),
                    Some(lang.text("箭头", "Arrow"))
                );
                let expected = f.bar.read(cx).preferred_size();
                assert!(expected.width <= px(width));
                let bar = w.find("annotation-toolbar").bounds();
                let mut last = None;
                for id in [
                    "anno-move",
                    "anno-collapse",
                    "anno-pointer",
                    "anno-rectangle",
                    "anno-arrow",
                    "anno-polyline",
                    "anno-pencil",
                    "anno-highlight-line",
                    "anno-text",
                    "anno-number",
                    "anno-mosaic-area",
                    "anno-texture-area",
                    "anno-spot-ellipse",
                    "anno-lens",
                    "anno-watermark",
                    "anno-eraser",
                    "anno-undo",
                    "anno-redo",
                    "anno-delete",
                    "anno-clear",
                    "anno-back",
                ] {
                    let node = w.find(id);
                    assert!(node.label().is_some(), "{id}");
                    let b = node.bounds();
                    assert!(
                        b.size.width > px(0.) && b.size.height > px(0.),
                        "{id} vanished at {width}"
                    );
                    assert!(
                        b.left() >= bar.left()
                            && b.right() <= bar.right()
                            && b.bottom() <= bar.bottom(),
                        "{id} {width} {b:?} {bar:?}"
                    );
                    if let Some(previous) = last {
                        let previous: gpui_kit::Bounds<gpui_kit::Pixels> = previous;
                        assert!(
                            b.left() >= previous.right() || b.top() >= previous.bottom(),
                            "{id} overlaps"
                        );
                    }
                    last = Some(b);
                }
            });
        }
    }
}

#[gpui_kit::test]
fn spotlight_border_controls_follow_the_actual_object(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 956.);
    f.click(cx, "anno-spot-ellipse");
    f.click(cx, "anno-variant-spot-rect");
    f.canvas.update(cx, |doc, cx| {
        assert!(doc.begin((-370., 30.), 1., cx));
        assert!(doc.finish((40., 115.), false, cx));
    });
    cx.run_until_parked();
    f.click(cx, "anno-prop-border");
    f.frame(cx, |w, cx| {
        assert!(w.try_find("anno-prop-color").is_none());
        assert!(w.try_find("anno-prop-width").is_none());
        assert!(w.try_find("anno-prop-radius").is_some());
        assert!(!f.canvas.read(cx).editor().selected().unwrap().style.outline);
    });
    f.click(cx, "anno-undo");
    f.frame(cx, |w, cx| {
        assert!(w.try_find("anno-prop-width").is_some());
        assert!(f.canvas.read(cx).editor().selected().unwrap().style.outline);
    });
    f.click(cx, "anno-variant-spot-ellipse");
    f.frame(cx, |w, _| {
        assert!(w.try_find("anno-prop-radius").is_none());
    });
}

#[gpui_kit::test]
fn palette_and_style_controls_change_selected_object_then_undo(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 800.);
    f.click(cx, "anno-rectangle");
    f.canvas.update(cx, |doc, cx| {
        assert_eq!(doc.tool(), Tool::Rectangle);
        assert!(doc.begin((-350., 30.), 1., cx));
        assert!(doc.finish((30., 75.), false, cx));
    });
    cx.run_until_parked();
    f.click(cx, "anno-prop-fill");
    f.click(cx, "anno-prop-color");
    f.click(cx, "anno-color-256FE3");
    f.frame(cx, |_, cx| {
        let item = f.canvas.read(cx).editor().selected().unwrap();
        assert!(item.style.fill);
        assert_eq!(item.style.color, [37, 111, 227]);
    });
    f.click(cx, "anno-undo");
    f.frame(cx, |_, cx| {
        let item = f.canvas.read(cx).editor().selected().unwrap();
        assert_ne!(item.style.color, [37, 111, 227]);
        assert!(item.style.fill);
    });
    f.click(cx, "anno-redo");
    f.click(cx, "anno-collapse");
    f.frame(cx, |w, cx| {
        assert!(f.bar.read(cx).collapsed());
        assert!(w.try_find("anno-undo").is_none());
        assert_eq!(
            f.canvas.read(cx).snapshot().objects[0].style.color,
            [37, 111, 227]
        );
    });
    f.click(cx, "anno-collapse");
    f.click(cx, "anno-variant-ellipse");
    f.frame(cx, |w, cx| {
        assert_eq!(f.canvas.read(cx).tool(), Tool::Ellipse);
        assert!(w.try_find("anno-prop-radius").is_none());
        assert!(f.canvas.read(cx).editor().selected().is_none());
    });
}

#[gpui_kit::test]
fn numeric_field_and_keyboard_reject_stale_target_changes(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Desktop, 800.);
    f.tool(cx, Tool::Pencil);
    f.click(cx, "anno-prop-width");
    f.click(cx, "anno-plus");
    f.frame(cx, |w, cx| {
        assert!(w.try_find("input-state").is_some());
        assert_eq!(f.canvas.read(cx).editor().settings().style.width, 13.);
        assert!(w.try_find("anno-save").is_some());
    });
    f.tool(cx, Tool::Arrow);
    f.frame(cx, |w, cx| {
        assert!(w.try_find("input-state").is_none());
        assert_eq!(f.canvas.read(cx).editor().settings().style.width, 4.);
    });
    f.canvas.update(cx, |canvas, cx| {
        assert!(!canvas.key(Key::Tool('1'), cx));
        assert!(!canvas.wheel(1, cx));
    });
}

#[gpui_kit::test]
fn key_tools_observe_theme_and_switch_during_capture_without_committing(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 780.);
    for accent in Accent::ALL {
        cx.update(|cx| Appearance::default().with_accent(accent).install(cx));
        f.canvas.update(cx, |doc, cx| {
            assert!(doc.key(Key::Tool('3'), cx));
            assert!(doc.begin((-14., 2.), 1., cx));
            doc.update((130., 35.), false, cx);
            assert!(!doc.key(Key::Tool('7'), cx));
            doc.set_tool(Tool::Pencil, cx);
            assert!(!doc.finish((120., 35.), false, cx));
            assert!(doc.snapshot().objects.is_empty());
        });
        cx.run_until_parked();
        f.frame(cx, |w, _| assert!(w.try_find("anno-prop-width").is_some()));
    }
}

struct ViewFixture {
    canvas: Entity<Canvas>,
    layer: Entity<AnnotationView>,
    window: AnyWindowHandle,
}
impl ViewFixture {
    fn open(cx: &mut TestAppContext) -> Self {
        let mut state = None;
        let window = cx.open_window(size(px(1200.), px(600.)), |window, cx| {
            let canvas = cx.new(|cx| Canvas::new(vec![(BOUNDS, 1.)], Host::Screenshot, cx));
            let layer = cx.new(|cx| AnnotationView::new(canvas.clone(), BOUNDS, window, cx));
            window.activate_window();
            state = Some((canvas, layer.clone()));
            Root::new(layer, window, cx)
        });
        cx.run_until_parked();
        let (canvas, layer) = state.unwrap();
        Self {
            canvas,
            layer,
            window: window.into(),
        }
    }
    fn frame(&self, cx: &mut TestAppContext, work: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            work(window, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn recording_desktop_ink_survives_independent_edits_and_retires_with_its_view(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = ViewFixture::open(cx);
    let mut original = Editor::new();
    original.set_tool(Tool::Rectangle);
    original.begin((-510., -40.), 1.);
    original.finish((-421., 50.), false);
    let mut document = original.snapshot();
    document.displays = vec![BOUNDS];
    let document = Arc::new(document);
    let source = Frozen::new(vec![
        Frame::new(BOUNDS, 96, Arc::new([18, 81, 31, 255].repeat(1200 * 600))).unwrap(),
    ])
    .unwrap();
    let suspend = || {
        Arc::new(
            lexift_annotation::DesktopInk::suspend(
                document.clone(),
                &source,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap(),
        )
    };
    let layer = suspend();
    let weak = Arc::downgrade(&layer);
    f.layer.update(cx, |v, cx| {
        v.set_recording_layer(RecordingLayer::Ink, cx);
        v.set_scale(1.25, cx);
        v.set_desktop_ink(layer, cx);
    });
    // A stale display must not admit a blank recording. Then install the
    // exact monitor scale, as the Windows host does before presentation.
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(f.layer.read(cx).pixel_count(), 0);
        assert_eq!(f.layer.read(cx).revision(), None);
    });
    f.layer.update(cx, |v, cx| v.set_scale(1., cx));
    // Supersede the retry worker before it posts a completion.
    f.canvas.update(cx, |doc, cx| {
        doc.set_tool(Tool::Rectangle, cx);
        doc.begin((-500., -30.), 1., cx);
        doc.finish((-425., 55.), false, cx);
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(f.layer.read(cx).pixel_count(), 2 * 512 * 512);
        assert_eq!(
            f.layer.read(cx).revision(),
            Some(f.canvas.read(cx).revision())
        );
        let editing = f.canvas.read(cx).snapshot();
        assert_eq!(editing.objects.len(), 1);
        assert_eq!(editing.objects[0].id, document.objects[0].id);
        assert_ne!(editing.objects[0].bounds, document.objects[0].bounds);
    });
    f.canvas.update(cx, |doc, cx| doc.clear(cx));
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(f.layer.read(cx).pixel_count(), 512 * 512);
        assert!(f.canvas.read(cx).snapshot().objects.is_empty());
        assert_eq!(document.objects.len(), 1);
    });
    f.layer.update(cx, |v, cx| {
        v.set_recording_layer(RecordingLayer::Controls, cx)
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| assert_eq!(f.layer.read(cx).pixel_count(), 0));
    assert!(weak.upgrade().is_none());
    // Closing a populated ink view must not retain its desktop or textures.
    let next = suspend();
    let retained = Arc::downgrade(&next);
    let view = f.layer.downgrade();
    f.layer.update(cx, |v, cx| {
        v.set_recording_layer(RecordingLayer::Ink, cx);
        v.set_desktop_ink(next, cx);
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(f.layer.read(cx).pixel_count(), 512 * 512)
    });
    // Release the fixture's extra entity handle on the app turn so GPUI
    // actually drains its deferred entity release callbacks.
    cx.update_window(f.window, move |_, w, _| {
        w.remove_window();
        drop(f);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(view.upgrade().is_none());
    assert!(retained.upgrade().is_none());
}

#[gpui_kit::test]
fn recording_toolbar_has_only_document_actions_and_keeps_pixel_owners_separate(
    cx: &mut TestAppContext,
) {
    init(cx);
    let controls = Fixture::open(cx, Host::Recording, 812.);
    controls.frame(cx, |w, cx| {
        for id in [
            "anno-copy",
            "anno-ocr",
            "anno-pin",
            "anno-save",
            "anno-back",
            "anno-record",
        ] {
            assert!(w.try_find(id).is_none());
        }
        assert!(w.try_find("anno-rectangle").is_some());
        assert!(!controls.bar.read(cx).busy(cx));
    });
    let ink = ViewFixture::open(cx);
    ink.layer.update(cx, |view, cx| {
        view.set_recording_layer(RecordingLayer::Ink, cx)
    });
    let mut plane = None;
    let window: AnyWindowHandle = cx
        .open_window(size(px(1200.), px(600.)), |w, cx| {
            let view = cx.new(|cx| {
                let mut next = AnnotationView::new(ink.canvas.clone(), BOUNDS, w, cx);
                next.set_recording_layer(RecordingLayer::Controls, cx);
                next
            });
            plane = Some(view.clone());
            Root::new(view, w, cx)
        })
        .into();
    let plane = plane.unwrap();
    ink.canvas.update(cx, |doc, cx| {
        doc.set_tool(Tool::Rectangle, cx);
        doc.begin((-510., -40.), 1., cx);
        doc.finish((-401., 42.), false, cx);
    });
    cx.run_until_parked();
    ink.frame(cx, |_, cx| {
        assert!(ink.layer.read(cx).pixel_count() > 0);
        assert_eq!(ink.layer.read(cx).revision(), plane.read(cx).revision());
    });
    let weak = plane.downgrade();
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    drop(plane);
    cx.run_until_parked();
    assert!(weak.upgrade().is_none());
    ink.frame(cx, |_, cx| assert!(ink.layer.read(cx).pixel_count() > 0));
}
#[gpui_kit::test]
fn one_transparent_tile_is_enough_for_a_local_stroke_and_cancellation_releases_it(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = ViewFixture::open(cx);
    f.canvas.update(cx, |doc, cx| {
        doc.set_tool(Tool::Rectangle, cx);
        doc.begin((-510., -40.), 1., cx);
        for i in 0..32 {
            doc.update((-500. + i as f32 * 2., 32.), false, cx);
        }
        doc.finish((-421., 50.), false, cx);
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(
            f.layer.read(cx).revision(),
            Some(f.canvas.read(cx).revision())
        );
        assert_eq!(f.layer.read(cx).pixel_count(), 512 * 512);
    });
    f.layer.update(cx, |v, cx| {
        v.set_clip(Some(Rect::new(-500, -40, -421, 50)), cx)
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(f.layer.read(cx).pixel_count(), 79 * 90)
    });
    f.layer.update(cx, |v, cx| v.cancel(cx));
    f.canvas.update(cx, |doc, cx| {
        doc.key(Key::Undo, cx);
        doc.key(Key::Redo, cx);
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| assert_eq!(f.layer.read(cx).pixel_count(), 0));
    f.layer.update(cx, |v, cx| v.refresh(cx));
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(f.layer.read(cx).pixel_count(), 79 * 90)
    });
}

#[gpui_kit::test]
fn effects_wait_for_an_immutable_frame_and_release_sources_on_clear(cx: &mut TestAppContext) {
    init(cx);
    let f = ViewFixture::open(cx);
    f.canvas.update(cx, |doc, cx| {
        doc.set_tool(Tool::MosaicArea, cx);
        doc.begin((-75., 20.), 1., cx);
        doc.finish((45., 120.), false, cx);
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert!(f.canvas.read(cx).requires_frame());
        assert_ne!(
            f.layer.read(cx).revision(),
            Some(f.canvas.read(cx).revision())
        );
    });
    let pixels = Arc::new([37, 53, 181, 255].repeat(1200 * 600));
    let weak = Arc::downgrade(&pixels);
    let source = Frozen::new(vec![Frame::new(BOUNDS, 96, pixels).unwrap()]).unwrap();
    f.canvas
        .update(cx, |doc, cx| doc.replace_source(Some(source), cx));
    cx.run_until_parked();
    f.frame(cx, |_, cx| {
        assert_eq!(
            f.layer.read(cx).revision(),
            Some(f.canvas.read(cx).revision())
        );
        assert!(f.layer.read(cx).pixel_count() > 0);
    });
    f.canvas.update(cx, |doc, cx| {
        doc.clear(cx);
        doc.replace_source(None, cx);
    });
    cx.run_until_parked();
    f.frame(cx, |_, cx| assert_eq!(f.layer.read(cx).pixel_count(), 0));
    assert!(weak.upgrade().is_none());
}

#[gpui_kit::test]
fn fonts_are_lazy_and_failed_requests_can_be_retried_from_the_toolbar(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 800.);
    f.tool(cx, Tool::Rectangle);
    f.canvas.update(cx, |doc, cx| {
        assert_eq!(doc.font_state(), FontState::Idle);
        doc.prepare_fonts_with(|| false, cx);
        doc.set_tool(Tool::Text, cx);
        doc.prepare_fonts_with(|| panic!("duplicate request"), cx);
        assert_eq!(doc.font_state(), FontState::Loading);
        assert!(!doc.begin((20., 30.), 1., cx));
    });
    cx.run_until_parked();
    let mut color_before = None;
    f.frame(cx, |window, cx| {
        assert_eq!(f.canvas.read(cx).font_state(), FontState::Failed);
        assert!(window.try_find("anno-font-retry").is_some());
        color_before = Some(window.find("anno-prop-color").bounds());
    });
    f.tool(cx, Tool::Sequence);
    f.frame(cx, |_, cx| {
        assert_eq!(f.canvas.read(cx).font_state(), FontState::Failed)
    });
    f.click(cx, "anno-font-retry");
    cx.run_until_parked();
    for tool in [Tool::Text, Tool::Watermark, Tool::Sequence] {
        f.tool(cx, tool);
        f.frame(cx, |window, cx| {
            assert_eq!(f.canvas.read(cx).font_state(), FontState::Ready);
            assert!(window.try_find("anno-font-retry").is_none());
            assert!(window.try_find("anno-prop-font").is_some());
            if tool == Tool::Text {
                assert_eq!(Some(window.find("anno-prop-color").bounds()), color_before);
            }
        });
    }
}

#[gpui_kit::test]
fn closing_while_fonts_load_releases_the_canvas_and_reopening_starts_idle(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 800.);
    f.canvas.update(cx, |doc, cx| {
        doc.set_tool(Tool::Sequence, cx);
        assert_eq!(doc.font_state(), FontState::Loading);
    });
    let weak = f.canvas.downgrade();
    cx.update_window(f.window, |_, w, _| w.remove_window())
        .unwrap();
    drop(f);
    cx.run_until_parked();
    assert!(weak.upgrade().is_none());
    let next = Fixture::open(cx, Host::Screenshot, 800.);
    next.frame(cx, |_, cx| {
        assert_eq!(next.canvas.read(cx).font_state(), FontState::Idle)
    });
    next.tool(cx, Tool::Sequence);
    next.frame(cx, |_, cx| {
        assert_eq!(next.canvas.read(cx).font_state(), FontState::Ready)
    });
}

#[gpui_kit::test]
fn an_outside_click_only_confirms_the_current_caption(cx: &mut TestAppContext) {
    init(cx);
    let f = ViewFixture::open(cx);
    f.canvas.update(cx, |canvas, cx| {
        canvas.set_tool(Tool::Sequence, cx);
    });
    cx.run_until_parked();
    let id = f.canvas.update(cx, |canvas, cx| {
        assert!(canvas.begin((-120., 80.), 1., cx));
        assert!(canvas.finish((-120., 80.), false, cx));
        let id = canvas.editor.selected().unwrap().id;
        assert!(canvas.edit_text(id, 1., cx));
        id
    });
    cx.run_until_parked();
    f.frame(cx, |w, cx| {
        w.press("a", cx);
        w.press("enter", cx);
        w.press("b", cx);
    });
    let revision = f.canvas.update(cx, |canvas, cx| {
        canvas.accept_inline(cx);
        canvas.revision()
    });
    cx.run_until_parked();
    f.canvas.update(cx, |canvas, cx| {
        assert!(!canvas.text_editing());
        let item = canvas.editor.selected().unwrap();
        assert!(matches!(&item.extra, Extra::Sequence(s) if s.caption.content == "a\nb"));
        assert!(canvas.edit_text(id, 1., cx));
    });
    cx.run_until_parked();
    f.canvas
        .update(cx, |_, cx| cx.emit(crate::canvas::CommitInline(revision)));
    cx.run_until_parked();
    f.canvas.update(cx, |canvas, cx| {
        assert!(canvas.text_editing());
        assert!(canvas.cancel(cx));
        assert_eq!(canvas.snapshot().next_sequence, 2);
    });
}

#[gpui_kit::test]
fn inline_text_commits_with_ctrl_enter_and_escape_drops_the_next_draft(cx: &mut TestAppContext) {
    init(cx);
    let f = ViewFixture::open(cx);
    f.canvas.update(cx, |doc, cx| {
        doc.set_tool(Tool::Text, cx);
    });
    cx.run_until_parked();
    for (x, y) in [(-515., 15.), (560., 430.)] {
        f.canvas.update(cx, |doc, cx| {
            assert_eq!(doc.font_state(), FontState::Ready);
            assert!(doc.begin((x, y), 1., cx));
            assert!(doc.finish((x, y), false, cx));
            assert!(doc.text_editing());
        });
        cx.run_until_parked();
        f.frame(cx, |w, cx| {
            let bounds = w.find("anno-text-editor").bounds();
            assert!(bounds.right() <= px(1200.) && bounds.bottom() <= px(600.));
            assert_eq!(w.find("input-state").focused(), Some(true));
            w.press("x", cx);
            w.press("enter", cx);
            w.press("y", cx);
            w.press(if x < 0. { "ctrl-enter" } else { "escape" }, cx);
        });
        f.frame(cx, |w, cx| {
            assert!(w.try_find("input-state").is_none());
            let doc = f.canvas.read(cx);
            assert!(!doc.text_editing());
            let session = doc.snapshot();
            assert_eq!(session.objects.len(), 1);
            let item = &session.objects[0];
            assert_eq!(item.kind, Kind::Text);
            assert!(matches!(&item.extra,Extra::Text(text)if text.content=="x\ny"));
        });
    }
}

#[gpui_kit::test]
fn invalid_or_revoked_output_actions_are_absent_from_visible_and_secondary_rows(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 820.);
    f.click(cx, "anno-output-more");
    f.frame(cx, |w, _| {
        for id in ["anno-long", "anno-record", "anno-output-options"] {
            assert!(w.try_find(id).is_some(), "{id}");
        }
    });
    f.bar.update(cx, |bar, cx| {
        bar.set_actions(
            &[Action::Ocr, Action::Ocr, Action::Save, Action::ClipboardPin],
            cx,
        )
    });
    cx.run_until_parked();
    f.frame(cx, |w, cx| {
        assert_eq!(f.bar.read(cx).actions(), &[Action::Ocr, Action::Save]);
        for id in [
            "anno-output-more",
            "anno-record",
            "anno-long",
            "anno-output-options",
            "anno-clipboard-pin",
            "anno-copy",
        ] {
            assert!(w.try_find(id).is_none(), "{id}");
        }
        assert!(w.try_find("anno-ocr").is_some());
        assert!(w.try_find("anno-save").is_some());
    });
}

#[gpui_kit::test]
fn compact_and_wide_property_panels_keep_controls_inside_the_surface(cx: &mut TestAppContext) {
    init(cx);
    for width in [264., 384., 800.] {
        let f = Fixture::open(cx, Host::Screenshot, width);
        for (tool, property) in [
            (Tool::Rectangle, "color"),
            (Tool::Pencil, "color"),
            (Tool::MosaicArea, "effect"),
            (Tool::Sequence, "number"),
            (Tool::Watermark, "template"),
        ] {
            f.tool(cx, tool);
            if tool != Tool::Watermark {
                f.click(cx, &format!("anno-prop-{property}"));
            }
            f.frame(cx, |w, cx| {
                let b = w.find("annotation-toolbar").bounds();
                let size = f.bar.read(cx).preferred_size();
                assert_eq!(b.size, size);
                let mut present = false;
                for id in [
                    "anno-color-FFFFFF",
                    "anno-channel-2",
                    "anno-apply",
                    "anno-cancel",
                    "anno-field-next",
                    "anno-plus",
                    "anno-minus",
                ] {
                    if let Some(node) = w.try_find(id) {
                        let area = node.bounds();
                        assert!(
                            area.left() >= b.left()
                                && area.right() <= b.right()
                                && area.top() >= b.top()
                                && area.bottom() <= b.bottom(),
                            "{width} {id} {area:?} {b:?}"
                        );
                        present = true;
                    }
                }
                assert!(present, "{tool:?} has no property controls");
            });
        }
    }
}

#[gpui_kit::test]
fn changing_a_parameter_rejects_late_input_when_the_tool_changes(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 820.);
    f.tool(cx, Tool::Pencil);
    f.click(cx, "anno-prop-width");
    f.frame(cx, |w, _| {
        assert_eq!(w.find("input-state").focused(), Some(true))
    });
    f.frame(cx, |w, cx| {
        w.press("ctrl-a", cx);
        w.press("0", cx);
        w.press("enter", cx);
    });
    f.frame(cx, |w, cx| {
        assert!(w.try_find("anno-input-error").is_some());
        assert_eq!(f.canvas.read(cx).editor().settings().style.width, 12.);
    });
    f.tool(cx, Tool::Arrow);
    f.frame(cx, |w, cx| {
        assert!(w.try_find("anno-input-error").is_none());
        assert_eq!(f.canvas.read(cx).editor().settings().style.width, 4.);
    });
}

#[gpui_kit::test]
fn all_hosts_route_only_supported_output_actions(cx: &mut TestAppContext) {
    init(cx);
    for host in [Host::Screenshot, Host::Desktop, Host::Image, Host::Pin] {
        let f = Fixture::open(cx, host, 838.);
        f.frame(cx, |w, _| {
            assert_eq!(w.try_find("anno-back").is_some(), host == Host::Screenshot);
            assert_eq!(w.try_find("anno-copy").is_some(), host != Host::Desktop);
            assert!(w.try_find("anno-save").is_some());
            assert_eq!(
                w.try_find("anno-pin").is_some(),
                matches!(host, Host::Screenshot | Host::Image)
            );
            assert_eq!(w.try_find("anno-ocr").is_some(), host != Host::Desktop);
            assert_eq!(
                w.try_find("anno-open-image").is_some(),
                host == Host::Desktop
            );
            assert_eq!(
                w.try_find("anno-clipboard-pin").is_some(),
                host == Host::Desktop
            );
            assert_eq!(
                w.try_find("anno-close").is_some(),
                matches!(host, Host::Desktop | Host::Pin)
            );
        });
    }
}

#[gpui_kit::test]
fn desktop_capture_row_fits_and_has_an_independent_action_for_each_delay(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    init(cx);
    for width in [264., 344., 824., 956.] {
        let f = Fixture::open(cx, Host::Desktop, width);
        let input = Rc::new(RefCell::new(Vec::new()));
        let output = input.clone();
        let _listen = cx.update(|cx| {
            cx.subscribe(&f.bar, move |_, action: &DesktopAction, _| {
                output.borrow_mut().push(*action);
            })
        });
        f.bar.update(cx, |bar, cx| bar.enable_desktop_actions(cx));
        f.frame(cx, |w, _| {
            assert_eq!(w.find("anno-pointer").checked(), Some(true));
            assert_eq!(w.find("anno-rectangle").checked(), Some(false));
        });
        f.click(cx, "anno-capture");
        for (id, command) in [
            ("anno-delay-3", DesktopAction::Delay(3)),
            ("anno-delay-5", DesktopAction::Delay(5)),
            ("anno-delay-10", DesktopAction::Delay(10)),
            ("anno-custom", DesktopAction::Custom),
            ("anno-multiple", DesktopAction::Multiple),
            ("anno-regions", DesktopAction::Regions),
            ("anno-history", DesktopAction::ImageHistory),
        ] {
            f.click(cx, "anno-capture-options");
            f.frame(cx, |w, cx| {
                let b = w.find(id).bounds();
                let total = f.bar.read(cx).preferred_size();
                assert!(
                    b.left() >= px(0.) && b.right() <= total.width && b.bottom() <= total.height,
                    "{id} {b:?} {total:?}"
                );
                w.click(id, cx);
            });
            assert_eq!(input.borrow().last(), Some(&command));
        }
        assert_eq!(input.borrow().len(), 8);
        assert_eq!(input.borrow()[0], DesktopAction::Capture);
        f.click(cx, "anno-capture-options");
        f.click(cx, "anno-collapse");
        f.frame(cx, |w, _| {
            assert!(w.try_find("anno-capture").is_none());
            assert!(w.try_find("anno-delay-3").is_none());
        });
        f.click(cx, "anno-collapse");
        f.frame(cx, |w, _| {
            assert!(w.try_find("anno-capture").is_some());
            assert!(w.try_find("anno-delay-3").is_none());
        });
    }
}

#[gpui_kit::test]
fn closing_a_temporary_parameter_keeps_the_canvas_keyboard_path(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 824.);
    for tool in [Tool::Watermark, Tool::Pencil] {
        f.tool(cx, tool);
        if tool == Tool::Pencil {
            f.click(cx, "anno-prop-width");
        }
        f.frame(cx, |w, cx| {
            assert_eq!(w.find("input-state").focused(), Some(true));
            w.press("escape", cx);
        });
        f.frame(cx, |w, cx| {
            assert!(w.try_find("input-state").is_none());
            assert!(f.bar.focus_handle(cx).is_focused(w));
        });
    }
    f.click(cx, "anno-prop-width");
    f.click(cx, "anno-cancel");
    f.frame(cx, |w, cx| assert!(f.bar.focus_handle(cx).is_focused(w)));
}

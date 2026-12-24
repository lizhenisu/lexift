use super::*;
use lexift_annotation::{Watermark, WatermarkPosition, default_font_family, font_families};

fn language(cx: &mut TestAppContext, language: Language) {
    cx.update(|cx| {
        cx.global::<Appearance>()
            .with_language(language)
            .install(cx);
    });
    cx.run_until_parked();
}

fn current(f: &Fixture, cx: &mut TestAppContext) -> String {
    cx.update(|cx| {
        f.canvas
            .read(cx)
            .editor()
            .settings()
            .text
            .font_family
            .clone()
    })
}

#[gpui_kit::test]
fn font_picker_changes_one_tool_and_uses_the_same_alias_after_reopen(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 940.);
    f.tool(cx, Tool::Text);
    assert_eq!(current(&f, cx), default_font_family("en").unwrap());
    let chosen = &font_families()[0];
    f.click(cx, "anno-prop-font");
    f.frame(cx, |w, cx| w.press("home", cx));
    f.click(cx, "anno-option-0");
    assert_eq!(&current(&f, cx), chosen);
    language(cx, Language::SimplifiedChinese);
    assert_eq!(&current(&f, cx), chosen);
    f.tool(cx, Tool::Sequence);
    let zh = default_font_family("zh-CN").unwrap();
    assert_eq!(current(&f, cx), zh);
    cx.update_window(f.window, |_, w, _| w.remove_window())
        .unwrap();
    drop(f);
    cx.run_until_parked();
    let next = Fixture::open(cx, Host::Desktop, 920.);
    next.tool(cx, Tool::Text);
    assert_eq!(&current(&next, cx), chosen);
    next.tool(cx, Tool::Watermark);
    assert_eq!(current(&next, cx), zh);
    language(cx, Language::English);
    assert_eq!(current(&next, cx), default_font_family("en").unwrap());
    next.tool(cx, Tool::Text);
    assert_eq!(&current(&next, cx), chosen);
}

fn assert_current_option(f: &Fixture, cx: &mut TestAppContext, index: usize) {
    f.frame(cx, |window, _| {
        let option = window.find(format!("anno-option-{index}"));
        assert_eq!(option.label(), Some(font_families()[index].as_str()));
        assert_eq!(option.checked(), Some(true));
        assert_eq!(window.find("input-state").focused(), Some(true));
        let field = window.find("annotation-toolbar").bounds();
        assert!(option.bounds().left() >= field.left());
        assert!(option.bounds().right() <= field.right());
    });
}

#[gpui_kit::test]
fn accepting_an_untouched_font_does_not_pin_a_language_default(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 940.);
    f.tool(cx, Tool::Text);
    let family = current(&f, cx);
    let index = font_families().iter().position(|v| v == &family).unwrap();
    f.click(cx, "anno-prop-font");
    f.frame(cx, |w, cx| w.press("enter", cx));
    assert_eq!(current(&f, cx), family);
    f.click(cx, "anno-prop-font");
    assert_current_option(&f, cx, index);
    language(cx, Language::SimplifiedChinese);
    let chinese = default_font_family("zh-CN").unwrap();
    assert_eq!(current(&f, cx), chinese);
    let index = font_families().iter().position(|v| v == chinese).unwrap();
    assert_current_option(&f, cx, index);
}

#[gpui_kit::test]
fn a_single_font_result_needs_no_paging_controls(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(cx, Host::Screenshot, 940.);
    fixture.tool(cx, Tool::Text);
    fixture.click(cx, "anno-prop-font");
    let longest = font_families().iter().max_by_key(|s| s.len()).unwrap();
    fixture.frame(cx, |w, cx| w.input(longest.as_str(), cx));
    fixture.frame(cx, |w, _| {
        assert!(w.try_find("anno-field-previous").is_none());
        assert!(w.try_find("anno-field-next").is_none());
        let item = w.find("anno-option-0");
        assert_eq!(item.label(), Some(longest.as_str()));
        assert_eq!(item.checked(), Some(true));
        assert!(item.bounds().bottom() <= w.find("annotation-toolbar").bounds().bottom());
    });
}

#[gpui_kit::test]
fn navigating_fonts_is_local_until_confirmed_and_survives_resizing(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 940.);
    f.tool(cx, Tool::Text);
    let initial = current(&f, cx);
    let names = font_families();
    let last = names.len() - 1;
    f.click(cx, "anno-prop-font");
    for (key, index) in [
        ("end", last),
        ("pagedown", last),
        ("down", last),
        ("home", 0),
        ("pageup", 0),
        ("up", 0),
        ("down", 1.min(last)),
    ] {
        f.frame(cx, |w, cx| w.press(key, cx));
        assert_current_option(&f, cx, index);
        assert_eq!(current(&f, cx), initial);
    }
    f.bar.update(cx, |b, cx| b.set_max_width(288., cx));
    assert_current_option(&f, cx, 1.min(last));
    f.frame(cx, |w, cx| w.press("escape", cx));
    assert_eq!(current(&f, cx), initial);
    f.bar.update(cx, |b, cx| b.set_max_width(940., cx));
    f.click(cx, "anno-prop-font");
    f.frame(cx, |w, cx| w.press("end", cx));
    f.frame(cx, |w, cx| w.press("enter", cx));
    assert_eq!(current(&f, cx), names[last]);
    f.click(cx, "anno-prop-font");
    assert_current_option(&f, cx, last);
    f.frame(cx, |w, cx| w.input("NoSuchLexiftFamily000", cx));
    f.frame(cx, |w, _| {
        assert_eq!(w.find("anno-font-empty").label(), Some("No matching fonts"));
    });
    f.frame(cx, |w, cx| w.press("enter", cx));
    assert_eq!(current(&f, cx), names[last]);
    f.frame(cx, |w, cx| {
        assert!(w.try_find("anno-option-0").is_none());
        assert!(w.try_find("anno-input-error").is_none());
        assert_eq!(w.find("input-state").focused(), Some(true));
        w.press("secondary-a", cx);
        w.input(names[0].as_str(), cx);
    });
    f.frame(cx, |w, cx| w.press("enter", cx));
    assert_eq!(current(&f, cx), names[0]);
}

#[gpui_kit::test]
fn a_second_document_changes_the_next_preset_but_not_an_existing_object(cx: &mut TestAppContext) {
    init(cx);
    let a = Fixture::open(cx, Host::Screenshot, 940.);
    a.tool(cx, Tool::Text);
    let original = current(&a, cx);
    a.canvas.update(cx, |doc, cx| {
        assert!(doc.begin((20., 30.), 1., cx));
        assert!(doc.finish((20., 30.), false, cx));
        let request = doc.text_request().unwrap();
        let mut value = request.text.clone();
        value.content = "LX 审核".into();
        assert!(doc.commit_text(&request, value, cx));
    });
    let b = Fixture::open(cx, Host::Image, 940.);
    b.tool(cx, Tool::Text);
    let names = font_families();
    let (key, index) = if names[0] == original {
        ("end", names.len() - 1)
    } else {
        ("home", 0)
    };
    b.click(cx, "anno-prop-font");
    b.frame(cx, |w, cx| w.press(key, cx));
    b.frame(cx, |w, cx| w.press("enter", cx));
    language(cx, Language::SimplifiedChinese);
    assert_eq!(current(&b, cx), names[index]);
    assert_eq!(current(&a, cx), names[index]);
    cx.update(|cx| {
        let doc = a.canvas.read(cx);
        let snapshot = doc.snapshot();
        assert!(matches!(&snapshot.objects[0].extra,Extra::Text(t) if t.font_family == original));
    });
    b.tool(cx, Tool::Sequence);
    assert_eq!(current(&b, cx), default_font_family("zh-CN").unwrap());
}

#[gpui_kit::test]
fn changing_language_keeps_draft_and_created_text_font(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 920.);
    f.tool(cx, Tool::Text);
    let original = current(&f, cx);
    f.canvas.update(cx, |doc, cx| {
        assert!(doc.begin((50., 40.), 1., cx));
        assert!(doc.finish((50., 40.), false, cx));
    });
    language(cx, Language::SimplifiedChinese);
    f.canvas.update(cx, |doc, cx| {
        let request = doc.text_request().unwrap();
        assert_eq!(request.text.font_family, original);
        let mut text = request.text.clone();
        text.content = "Example 字".into();
        assert!(doc.commit_text(&request, text, cx));
    });
    f.tool(cx, Tool::Rectangle);
    f.tool(cx, Tool::Text);
    assert_eq!(current(&f, cx), default_font_family("zh-CN").unwrap());
    f.frame(cx, |_, cx| {
        let doc = f.canvas.read(cx).snapshot();
        assert!(matches!(&doc.objects[0].extra, Extra::Text(s) if s.font_family == original));
    });
}

#[gpui_kit::test]
fn watermark_style_edits_preserve_the_time_captured_at_application(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 940.);
    f.canvas.update(cx, |doc, cx| {
        doc.editor.session_mut().set_watermark(Some(Watermark {
            template: "$yyyy-MM-dd HH:mm:ss$".into(),
            content: "2001-02-03 04:05:06".into(),
            font_family: "Arial".into(),
            font_size: 22.,
            opacity: 82,
            color: [34, 45, 56],
            position: WatermarkPosition::Center,
        }));
        doc.changed(cx);
    });
    f.tool(cx, Tool::Watermark);
    f.click(cx, "anno-cancel");
    f.click(cx, "anno-prop-size");
    f.click(cx, "anno-plus");
    f.frame(cx, |_, cx| {
        let mark = f.canvas.read(cx).snapshot().watermark.unwrap();
        assert_eq!(mark.font_size, 23.);
        assert_eq!(mark.template, "$yyyy-MM-dd HH:mm:ss$");
        assert_eq!(mark.content, "2001-02-03 04:05:06");
        assert_eq!(mark.font_family, "Arial");
    });
}

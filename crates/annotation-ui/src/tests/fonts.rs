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

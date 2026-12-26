use super::*;

fn switch(cx: &mut TestAppContext, language: Language) {
    cx.update(|cx| {
        cx.global::<Appearance>()
            .with_language(language)
            .install(cx)
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn font_search_and_watermark_keep_their_input_and_cursor_when_relabelled(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 940.);
    for (tool, zh, en) in [
        (Tool::Text, "搜索字体", "Find a font"),
        (Tool::Watermark, "水印内容", "Watermark text"),
    ] {
        f.tool(cx, tool);
        if tool == Tool::Text {
            f.click(cx, "anno-prop-font");
        }
        f.frame(cx, |w, cx| {
            assert_eq!(w.find("input-state").placeholder(), Some(en));
            assert_eq!(w.find("input-state").focused(), Some(true));
            w.press("secondary-a", cx);
            w.input("ab", cx);
            w.press("left", cx);
        });
        switch(cx, Language::SimplifiedChinese);
        f.frame(cx, |w, cx| {
            let field = w.find("input-state");
            assert_eq!(field.placeholder(), Some(zh));
            assert_eq!(field.value(), Some("ab"));
            assert_eq!(field.focused(), Some(true));
            w.input("x", cx);
        });
        switch(cx, Language::English);
        f.frame(cx, |w, _| {
            let field = w.find("input-state");
            assert_eq!(field.placeholder(), Some(en));
            assert_eq!(field.value(), Some("axb"));
            assert_eq!(field.focused(), Some(true));
        });
        f.click(cx, "anno-cancel");
        f.frame(cx, |w, cx| {
            assert!(w.try_find("input-state").is_none());
            assert!(f.canvas.read(cx).snapshot().watermark.is_none());
        });
    }
}

#[gpui_kit::test]
fn inline_text_stays_uncommitted_and_localized_until_explicit_accept(cx: &mut TestAppContext) {
    init(cx);
    let f = ViewFixture::open(cx);
    f.canvas.update(cx, |doc, cx| {
        doc.set_tool(Tool::Text, cx);
    });
    cx.run_until_parked();
    f.canvas.update(cx, |doc, cx| {
        assert!(doc.begin((50., 40.), 1., cx));
        assert!(doc.finish((50., 40.), false, cx));
    });
    cx.run_until_parked();
    f.frame(cx, |w, cx| {
        assert_eq!(w.find("input-state").placeholder(), Some("Edit text"));
        w.input("x字", cx);
        w.press("left", cx);
    });
    switch(cx, Language::SimplifiedChinese);
    f.frame(cx, |w, cx| {
        let field = w.find("input-state");
        assert_eq!(field.placeholder(), Some("编辑文字"));
        assert_eq!(field.focused(), Some(true));
        assert_eq!(field.value(), Some("x字"));
        assert!(f.canvas.read(cx).snapshot().objects.is_empty());
        w.input("y", cx);
    });
    switch(cx, Language::English);
    f.frame(cx, |w, cx| {
        assert_eq!(w.find("input-state").value(), Some("xy字"));
        w.press("ctrl-enter", cx);
    });
    switch(cx, Language::SimplifiedChinese);
    f.frame(cx, |w, cx| {
        assert!(w.try_find("input-state").is_none());
        let session = f.canvas.read(cx).snapshot();
        assert_eq!(session.objects.len(), 1);
        assert!(matches!(&session.objects[0].extra, Extra::Text(text) if text.content == "xy字"));
    });
}

#[gpui_kit::test]
fn inline_byte_limit_survives_submit_and_escape_never_creates_text(cx: &mut TestAppContext) {
    init(cx);
    let f = ViewFixture::open(cx);
    f.canvas.update(cx, |canvas, cx| {
        canvas.set_tool(Tool::Text, cx);
    });
    cx.run_until_parked();
    f.canvas.update(cx, |canvas, cx| {
        assert!(canvas.begin((594., 465.), 1., cx));
        assert!(canvas.finish((594., 465.), false, cx));
    });
    cx.run_until_parked();
    let limit = lexift_annotation::MAX_TEXT_BYTES;
    let valid = "文".repeat(limit / 3) + "a";
    assert_eq!(valid.len(), limit);
    f.frame(cx, |w, cx| w.input(&valid, cx));
    f.frame(cx, |w, cx| {
        assert!(w.try_find("anno-text-error").is_none());
        assert_ne!(w.find("anno-text-done").disabled(), Some(true));
        w.input("b", cx);
        w.press("ctrl-enter", cx);
    });
    switch(cx, Language::SimplifiedChinese);
    f.frame(cx, |w, cx| {
        let panel = w.find("anno-text-editor").bounds();
        assert!(panel.right() <= px(1200.) && panel.bottom() <= px(600.));
        assert_eq!(
            w.find("anno-text-error").label(),
            Some("文字超过 64 KiB，请缩短后重试。")
        );
        assert!(w.find("anno-text-done").disabled() == Some(true));
        assert!(w.find("input-state").focused() == Some(true));
        assert!(f.layer.read(cx).draft_snapshot(cx).is_none());
        assert!(f.canvas.read(cx).text_editing());
        w.press("escape", cx);
    });
    f.frame(cx, |w, cx| {
        assert!(w.try_find("anno-text-editor").is_none());
        assert!(f.canvas.read(cx).snapshot().objects.is_empty());
        assert!(!f.canvas.read(cx).text_editing());
        w.remove_window();
    });
}

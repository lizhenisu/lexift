use super::*;

#[gpui_kit::test]
fn the_longest_time_format_fits_at_each_toolbar_width(cx: &mut TestAppContext) {
    init(cx);
    for width in [940., 640., 342., 288.] {
        let f = Fixture::open(cx, Host::Screenshot, width);
        f.tool(cx, Tool::Watermark);
        let mut pages = 1;
        while !cx
            .update_window(f.window, |_, w, cx| {
                w.render_frame(cx);
                w.try_find("anno-option-10").is_some()
            })
            .unwrap()
        {
            f.click(cx, "anno-field-next");
            pages += 1;
            assert!(pages <= 11);
        }
        if width >= 940. {
            assert_eq!(pages, 2);
        }
        f.frame(cx, |w, _| {
            let bar = w.find("annotation-toolbar").bounds();
            let item = w.find("anno-option-10");
            assert_eq!(item.label(), Some("yyyy-MM-dd HH:mm:ss"));
            let option = item.bounds();
            assert!(option.size.width >= px(134.), "{width}: {option:?}");
            assert!(option.left() >= bar.left() && option.right() <= bar.right());
            assert!(w.find("anno-field-next").bounds().right() <= bar.right());
        });
    }
}

#[gpui_kit::test]
fn watermark_accepts_multiple_lines_and_inserts_a_preset_at_the_caret(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 940.);
    f.tool(cx, Tool::Watermark);
    f.frame(cx, |w, cx| {
        assert_eq!(w.find("input-state").focused(), Some(true));
        w.press("a", cx);
        w.press("enter", cx);
        w.press("b", cx);
        w.press("left", cx);
        assert!(f.canvas.read(cx).snapshot().watermark.is_none());
    });
    f.click(cx, "anno-option-0");
    f.frame(cx, |w, cx| {
        assert_eq!(w.find("input-state").focused(), Some(true));
        w.press("ctrl-enter", cx);
    });
    let saved = cx.update(|cx| f.canvas.read(cx).snapshot().watermark.unwrap());
    assert_eq!(saved.template, "a\n$yyyy/MM/dd$b");
    assert!(saved.content.starts_with("a\n"));
    assert!(saved.content.ends_with('b'));
    assert_eq!(saved.content.bytes().filter(u8::is_ascii_digit).count(), 8);
    f.click(cx, "anno-prop-template");
    f.frame(cx, |w, cx| {
        w.press("x", cx);
        w.press("escape", cx);
    });
    f.frame(cx, |w, cx| {
        assert!(w.try_find("input-state").is_none());
        assert_eq!(
            f.canvas.read(cx).snapshot().watermark.as_ref(),
            Some(&saved)
        );
    });
}

#[gpui_kit::test]
fn all_eleven_timestamp_presets_are_reachable_from_a_narrow_watermark_form(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(cx, Host::Screenshot, 342.);
    f.tool(cx, Tool::Watermark);
    let templates = [
        "$yyyy/MM/dd$",
        "$yyyy-MM-dd$",
        "$yyyy.MM.dd$",
        "$MM/dd$",
        "$EEEE$",
        "$HH:mm$",
        "$HH:mm:ss$",
        "$hh:mm a$",
        "$HH:mm:ss.SSS$",
        "$yyyy/MM/dd HH:mm$",
        "$yyyy-MM-dd HH:mm:ss$",
    ];
    for (i, expected) in templates.iter().enumerate() {
        let id = format!("anno-option-{i}");
        if i != 0 {
            f.click(cx, "anno-prop-template");
        }
        for _ in 0..templates.len() {
            let available = cx
                .update_window(f.window, |_, w, cx| {
                    w.render_frame(cx);
                    w.try_find(id.clone()).is_some()
                })
                .unwrap();
            if available {
                break;
            }
            f.click(cx, "anno-field-next");
        }
        f.click(cx, &id);
        f.click(cx, "anno-apply");
        let mark = cx.update(|cx| f.canvas.read(cx).snapshot().watermark.unwrap());
        assert_eq!(&mark.template, expected);
        assert!(!mark.content.is_empty());
        assert!(!mark.content.contains('$'));
    }
}

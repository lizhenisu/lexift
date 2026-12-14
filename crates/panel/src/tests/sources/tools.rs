use super::*;
use lexift_tools::{COPY_PLAIN, COUNT, SAVE_PNG, TRIM, statistics};
use lexift_ui::Msg;

#[test]
fn displayed_columns_have_spacing_without_changing_the_clipboard_source() {
    let original: gpui_kit::SharedString = "明细\t42\r\nB\rC\u{2028}D".into();
    assert_eq!(
        crate::presentation::visible_text(&original).as_ref(),
        "明细    42\nB\nC\nD"
    );
    assert_eq!(original.as_ref(), "明细\t42\r\nB\rC\u{2028}D");
}

const IMAGE: SourceInfo = SourceInfo::ClipboardImage {
    version: 9,
    width: 300,
    height: 180,
};

async fn session(cx: &mut TestAppContext, items: &[SourceInfo]) -> Fixture {
    let opened = Fixture::open(cx).await;
    opened.panel.update(cx, |panel, _| {
        lexift_tools::register(Arc::make_mut(&mut panel.catalog)).unwrap();
    });
    opened.deliver(cx, items);
    opened
}

#[gpui_kit::test]
async fn copy_actions_keep_their_own_version_and_reject_double_submit(cx: &mut TestAppContext) {
    let opened = session(cx, &[SELECT, CLIP]).await;
    opened.frame(cx, |window, cx| {
        window.click("selection-text.copy-plain", cx);
        window.press("enter", cx);
        window.click("clipboard-text.copy-plain", cx);
    });
    let first = opened.request();
    assert_eq!(first.target, Target::new(COPY_PLAIN, SELECT.source()));
    assert_eq!(opened.events.borrow().len(), 1);
    opened
        .panel
        .update(cx, |panel, cx| panel.fail(first, Msg::ClipboardBusy, cx));
    opened.frame(cx, |window, cx| {
        assert!(window.find("panel-feedback").visible());
        assert_eq!(
            window.find("selection-text.copy-plain").selected(),
            Some(true)
        );
        window.click("clipboard-text.copy-plain", cx);
    });
    let second = opened.request();
    assert_eq!(second.target, Target::new(COPY_PLAIN, CLIP.source()));
    opened.panel.update(cx, |panel, cx| {
        assert!(!panel.commit_and_close(first, cx));
        assert!(panel.commit_and_close(second, cx));
    });
    opened.frame(cx, |window, cx| window.press("enter", cx));
    assert_eq!(opened.events.borrow().len(), 2);
    opened
        .panel
        .update(cx, |panel, cx| panel.dispatch_failed(cx));
    opened.frame(cx, |window, cx| {
        window.click("selection-text.copy-plain", cx)
    });
    assert_eq!(opened.events.borrow().len(), 3);
    assert_ne!(opened.request(), first);
}

#[gpui_kit::test]
async fn save_cancel_and_failure_keep_query_selection_and_expanded_preview(
    cx: &mut TestAppContext,
) {
    let opened = session(cx, &[IMAGE]).await;
    opened.frame(cx, |window, cx| window.input("png", cx));
    opened.frame(cx, |window, cx| {
        assert_eq!(
            window.find("clipboard-image.save-png").selected(),
            Some(true)
        );
        window.press("tab", cx);
    });
    assert!(opened.respond(cx, opened.request()));
    for retry in [false, true] {
        opened.frame(cx, |window, cx| window.press("enter", cx));
        let req = opened.request();
        assert_eq!(req.target, Target::new(SAVE_PNG, IMAGE.source()));
        opened.panel.update(cx, |panel, cx| {
            if retry {
                panel.fail(req, Msg::SaveFailed, cx);
            } else {
                assert!(panel.finish_action(req, cx));
            }
        });
        opened.deliver(cx, &[IMAGE, SELECT]);
        opened.frame(cx, |window, _| {
            assert!(window.find("panel-preview").visible());
            assert_eq!(window.find("panel-search").value(), Some("png"));
            assert_eq!(window.find("panel-search").focused(), Some(true));
            assert_eq!(
                window.find("clipboard-image.save-png").selected(),
                Some(true)
            );
            assert_eq!(window.try_find("panel-feedback").is_some(), retry);
        });
    }
}

#[gpui_kit::test]
async fn count_stays_inline_and_does_not_leak_text_or_feed_the_query(cx: &mut TestAppContext) {
    let opened = session(cx, &[SELECT, CLIP]).await;
    opened.frame(cx, |window, cx| window.input("tjzs", cx));
    opened.frame(cx, |window, cx| window.press("enter", cx));
    let req = opened.request();
    assert_eq!(req.target, Target::new(COUNT, SELECT.source()));
    opened.panel.update(cx, |panel, cx| {
        assert!(panel.finish_preview(req, Preview::Statistics(statistics("SEL-7K3-ABCD")), cx));
    });
    let h = opened.height(cx);
    cx.simulate_window_resize(opened.window, size(px(392.), px(h)));
    opened.frame(cx, |window, cx| {
        assert_eq!(window.find("panel-preview").label(), Some("Word count"));
        for (id, n) in [
            ("words", 3),
            ("characters", 12),
            ("nonspace", 12),
            ("lines", 1),
        ] {
            let value = window.find(format!("count-{id}"));
            assert!(value.visible());
            assert!(value.label().unwrap().ends_with(&format!(" {n}")));
            assert!(value.bounds().right() < px(392.));
        }
        window.press("escape", cx);
        assert_eq!(window.find("panel-search").value(), Some("tjzs"));
        assert!(window.try_find("panel-preview").is_none());
    });
}

#[gpui_kit::test]
async fn trim_does_not_move_to_a_new_version_on_error(cx: &mut TestAppContext) {
    let opened = session(cx, &[CLIP]).await;
    opened.frame(cx, |window, cx| window.input("trim", cx));
    opened.frame(cx, |window, cx| window.press("enter", cx));
    let req = opened.request();
    assert_eq!(req.target, Target::new(TRIM, CLIP.source()));
    opened.panel.update(cx, |panel, cx| panel.stale(req, cx));
    opened.deliver(cx, &[NEXT]);
    opened.frame(cx, |window, cx| {
        assert!(window.find("panel-feedback").visible());
        assert_eq!(window.find("panel-search").value(), Some("trim"));
        window.press("enter", cx);
    });
    assert_eq!(opened.events.borrow().len(), 1);
}

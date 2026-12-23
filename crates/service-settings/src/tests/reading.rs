use super::*;

#[gpui_kit::test]
fn reading_position_keeps_last_header_draft_and_footer_after_a_monitor_round_trip(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx, 610., Language::SimplifiedChinese);
    f.click("service-ollama", cx);
    f.input("service-url", "http://127.0.0.1:65431/unsaved", cx);
    for _ in 0..5 {
        f.click("service-add-header", cx);
    }
    let last = "service-header-native-5-name";
    f.input(last, "x-sample-5", cx);
    let place = |cx: &mut TestAppContext, scale, width, height| {
        cx.simulate_window_scale_factor_change(f.handle, scale);
        cx.simulate_window_resize(f.handle, size(px(width), px(height)));
        cx.run_until_parked();
        f.frame(cx, |w, _| assert_eq!(w.scale_factor(), scale));
    };
    place(cx, 1.25, 498., 405.);
    let scroll = cx
        .update_window(f.handle, |_, w, cx| {
            let handle = f
                .view
                .update(cx, |view, _| view.scroll.before_layout(w).clone());
            handle.scroll_to_bottom();
            w.refresh();
            handle
        })
        .unwrap();
    let anchor = |cx: &mut TestAppContext| {
        cx.update_window(f.handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(-scroll.offset().y, scroll.max_offset().y);
            assert!(scroll.max_offset().y > px(0.));
            assert_eq!(w.find(last).value(), Some("x-sample-5"));
            assert_eq!(w.find(last).focused(), Some(true));
            assert!(w.find("service-check").visible());
            (w.find("service-check").bounds(), w.focused(cx).unwrap())
        })
        .unwrap()
    };
    let before = anchor(cx);
    // WM_DPICHANGED can expose a roomier logical client before positioning
    // settles; a plain ScrollHandle permanently clamps to that shorter range.
    place(cx, 1., 620., 516.);
    place(cx, 1., 496., 404.);
    place(cx, 1., 620., 516.);
    place(cx, 1.25, 498., 405.);
    assert_eq!(anchor(cx), before);
    assert!(f.dirty(cx));
    assert_eq!(f.saved.get(), 0);
}

use super::*;

#[gpui_kit::test]
fn reading_position_survives_a_temporary_non_scrolling_viewport_with_an_unsaved_prefix(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx);
    f.input("Sample", cx);
    let place = |cx: &mut TestAppContext, scale, height| {
        cx.simulate_window_scale_factor_change(f.handle, scale);
        cx.simulate_window_resize(f.handle, size(px(456.), px(height)));
        cx.run_until_parked();
        f.frame(cx, |w, _| assert_eq!(w.scale_factor(), scale));
    };
    // The native 688 x 500 case can fit this page completely. Shrink its
    // independent viewport here to exercise a real positive scroll range.
    place(cx, 1., 232.);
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
            assert!(scroll.max_offset().y > px(0.));
            assert_eq!(-scroll.offset().y, scroll.max_offset().y);
            assert_eq!(w.find(INPUT).value(), Some("Sample"));
            assert_eq!(w.find(INPUT).focused(), Some(true));
            w.find(EXAMPLE).bounds()
        })
        .unwrap()
    };
    let before = anchor(cx);
    place(cx, 1.25, 800.);
    assert_eq!(scroll.max_offset().y, px(0.));
    place(cx, 1., 232.);
    assert_eq!(anchor(cx), before);
    assert!(f.dirty(cx));
    f.expect(&[]);
}

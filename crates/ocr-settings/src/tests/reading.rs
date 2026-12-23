use super::*;
use gpui_kit::point;

#[gpui_kit::test]
fn reading_position_restores_the_resource_footer_then_respects_a_new_middle_position(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx, archives);
    let place = |cx: &mut TestAppContext, scale, height| {
        cx.simulate_window_scale_factor_change(f.handle, scale);
        cx.simulate_window_resize(f.handle, size(px(498.), px(height)));
        cx.run_until_parked();
        f.frame(cx, |w, _| assert_eq!(w.scale_factor(), scale));
    };
    place(cx, 1.25, 405.);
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
            let item = w.find("ocr-korean-status");
            assert!(item.visible());
            item.bounds()
        })
        .unwrap()
    };
    let bottom = anchor(cx);
    let limit = scroll.max_offset().y;
    assert!(limit > px(0.));
    assert_eq!(-scroll.offset().y, limit);
    place(cx, 1., 515.);
    place(cx, 1., 404.);
    place(cx, 1., 515.);
    place(cx, 1.25, 405.);
    assert_eq!(anchor(cx), bottom);
    assert_eq!(-scroll.offset().y, limit);
    let middle = limit / 2.;
    scroll.set_offset(point(px(0.), -middle));
    place(cx, 1., 1100.);
    assert_eq!(scroll.max_offset().y, px(0.));
    place(cx, 1.25, 405.);
    assert_eq!(-scroll.offset().y, middle);
    f.frame(cx, |w, cx| f.view.update(cx, |v, cx| v.left_page(w, cx)));
    place(cx, 1., 1100.);
    place(cx, 1.25, 405.);
    f.frame(cx, |w, cx| {
        f.view.update(cx, |v, _| {
            assert_eq!(v.scroll.before_layout(w).offset().y, px(0.));
        })
    });
}

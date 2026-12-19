use super::*;

#[gpui_kit::test]
fn tiny_fitted_images_keep_the_exact_source_center_at_one_to_one(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(930., false, cx);
    f.frame(cx, |window, _| {
        let image = document();
        for (size, viewport, dpi) in [
            ([600, 16000], [764., 722.], 1.),
            ([600, 32768], [957., 904.], 1.25),
            ([5000, 4000], [1432., 904.], 1.25),
            ([8001, 5001], [1145., 723.], 1.),
        ] {
            // Geometry alone determines the anchor. Simulate the projected
            // size without allocating another full-resolution texture.
            let mut layout = Layout::new(&image, window, None, false);
            let mut projection = layout.projection;
            projection.size = size;
            layout.reset_projection(projection);
            layout.resize_client(viewport, dpi);
            layout.end_placement();
            let source_center = size.map(|n| f64::from(n) / 2.);
            assert!(layout.view.scale < 1.);
            for step in 0..3 {
                assert!(layout.zoom(1.));
                let actual = layout.view.source(layout.center());
                for (a, expected) in actual.into_iter().zip(source_center) {
                    assert!((a - expected).abs() < 1e-8, "{size:?} step {step}");
                }
                layout.resize_client([673., 483.], 1.);
                layout.fit();
            }
        }
        let mut natural = Layout::new(&image, window, None, false);
        natural.resize_client([781., 541.], 1.);
        assert_eq!(natural.view.scale, 1.);
        assert_eq!(natural.view.offset.map(f64::fract), [0., 0.]);
    });
}

#[gpui_kit::test]
fn fitted_view_tracks_final_physical_size_but_manual_zoom_preserves_the_center(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(930., false, cx);
    f.frame(cx, |window, _| {
        let source = Document::from_image(
            Image::new(Rect::new(-20, 15, 980, 1015), vec![240; 1000 * 1000 * 4]).unwrap(),
            Origin::File,
        )
        .unwrap();
        let mut layout = Layout::new(&source, window, None, false);
        // Initial GPUI estimate, then the actual measured 96 and 120 DPI
        // clients of the synthetic Windows document.
        for (size, dpi, expected) in [
            ([1080., 877.], 1., 0.829),
            ([1080., 722.], 1., 0.674),
            ([1102., 904.], 1.25, 0.844),
            ([1120., 1120.], 1., 1.),
        ] {
            layout.resize_client(size, dpi);
            assert!((layout.view.scale - expected).abs() < 1e-9);
            for (axis, available) in size.into_iter().enumerate() {
                let low = layout.view.offset[axis];
                let high = available - low - 1000. * layout.view.scale;
                assert!(low >= 24. * f64::from(dpi) - 0.5 && (low - high).abs() <= 1.);
            }
        }
        assert!(layout.zoom(1.));
        let center = layout.view.source(layout.center());
        layout.resize_client([1080., 722.], 1.);
        assert_eq!(layout.view.scale, 1.);
        assert_eq!(layout.view.source(layout.center()), center);
        assert!(layout.wheel([430., 270.], 60.));
        let center = layout.view.source(layout.center());
        layout.resize_client([1102., 904.], 1.25);
        assert!((layout.view.scale - 1.15).abs() < 1e-9);
        for (before, after) in center.into_iter().zip(layout.view.source(layout.center())) {
            assert!((before - after).abs() < 1e-9)
        }
        layout.fit();
        assert!((layout.view.scale - 0.844).abs() < 1e-9);
        let mut opened = Layout::new(&source, window, None, false);
        opened.resize_client([1080., 722.], 1.);
        opened.end_placement();
        let center = opened.view.source(opened.center());
        opened.resize_client([1102., 904.], 1.25);
        assert!((opened.view.scale - 0.674).abs() < 1e-9);
        assert_eq!(opened.view.source(opened.center()), center);
    });
}

#[gpui_kit::test]
fn fitted_pan_cancellation_restores_fit_but_losing_capture_keeps_physical_position(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(842., false, cx);
    f.modify(cx, |e, window, cx| {
        e.layout = Layout::new(&e.document, window, None, false);
        let initial = e.layout.center();
        e.start_pan(initial);
        e.layout.view.pan_to([initial[0] - 17., initial[1] + 9.]);
        assert!(e.cancel_gesture(cx));
        e.layout.resize_client([146., 200.], 1.);
        assert!((e.scale() - 0.5).abs() < 1e-9);
        let point = e.layout.center();
        e.start_pan(point);
        e.layout.view.pan_to([point[0] + 21., point[1] - 8.]);
        e.release_gesture(cx);
        let center = e.layout.view.source(e.layout.center());
        e.layout.resize_client([524., 400.], 1.25);
        assert!((e.scale() - 0.5).abs() < 1e-9);
        assert_eq!(e.layout.view.source(e.layout.center()), center);
        e.layout.fit();
        assert_eq!(e.scale(), 1.);
    });
}

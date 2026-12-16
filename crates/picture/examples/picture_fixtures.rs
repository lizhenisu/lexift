//! Deterministic inputs only. Files are written through the real image path.
use lexift_annotation::{Editor, Tool};
use lexift_picture::{
    Document, Image, ImageFormat, ImageScale, Origin, PREVIEW_CACHE_BYTES, PreciseViewport,
    PreviewCache, Rect, SaveTarget, image_color, image_transform, raster_view,
};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};
fn fixture() -> Image {
    let mut pixels = Vec::new();
    for _ in 0..192 {
        for x in 0..320 {
            let p = match x {
                0..160 => [35, 73, 155, 255],
                160..192 => [220, 42, 12, 128],
                192..240 => [191, 196, 44, 255],
                _ => [0; 4],
            };
            pixels.extend_from_slice(&p);
        }
    }
    Image::new(Rect::new(0, 0, 320, 192), pixels).unwrap()
}
fn save(root: &Path, name: &str, format: ImageFormat, image: &Image) {
    let target = SaveTarget::new_file(root.join(name), format).unwrap();
    target.save(image, &AtomicBool::new(false)).unwrap();
}
fn exports(root: &Path) {
    let c = AtomicBool::new(false);
    save(root, "original.png", ImageFormat::Png, &fixture());
    let mut doc = Document::open(&root.join("original.png"), &c).unwrap();
    let initial = doc.snapshot();
    let mut editor = Editor::from_session(doc.session().clone());
    editor.set_tool(Tool::Rectangle);
    editor.settings_mut().style.fill = true;
    editor.settings_mut().style.color = [214, 73, 103];
    editor.settings_mut().style.rounding = 0.;
    editor.begin((32., 32.), 1.);
    editor.finish((128., 96.), false);
    doc.accept_annotations(&initial, editor.session().clone())
        .unwrap();
    assert!(doc.crop(Rect::new(16, 16, 272, 144)).unwrap());
    assert!(doc.rotate(image_transform::Action::Right));
    assert!(doc.color(image_color::Action::Invert));
    assert!(doc.resize(ImageScale::new(1, 2).unwrap()).unwrap());
    assert_eq!(doc.size(), [64, 128]);
    let snap = doc.snapshot();
    let result = snap.render(&c).unwrap();
    save(root, "edited.png", ImageFormat::Png, &result);
    save(root, "edited.jpg", ImageFormat::Jpeg, &result);
    save(root, "ocr.png", ImageFormat::Png, &snap.ocr(&c).unwrap());
    for _ in 0..5 {
        assert!(doc.undo());
    }
    let before = doc.snapshot().render(&c).unwrap();
    assert_eq!(before, fixture());
    save(root, "undo.png", ImageFormat::Png, &before);
    for _ in 0..5 {
        assert!(doc.redo());
    }
    let after = doc.snapshot().render(&c).unwrap();
    assert_eq!(after, result);
    save(root, "redo.png", ImageFormat::Png, &after);
    let mut repeat = Document::open(&root.join("undo.png"), &c).unwrap();
    repeat.color(image_color::Action::Invert);
    let saved = repeat
        .snapshot()
        .save(repeat.target().unwrap(), &c)
        .unwrap();
    repeat.undo();
    repeat.snapshot().save(&saved, &c).unwrap();
    let annotation = fixture();
    let mut view = PreciseViewport::new([0., 0., 320., 192.], [110., 60.]);
    assert!(view.zoom_at([55., 30.], 2.));
    save(
        root,
        "viewport.png",
        ImageFormat::Png,
        &raster_view(&annotation, &view, [0., 0.], &c).unwrap(),
    );
    println!(
        "files=7 original=320x192 edited=64x128 viewport=110x60 confirmed=5 undone=5 redone=5"
    );
}
fn bench(w: u32, h: u32) {
    let c = AtomicBool::new(false);
    assert!(matches!(
        (w, h),
        (1000, 1000) | (4000, 2000) | (5000, 4000) | (8000, 5000) | (600, 16000) | (600, 32768)
    ));
    let start = Instant::now();
    let source = Image::new(
        Rect::new(0, 0, w as i32, h as i32),
        [31, 122, 197, 255].repeat((w * h) as usize),
    )
    .unwrap();
    let mut doc = Document::from_image(source, Origin::File).unwrap();
    let weak = Arc::downgrade(&doc.frozen().frames()[0].shared_rgba());
    let created = start.elapsed().as_micros();
    let mut cache = PreviewCache::default();
    let baseline = doc.snapshot();
    let earlier = Instant::now();
    let frame = cache.render(&baseline, true, &c).unwrap();
    let elapsed = earlier.elapsed().as_micros();
    // Hold both allocations across the first memory observation, even when a
    // small fixture would finish before the measurement process is scheduled.
    println!("frame-ready");
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    let mut ack = String::new();
    std::io::stdin().read_line(&mut ack).unwrap();
    assert_eq!(ack.trim(), "continue");
    assert!(cache.bytes() <= PREVIEW_CACHE_BYTES);
    if frame.pixels.len() > PREVIEW_CACHE_BYTES {
        assert_eq!(cache.bytes(), 0)
    } else {
        assert!(Arc::ptr_eq(
            &cache.render(&baseline, true, &c).unwrap(),
            &frame
        ));
    }
    let mut view = PreciseViewport::new([0., 0., w.into(), h.into()], [640., 380.]);
    let started = Instant::now();
    for step in [0., 1., 2., 3., 4.] {
        view.zoom_at([320., 190.], 1.1_f64.powf(step));
        let pixels = raster_view(&frame, &view, [0., 0.], &c).unwrap();
        assert_eq!(pixels.pixels.len(), 640 * 380 * 4);
    }
    let browse = started.elapsed().as_micros();
    let charged = cache.bytes();
    drop(baseline);
    drop(frame);
    cache.clear();
    let started = Instant::now();
    let half = match doc.resize(ImageScale::new(1, 2).unwrap()) {
        Ok(true) => {
            let out = doc.snapshot().render(&c).unwrap();
            assert_eq!(out.pixels.len(), (w * h) as usize);
            started.elapsed().as_micros().to_string()
        }
        Err(lexift_picture::Error::OutOfMemory) => {
            assert_eq!((w, h), (8000, 5000));
            assert_eq!(doc.size(), [w, h]);
            "budget-refused".to_owned()
        }
        _ => panic!("invalid resize result"),
    };
    let started = Instant::now();
    assert!(doc.snapshot().render(&AtomicBool::new(true)).is_err());
    let cancelled = started.elapsed().as_micros();
    drop(doc);
    assert!(weak.upgrade().is_none());
    println!(
        "size={w}x{h} init_us={created} full_us={elapsed} browse5_us={browse} half_us={half} cancel_preflight_us={cancelled} cache_bytes={charged} released=true"
    );
}
// Isolate the 40 MP algorithm under a bounded two-raster working set.
// The editor's transaction preflight remains in force for --bench.
fn stress_half() {
    let source = lexift_annotation::Raster {
        bounds: Rect::new(0, 0, 8000, 5000),
        pixels: [20, 70, 102, 128, 21, 71, 103, 129].repeat(20_000_000),
    };
    let timer = Instant::now();
    let sample = ImageScale::new(1, 2)
        .unwrap()
        .pixels(source, &AtomicBool::new(false))
        .unwrap();
    let us = timer.elapsed().as_micros();
    assert_eq!(sample.bounds, Rect::new(0, 0, 4000, 2500));
    assert_eq!(sample.pixels.len(), 40_000_000);
    assert!(
        sample
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [21, 71, 103, 129])
    );
    println!("stress_half_us={us} pixels=10000000 verified=true");
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.as_slice(),[flag] if flag=="--stress-half") {
        stress_half();
        return;
    }
    if let [flag, w, h] = args.as_slice()
        && flag == "--bench"
    {
        bench(w.parse().unwrap(), h.parse().unwrap());
        return;
    }
    let [id] = args.as_slice() else {
        panic!("expected fixture id")
    };
    assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    let base = Path::new("target/m12").canonicalize().unwrap();
    assert_eq!(
        base,
        std::env::current_dir()
            .unwrap()
            .canonicalize()
            .unwrap()
            .join("target/m12")
    );
    let root = base.join(format!("output-{id}"));
    std::fs::create_dir(&root).unwrap();
    exports(&root);
}

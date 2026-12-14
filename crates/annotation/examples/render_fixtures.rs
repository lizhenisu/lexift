//! Synthetic-only export fixtures for independent Windows decoding.
use lexift_annotation::{Editor, Tool, render, render_with_cursor};
use lexift_capture::{
    Cursor, Decoration, Frame, Frozen, Image, Layer, Mode, Point, Raster, Rect, Selection,
    Stitcher, WindowCandidate, WindowToken, cursor, decoration, long_capture::Feedback,
};
use std::{
    fs::{OpenOptions, create_dir},
    io::Write,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

const FULL: Rect = Rect::new(-160, -90, 160, 90);
const LEFT: [u8; 4] = [24, 88, 156, 255];
const RIGHT: [u8; 4] = [218, 235, 74, 255];
fn dump(root: &Path, name: &str, bytes: &[u8]) {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(name))
        .unwrap();
    file.write_all(bytes).unwrap();
}
fn save(root: &Path, name: &str, image: &Image) {
    dump(root, &format!("{name}.png"), &image.png().unwrap());
    dump(root, &format!("{name}.rgba"), &image.pixels);
}
fn solid(b: Rect, dpi: u32, c: [u8; 4]) -> Frame {
    Frame::new(b, dpi, Arc::new(c.repeat(b.pixel_bytes().unwrap() / 4))).unwrap()
}
fn layer(b: Rect, order: u32, selectable: bool) -> Layer {
    Layer {
        candidate: WindowCandidate {
            window: WindowToken(1 + order as isize),
            order,
            process_id: 17,
            bounds: b,
        },
        coverage: vec![b],
        selectable,
    }
}
fn scrolling(offset: usize) -> Arc<Raster> {
    let mut pixels = Vec::new();
    for y in offset..offset + 160 {
        for x in 0..96 {
            let v = (y as u32)
                .wrapping_mul(747796405)
                .wrapping_add((x as u32).wrapping_mul(2891336453))
                ^ ((y * x) as u32);
            pixels.extend_from_slice(&[v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]);
        }
    }
    Arc::new(Raster {
        bounds: Rect::new(-100, 50, -4, 210),
        pixels,
    })
}
fn duration(label: &str, count: usize, mut work: impl FnMut()) {
    work();
    let mut elapsed = Vec::new();
    for _ in 0..count {
        let start = Instant::now();
        work();
        elapsed.push(start.elapsed().as_micros());
    }
    elapsed.sort_unstable();
    println!(
        "{label} runs={count} median_us={} p95_us={}",
        elapsed[count / 2],
        elapsed[count * 95 / 100]
    );
}
fn main() {
    let id = std::env::args().nth(1).expect("fixture id");
    assert!(id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()));
    let parent = Path::new("target/m10").canonicalize().unwrap();
    assert_eq!(
        parent,
        std::env::current_dir()
            .unwrap()
            .canonicalize()
            .unwrap()
            .join("target/m10")
    );
    let root = parent.join(format!("decode-{id}"));
    create_dir(&root).unwrap();
    let cancel = AtomicBool::new(false);
    let source = Frozen::new(vec![
        solid(Rect::new(-160, -90, 0, 90), 96, LEFT),
        solid(Rect::new(0, -90, 160, 90), 120, RIGHT),
    ])
    .unwrap();
    let plain = source.crop(FULL).unwrap();
    save(&root, "plain", &plain);
    let mut selection = Selection::new(&source);
    assert!(selection.set_layers(vec![
        layer(Rect::new(-27, -32, 27, 32), 0, false),
        layer(FULL, 1, true)
    ]));
    assert!(selection.set_mode(Mode::Windows));
    let p = Point { x: 70, y: 0 };
    assert!(selection.begin(p, None, 1.25));
    assert!(selection.finish(p).unwrap());
    let job = selection.begin_output().unwrap();
    let cut = job.image().unwrap();
    save(&root, "occluded", &cut);
    dump(&root, "occluded.jpg", &cut.jpeg(96).unwrap());
    let mut editor = Editor::new();
    editor.set_monitors(&source.monitors());
    editor.session_mut().image_mask = job.mask();
    editor.set_tool(Tool::Rectangle);
    editor.settings_mut().style.color = [207, 39, 117];
    editor.settings_mut().style.fill = true;
    editor.settings_mut().style.rounding = 0.;
    assert!(editor.begin((-110., -52.), 1.));
    assert!(editor.finish((98., 8.), false));
    editor.session_mut().image_corner_radius = 18;
    editor.session_mut().screenshot_decoration = Some(Decoration {
        kind: decoration::Kind::Border,
        strength: 4,
        rgb: [32, 25, 56],
    });
    let pointer = Cursor {
        bounds: Rect::new(78, 37, 94, 53),
        hotspot: Point { x: 81, y: 39 },
        pixels: cursor::Pixels::Alpha([223, 92, 35, 255].repeat(16 * 16)),
    };
    let marked =
        render_with_cursor(editor.session(), &source, FULL, Some(&pointer), &cancel).unwrap();
    assert_eq!((marked.width(), marked.height()), (328, 188));
    save(&root, "decorated", &marked);
    let mut polygon = Selection::new(&source);
    assert!(polygon.set_mode(Mode::Polygon));
    for (x, y) in [(-140, -73), (129, -17), (-37, 85)] {
        let p = Point { x, y };
        assert!(polygon.begin(p, None, 1.));
        polygon.finish(p).unwrap();
    }
    assert!(polygon.close_polygon().unwrap());
    let triangle = polygon.begin_output().unwrap().image().unwrap();
    save(&root, "triangle", &triangle);
    let mut long = Stitcher::new(scrolling(0)).unwrap();
    for offset in [48, 96, 144] {
        assert_eq!(
            long.push(scrolling(offset), &cancel).unwrap(),
            Feedback::Accepted
        );
    }
    let tall = long.flatten(&cancel).unwrap().into_image().unwrap();
    assert_eq!((tall.width(), tall.height()), (96, 304));
    save(&root, "scroll", &tall);
    let hd = Rect::new(-960, -540, 960, 540);
    let desktop = Frozen::new(vec![solid(hd, 96, LEFT)]).unwrap();
    let mut scene = Editor::new();
    scene.set_monitors(&desktop.monitors());
    for tool in [
        Tool::Rectangle,
        Tool::Ellipse,
        Tool::Arrow,
        Tool::HighlightRectangle,
    ] {
        scene.set_tool(tool);
        assert!(scene.begin((-320., -213.), 1.));
        assert!(scene.finish((443., 185.), false));
    }
    duration("crop_1920x1080", 40, || {
        std::hint::black_box(desktop.crop(hd).unwrap());
    });
    duration("render_four_1920x1080", 20, || {
        std::hint::black_box(render(scene.session(), &desktop, hd, &cancel).unwrap());
    });
    duration("render_320x180", 40, || {
        std::hint::black_box(render(editor.session(), &source, FULL, &cancel).unwrap());
    });
    println!(
        "triangle={}x{} strips_retained_bytes={}",
        triangle.width(),
        triangle.height(),
        long.retained_bytes()
    );
}

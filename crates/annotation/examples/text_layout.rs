//! Compare fixed system-font layouts across builds on the same Windows machine.
//! Geometry is kept as float bits and UTF-8 offsets. Never accept external text.
use lexift_annotation::{
    Bounds, Extra, Image, Kind, Object, Rect, Settings, Style, TextAnnotation, TextOutline, Tool,
    annotation_text::{
        caret_at, draw_caret, draw_composition_underline, draw_selection, draw_text,
        text_ink_bounds,
    },
    clear_render_cache, font_families, text_bounds,
};
use std::{
    fs::{File, create_dir},
    hint::black_box,
    io::Write,
    path::Path,
    time::Instant,
};
use tiny_skia::{Color, Pixmap};

#[path = "../tests/support/timing.rs"]
mod timing;

const AREA: Rect = Rect::new(-620, -60, 20, 300);
const AT: (f32, f32) = (-571.5, 20.25);
const SAMPLE: &str = "Align AVgj 形与影\n一行文字 · 06:28\n  字距 Δ 2026!";

fn measure<R>(name: &str, count: usize, operation: impl Fn() -> R) {
    black_box(operation());
    let mut samples = Vec::with_capacity(count);
    for _ in 0..count {
        let start = Instant::now();
        let result = black_box(operation());
        samples.push(start.elapsed());
        drop(result);
    }
    timing::report(name, 1, &samples);
}

fn text(content: &str, size: f32) -> TextAnnotation {
    let mut t = Settings::for_tool(Tool::Text).text;
    t.content = content.into();
    t.font_size = size;
    t.font_family = "Microsoft YaHei".into();
    t.outline = None;
    t.background = None;
    t
}

fn object(t: TextAnnotation, scale: f32) -> Object {
    Object {
        image_basis: Default::default(),
        erased: Vec::new(),
        id: Default::default(),
        bounds: text_bounds(AT, &t, scale),
        kind: Kind::Text,
        style: Style {
            color: [49, 37, 105],
            ..Default::default()
        },
        points: Vec::new(),
        extra: Extra::Text(t),
    }
}

fn paint(item: &Object, scale: f32, interactive: bool) -> Pixmap {
    let mut page = Pixmap::new(AREA.width(), AREA.height()).unwrap();
    page.fill(Color::WHITE);
    if interactive {
        draw_selection(&mut page, item, 6..17, AREA);
    }
    draw_text(&mut page, item, AREA, scale);
    if interactive {
        draw_composition_underline(&mut page, item, 21..27, AREA, scale);
        draw_caret(&mut page, item, 27, AREA, scale, None);
    }
    page
}

fn bits(b: Bounds) -> [u32; 4] {
    [b.left, b.top, b.right, b.bottom].map(f32::to_bits)
}

fn compare(folder: &Path) {
    let mut record = File::create_new(folder.join("layout.txt")).unwrap();
    for (dpi, scale) in [(96, 1.), (120, 1.25)] {
        for variant in 0..6 {
            let mut t = text(SAMPLE, 26.);
            if variant % 2 == 1 {
                t.font_family = "Arial".into();
            }
            t.italic = matches!(variant, 1 | 3 | 4);
            t.bold = matches!(variant, 2 | 3 | 5);
            if (2..5).contains(&variant) {
                t.outline = Some(TextOutline {
                    color: [150, 192, 234],
                    width: 2.5,
                });
            }
            if variant >= 3 {
                t.rotation = -0.17;
            }
            let ink = text_ink_bounds(&t, scale).unwrap();
            let item = object(t, scale);
            let offsets: Vec<_> = [29., 70., 111.]
                .into_iter()
                .flat_map(|y| {
                    let item = &item;
                    (0..10).map(move |x| caret_at(item, (AT.0 + x as f32 * 23., AT.1 + y)))
                })
                .collect();
            assert!(offsets.iter().all(|&i| SAMPLE.is_char_boundary(i)));
            writeln!(
                record,
                "{dpi} {variant} {:?} {:?} {offsets:?}",
                bits(item.bounds),
                bits(ink)
            )
            .unwrap();
            let rgba = paint(&item, scale, variant == 5).take();
            assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            let image = Image::new(AREA, rgba).unwrap();
            File::create_new(folder.join(format!("{dpi}-{variant}.png")))
                .unwrap()
                .write_all(&image.png().unwrap())
                .unwrap();
            File::create_new(folder.join(format!("{dpi}-{variant}.rgba")))
                .unwrap()
                .write_all(&image.pixels)
                .unwrap();
        }
    }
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
    let folder = parent.join(format!("text-{id}"));
    create_dir(&folder).unwrap();
    assert!(
        ["Arial", "Microsoft YaHei"]
            .iter()
            .all(|name| font_families().iter().any(|f| f == *name))
    );
    let small = text("108", 32.);
    let short = text(SAMPLE, 26.);
    let mut alternate = short.clone();
    alternate.font_family = "Arial".into();
    alternate.bold = true;
    alternate.italic = true;
    let long = text(&format!("{SAMPLE}\n").repeat(24), 18.);
    measure("number", 100, || text_bounds(AT, &small, 1.));
    measure("mixed", 40, || text_bounds(AT, &short, 1.25));
    measure("fallback", 40, || text_bounds(AT, &alternate, 1.25));
    measure("multiline", 20, || text_bounds(AT, &long, 1.25));
    let item = object(long, 1.25);
    measure("selection", 20, || caret_at(&item, (-507., 131.)));
    let sample = object(alternate, 1.25);
    measure("raster", 20, || paint(&sample, 1.25, false));
    clear_render_cache();
    compare(&folder);
    clear_render_cache();
    println!("text_layout=passed dpi=96,120 variants=6");
}

use super::*;
use crate::{Editor, Tool, cursor};
use lexift_capture::{Frame, Mask, Point};

const FULL: Rect = Rect::new(-137, -100, 153, 116);

fn image(bounds: Rect, dpi: u32) -> Frame {
    let mut pixels = vec![0; bounds.pixel_bytes().unwrap()];
    for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *p = [
            (i % 233) as u8,
            i.wrapping_mul(37) as u8,
            (i / 17) as u8,
            [0, 1, 76, 128, 254, 255][i % 6],
        ];
    }
    Frame::new(bounds, dpi, Arc::new(pixels)).unwrap()
}

fn document(source: &Frozen, tools: &[Tool]) -> Session {
    let mut e = Editor::new();
    assert!(e.set_monitors(&source.monitors()));
    for &tool in tools {
        e.set_tool(tool);
        assert!(e.begin((-37., -27.), 1.25));
        e.update((32., 29.), false);
        assert!(e.finish((32., 29.), false), "{tool:?}");
    }
    assert_eq!(e.session().objects.len(), tools.len());
    for (item, &tool) in e.session().objects.iter().zip(tools) {
        assert_eq!(Some(item.kind), tool.kind());
    }
    let mut doc = e.snapshot().restored_image();
    if doc.displays.is_empty() {
        doc.displays = vec![FULL];
    }
    doc
}

fn compare(doc: Session, source: &Frozen, bounds: Rect, should_move: bool) {
    let pin = Cursor {
        bounds: Rect::new(-30, -20, -11, 5),
        hotspot: Point { x: -28, y: -18 },
        pixels: cursor::Pixels::Alpha([199, 26, 92, 210].repeat(19 * 25)),
    };
    let cancelled = AtomicBool::new(false);
    let input = source.crop(bounds).unwrap();
    let job = mosaic_worker::Job {
        capture: Arc::new(samples(&doc, source, bounds, true, &cancelled).unwrap()),
        session: Arc::new(doc),
        provisional_index: None,
        monitors: source.monitors(),
    };
    let effects = mosaic_worker::process_once(&job, &|| false).unwrap();
    let form = || mosaic_worker::Job {
        capture: job.capture.clone(),
        session: job.session.clone(),
        monitors: job.monitors.clone(),
        provisional_index: None,
    };
    let original = job.capture.regions.clone();
    let reference = flatten(form(), &effects, bounds, Some(&pin), &cancelled).unwrap();
    assert_eq!(original, job.capture.regions);
    assert!(flatten(form(), &effects, bounds, None, &AtomicBool::new(true)).is_err());
    let ptr = job.capture.regions[0].pixels.as_ptr();
    let result = flatten(job, &effects, bounds, Some(&pin), &cancelled).unwrap();
    assert_eq!(ptr == result.pixels.as_ptr(), should_move);
    assert_eq!(result, reference);
    assert_eq!(source.crop(bounds).unwrap(), input);
}

#[test]
fn exact_single_screen_output_reuses_only_a_private_crop_after_sampling() {
    for dpi in [96, 120] {
        let source = Frozen::new(vec![image(FULL, dpi)]).unwrap();
        for tool in [
            Tool::Rectangle,
            Tool::Ellipse,
            Tool::HighlightRectangle,
            Tool::Magnifier,
            Tool::MosaicArea,
            Tool::MosaicBrush,
            Tool::StickerArea,
            Tool::SpotlightEllipse,
        ] {
            let mut doc = document(&source, &[Tool::Arrow, tool]);
            compare(doc.clone(), &source, FULL, true);
            doc.image_mask = Some(Arc::new(Mask::from(vec![
                Rect::new(-116, -92, -17, 102),
                Rect::new(5, -81, 125, 92),
            ])));
            compare(doc, &source, FULL, true);
        }
    }
}

#[test]
fn extra_samples_gaps_and_mixed_monitor_partitions_stay_separate() {
    let source = Frozen::new(vec![image(FULL, 120)]).unwrap();
    let small = Rect::new(-5, -3, 19, 8);
    compare(
        document(&source, &[Tool::MosaicArea]),
        &source,
        small,
        false,
    );
    let spans = Frozen::new(vec![
        image(Rect::new(-137, -100, -8, 116), 96),
        image(Rect::new(4, -86, 153, 110), 120),
    ])
    .unwrap();
    let doc = document(&spans, &[Tool::Rectangle, Tool::HighlightLine]);
    compare(doc.clone(), &spans, FULL, false);
    compare(doc.clone(), &spans, Rect::new(-110, -70, -23, 77), true);
    compare(doc, &spans, Rect::new(-110, -70, 0, 77), false);
}

//! Run only in a dedicated process, against the generated printed samples.
use super::{acquire, home, performance::sample, record};
use crate::{Error, NEVER, Result, Strategy, tiles};
use image::{Rgba, RgbaImage, imageops};
use serde_json::json;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

fn printed(width: u32, height: u32, line: &RgbaImage, rows: &[u32]) -> RgbaImage {
    let mut page = RgbaImage::from_pixel(width, height, Rgba([255; 4]));
    for &row in rows {
        assert!(width >= line.width() && row + line.height() <= height);
        imageops::replace(&mut page, line, 0, i64::from(row));
    }
    page
}

pub(super) fn run() -> Result<()> {
    let dir = home();
    let engine = acquire(&dir.join("seams"), false)?;
    let printed_lines = image::open(dir.join("corpus/repeated.png"))
        .unwrap()
        .into_rgba8();
    let line = imageops::crop_imm(&printed_lines, 0, 0, 520, 52).to_image();
    let text = std::fs::read_to_string(dir.join("corpus/repeated.txt")).unwrap();
    let word = text.lines().next().unwrap();
    assert_eq!(text.lines().count(), 21);
    assert!(text.lines().all(|s| s == word));

    // Exercise the switch to tiled detection, cuts at each side of the
    // overlap, a 193 px final tile and identical full rows in an overlap.
    let mut reports = Vec::new();
    let mut exact = true;
    for (height, rows) in [
        (960, &[64, 744, 845, 902][..]),
        (961, &[64, 744, 845, 902]),
        (1728, &[64, 744, 845, 936, 1512, 1670]),
        (1729, &[64, 744, 845, 936, 1512, 1670]),
        (1800, &[64, 744, 845, 936, 1512, 1608, 1704]),
        (2497, &[64, 744, 845, 936, 1512, 1608, 1704, 2280, 2394]),
    ] {
        let expected = vec![word; rows.len()].join("\n");
        let image = printed(520, height, &line, rows);
        let started = Instant::now();
        let found = engine.recognize(520, height, &image, Strategy::Automatic, &NEVER);
        let elapsed = started.elapsed().as_micros();
        let same = found.as_deref() == Ok(expected.as_str());
        reports.push(json!({
            "height":height,"tiles":tiles::windows(height),"rows":rows.len(),
            "detected_rows":found.as_ref().ok().map(|s|s.lines().count()),
            "exact":same,"error":found.err().map(|e|e.to_string()),"us":elapsed,
        }));
        exact &= same;
    }
    record("seam-lines", json!(reports));

    // Use the public API with full-size inputs. Distinguish the exact
    // one-pixel size checks from a complete 40 MP scan.
    let before = sample();
    let mut pixels = vec![255; 160_000_004];
    let t = Instant::now();
    assert_eq!(
        engine
            .recognize(53, 754_717, &pixels, Strategy::Automatic, &NEVER)
            .err(),
        Some(Error::TooLarge)
    );
    let overflow_us = t.elapsed().as_micros();
    crate::validate(39, 1_025_641, &pixels[..159_999_996])?;
    pixels.truncate(160_000_000);
    let mut page = RgbaImage::from_raw(1000, 40000, pixels).unwrap();
    // All five lines are real input including the very end of the last
    // partial tile. No generated image or recognized text is logged.
    for y in [50, 936, 1704, 21355, 39940] {
        imageops::replace(&mut page, &line, 0, y);
    }
    let now = Instant::now();
    let full = engine.recognize(1000, 40000, &page, Strategy::Automatic, &NEVER);
    let elapsed = now.elapsed().as_micros();
    let expected = [word; 5].join("\n");
    let maximum = sample();
    let full_exact = full.as_deref() == Ok(expected.as_str());
    record(
        "seam-maximum",
        json!({"before":before,"maximum":maximum,"maximum_us":elapsed,
        "rows":full.as_ref().ok().map(|s|s.lines().count()),"exact":full_exact,
        "error":full.err().map(|e|e.to_string()),"overflow_us":overflow_us,
        "last_tile":tiles::windows(40000).last()}),
    );

    let cancel = AtomicBool::new(false);
    let cancelled_us = thread::scope(|scope| {
        let work =
            scope.spawn(|| engine.recognize(1000, 40000, &page, Strategy::Automatic, &cancel));
        thread::sleep(Duration::from_millis(250));
        assert!(!work.is_finished());
        assert_eq!(engine.resources().err(), Some(Error::Busy));
        engine.release();
        let clock = Instant::now();
        cancel.store(true, Ordering::Release);
        assert_eq!(
            work.join().expect("worker failed").err(),
            Some(Error::Cancelled)
        );
        clock.elapsed().as_micros()
    });
    drop(page);
    let state = engine.lock()?;
    assert!(state.engine.is_none() && state.cache.is_none());
    drop(state);
    let released = sample();
    let retry = engine.recognize(
        line.width(),
        line.height(),
        &line,
        Strategy::Automatic,
        &NEVER,
    );
    engine.release();
    let retry_ok = retry.as_deref() == Ok(word);
    record(
        "seam-cancel",
        json!({"cancelled_us":cancelled_us,"released":released,
        "retried":retry_ok,"exit":sample()}),
    );
    assert!(retry_ok, "retry after cancellation");
    assert!(exact, "one or more seam layouts differ");
    assert!(full_exact, "40 MP layout differs");
    println!("verified six seam layouts, 40 MP exact text, busy state, cancellation and retry");
    Ok(())
}

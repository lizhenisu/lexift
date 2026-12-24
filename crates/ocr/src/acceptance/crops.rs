//! Single-line diagnostics. Keep detector geometry and counts for generated
//! fixtures only. Never write recognized characters or candidate strings.
use super::{acquire, home, metrics};
use crate::{Error, NEVER, Pack, Result, Strategy, frame::Frame, inference::Engine, recognition};
use image::RgbImage;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn compare(actual: &str, expected: &str) -> Value {
    let strip = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let mut counts = [0usize; 5];
    for ch in actual.chars() {
        counts[if ch.is_whitespace() {
            0
        } else if ch.is_ascii_alphanumeric() {
            1
        } else if ('\u{ac00}'..='\u{d7a3}').contains(&ch) {
            2
        } else if ('\u{3400}'..='\u{9fff}').contains(&ch) {
            3
        } else {
            4
        }] += 1;
    }
    json!({"edits":metrics::distance(actual,expected),
           "compact_edits":metrics::distance(&strip(actual),&strip(expected)),
           "categories":counts})
}

fn candidates(
    engine: &mut Engine,
    image: &RgbImage,
    remaining: Option<&mut usize>,
) -> Result<[String; 3]> {
    let base = engine.candidates(image, Pack::Base, 1)?.remove(0);
    let korean = engine.candidates(image, Pack::Korean, 1)?.remove(0);
    Ok([
        base.text(),
        korean.text(),
        match remaining {
            Some(n) => engine.mixed_line(image, &base, &korean, n, &NEVER)?,
            None => recognition::select(&base, &korean),
        },
    ])
}

fn inspect(engine: &mut Engine, dir: &Path, row: metrics::Row) -> Result<Value> {
    let content = fs::read(dir.join(&row.file)).map_err(crate::files::io_error)?;
    assert!(content.len() < 1_048_576);
    let image = image::load_from_memory_with_format(&content, image::ImageFormat::Png)
        .map_err(|_| Error::InvalidImage)?
        .into_rgba8();
    let (w, h) = image.dimensions();
    assert!(w <= 1600 && h <= 192);
    let frame = || Frame::new(w, h, &image);
    let output = match engine.recognize(frame()?, Strategy::AutomaticKorean, &NEVER) {
        Ok(s) => s,
        Err(Error::NoText) => String::new(),
        Err(e) => return Err(e),
    };
    let source = frame()?.read((0, 0, w, h), &NEVER)?;
    let (detected, regions) = engine.diagnostic_bounds(&source)?;
    let [base, korean, entire] = candidates(engine, &source, None)?;
    let mut remaining = recognition::MAX_PREFIX_READS;
    let mut strings: [Vec<String>; 3] = Default::default();
    let mut readings = Vec::new();
    for &rect in &regions {
        let crop = frame()?.read(rect, &NEVER)?;
        for (batch, text) in
            strings
                .iter_mut()
                .zip(candidates(engine, &crop, Some(&mut remaining))?)
        {
            batch.push(text);
        }
        let text = strings[2].last().unwrap();
        if !text.trim().is_empty() {
            let (l, t, r, b) = rect;
            readings.push((l, t, r, b, text.clone()));
        }
    }
    let rebuilt = crate::inference::diagnostic_composition(&readings);
    let metric = |s: &str| compare(s, &row.text);
    Ok(json!({
        "fixture":row.file,"sha256":format!("{:x}",Sha256::digest(content)),
        "size":[w,h],"detected":detected,"boxes":regions,
        "chars":row.text.chars().count(),
        "expected":metric(&row.text),
        "product":metric(&output),
        "whole":metric(&entire),"whole_primary":metric(&base),"whole_korean":metric(&korean),
        "crop_primary":metric(&strings[0].concat()),"crop_korean":metric(&strings[1].concat()),
        "crop_joined":metric(&strings[2].concat()),"crop_spaced":metric(&strings[2].join(" ")),
        "rebuilt":metric(&rebuilt),"same_as_product":rebuilt==output
    }))
}

fn extra(dir: &Path, split: &str) -> Vec<metrics::Row> {
    let cases: Vec<metrics::Row> =
        serde_json::from_slice(&fs::read(dir.join("cases.json")).unwrap()).unwrap();
    let groups = ["latin_ko", "ko_latin", "han_ko", "no_gap", "control"];
    assert_eq!(cases.len(), groups.len() * 12);
    for (i, row) in cases.iter().enumerate() {
        let group = groups[i / 12];
        assert!(row.split == split && row.language == group && (1..=128).contains(&row.text.len()));
        assert!(row.file == format!("{split}-{group}-{}-{}.png", i / 3 % 4, i % 3));
    }
    cases
}

pub(super) fn run(check: bool) -> Result<()> {
    let root = home();
    let owner = acquire(&root.join("line-models"), false)?;
    let mut engine = Engine::new(&owner.root, &NEVER)?;
    let (split, extra_split) = if check {
        ("validation", "check")
    } else {
        ("calibration", "dev")
    };
    let corpus = root.join("corpus");
    let lines = root.join("lines");
    let cases = metrics::rows(&corpus, split);
    let mut results = Vec::new();
    for (folder, rows) in [(&corpus, cases), (&lines, extra(&lines, extra_split))] {
        for row in rows {
            results.push(inspect(&mut engine, folder, row)?);
        }
    }
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join("crops.json"))
        .map_err(crate::files::io_error)?;
    serde_json::to_writer(&mut output, &json!({"split":extra_split,"cases":results})).unwrap();
    println!("verified crop comparisons {}", results.len());
    Ok(())
}

#[test]
fn no_text_is_returned_by_the_diagnostic_counters() {
    let item = compare("x한字 .", "x한 字.");
    assert_eq!(item["categories"], json!([1, 1, 1, 1, 1]));
    assert_eq!(item["compact_edits"], 0);
    assert_eq!(item["edits"], 2);
    assert_eq!(item.as_object().unwrap().len(), 3);
}

//! Recreate the two monotonic precision tables solely from calibration
//! labels. Holdout labels are not present in this input file.
use super::{metrics, record};
use crate::{
    LocalOcr, NEVER, Pack, Result,
    inference::Engine,
    recognition::{Recognition, select_threshold},
};
use std::path::Path;

fn aligned_tokens(reading: &Recognition, reference: &str) -> Vec<(f64, f64)> {
    let actual: Vec<_> = reading.text().chars().collect();
    let truth: Vec<_> = reference.chars().collect();
    let mut distances = vec![vec![0; truth.len() + 1]; actual.len() + 1];
    for (i, row) in distances.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, value) in distances[0].iter_mut().enumerate() {
        *value = j;
    }
    for (i, &x) in actual.iter().enumerate() {
        for (j, &y) in truth.iter().enumerate() {
            distances[i + 1][j + 1] = (distances[i][j + 1] + 1)
                .min(distances[i + 1][j] + 1)
                .min(distances[i][j] + usize::from(x != y));
        }
    }
    let (mut i, mut j) = (actual.len(), truth.len());
    let mut matches = vec![0; actual.len()];
    while i + j > 0 {
        if i > 0
            && j > 0
            && distances[i][j]
                == distances[i - 1][j - 1] + usize::from(actual[i - 1] != truth[j - 1])
        {
            matches[i - 1] = u32::from(actual[i - 1] == truth[j - 1]);
            i -= 1;
            j -= 1;
        } else if i > 0 && distances[i][j] == distances[i - 1][j] + 1 {
            i -= 1
        } else {
            j -= 1
        }
    }
    let mut offset = 0;
    reading
        .tokens
        .iter()
        .map(|token| {
            let n = token.text.chars().count();
            let correct = matches[offset..offset + n].iter().sum::<u32>();
            offset += n;
            (
                f64::from(token.probability),
                f64::from(correct) / n.max(1) as f64,
            )
        })
        .collect()
}

fn fit(labels: &[(f64, f64)]) -> Vec<[f64; 2]> {
    let mut groups: Vec<[f64; 4]> = Vec::new();
    for limits in [0., 0.25, 0.5, 0.65, 0.75, 0.85, 0.9, 0.95, 0.98, 1.00001].windows(2) {
        let (lo, hi) = (limits[0], limits[1]);
        let (yes, n) = labels
            .iter()
            .filter(|(x, _)| *x >= lo && *x < hi)
            .fold((1., 2.), |(yes, n), (_, label)| (yes + label, n + 1.));
        groups.push([lo, hi, yes, n]);
        while groups.len() > 1 {
            let b = groups[groups.len() - 1];
            let a = groups[groups.len() - 2];
            if a[2] / a[3] <= b[2] / b[3] {
                break;
            }
            groups.truncate(groups.len() - 2);
            groups.push([a[0], b[1], a[2] + b[2], a[3] + b[3]]);
        }
    }
    let mut points = vec![[0., groups[0][2] / groups[0][3]]];
    points.extend(groups.iter().map(|g| [(g[0] + g[1]) / 2., g[2] / g[3]]));
    points.push([1., points.last().unwrap()[1]]);
    points
}

pub fn verify(ocr: &LocalOcr, fixtures: &Path) -> Result<()> {
    let mut engine = Engine::new(&ocr.root, &NEVER)?;
    let mut records = Vec::new();
    let mut values = [Vec::new(), Vec::new()];
    for item in metrics::rows(fixtures, "calibration") {
        let input = image::open(fixtures.join(item.file)).unwrap().into_rgb8();
        let u = engine.candidates(&input, Pack::Base, 1)?.remove(0);
        let k = engine.candidates(&input, Pack::Korean, 1)?.remove(0);
        if records.is_empty() {
            for (pack, single) in [(Pack::Base, &u), (Pack::Korean, &k)] {
                for n in [2, 4] {
                    let got = engine.candidates(&input, pack, n)?;
                    assert!(got.len() == n && got.iter().all(|r| r.text() == single.text()));
                }
            }
        }
        values[0].extend(aligned_tokens(&u, &item.text));
        values[1].extend(aligned_tokens(&k, &item.text));
        records.push((u, k, item.text));
    }
    let fixed: serde_json::Value =
        serde_json::from_str(include_str!("../calibration.json")).unwrap();
    for (key, evidence) in ["universal", "korean"].into_iter().zip(values) {
        let table = fit(&evidence);
        let actual: Vec<[f64; 2]> = serde_json::from_value(fixed[key].clone()).unwrap();
        assert_eq!(table.len(), actual.len());
        assert!(
            table
                .iter()
                .flatten()
                .zip(actual.iter().flatten())
                .all(|(a, b)| (a - b).abs() < 1e-7)
        );
    }
    let mut best = None;
    for minimum in [70, 80, 90, 95] {
        for margin in [0, 1, 2, 4, 6, 8, 10] {
            let errors: usize = records
                .iter()
                .map(|(u, k, text)| {
                    let candidate =
                        select_threshold(u, k, minimum as f32 / 100., margin as f32 / 100.);
                    metrics::distance(&candidate, text)
                })
                .sum();
            let trial = (errors, -margin, -minimum);
            best = Some(best.map_or(trial, |old| std::cmp::min(old, trial)));
        }
    }
    let (errors, margin, minimum) = best.unwrap();
    assert_eq!(
        errors,
        fixed["calibration_edit_errors"].as_u64().unwrap() as usize
    );
    assert_eq!(-margin as f64 / 100., fixed["margin"].as_f64().unwrap());
    assert_eq!(-minimum as f64 / 100., fixed["minimum"].as_f64().unwrap());
    record(
        "calibration",
        serde_json::json!({"count":records.len(),"errors":errors,"tables":2,"margin":-margin,"minimum":-minimum,"batch_equivalence":[1,2,4]}),
    );
    Ok(())
}

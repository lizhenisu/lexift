//! Balanced comparison of *intra*-operator parallelism. CPU counters cover
//! the entire dedicated application process. Never change process affinity.
use super::{acquire, home, metrics, performance::sample, record, scan};
use crate::{Result, Strategy, inference::TRIAL_THREADS};
use serde_json::{Value, json};
use std::{
    fs, thread,
    time::{Duration, Instant},
};

const ORDERS: [[usize; 3]; 6] = [
    [2, 3, 4],
    [3, 4, 2],
    [4, 2, 3],
    [4, 3, 2],
    [3, 2, 4],
    [2, 4, 3],
];

fn cpu() -> u64 {
    sample()["cpu_100ns"].as_u64().unwrap()
}

struct Example {
    id: &'static str,
    image: image::RgbaImage,
    expected: String,
    strategy: Strategy,
}

fn examples() -> Vec<Example> {
    let dir = home().join("corpus");
    let mut cases: Vec<_> = ["one", "ten", "twenty-eight", "variable", "tall", "repeated"]
        .into_iter()
        .map(|id| Example {
            id,
            image: image::open(dir.join(format!("{id}.png")))
                .unwrap()
                .into_rgba8(),
            expected: fs::read_to_string(dir.join(format!("{id}.txt"))).unwrap(),
            strategy: Strategy::Automatic,
        })
        .collect();
    let mixed = metrics::rows(&dir, "calibration")
        .into_iter()
        .find(|r| r.file == "calibration-12-34.png")
        .unwrap();
    cases.push(Example {
        id: "mixed",
        image: image::open(dir.join(mixed.file)).unwrap().into_rgba8(),
        expected: mixed.text,
        strategy: Strategy::AutomaticKorean,
    });
    cases
}

pub(super) fn compare(spin: bool) -> Result<()> {
    let prior = crate::inference::TRIAL_SPIN.replace(spin);
    let processors = thread::available_parallelism().unwrap().get();
    assert!(processors >= 4, "needs four available CPUs");
    let dir = home();
    let engine = acquire(&dir.join("parallelism"), false)?;
    let cases = examples();
    let mut rows = Vec::<Value>::with_capacity(18);
    for (block, order) in ORDERS.iter().enumerate() {
        for &workers in order {
            engine.release();
            TRIAL_THREADS.set(Some(workers));
            let mut groups = Vec::with_capacity(cases.len());
            for test in &cases {
                let t = Instant::now();
                let first = scan(&engine, &test.image, test.strategy);
                let first_us = t.elapsed().as_micros() as u64;
                assert!(
                    first == test.expected,
                    "unexpected initial text in {}",
                    test.id
                );
                let mut times = [0u64; 4];
                let start = cpu();
                for us in &mut times {
                    let t = Instant::now();
                    let text = scan(&engine, &test.image, test.strategy);
                    *us = t.elapsed().as_micros() as u64;
                    assert!(text == first, "inconsistent text in {}", test.id);
                }
                let usage = cpu() - start;
                groups.push(json!({"id":test.id,"first_us":first_us,"wall_us":times,
                    "cpu_100ns":usage,"chars":first.chars().count(),"exact":true}));
            }
            let loaded = sample();
            let t = Instant::now();
            thread::sleep(Duration::from_millis(500));
            let quiet_us = t.elapsed().as_micros() as u64;
            let quiet_cpu = cpu() - loaded["cpu_100ns"].as_u64().unwrap();
            engine.release();
            let retired = sample();
            rows.push(json!({"block":block,"threads":workers,"groups":groups,
                "loaded":loaded,"idle_us":quiet_us,"idle_cpu_100ns":quiet_cpu,"retired":retired}));
            println!("verified thread group {}", rows.len());
        }
    }
    TRIAL_THREADS.set(None);
    crate::inference::TRIAL_SPIN.set(prior);
    record(
        if spin { "spinning" } else { "threads" },
        json!({"available":processors,"rows":rows}),
    );
    Ok(())
}

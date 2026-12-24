//! Native process samples. All image buffers are synthetic and in-memory.
use super::{acquire, home, record, scan};
use crate::{Error, NEVER, Result, Strategy};
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{GetCurrentProcess, GetProcessHandleCount, GetProcessTimes},
    },
};

pub(super) fn sample() -> Value {
    let mut m = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let mut handles = 0;
    let [mut created, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: All measurements use our process pseudo-handle and initialized
    // output structs. Query no system-wide windows, process list or documents.
    unsafe {
        let process = GetCurrentProcess();
        assert_ne!(
            K32GetProcessMemoryInfo(process, (&raw mut m).cast(), m.cb),
            0
        );
        assert_ne!(GetProcessHandleCount(process, &mut handles), 0);
        assert_ne!(
            GetProcessTimes(process, &mut created, &mut exit, &mut kernel, &mut user),
            0
        );
    }
    let ticks =
        |time: FILETIME| u64::from(time.dwLowDateTime) | (u64::from(time.dwHighDateTime) << 32);
    json!({"private":m.PrivateUsage,"working":m.WorkingSetSize,
           "peak_working":m.PeakWorkingSetSize,"peak_commit":m.PeakPagefileUsage,
           "handles":handles,"cpu_100ns":ticks(user)+ticks(kernel)})
}

pub fn compare() -> Result<()> {
    let dir = home();
    let engine = acquire(&dir.join("stress"), false)?;
    let images = ["one", "ten", "twenty-eight", "variable"].map(|name| {
        let input = dir.join("corpus").join(format!("{name}.png"));
        (name, image::open(input).unwrap().into_rgba8())
    });
    let mut timings = Vec::new();
    for spin in [false, true, true, false, true, false, false, true] {
        crate::inference::TRIAL_SPIN.set(spin);
        engine.release();
        for (name, image) in &images {
            let initial = scan(&engine, image, Strategy::Automatic);
            assert!(!initial.is_empty());
            let mut times = Vec::new();
            let cpu = sample()["cpu_100ns"].as_u64().unwrap();
            for _ in 0..4 {
                let start = Instant::now();
                let text = scan(&engine, image, Strategy::Automatic);
                times.push(start.elapsed().as_micros() as u64);
                assert!(text == initial);
            }
            let done = sample()["cpu_100ns"].as_u64().unwrap();
            timings.push(json!({"spinning":spin,"name":name,"wall_us":times,"cpu_100ns":done-cpu}));
        }
        let cpu = sample()["cpu_100ns"].as_u64().unwrap();
        thread::sleep(Duration::from_millis(500));
        timings.push(json!({"spinning":spin,"name":"idle","cpu_100ns":sample()["cpu_100ns"].as_u64().unwrap()-cpu}));
    }
    engine.release();
    record("comparison", json!(timings));
    crate::inference::TRIAL_SPIN.set(crate::inference::INTRA_SPIN);
    let cycles = if std::env::var("LEXIFT_OCR_STRESS").as_deref() == Ok("200") {
        200
    } else {
        50
    };
    let mut released = Vec::new();
    for _ in 0..cycles {
        let result = scan(&engine, &images[0].1, Strategy::AutomaticKorean);
        assert!(!result.is_empty());
        engine.release();
        released.push(sample());
    }
    record("retirement", json!(released));
    let handles = released[0]["handles"].as_u64().unwrap();
    assert!(
        released
            .iter()
            .all(|row| row["handles"].as_u64().unwrap() <= handles + 1)
    );
    println!("verified {cycles} release cycles handles={handles}");
    Ok(())
}

pub fn run() -> Result<()> {
    let dir = home();
    let engine = acquire(&dir.join("memory"), false)?;
    let base = image::open(dir.join("corpus/validation-0-34.png"))
        .unwrap()
        .into_rgba8();
    engine.release();
    let initial = sample();
    let now = Instant::now();
    let info = engine.resources()?;
    let check = now.elapsed().as_micros();
    assert!(info.base.ready() && info.korean.ready());
    let now = Instant::now();
    for _ in 0..20 {
        assert_eq!(engine.resources()?, info);
    }
    let cached = now.elapsed().as_micros() / 20;
    let mut rounds = Vec::new();
    for _ in 0..8 {
        let now = Instant::now();
        let text = scan(&engine, &base, Strategy::AutomaticKorean);
        let cold = now.elapsed().as_micros();
        let ready = sample();
        let now = Instant::now();
        for _ in 0..3 {
            assert!(scan(&engine, &base, Strategy::AutomaticKorean) == text);
        }
        let warm = now.elapsed().as_micros() / 3;
        engine.release_korean();
        let single = sample();
        engine.release();
        {
            let state = engine.lock()?;
            assert!(state.engine.is_none() && state.cache.is_none());
        }
        let released = sample();
        rounds.push(json!({"reload_us":cold,"warm_us":warm,"dual":ready,"single":single,"released":released}));
    }
    let input = vec![255; 160_000_000];
    let now = Instant::now();
    let inside = engine.recognize(8000, 5000, &input, Strategy::Automatic, &NEVER);
    let elapsed = now.elapsed().as_micros();
    let peak = sample();
    assert_eq!(inside.err(), Some(Error::NoText));
    assert_eq!(
        engine
            .recognize(8001, 5000, &input, Strategy::Automatic, &NEVER)
            .err(),
        Some(Error::TooLarge)
    );
    drop(input);
    let before = sample();
    thread::sleep(Duration::from_secs(2));
    let after = sample();
    engine.release();
    let closed = sample();
    record(
        "performance",
        json!({
            "initial":initial,"verified_us":check,"cached_us":cached,"rounds":rounds,
            "maximum_us":elapsed,"maximum":peak,
            "idle_start":before,"idle_end":after,"released":closed,
        }),
    );
    let handles = |i: usize| rounds[i]["released"]["handles"].as_u64().unwrap();
    assert!(handles(7) <= handles(0) + 1);
    println!(
        "verified cycles=8 peak_commit={} max_us={elapsed}",
        peak["peak_commit"]
    );
    Ok(())
}

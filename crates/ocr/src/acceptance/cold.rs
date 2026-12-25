//! Compare real integrity checks on the same assets, alternating the order
//! of one, two and three workers. Never use or persist a user document.
use super::{acquire, home, performance::sample, scan};
use crate::{
    Pack, Result, Strategy,
    files::checks::{DISPATCHED, TRIAL},
};
use std::{fs, io::Write as _, time::Instant};

const ORDERS: [[usize; 3]; 6] = [
    [1, 2, 3],
    [2, 3, 1],
    [3, 1, 2],
    [3, 2, 1],
    [1, 3, 2],
    [2, 1, 3],
];

pub(super) fn run() -> Result<()> {
    let dir = home();
    let owner = acquire(&dir.join("cold"), false)?;
    let corpus = dir.join("corpus");
    let mut log = fs::File::create_new(dir.join("cold.jsonl")).unwrap();
    let probe = image::open(corpus.join("one.png")).unwrap().into_rgba8();
    let reference = fs::read_to_string(corpus.join("one.txt")).unwrap();
    let first = Instant::now();
    TRIAL.set(Some(1));
    assert!(scan(&owner, &probe, Strategy::AutomaticKorean) == reference);
    println!(
        "runtime and first recognition {} us",
        first.elapsed().as_micros()
    );
    owner.release();
    let mut serial = 0;
    for extension in [true, false] {
        if !extension {
            owner.remove(Pack::Korean)?;
        }
        TRIAL.set(None);
        owner.release();
        DISPATCHED.set(0);
        let info = owner.resources()?;
        assert!(info.base.ready() && info.korean.ready() == extension);
        let measured = DISPATCHED.get();
        let capacity = std::thread::available_parallelism().map_or(1, |n| n.get());
        let intended = (capacity / 4).clamp(1, if extension { 3 } else { 2 });
        assert_eq!(measured, intended);
        DISPATCHED.set(0);
        assert_eq!(owner.resources()?, info);
        assert_eq!(DISPATCHED.get(), 0);
        println!(
            "verified default extension={extension} processors={capacity} workers={measured} cached=0"
        );
        for name in ["one", "ten", "twenty-eight", "variable", "korean-enabled"] {
            if name == "korean-enabled" && !extension {
                continue;
            }
            let (layout, strategy) = if name == "korean-enabled" {
                ("one", Strategy::AutomaticKorean)
            } else {
                (name, Strategy::Automatic)
            };
            let image = image::open(corpus.join(format!("{layout}.png")))
                .unwrap()
                .into_rgba8();
            let expected = fs::read_to_string(corpus.join(format!("{layout}.txt"))).unwrap();
            assert!(!expected.is_empty());
            for (block, order) in ORDERS.into_iter().enumerate() {
                for workers in order {
                    TRIAL.set(Some(workers));
                    owner.release();
                    {
                        let state = owner.lock()?;
                        assert!(state.cache.is_none() && state.engine.is_none());
                    }
                    serial += 1;
                    let before = sample();
                    let began = Instant::now();
                    DISPATCHED.set(0);
                    let info = owner.resources()?;
                    let verify = began.elapsed().as_micros();
                    let dispatched = DISPATCHED.get();
                    assert_eq!(dispatched, if extension { workers } else { workers.min(2) });
                    assert!(info.base.ready() && info.korean.ready() == extension);
                    let actual = scan(&owner, &image, strategy);
                    let reload = began.elapsed().as_micros();
                    let ready = sample();
                    assert!(actual == expected, "incorrect cold text at {serial}");
                    let cached = Instant::now();
                    assert_eq!(owner.resources()?, info);
                    let cached = cached.elapsed().as_micros();
                    let warm = Instant::now();
                    let actual = scan(&owner, &image, strategy);
                    let warm = warm.elapsed().as_micros();
                    assert!(actual == expected, "incorrect warm text at {serial}");
                    owner.release();
                    {
                        let state = owner.lock()?;
                        assert!(state.cache.is_none() && state.engine.is_none());
                    }
                    let row = serde_json::json!({
                        "serial":serial,"block":block,"extension":extension,"case":name,"workers":workers,"actual":dispatched,
                        "verify_us":verify,"reload_us":reload,"warm_us":warm,"cache_us":cached,
                        "exact":true,"characters":expected.chars().count(),
                        "before":before,"ready":ready,"retired":sample()
                    });
                    writeln!(log, "{row}").unwrap();
                }
            }
            println!("verified {serial} controlled reloads");
        }
    }
    log.sync_all().unwrap();
    TRIAL.set(None);
    assert_eq!(serial, 162);
    Ok(())
}

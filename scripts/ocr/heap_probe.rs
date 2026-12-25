//! Isolated release measurement only. The binary lives in its generated
//! case, has no input channel and can use only the two pinned archives.
use lexift_ocr::{LocalOcr, Pack, Strategy};
use lexift_platform::allocation::CountedSystem;
use std::{
    env, fs,
    mem::size_of,
    sync::atomic::AtomicBool,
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

#[global_allocator]
static ALLOCATOR: CountedSystem = CountedSystem::new();
static STOP: AtomicBool = AtomicBool::new(false);
static IMAGE: &[u8; 520 * 64 * 4] = include_bytes!(env!("LEXIFT_PROBE_RASTER"));
const CASE: &str = env!("LEXIFT_PROBE_CASE");
const MODE: &str = env!("LEXIFT_PROBE_MODE");
const ROUNDS: &str = env!("LEXIFT_PROBE_ROUNDS");

fn sample(sequence: usize, phase: &str, clock: Instant) {
    let elapsed = clock.elapsed().as_micros();
    let snapshot = ALLOCATOR.snapshot();
    let (heap, mappings) = lexift_platform::diagnostic_memory();
    let [in_use, commit, reserved] = heap.unwrap_or_default();
    let [private, mapped, image] = mappings.unwrap_or_default();
    let mut status = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let mut handles = 0;
    let [mut create, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: The process pseudo-handle is valid for the duration of the
    // call. All output slots are local and match the exact ABI lengths.
    unsafe {
        let current = GetCurrentProcess();
        assert_ne!(
            K32GetProcessMemoryInfo(current, (&raw mut status).cast(), status.cb),
            0
        );
        assert_ne!(GetProcessHandleCount(current, &mut handles), 0);
        assert_ne!(
            GetProcessTimes(current, &mut create, &mut exit, &mut kernel, &mut user),
            0
        );
    }
    let ticks =
        |time: FILETIME| u64::from(time.dwLowDateTime) | (u64::from(time.dwHighDateTime) << 32);
    println!(
        "sample {sequence} {phase} {elapsed} {} {} {} {in_use} {commit} {reserved} {private} {mapped} {image} {} {} {handles} {}",
        snapshot.bytes(),
        snapshot.large_bytes,
        snapshot.large_count(),
        status.PrivateUsage,
        status.WorkingSetSize,
        ticks(user) + ticks(kernel)
    );
}

fn check_model(engine: &LocalOcr) {
    let strategy = if MODE == "base" {
        Strategy::Automatic
    } else {
        Strategy::AutomaticKorean
    };
    let text = engine.recognize(520, 64, IMAGE, strategy, &STOP).unwrap();
    assert!(text == "Page 01");
}

fn main() {
    std::panic::set_hook(Box::new(|_| eprintln!("controlled heap case stopped")));
    assert_eq!(env::args_os().len(), 1);
    let directory = env::current_dir().unwrap().canonicalize().unwrap();
    assert_eq!(directory.file_name().and_then(|s| s.to_str()), Some(CASE));
    assert_eq!(
        env::current_exe().unwrap().canonicalize().unwrap(),
        directory.join("heap-test.exe")
    );
    assert_eq!(CASE.len(), 32);
    assert!(CASE.bytes().all(|c| c.is_ascii_hexdigit()));
    let count = ROUNDS.parse::<usize>().unwrap();
    assert!(matches!(count, 100 | 1000));
    assert!(matches!(
        MODE,
        "verify" | "reuse" | "reload" | "base" | "extend" | "hint"
    ));
    let root = directory.join("resources");
    fs::create_dir(&root).unwrap();
    let engine = LocalOcr::new(root);
    for pack in [Pack::Base, Pack::Korean] {
        let archive = directory.join("packages").join(pack.filename());
        let state = engine.install(pack, &archive, &STOP, |_| {}).unwrap();
        assert!(state.base.ready() && (pack == Pack::Base || state.korean.ready()));
    }
    engine.release();
    println!("ready {CASE} {MODE} {count}");
    let start = Instant::now();
    sample(0, "start", start);
    for i in 1..=count {
        if MODE == "verify" {
            let state = engine.resources().unwrap();
            assert!(state.base.ready() && state.korean.ready());
        } else {
            check_model(&engine);
            check_model(&engine);
        }
        if i == count {
            sample(i, "held", start);
        }
        if MODE != "reuse" {
            engine.release_korean();
            if MODE != "extend" {
                engine.release();
            }
        }
        sample(i, MODE, start);
    }
    engine.release_korean();
    engine.release();
    drop(engine);
    let idle = Instant::now();
    sample(0, "idle", idle);
    for second in [2, 15, 45, 75, 105, 135] {
        let target = Duration::from_secs(second);
        thread::sleep(target.saturating_sub(idle.elapsed()));
        assert!(idle.elapsed() >= target);
        sample(second as usize, "idle", idle);
    }
    if MODE == "hint" {
        // Compare with this same process after a full natural idle period.
        // Never trim its working set. No other heap or process is touched.
        let began = Instant::now();
        lexift_platform::optimize_diagnostic_heap().unwrap();
        let ns = began.elapsed().as_nanos();
        println!("hint {ns}");
        sample(0, "after", idle);
        for second in [2, 15] {
            let target = Duration::from_secs(second);
            thread::sleep(target.saturating_sub(began.elapsed()));
            assert!(began.elapsed() >= target);
            sample(second as usize, "after", idle);
        }
    }
    println!("complete {CASE} {MODE} {count}");
}

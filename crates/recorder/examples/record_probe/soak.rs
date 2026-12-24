//! Standalone memory diagnosis. This observer is never part of an app or
//! cadence experiment. Only numeric totals cross the controlled probe pipe.
use super::{Camera, Duration, Instant, Result, resilience};
use lexift_platform::allocation::CountedSystem;
use std::thread;

#[global_allocator]
static ALLOCATOR: CountedSystem = CountedSystem::new();

const CANCEL: usize = 20;
const END: usize = CANCEL + 500;
const IDLE_SECONDS: [u64; 6] = [2, 15, 45, 75, 105, 135];
const SHUTDOWN_SECONDS: [u64; 2] = [2, 15];

fn totals(values: Option<[usize; 3]>) -> [i64; 3] {
    values.map(|v| v.map(|x| x as i64)).unwrap_or([-1; 3])
}

fn sample(seq: usize, phase: &str, since: Instant) -> Result<()> {
    let elapsed = since.elapsed().as_millis();
    let live = ALLOCATOR.snapshot();
    let (heap, regions) = lexift_platform::diagnostic_memory();
    let [used, commit, reserve] = totals(heap);
    let [private, mapped, image] = totals(regions);
    println!(
        "soak-bytes {seq} {elapsed} {} {} {} {used} {commit} {reserve} {private} {mapped} {image}",
        live.bytes(),
        live.large_bytes,
        live.large_count()
    );
    resilience::checkpoint(seq, phase)
}

fn quiet(after: usize, phase: &str, targets: &[u64], optimize: bool) -> Result<()> {
    let start = Instant::now();
    for (offset, &seconds) in targets.iter().enumerate() {
        if optimize && seconds == 75 {
            // Mirror the existing 60 s graphics idle timer plus the 5 s
            // grace interval. Only a dedicated disposable process gets here.
            thread::sleep(Duration::from_secs(65).saturating_sub(start.elapsed()));
            let tick = start.elapsed().as_millis();
            let t = Instant::now();
            lexift_platform::optimize_diagnostic_heap()?;
            println!("soak-optimize {tick} {}", t.elapsed().as_micros());
        }
        thread::sleep(Duration::from_secs(seconds).saturating_sub(start.elapsed()));
        sample(after + offset + 1, phase, start)?;
    }
    Ok(())
}

impl Camera {
    pub(super) fn soak(&mut self, optimize: bool) -> Result<()> {
        let start = Instant::now();
        sample(0, "baseline", start)?;
        for i in 1..=END {
            let cancel = i <= CANCEL;
            self.retire_recording(i, cancel)?;
            sample(i, if cancel { "cancel" } else { "seal" }, start)?;
        }
        quiet(END, "idle", &IDLE_SECONDS, optimize)
    }
}

pub(super) fn after_shutdown() -> Result<()> {
    quiet(
        END + IDLE_SECONDS.len(),
        "shutdown",
        &SHUTDOWN_SECONDS,
        false,
    )
}

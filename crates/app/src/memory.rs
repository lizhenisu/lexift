//! Optional diagnostics for distinguishing live Rust allocations from OS
//! residency, UI Automation, native graphics and other allocator caches.
//! No pointer, call arguments, text, allocation contents or paths are recorded.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
};

const EXACT: usize = 4096;
const OVERFLOW: usize = EXACT + 1;

#[global_allocator]
static ALLOCATOR: CountedSystem = CountedSystem;
static LARGE_BYTES: AtomicIsize = AtomicIsize::new(0);
static COUNTS: [AtomicIsize; OVERFLOW + 1] = [const { AtomicIsize::new(0) }; OVERFLOW + 1];

struct CountedSystem;

fn adjust(bytes: usize, delta: isize) {
    // Global allocator callbacks must never allocate or unwind.
    COUNTS[bytes.min(OVERFLOW)].fetch_add(delta, Relaxed);
    if bytes > EXACT {
        LARGE_BYTES.fetch_add((bytes as isize).wrapping_mul(delta), Relaxed);
    }
}

// SAFETY: We use System for every operation and pass the original allocation
// and its exact layout through unchanged. Counters do not alias user memory.
unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: GlobalAlloc guarantees a nonzero, valid layout.
        let result = unsafe { System.alloc(layout) };
        if !result.is_null() {
            adjust(layout.size(), 1);
        }
        result
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Same layout, with the required zero initialization.
        let result = unsafe { System.alloc_zeroed(layout) };
        if !result.is_null() {
            adjust(layout.size(), 1);
        }
        result
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        adjust(layout.size(), -1);
        // SAFETY: All allocations came directly from System.
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: The caller satisfies GlobalAlloc's requirements and the
        // old pointer remains live if the allocation fails.
        let result = unsafe { System.realloc(ptr, layout, size) };
        if !result.is_null() {
            adjust(layout.size(), -1);
            adjust(size, 1);
        }
        result
    }
}

pub(super) async fn sample(
    profile: &crate::profile::Profile,
    closed: usize,
    cx: &mut gpui_kit::AsyncApp,
) {
    use gpui_kit::AppContext as _;
    use std::{fs::OpenOptions, io::Write};
    let Some(root) = &profile.evidence else {
        return;
    };
    if closed != 1 && !closed.is_multiple_of(25) {
        return;
    }
    let counts = COUNTS.each_ref().map(|c| c.load(Relaxed));
    let large_bytes = LARGE_BYTES.load(Relaxed);
    let path = root.join("allocations.jsonl");
    cx.background_spawn(async move {
        let bytes = counts[..=EXACT]
            .iter()
            .enumerate()
            .map(|(size, n)| (size as isize).wrapping_mul(*n))
            .fold(large_bytes, isize::wrapping_add);
        let sizes: Vec<_> = counts[..=EXACT]
            .iter()
            .enumerate()
            .filter(|(_, n)| **n != 0)
            .collect();
        #[cfg(windows)]
        let providers = lexift_platform::ProviderBatch::stats();
        #[cfg(not(windows))]
        let providers = ();
        #[cfg(windows)]
        let (process_heap, committed_regions) = lexift_platform::diagnostic_memory();
        #[cfg(not(windows))]
        let (process_heap, committed_regions) = ((), ());
        let row = serde_json::json!({
            "process_heap":process_heap, "committed_regions":committed_regions,
            "providers":providers,
            "closed":closed, "bytes":bytes, "large_bytes":large_bytes,
            "large_count":counts[OVERFLOW], "sizes":sizes,
        });
        if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(path) {
            let _ = writeln!(file, "{row}");
        }
    })
    .await;
}

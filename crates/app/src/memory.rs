//! Optional, content-free samples at settled window-closure boundaries.
use lexift_platform::allocation::CountedSystem;

#[global_allocator]
static ALLOCATOR: CountedSystem = CountedSystem::new();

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
    let sample = ALLOCATOR.snapshot();
    let path = root.join("allocations.jsonl");
    cx.background_spawn(async move {
        let sizes: Vec<_> = sample.sizes().collect();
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
            "closed":closed, "bytes":sample.bytes(), "large_bytes":sample.large_bytes,
            "large_count":sample.large_count(), "sizes":sizes,
        });
        if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(path) {
            let _ = writeln!(file, "{row}");
        }
    })
    .await;
}

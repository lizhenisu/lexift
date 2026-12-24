//! Optional diagnostics for distinguishing live Rust allocations from OS
//! residency, UI Automation, native graphics and other allocator caches.
//! No pointer, call arguments, text, allocation contents or paths are recorded.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
};

const EXACT: usize = 4096;
const OVERFLOW: usize = EXACT + 1;

/// Install only in a dedicated diagnostics executable. Each process owns
/// its counters. The library never installs a global allocator itself.
pub struct CountedSystem {
    large_bytes: AtomicIsize,
    counts: [AtomicIsize; OVERFLOW + 1],
}

impl Default for CountedSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl CountedSystem {
    pub const fn new() -> Self {
        Self {
            large_bytes: AtomicIsize::new(0),
            counts: [const { AtomicIsize::new(0) }; OVERFLOW + 1],
        }
    }

    fn adjust(&self, bytes: usize, delta: isize) {
        // Global allocator callbacks must never allocate or unwind.
        self.counts[bytes.min(OVERFLOW)].fetch_add(delta, Relaxed);
        if bytes > EXACT {
            self.large_bytes
                .fetch_add((bytes as isize).wrapping_mul(delta), Relaxed);
        }
    }

    /// Independent counters, sampled at a quiet boundary. Concurrent
    /// reallocations can straddle a read. Never use this for admission.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            counts: self.counts.each_ref().map(|c| c.load(Relaxed)),
            large_bytes: self.large_bytes.load(Relaxed),
        }
    }
}

pub struct Snapshot {
    counts: [isize; OVERFLOW + 1],
    pub large_bytes: isize,
}

impl Snapshot {
    pub fn bytes(&self) -> isize {
        self.sizes()
            .map(|(size, n)| (size as isize).wrapping_mul(n))
            .fold(self.large_bytes, isize::wrapping_add)
    }

    pub fn large_count(&self) -> isize {
        self.counts[OVERFLOW]
    }

    pub fn sizes(&self) -> impl Iterator<Item = (usize, isize)> + '_ {
        self.counts[..=EXACT]
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, n)| *n != 0)
    }
}

// SAFETY: We use System for every operation and pass the original allocation
// and its exact layout through unchanged. Counters do not alias user memory.
unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: GlobalAlloc guarantees a nonzero, valid layout.
        let result = unsafe { System.alloc(layout) };
        if !result.is_null() {
            self.adjust(layout.size(), 1);
        }
        result
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Same layout, with the required zero initialization.
        let result = unsafe { System.alloc_zeroed(layout) };
        if !result.is_null() {
            self.adjust(layout.size(), 1);
        }
        result
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        self.adjust(layout.size(), -1);
        // SAFETY: All allocations came directly from System.
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: The caller satisfies GlobalAlloc's requirements and the
        // old pointer remains live if the allocation fails.
        let result = unsafe { System.realloc(ptr, layout, size) };
        if !result.is_null() {
            self.adjust(layout.size(), -1);
            self.adjust(size, 1);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_bins_and_larger_totals_follow_successful_allocations() {
        let allocator = CountedSystem::new();
        let small = Layout::from_size_align(EXACT, 16).unwrap();
        let large = Layout::from_size_align(EXACT * 2, 16).unwrap();
        // SAFETY: Both allocations use the allocator under test. Check each
        // pointer before use and free it once with the matching layout.
        unsafe {
            let p = allocator.alloc(small);
            assert!(!p.is_null());
            let q = allocator.alloc_zeroed(large);
            assert!(!q.is_null());
            assert_eq!(q.read(), 0);
            let first = allocator.snapshot();
            assert_eq!(first.bytes(), (EXACT * 3) as isize);
            assert_eq!(first.sizes().collect::<Vec<_>>(), [(EXACT, 1)]);
            assert_eq!(first.large_count(), 1);
            let r = allocator.realloc(p, small, large.size());
            assert!(!r.is_null());
            let resized = allocator.snapshot();
            assert_eq!(resized.large_count(), 2);
            assert_eq!(resized.bytes(), (EXACT * 4) as isize);
            assert_eq!(resized.sizes().count(), 0);
            allocator.dealloc(q, large);
            allocator.dealloc(r, large);
            assert_eq!(allocator.snapshot().bytes(), 0);
        }
    }
}

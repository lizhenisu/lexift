//! Independent bounded clipboard, editable image, physical region and desktop histories.
pub mod captures;
pub mod clipboard;
pub mod images;

/// Process-local order of explicit removal decisions and incoming results.
/// A Windows clipboard sequence cannot order a mouse click or an image job.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EventOrder(u64);

impl EventOrder {
    pub fn mark() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // Equal marks are conservatively retained if numbering is exhausted.
        Self(
            NEXT.try_update(Relaxed, Relaxed, |n| n.checked_add(1))
                .unwrap_or(u64::MAX),
        )
    }
}

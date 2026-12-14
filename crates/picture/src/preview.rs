//! Rebuildable content cache and a bounded, scheduler-independent preview mailbox.
//! Hover, position and viewport changes reuse installed pixels at the host.
use crate::{Error, Image, PREVIEW_CACHE_BYTES, Result, Snapshot, check};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

struct Entry {
    ticket: Arc<()>,
    marks: bool,
    pixels: Arc<Image>,
}

#[derive(Default)]
pub struct PreviewCache {
    entry: Option<Entry>,
}
impl PreviewCache {
    pub fn bytes(&self) -> usize {
        self.entry
            .as_ref()
            .map_or(0, |e| e.pixels.pixels.capacity())
    }
    pub fn clear(&mut self) {
        self.entry = None
    }
    pub fn render(
        &mut self,
        snapshot: &Snapshot,
        marks: bool,
        cancel: &AtomicBool,
    ) -> Result<Arc<Image>> {
        check(cancel)?;
        let ticket = snapshot.ticket();
        if let Some(entry) = self
            .entry
            .as_ref()
            .filter(|entry| entry.marks == marks && Arc::ptr_eq(&entry.ticket, &ticket))
        {
            return Ok(entry.pixels.clone());
        }
        self.clear();
        let pixels = Arc::new(snapshot.render_visible(marks, cancel)?);
        check(cancel)?;
        if pixels.pixels.capacity() <= PREVIEW_CACHE_BYTES {
            self.entry = Some(Entry {
                ticket,
                marks,
                pixels: pixels.clone(),
            });
        }
        Ok(pixels)
    }
}

/// Exactly one in-flight operation and at most one pending immutable request.
/// Ordinary changes replace the pending request without restarting the running
/// calculation. Explicit cancellation/close invalidates its result immediately.
#[derive(Default)]
pub struct PreviewQueue {
    current: Option<Arc<AtomicBool>>,
    next: Option<(Snapshot, bool)>,
    closed: bool,
}
pub struct Work {
    snapshot: Snapshot,
    marks: bool,
    cancelled: Arc<AtomicBool>,
}
impl Work {
    pub fn render(&self, cache: &mut PreviewCache) -> Result<Arc<Image>> {
        cache.render(&self.snapshot, self.marks, &self.cancelled)
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn revision(&self) -> u64 {
        self.snapshot.revision()
    }
}
impl PreviewQueue {
    pub fn submit(&mut self, snapshot: Snapshot, marks: bool) -> bool {
        if self.closed {
            return false;
        }
        self.next = Some((snapshot, marks));
        true
    }
    pub fn busy(&self) -> bool {
        self.current.is_some()
    }
    pub fn pending(&self) -> bool {
        self.next.is_some()
    }
    pub fn begin(&mut self) -> Option<Work> {
        if self.closed || self.busy() {
            return None;
        }
        let (snapshot, marks) = self.next.take()?;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.current = Some(cancelled.clone());
        Some(Work {
            snapshot,
            marks,
            cancelled,
        })
    }
    /// Complete exactly the active request. A false return discards its result.
    /// On either outcome, take the next request with begin().
    pub fn complete(&mut self, work: &Work) -> bool {
        let Some(current) = &self.current else {
            return false;
        };
        if !Arc::ptr_eq(current, &work.cancelled) {
            return false;
        }
        self.current = None;
        !self.closed && !work.cancelled() && self.next.is_none()
    }
    pub fn cancel(&mut self) {
        if let Some(cancel) = &self.current {
            cancel.store(true, Ordering::Release);
        }
        self.next = None;
    }
    pub fn close(&mut self) {
        self.cancel();
        self.closed = true;
    }
    pub fn ensure_open(&self) -> Result<()> {
        if self.closed {
            Err(Error::Stale)
        } else {
            Ok(())
        }
    }
}
impl Drop for PreviewQueue {
    fn drop(&mut self) {
        self.close();
    }
}

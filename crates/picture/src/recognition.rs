//! One image-recognition worker shared by all image editors and pins.
//! A replacement revokes publication immediately. New work can only start
//! after the previous worker has returned, including after cancellation.
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone)]
pub struct Ticket {
    pub window: u64,
    pub request: u64,
    stop: Arc<AtomicBool>,
}
impl Ticket {
    pub fn new(window: u64, request: u64, stop: Arc<AtomicBool>) -> Self {
        Self {
            window,
            request,
            stop,
        }
    }
    pub fn matches(&self, window: u64, request: Option<u64>) -> bool {
        self.window == window && request.is_none_or(|id| self.request == id)
    }
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
    fn same(&self, other: &Self) -> bool {
        self.matches(other.window, Some(other.request)) && Arc::ptr_eq(&self.stop, &other.stop)
    }
}

/// Revoke late publications as soon as the UI successfully posts a new
/// command. The desktop dispatcher can still be waiting on a prior write at
/// that point. Neither the window nor its image is retained by this guard.
#[derive(Clone, Default)]
pub struct Latest(Arc<Mutex<Weak<AtomicBool>>>);
impl Latest {
    pub fn posted(&self, stop: &Arc<AtomicBool>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(stop);
    }
    /// A replacement can own the next output while the old worker retires.
    /// A cancelled or closed owner immediately releases its import exclusion.
    pub fn active(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .upgrade()
            .is_some_and(|stop| !stop.load(Ordering::Acquire))
    }
    pub fn allows(&self, ticket: &Ticket) -> bool {
        let latest = self.0.lock().unwrap_or_else(|e| e.into_inner());
        !ticket.cancelled() && latest.ptr_eq(&Arc::downgrade(&ticket.stop))
    }
}

pub enum Admission<T> {
    Start(Ticket, T),
    Queued { retired: Option<Ticket> },
    Duplicate,
}

/// The running payload is held by the worker. Only its cancellation signal
/// and the newest pending payload stay in the controller.
pub struct Queue<T> {
    running: Option<Ticket>,
    next: Option<(Ticket, T)>,
}
impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            running: None,
            next: None,
        }
    }
}
impl<T> Queue<T> {
    pub fn submit(&mut self, ticket: Ticket, work: T) -> Admission<T> {
        if ticket.cancelled()
            || self.running.as_ref().is_some_and(|r| r.same(&ticket))
            || self.next.as_ref().is_some_and(|(r, _)| r.same(&ticket))
        {
            return Admission::Duplicate;
        }
        let Some(active) = &self.running else {
            self.running = Some(ticket.clone());
            return Admission::Start(ticket, work);
        };
        let retired = if let Some((old, _)) = self.next.take() {
            old.cancel();
            Some(old)
        } else if active.cancelled() {
            None
        } else {
            active.cancel();
            Some(active.clone())
        };
        self.next = Some((ticket, work));
        Admission::Queued { retired }
    }
    pub fn cancel(&mut self, window: u64, request: Option<u64>) {
        if let Some(current) = self.running.as_ref().filter(|r| r.matches(window, request)) {
            current.cancel();
        }
        if let Some((next, _)) = self.next.take_if(|(r, _)| r.matches(window, request)) {
            next.cancel();
        }
    }
    pub fn returned(&mut self, completed: &Ticket) -> Option<(Ticket, T)> {
        self.running.take_if(|r| r.same(completed))?;
        let (next, work) = self.next.take()?;
        if next.cancelled() {
            return None;
        }
        self.running = Some(next.clone());
        Some((next, work))
    }
}
impl<T> Drop for Queue<T> {
    fn drop(&mut self) {
        if let Some(r) = &self.running {
            r.cancel()
        }
        if let Some((r, _)) = &self.next {
            r.cancel()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(owner: u64, n: u64) -> Ticket {
        Ticket::new(owner, n, Arc::new(AtomicBool::new(false)))
    }

    #[test]
    fn image_import_waits_only_for_live_recognition_intent() {
        let latest = Latest::default();
        assert!(!latest.active());
        let original = task(2, 1);
        latest.posted(&original.stop);
        assert!(latest.active());
        let queued = task(3, 1);
        latest.posted(&queued.stop);
        original.cancel();
        assert!(latest.active());
        queued.cancel();
        assert!(!latest.active());
        let replacement = task(2, 2);
        latest.posted(&replacement.stop);
        assert!(latest.active());
        drop(replacement);
        assert!(!latest.active());
    }

    #[test]
    fn picture_recognition_posting_another_command_revokes_late_writes_before_dispatch() {
        let latest = Latest::default();
        let first = task(2, 1);
        let next = task(8, 1);
        let reused = task(8, 1);
        let worker = latest.clone();
        latest.posted(&first.stop);
        assert!(worker.allows(&first));
        latest.posted(&next.stop);
        assert!(!worker.allows(&first));
        assert!(!first.cancelled());
        assert!(worker.allows(&next));
        assert!(!worker.allows(&reused));
        next.cancel();
        assert!(!worker.allows(&next));
        let weak = Arc::downgrade(&next.stop);
        drop(next);
        assert!(weak.upgrade().is_none());
        assert!(!worker.allows(&first));
        latest.posted(&reused.stop);
        assert!(worker.allows(&reused));
    }

    #[test]
    fn picture_recognition_runs_only_first_and_latest_even_if_retired_results_arrive_late() {
        let mut queue = Queue::default();
        let first = task(1, 1);
        assert!(matches!(
            queue.submit(first.clone(), 1),
            Admission::Start(_, 1)
        ));
        assert!(matches!(
            queue.submit(first.clone(), 1),
            Admission::Duplicate
        ));
        let mut previous = first.clone();
        for index in 2..=50 {
            let next = task(index % 3, index);
            let Admission::Queued { retired: Some(old) } = queue.submit(next.clone(), index) else {
                panic!("pending request should supersede its predecessor")
            };
            assert!(previous.cancelled());
            assert!(old.same(&previous));
            assert!(matches!(
                queue.submit(next.clone(), index),
                Admission::Duplicate
            ));
            assert!(!next.cancelled());
            previous = next;
        }
        assert!(queue.returned(&task(1, 1)).is_none());
        let (last, id) = queue.returned(&first).unwrap();
        assert!(previous.same(&last));
        assert_eq!(id, 50);
        assert!(queue.returned(&first).is_none());
        assert!(!previous.cancelled());
        assert!(queue.returned(&last).is_none());
        assert!(!last.cancelled());
        assert!(matches!(
            queue.submit(task(1, 2), 51),
            Admission::Start(_, 51)
        ));
    }

    #[test]
    fn picture_recognition_cancellation_is_owner_scoped_and_releases_superseded_inputs() {
        let current = task(7, 42);
        let pending = task(7, 43);
        let newest = task(9, 44);
        let retained = Arc::new(17);
        let mut queue = Queue::default();
        queue.submit(current.clone(), Arc::new(0));
        queue.cancel(7, Some(41));
        assert!(!current.cancelled());
        queue.submit(pending.clone(), retained.clone());
        assert_eq!(Arc::strong_count(&retained), 2);
        queue.cancel(7, Some(42));
        assert!(!pending.cancelled());
        queue.cancel(7, Some(43));
        assert!(pending.cancelled());
        assert_eq!(Arc::strong_count(&retained), 1);
        queue.submit(newest.clone(), retained.clone());
        queue.cancel(7, None);
        assert!(!newest.cancelled());
        let (active, work) = queue.returned(&current).unwrap();
        assert_eq!(*work, 17);
        assert!(active.same(&newest));
        let pending = task(10, 45);
        queue.submit(pending.clone(), retained.clone());
        drop(queue);
        drop(work);
        assert!(pending.cancelled());
        assert!(newest.cancelled());
        assert_eq!(Arc::strong_count(&retained), 1);
    }

    #[test]
    fn picture_recognition_ignores_an_early_ui_cancel_before_delivery() {
        let mut queue = Queue::default();
        let first = task(7, 1);
        let next = task(8, 1);
        queue.submit(first.clone(), ());
        queue.submit(next.clone(), ());
        next.cancel();
        assert!(queue.returned(&first).is_none());
        assert!(matches!(
            queue.submit(task(8, 2), ()),
            Admission::Start(_, ())
        ));
    }
}

//! A single long timer serves GPU suspension. The GPUI Windows scheduler
//! retains a cancelled timer's underlying runnable until the deadline. Updating
//! the deadline here avoids leaving one timer behind on every panel dismissal.
use super::{ActionRequest, Dispatch};
use gpui_kit::{AsyncApp, Task};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

const DELAY: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Deadline(Option<Instant>);

impl Deadline {
    fn observe(&mut self, idle: bool, now: Instant) -> Option<Duration> {
        if !idle {
            self.0 = None;
            return None;
        }
        let end = *self.0.get_or_insert(now + DELAY);
        Some(end.saturating_duration_since(now))
    }

    fn due(&self, now: Instant) -> bool {
        self.0.is_some_and(|end| now >= end)
    }
}

// Individual HWNDs and removed nodes retire immediately. Releasing all
// providers also tears down the process-wide UIA connection. Give a rapid
// close/reopen sequence a single quiet point for that last operation.
const PROVIDER_QUIET: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Retirement {
    clock: Weak<Cell<Option<Instant>>>,
    alarm: Option<Task<()>>,
}

impl Retirement {
    /// The task is the sole strong owner. Clearing an obsolete deadline
    /// won't queue another runnable while its old timer is still pending.
    fn schedule(&mut self, idle_at: Option<Instant>) -> Option<Rc<Cell<Option<Instant>>>> {
        let deadline = idle_at.map(|start| start + PROVIDER_QUIET);
        if let Some(clock) = self.clock.upgrade() {
            clock.set(deadline);
            return None;
        }
        let clock = Rc::new(Cell::new(Some(deadline?)));
        self.clock = Rc::downgrade(&clock);
        Some(clock)
    }

    fn observe(&mut self, idle_at: Option<Instant>, cx: &AsyncApp) {
        let Some(clock) = self.schedule(idle_at) else {
            return;
        };
        self.alarm = Some(cx.spawn(async move |cx| {
            while let Some(boundary) = clock.get() {
                let delay = boundary.saturating_duration_since(Instant::now());
                if !delay.is_zero() {
                    cx.background_executor().timer(delay).await;
                    continue;
                }
                if cx.update(|cx| cx.windows().is_empty()) {
                    // The platform also requires that the last HWND be gone
                    // and that this is not a synchronous SendMessage callback.
                    lexift_platform::retire_accessibility();
                }
                break;
            }
        }));
    }
}

#[derive(Default)]
pub(super) struct Idle {
    deadline: Deadline,
    alarm: Option<Task<()>>,
    retirement: Retirement,
    pages: Option<Task<()>>,
}

impl Idle {
    pub fn observe(&mut self, idle: bool, dispatch: &Dispatch, cx: &AsyncApp) {
        let now = Instant::now();
        if idle != self.deadline.0.is_some() {
            self.retirement.observe(idle.then_some(now), cx);
        }
        if let Some(delay) = self.deadline.observe(idle, now)
            && self.alarm.is_none()
        {
            let dispatch = dispatch.clone();
            self.alarm = Some(cx.spawn(async move |cx| {
                cx.background_executor().timer(delay).await;
                let _ = dispatch.send(ActionRequest::Suspend).await;
            }));
        }
    }

    pub fn suspended(&mut self, dispatch: &Dispatch, cx: &AsyncApp) {
        // Retire the GPU first. Offer resident pages only after a further
        // quiet interval, and recheck the current state before doing so.
        let dispatch = dispatch.clone();
        self.pages = Some(cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = dispatch.send(ActionRequest::ReleasePages).await;
        }));
    }

    pub fn fired(&mut self) -> bool {
        self.alarm = None;
        self.deadline.due(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_cleanup_has_one_pending_alarm_for_a_burst_of_closes() {
        let start = Instant::now();
        let mut retirement = Retirement::default();
        assert!(retirement.schedule(None).is_none());
        let clock = retirement.schedule(Some(start)).unwrap();
        for n in 1..=500 {
            let before = clock.get().unwrap();
            let reopened = start + Duration::from_millis(n * 80);
            assert!(reopened < before);
            assert!(retirement.schedule(None).is_none());
            assert_eq!(clock.get(), None);
            assert!(retirement.schedule(Some(reopened)).is_none());
            assert_eq!(clock.get(), Some(reopened + PROVIDER_QUIET));
            assert!(clock.get().unwrap() > before);
            assert_eq!(Rc::strong_count(&clock), 1);
        }
        drop(clock);
        assert!(retirement.clock.upgrade().is_none());
        let next = retirement.schedule(Some(start + DELAY)).unwrap();
        assert_eq!(next.get(), Some(start + DELAY + PROVIDER_QUIET));
        assert!(retirement.schedule(None).is_none());
        assert_eq!(next.get(), None);
    }

    #[test]
    fn stale_timer_does_not_retire_a_recently_reopened_panel() {
        let start = Instant::now();
        let mut timer = Deadline::default();
        assert_eq!(timer.observe(true, start), Some(DELAY));
        // Background messages alone do not reset the deadline.
        assert_eq!(
            timer.observe(true, start + Duration::from_secs(9)),
            Some(Duration::from_secs(51))
        );
        for n in 1..=500 {
            let now = start + Duration::from_millis(10_000 + n * 80);
            assert_eq!(timer.observe(false, now), None);
            assert!(!timer.due(start + DELAY));
            assert_eq!(timer.observe(true, now), Some(DELAY));
        }
        assert!(!timer.due(start + DELAY));
        assert_eq!(
            timer.observe(true, start + DELAY),
            Some(Duration::from_secs(50))
        );
        assert!(timer.due(start + Duration::from_secs(110)));
    }
}

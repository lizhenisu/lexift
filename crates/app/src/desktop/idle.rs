//! A single long timer serves GPU suspension. The GPUI Windows scheduler
//! retains a cancelled timer's underlying runnable until the deadline. Updating
//! the deadline here avoids leaving one timer behind on every panel dismissal.
use super::{ActionRequest, Dispatch};
use gpui_kit::{AsyncApp, Task};
use std::time::{Duration, Instant};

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

#[derive(Default)]
pub(super) struct Idle {
    deadline: Deadline,
    alarm: Option<Task<()>>,
    retirement: Option<Task<()>>,
    pages: Option<Task<()>>,
}

impl Idle {
    pub fn observe(&mut self, idle: bool, dispatch: &Dispatch, cx: &AsyncApp) {
        if idle && self.deadline.0.is_none() {
            // GPUI retires the underlying HWND after dropping the view.
            self.retirement = Some(cx.spawn(async |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(25))
                    .await;
                if cx.update(|cx| cx.windows().is_empty()) {
                    lexift_platform::retire_accessibility();
                }
            }));
        }
        if let Some(delay) = self.deadline.observe(idle, Instant::now())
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

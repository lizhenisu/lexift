//! Timing and frame acceptance for one automatic scroll run.
use super::{Axis, Feedback};
use crate::domain::geometry::Rect;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Manual,
    Waiting,
    Running,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    TargetTimeout,
    TargetChanged,
    InputUnavailable,
    Uncertain,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub generation: u64,
    pub mode: Mode,
    pub reason: Option<Stop>,
}

impl State {
    pub(crate) fn stop(&mut self, reason: Option<Stop>) {
        self.mode = Mode::Manual;
        self.reason = reason;
    }
}

pub const TARGET_WAIT: Duration = Duration::from_secs(5);
pub const STEP_TIMEOUT: Duration = Duration::from_millis(1500);
pub const UNSTABLE_FRAME_WAIT: Duration = Duration::from_millis(180);
const WHEEL_INTERVAL: Duration = Duration::from_millis(110);
const PIXEL_SETTLE: Duration = Duration::from_millis(60);

/// Remaining time to the next session tick, even after a stop or pointer exit.
pub fn until_next_wheel_tick(session_age: Duration) -> Duration {
    let elapsed_in_tick = session_age.as_nanos() % WHEEL_INTERVAL.as_nanos();
    WHEEL_INTERVAL - Duration::from_nanos(elapsed_in_tick as u64)
}

pub fn wheel_amount(bounds: Rect, axis: Axis, dpi: u32) -> u16 {
    let span = match axis {
        Axis::Vertical => i64::from(bounds.bottom) - i64::from(bounds.top),
        Axis::Horizontal => i64::from(bounds.right) - i64::from(bounds.left),
    };
    let logical = span * 96 / i64::from(dpi.max(1));
    match logical {
        ..300 => 25,
        300..500 => 35,
        500..700 => 45,
        700..900 => 55,
        _ => 65,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Wait,
    Scroll,
    Stop(Stop),
}

/// Pace wheel input while the current viewport still matches the stitched tail.
#[derive(Default)]
pub struct Steps {
    sent: Option<Duration>,
    settled: Option<Duration>,
    uncertain: bool,
}

impl Steps {
    pub fn sent(&mut self, now: Duration) {
        self.sent = Some(now);
        self.settled = None;
        self.uncertain = false;
    }

    pub fn frame(&mut self, feedback: Feedback, now: Duration) {
        if self.sent.is_none() {
            return;
        }
        match feedback {
            Feedback::Accepted => {
                self.settled = Some(now);
                self.uncertain = false;
            }
            Feedback::Uncertain | Feedback::Located => self.uncertain = true,
            Feedback::Unchanged if self.uncertain => {
                self.settled = Some(now);
                self.uncertain = false;
            }
            _ => {}
        }
    }

    pub fn settling(&self, now: Duration, aligned: bool) -> bool {
        self.sent
            .is_some_and(|sent| now.saturating_sub(sent) < STEP_TIMEOUT)
            && match self.next(now, aligned) {
                Next::Wait => true,
                Next::Scroll => self.settled.is_none(),
                Next::Stop(_) => false,
            }
    }

    /// The next input deadline when the viewport already matches the stitched tail.
    pub fn wheel_wait(&self, now: Duration, aligned: bool) -> Option<Duration> {
        let sent = self.sent?;
        if !aligned || self.uncertain {
            return None;
        }
        let wheel = WHEEL_INTERVAL.saturating_sub(now.saturating_sub(sent));
        let settle = self.settled.map_or(Duration::ZERO, |at| {
            PIXEL_SETTLE.saturating_sub(now.saturating_sub(at))
        });
        Some(wheel.max(settle))
    }

    pub fn next(&self, now: Duration, aligned: bool) -> Next {
        let Some(sent) = self.sent else {
            return if aligned {
                Next::Scroll
            } else {
                Next::Stop(Stop::Uncertain)
            };
        };
        let since_wheel = now.saturating_sub(sent);
        if since_wheel >= STEP_TIMEOUT && (!aligned || self.uncertain || self.settled.is_some()) {
            return Next::Stop(Stop::Uncertain);
        }
        if self
            .wheel_wait(now, aligned)
            .is_none_or(|wait| !wait.is_zero())
        {
            Next::Wait
        } else {
            Next::Scroll
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_phase_advances_while_input_is_inactive() {
        let ms = Duration::from_millis;
        assert_eq!(until_next_wheel_tick(ms(5)), ms(105));
        assert_eq!(until_next_wheel_tick(ms(109)), ms(1));
        assert_eq!(until_next_wheel_tick(ms(110)), ms(110));
        assert_eq!(until_next_wheel_tick(ms(809)), ms(71));
        assert_eq!(until_next_wheel_tick(ms(2_449)), ms(81));
        assert_eq!(until_next_wheel_tick(ms(2_530)), ms(110));
    }

    #[test]
    fn matched_duplicates_keep_scrolling_and_unreliable_frames_time_out() {
        let ms = Duration::from_millis;
        let mut steps = Steps::default();
        assert_eq!(steps.next(ms(0), false), Next::Stop(Stop::Uncertain));
        assert_eq!(steps.next(ms(0), true), Next::Scroll);
        steps.sent(ms(0));
        steps.frame(Feedback::Unchanged, ms(50));
        steps.frame(Feedback::Located, ms(200));
        assert_eq!(steps.next(ms(250), false), Next::Wait);
        steps.frame(Feedback::Unchanged, ms(260));
        assert_eq!(steps.next(ms(270), true), Next::Wait);
        steps.frame(Feedback::Accepted, ms(300));
        steps.frame(Feedback::Accepted, ms(400));
        assert_eq!(steps.wheel_wait(ms(430), true), Some(ms(30)));
        assert_eq!(steps.wheel_wait(ms(430), false), None);
        assert_eq!(steps.next(ms(459), true), Next::Wait);
        assert_eq!(steps.next(ms(460), true), Next::Scroll);
        steps.sent(ms(460));
        assert_eq!(steps.next(ms(1960), true), Next::Scroll);
        assert!(!steps.settling(ms(1960), true));
        steps.frame(Feedback::Uncertain, ms(1970));
        assert_eq!(steps.next(ms(1980), false), Next::Stop(Stop::Uncertain));
        steps = Steps::default();
        steps.sent(ms(2200));
        steps.frame(Feedback::Accepted, ms(2250));
        steps.frame(Feedback::Uncertain, ms(2440));
        steps.frame(Feedback::Unchanged, ms(2460));
        assert_eq!(steps.next(ms(2519), true), Next::Wait);
        assert_eq!(steps.next(ms(2520), true), Next::Scroll);
        steps.sent(ms(3000));
        steps.frame(Feedback::Accepted, ms(4450));
        assert_eq!(steps.next(ms(4500), true), Next::Stop(Stop::Uncertain));
    }

    #[test]
    fn continues_across_multiple_detents_but_uncertain_frames_block_input() {
        let ms = Duration::from_millis;
        let mut steps = Steps::default();
        for at in (0..3_000).step_by(110) {
            assert_eq!(steps.next(ms(at), true), Next::Scroll);
            steps.sent(ms(at));
            assert_eq!(steps.wheel_wait(ms(at + 93), true), Some(ms(17)));
            assert_eq!(steps.next(ms(at + 109), true), Next::Wait);
        }
        let mut steps = Steps::default();
        steps.sent(ms(0));
        steps.frame(Feedback::Uncertain, ms(75));
        assert_eq!(steps.next(ms(110), true), Next::Wait);
        steps.frame(Feedback::Accepted, ms(135));
        assert_eq!(steps.next(ms(194), true), Next::Wait);
        assert_eq!(steps.next(ms(195), true), Next::Scroll);
        steps.sent(ms(195));
        steps.frame(Feedback::Accepted, ms(215));
        assert_eq!(steps.next(ms(304), true), Next::Wait);
        assert_eq!(steps.next(ms(305), true), Next::Scroll);
    }

    #[test]
    fn wheel_amount_uses_the_logical_span_on_the_active_axis() {
        let left = -1600;
        let top = -300;
        for (dpi, span, amount) in [
            (96, 299, 25),
            (96, 300, 35),
            (96, 499, 35),
            (96, 500, 45),
            (96, 699, 45),
            (96, 700, 55),
            (96, 899, 55),
            (96, 900, 65),
            (120, 374, 25),
            (120, 375, 35),
            (120, 624, 35),
            (120, 625, 45),
            (120, 874, 45),
            (120, 875, 55),
            (120, 1124, 55),
            (120, 1125, 65),
            (144, 2160, 65),
        ] {
            let vertical = Rect {
                left,
                top,
                right: left + 80,
                bottom: top + span,
            };
            let horizontal = Rect {
                left,
                top,
                right: left + span,
                bottom: top + 80,
            };
            assert_eq!(wheel_amount(vertical, Axis::Vertical, dpi), amount);
            assert_eq!(wheel_amount(horizontal, Axis::Horizontal, dpi), amount);
            assert_eq!(wheel_amount(vertical, Axis::Horizontal, dpi), 25);
        }
    }
}

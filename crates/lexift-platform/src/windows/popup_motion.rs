//! Replays coalesced Windows mouse samples only during an opted-in, captured stroke.
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ClientToScreen,
    UI::{
        Input::KeyboardAndMouse::{
            GMMP_USE_DISPLAY_POINTS, GetCapture, GetMouseMovePointsEx, MOUSEMOVEPOINT,
        },
        WindowsAndMessaging::GetMessageTime,
    },
};

const HISTORY_CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    point: (i32, i32),
    tick: u32,
}

impl From<MOUSEMOVEPOINT> for Sample {
    fn from(value: MOUSEMOVEPOINT) -> Self {
        Self {
            point: (i32::from(value.x as i16), i32::from(value.y as i16)),
            tick: value.time,
        }
    }
}

#[derive(Default)]
pub(super) struct MotionHistory {
    enabled: bool,
    stroke: Option<Stroke>,
}

struct Stroke {
    pressed: Sample,
    delivered: Option<(Sample, bool)>,
}

fn after(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

impl Stroke {
    /// Records are newest first. Never replay a batch that cannot be anchored
    /// to the current native message and the previous delivery.
    fn interior(&mut self, current: Sample, samples: &[Sample]) -> std::ops::Range<usize> {
        let start = samples
            .iter()
            .take_while(|sample| after(sample.tick, current.tick))
            .count();
        let end = start
            + samples[start..]
                .iter()
                .take_while(|sample| !after(self.pressed.tick, sample.tick))
                .count();
        let mut records = samples[start..end].iter().enumerate();
        let Some((_, latest)) = records
            .next()
            .filter(|(_, sample)| sample.point == current.point)
        else {
            self.delivered = Some((current, false));
            return 0..0;
        };
        let previous = self.delivered.replace((*latest, true));
        let Some((prior, exact)) = previous else {
            // A real move can share the button-down timestamp. Include it only
            // if the history still identifies the actual pressed position.
            let anchor_end = (end + 1).min(samples.len());
            let mut anchors = (start + 1..anchor_end).filter(|&i| {
                samples[i].point == self.pressed.point && !after(samples[i].tick, self.pressed.tick)
            });
            if let (Some(anchor), None) = (anchors.next(), anchors.next()) {
                return start + 1..anchor;
            }
            let strict_end = start
                + samples[start..end]
                    .iter()
                    .take_while(|s| after(s.tick, self.pressed.tick))
                    .count();
            return if strict_end == HISTORY_CAPACITY || strict_end <= start + 1 {
                0..0
            } else {
                start + 1..strict_end
            };
        };
        let mut matches = records.filter(|(_, entry)| {
            if exact {
                **entry == prior
            } else {
                entry.point == prior.point && !after(entry.tick, prior.tick)
            }
        });
        match (matches.next(), matches.next()) {
            (Some((index, _)), None) => start + 1..start + index,
            _ => 0..0,
        }
    }
}

impl MotionHistory {
    pub fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.stop();
        }
    }

    pub fn start(&mut self, hwnd: HWND, client: (f32, f32), tick: u32) {
        self.stroke = self
            .enabled
            .then(|| screen_position(hwnd, client))
            .flatten()
            .map(|(point, _)| Stroke {
                pressed: Sample { point, tick },
                delivered: None,
            });
    }

    pub fn stop(&mut self) {
        self.stroke = None;
    }

    /// Returns only intermediate points. The caller delivers the current message
    /// through its normal path, including when Windows omits a history entry.
    pub fn recover(&mut self, hwnd: HWND, client: (f32, f32)) -> Vec<(f32, f32)> {
        let Some(stroke) = &mut self.stroke else {
            return Vec::new();
        };
        if unsafe { GetCapture() } != hwnd {
            self.stop();
            return Vec::new();
        }
        let Some(((x, y), origin)) = screen_position(hwnd, client) else {
            self.stop();
            return Vec::new();
        };
        let current = Sample {
            point: (x, y),
            tick: unsafe { GetMessageTime() } as u32,
        };
        let mut query = MOUSEMOVEPOINT {
            x: x & 0xffff,
            y: y & 0xffff,
            time: current.tick,
            dwExtraInfo: 0,
        };
        let mut history = [MOUSEMOVEPOINT::default(); HISTORY_CAPACITY];
        let query_points = |query: &MOUSEMOVEPOINT, history: &mut [MOUSEMOVEPOINT]| unsafe {
            GetMouseMovePointsEx(
                size_of::<MOUSEMOVEPOINT>() as u32,
                query,
                history,
                GMMP_USE_DISPLAY_POINTS,
            )
        };
        let mut count = query_points(&query, &mut history);
        if count < 0 {
            query.time = 0;
            count = query_points(&query, &mut history);
        }
        let samples = history.map(Sample::from);
        let range = stroke.interior(current, &samples[..count.max(0) as usize]);
        samples[range]
            .iter()
            .rev()
            .map(|sample| {
                (
                    (sample.point.0 - origin.x) as f32,
                    (sample.point.1 - origin.y) as f32,
                )
            })
            .collect()
    }
}

fn screen_position(hwnd: HWND, client: (f32, f32)) -> Option<((i32, i32), POINT)> {
    let mut origin = POINT::default();
    if !unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool() {
        return None;
    }
    let x = origin.x + client.0 as i32;
    let y = origin.y + client.1 as i32;
    (i16::try_from(x).is_ok() && i16::try_from(y).is_ok()).then_some(((x, y), origin))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: i32, tick: u32) -> Sample {
        Sample {
            point: (x, 0),
            tick,
        }
    }

    #[test]
    fn orders_coalesced_samples_across_the_clock_wrap_and_skips_other_strokes() {
        let mut stroke = Stroke {
            pressed: p(20, u32::MAX - 2),
            delivered: None,
        };
        let initial = [p(-7, 1), p(-6, 0), p(-5, u32::MAX), p(20, u32::MAX - 2)];
        assert_eq!(stroke.interior(p(-7, 1), &initial), 1..3);
        let foldback = [p(-7, 4), p(-6, 3), p(-7, 1), p(-6, 0)];
        assert_eq!(stroke.interior(p(-7, 4), &foldback), 1..2);
    }

    #[test]
    fn timestamps_bound_fallback_to_the_current_message() {
        let mut stroke = Stroke {
            pressed: p(0, 100),
            delivered: None,
        };
        assert_eq!(stroke.interior(p(2, 103), &[]), 0..0);
        let samples = [p(6, 111), p(6, 108), p(4, 105), p(2, 102), p(1, 101)];
        assert_eq!(stroke.interior(p(6, 109), &samples), 2..3);
        let wrong_endpoint = [p(7, 112), p(8, 111), p(6, 108)];
        assert_eq!(stroke.interior(p(8, 113), &wrong_endpoint), 0..0);
    }

    #[test]
    fn missing_or_ambiguous_anchors_are_not_replayed() {
        let mut stroke = Stroke {
            pressed: p(-1, 100),
            delivered: None,
        };
        let full = std::array::from_fn::<_, HISTORY_CAPACITY, _>(|i| p(i as i32, 200 - i as u32));
        assert_eq!(stroke.interior(p(0, 200), &full), 0..0);
        let duplicates = [p(2, 204), p(1, 203), p(0, 200), p(0, 200)];
        assert_eq!(stroke.interior(p(2, 204), &duplicates), 0..0);
        let missing = [p(4, 207), p(3, 206)];
        assert_eq!(stroke.interior(p(4, 207), &missing), 0..0);
    }

    #[test]
    fn recovers_moves_that_share_the_press_timestamp_when_the_start_is_known() {
        let mut stroke = Stroke {
            pressed: p(0, 100),
            delivered: None,
        };
        let batch = [p(3, 101), p(2, 100), p(1, 100), p(0, 99), p(-1, 97)];
        assert_eq!(stroke.interior(p(3, 101), &batch), 1..3);
        let mut ambiguous = Stroke {
            pressed: p(0, 100),
            delivered: None,
        };
        let batch = [p(3, 101), p(2, 100), p(0, 100), p(1, 100), p(0, 99)];
        assert_eq!(ambiguous.interior(p(3, 101), &batch), 0..0);
    }
}

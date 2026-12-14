//! Coordinate a screenshot double-click across the selection-to-editor window handoff.
use super::*;
use std::cell::Cell;

thread_local! {
    static INTERVAL_QUERY: Cell<Option<fn() -> Duration>> = const { Cell::new(None) };
}

pub(crate) fn set_interval_query(query: Option<fn() -> Duration>) {
    INTERVAL_QUERY.set(query);
}

pub(crate) fn interval() -> Duration {
    INTERVAL_QUERY
        .get()
        .map_or(Duration::from_millis(500), |get| get())
}

/// Polygon closure compares the two release positions in physical pixels.
pub(crate) fn closes_polygon(first: Point, second: Point, elapsed: Duration) -> bool {
    first.x.abs_diff(second.x) <= 4 && first.y.abs_diff(second.y) <= 4 && elapsed <= interval()
}

#[derive(Clone, Copy)]
struct Click {
    session: u64,
    point: Point,
    at: Instant,
    candidate: bool,
}

#[derive(Default)]
pub(super) struct State {
    first: Option<Click>,
    pressed: Option<(u64, Point)>,
    pending: Option<u64>,
}

impl State {
    fn take_pair(
        &mut self,
        session: u64,
        point: Point,
        scale: f32,
        at: Instant,
        body: bool,
    ) -> bool {
        if !self.first.take().is_some_and(|first| {
            first.session == session
                && (body || first.candidate)
                && at.saturating_duration_since(first.at) <= interval()
                && (i64::from(first.point.x) - i64::from(point.x)).abs() as f32 <= 4. * scale
                && (i64::from(first.point.y) - i64::from(point.y)).abs() as f32 <= 4. * scale
        }) {
            return false;
        }
        self.pending = Some(session);
        true
    }
}

pub(crate) fn remember_candidate(session: u64, point: Point) {
    FLOW.with(|flow| {
        flow.borrow_mut().click.first = Some(Click {
            session,
            point,
            at: Instant::now(),
            candidate: true,
        });
    });
}

pub(crate) fn retains_selection_input(session: u64) -> bool {
    FLOW.with(|flow| {
        flow.borrow()
            .click
            .first
            .is_some_and(|first| first.session == session && first.candidate)
    })
}

pub(crate) fn clear_candidate(session: u64) {
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        if flow.state.session == session {
            flow.click = State::default();
        }
    });
}

pub(crate) fn press_candidate(session: u64, point: Point, scale: f32) {
    let accepted = FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        flow.state.session == session
            && flow.click.first.is_some_and(|first| first.candidate)
            && flow
                .click
                .take_pair(session, point, scale, Instant::now(), false)
    });
    if accepted {
        schedule(session);
    }
}

pub(super) fn press_editor(session: u64, point: Point, scale: f32, body: bool) -> bool {
    let accepted = FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        if flow.state.session != session || flow.state.phase != ScreenshotPhase::Editing {
            return false;
        }
        if flow.click.pending == Some(session) {
            return true;
        }
        flow.click.pressed = None;
        if flow
            .click
            .take_pair(session, point, scale, Instant::now(), body)
        {
            return true;
        }
        flow.click.pressed = body.then_some((session, point));
        false
    });
    if accepted {
        schedule(session);
    }
    accepted
}

pub(crate) fn press_mask(session: u64, point: Point, scale: f32) -> bool {
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        if flow.state.session != session || flow.state.phase != ScreenshotPhase::Selecting {
            return false;
        }
        if flow
            .click
            .take_pair(session, point, scale, Instant::now(), true)
        {
            // Mask output follows the selection host's command path.
            flow.click.pending = None;
            return true;
        }
        flow.click.pressed = Some((session, point));
        false
    })
}

pub(crate) fn move_pressed(session: u64, point: Point) {
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        if flow
            .click
            .pressed
            .is_some_and(|(id, start)| id == session && start != point)
        {
            flow.click.pressed = None;
        }
    });
}

pub(crate) fn release(session: u64, point: Point) {
    FLOW.with(|flow| {
        let mut flow = flow.borrow_mut();
        if flow.click.pressed.take() == Some((session, point)) {
            flow.click.first = Some(Click {
                session,
                point,
                at: Instant::now(),
                candidate: false,
            });
        }
    });
}

pub(super) fn pending(session: u64) -> bool {
    FLOW.with(|flow| flow.borrow().click.pending == Some(session))
}

fn schedule(session: u64) {
    slint::Timer::single_shot(Duration::ZERO, move || flush(session));
}

pub(super) fn flush(session: u64) {
    if !pending(session) {
        return;
    }
    let ready = REGISTRY.with(|slot| {
        slot.borrow().as_ref().is_some_and(|r| {
            r.screenshot
                .as_ref()
                .is_some_and(|editor| editor.id == session && editor.pin.is_none())
                && !r.canvas_state.canvases.is_empty()
                && r.canvas_state
                    .canvases
                    .iter()
                    .all(|canvas| canvas.bootstrap == CanvasBootstrap::Ready)
                && r.document.mode.is_mouse()
        })
    });
    if ready
        && FLOW.with(|flow| {
            let mut flow = flow.borrow_mut();
            if flow.state.session != session || flow.state.phase != ScreenshotPhase::Editing {
                return false;
            }
            flow.click.pending.take() == Some(session)
        })
    {
        super::output(ScreenshotOutput::Copy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygon_double_click_uses_independent_physical_axis_limits() {
        let first = Point { x: -100, y: 40 };
        let elapsed = Duration::from_millis(120);
        assert!(closes_polygon(first, Point { x: -96, y: 44 }, elapsed));
        assert!(!closes_polygon(first, Point { x: -95, y: 40 }, elapsed));
        assert!(!closes_polygon(first, Point { x: -100, y: 35 }, elapsed));
        assert!(!closes_polygon(first, first, Duration::from_secs(1)));
    }

    #[test]
    fn a_click_pair_is_owned_by_its_session_and_uses_physical_distance() {
        let at = Instant::now();
        let point = Point { x: -100, y: 40 };
        let first = Click {
            session: 8,
            point,
            at,
            candidate: true,
        };
        let mut gesture = State {
            first: Some(first),
            ..State::default()
        };
        assert!(!gesture.take_pair(9, point, 1.25, at, false));
        gesture.first = Some(first);
        assert!(!gesture.take_pair(8, Point { x: -94, y: 40 }, 1.25, at, false));
        gesture.first = Some(first);
        assert!(!gesture.take_pair(8, point, 1.25, at + Duration::from_millis(501), false));
        gesture.first = Some(Click {
            candidate: false,
            ..first
        });
        assert!(!gesture.take_pair(8, point, 1.25, at, false));
        gesture.first = Some(first);
        assert!(gesture.take_pair(8, Point { x: -95, y: 40 }, 1.25, at, false));
        assert_eq!(gesture.pending, Some(8));
        assert!(gesture.first.is_none());
    }

    #[test]
    fn a_click_pair_reads_the_latest_system_interval() {
        let point = Point { x: 10, y: 15 };
        let at = Instant::now();
        let first = Click {
            session: 1,
            point,
            at,
            candidate: false,
        };
        let mut gesture = State {
            first: Some(first),
            ..State::default()
        };
        let second = at + Duration::from_millis(650);
        set_interval_query(Some(|| Duration::from_millis(300)));
        let fast = gesture.take_pair(1, point, 1., second, true);
        gesture.first = Some(first);
        set_interval_query(Some(|| Duration::from_millis(900)));
        let slow = gesture.take_pair(1, point, 1., second, true);
        set_interval_query(None);
        assert!(!fast);
        assert!(slow);
    }
}

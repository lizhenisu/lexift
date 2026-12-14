//! Session-scoped control of live capture, separate from desktop region editing.
use super::{
    Axis, EntryMode, Feedback, Preview, Trim,
    auto_scroll::{Mode, Stop},
};
use crate::domain::screenshot::ScreenshotOutput;
use crate::{
    Result,
    domain::{
        geometry::{Point, Rect},
        screenshot::{ScreenshotCommand, ScreenshotPhase, ScreenshotState},
    },
    ports::{magnifier::WindowToken, screen_capture::CapturedRegion},
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    AwaitingFrame,
    Capturing,
    Paused,
    ConfirmingClear { was_paused: bool },
    Clearing,
    Stopped,
    Finishing,
    FinishingRecognition,
    Frozen,
    Editing,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub operation: u64,
    pub source: Rect,
    pub moved_source: Option<Rect>,
    pub phase: Phase,
    pub sequence: u64,
    pub width: usize,
    pub height: usize,
    pub feedback: Feedback,
    pub target: Option<ScreenshotOutput>,
    pub auto_scroll: super::auto_scroll::State,
    pub trim_pending: bool,
    pub axis: Axis,
    pub axis_locked: bool,
    pub auto_trim: bool,
    pub shortcuts: bool,
    pub entry_mode: EntryMode,
    pub pending_capture: Option<CaptureSetup>,
    pub axis_pending: Option<u64>,
    pub axis_request: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSetup {
    excluded: Vec<WindowToken>,
    control_window: Option<WindowToken>,
    preview_size: (usize, usize, usize),
}

impl State {
    pub fn capture_source(&self) -> Rect {
        self.moved_source.unwrap_or(self.source)
    }

    fn start_worker(&mut self, session: u64, setup: CaptureSetup) -> Command {
        self.phase = Phase::AwaitingFrame;
        Command::Capture {
            session,
            operation: self.operation,
            bounds: self.capture_source(),
            excluded: setup.excluded,
            control_window: setup.control_window,
            preview_size: setup.preview_size,
            axis: self.axis,
        }
    }
}

/// Translate a capture rectangle without resizing it or introducing gaps in its pixels.
pub fn move_source(source: Rect, layout: &[Rect], delta: Point) -> Option<Rect> {
    let screen = layout.iter().copied().reduce(|a, b| Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })?;
    let width = i64::from(source.right) - i64::from(source.left);
    let height = i64::from(source.bottom) - i64::from(source.top);
    let max_left = i64::from(screen.right) - width;
    let max_top = i64::from(screen.bottom) - height;
    if width <= 0
        || height <= 0
        || max_left < i64::from(screen.left)
        || max_top < i64::from(screen.top)
    {
        return None;
    }
    let left =
        (i64::from(source.left) + i64::from(delta.x)).clamp(i64::from(screen.left), max_left);
    let top = (i64::from(source.top) + i64::from(delta.y)).clamp(i64::from(screen.top), max_top);
    let bounds = Rect {
        left: left as i32,
        top: top as i32,
        right: (left + width) as i32,
        bottom: (top + height) as i32,
    };
    crate::domain::screenshot_presets::covers(bounds, layout).then_some(bounds)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Start {
        session: u64,
        bounds: Rect,
    },
    Ready {
        session: u64,
        operation: u64,
        excluded: Vec<WindowToken>,
        control_window: Option<WindowToken>,
        preview_size: (usize, usize, usize),
    },
    MoveSource {
        session: u64,
        operation: u64,
        sequence: u64,
        from: Rect,
        delta: Point,
    },
    Progress {
        session: u64,
        operation: u64,
        sequence: u64,
        width: usize,
        height: usize,
        feedback: Feedback,
        preview: Preview,
    },
    SetAutoScroll {
        session: u64,
        operation: u64,
        generation: u64,
        active: bool,
    },
    ChangeAxis {
        session: u64,
        operation: u64,
        sequence: u64,
        axis: Axis,
    },
    AxisChanged {
        session: u64,
        operation: u64,
        request: u64,
        sequence: u64,
        axis: Axis,
        preview: Option<Preview>,
    },
    Trim {
        session: u64,
        operation: u64,
        sequence: u64,
        direction: Option<Trim>,
    },
    TrimReady {
        session: u64,
        operation: u64,
    },
    AutoScrollStarted {
        session: u64,
        operation: u64,
        generation: u64,
    },
    AutoScrollStopped {
        session: u64,
        operation: u64,
        generation: u64,
        reason: Stop,
    },
    Pause {
        session: u64,
        operation: u64,
        paused: bool,
    },
    ToggleCapture {
        session: u64,
        operation: u64,
    },
    ClearDecision {
        session: u64,
        operation: u64,
        confirmed: bool,
        do_not_ask: bool,
    },
    Cleared {
        session: u64,
        operation: u64,
        sequence: u64,
    },
    Finish {
        session: u64,
        operation: u64,
        target: Option<ScreenshotOutput>,
    },
    SetAutoTrim {
        session: u64,
        operation: u64,
        enabled: bool,
    },
    FinishRecognition {
        session: u64,
        operation: u64,
    },
    Finished {
        session: u64,
        operation: u64,
        result: Result<Arc<CapturedRegion>>,
    },
    EditorUnavailable {
        session: u64,
        operation: u64,
    },
    OpenEditor {
        session: u64,
        operation: u64,
        image: Arc<CapturedRegion>,
    },
    Cancel {
        session: u64,
        operation: u64,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Prepare {
        session: u64,
        operation: u64,
        bounds: Rect,
    },
    Capture {
        session: u64,
        operation: u64,
        bounds: Rect,
        excluded: Vec<WindowToken>,
        control_window: Option<WindowToken>,
        preview_size: (usize, usize, usize),
        axis: Axis,
    },
    Present {
        session: u64,
        operation: u64,
        sequence: u64,
        axis: Axis,
        first: bool,
        preview: Preview,
    },
    ChangeAxis {
        session: u64,
        operation: u64,
        request: u64,
        sequence: u64,
        axis: Axis,
    },
    Trim {
        session: u64,
        operation: u64,
        sequence: u64,
        direction: Option<Trim>,
    },
    Pause {
        session: u64,
        operation: u64,
        paused: bool,
    },
    ConfirmClear {
        session: u64,
        operation: u64,
    },
    Clear {
        session: u64,
        operation: u64,
    },
    Finish {
        session: u64,
        operation: u64,
    },
    Edit {
        session: u64,
        operation: u64,
        image: Arc<CapturedRegion>,
        target: Option<ScreenshotOutput>,
    },
    Restore {
        session: u64,
        operation: u64,
    },
}
pub(crate) fn reduce(
    s: &mut ScreenshotState,
    event: Event,
    skip_clear_confirmation: bool,
    recognition_strategy: impl FnOnce() -> crate::domain::ocr::OcrRecognitionStrategy,
) -> Vec<ScreenshotCommand> {
    let wrap = |c| vec![ScreenshotCommand::Long(c)];
    if let Event::Start { session, bounds } = event {
        if session != s.session
            || s.phase != ScreenshotPhase::Editing
            || s.long.is_some()
            || s.bounds != Some(bounds)
            || !crate::domain::screenshot_presets::covers(bounds, &s.layout)
        {
            return vec![];
        }
        s.operation += 1;
        s.color_pending = None;
        s.color_result = None;
        s.long = Some(State {
            operation: s.operation,
            source: bounds,
            moved_source: None,
            phase: Phase::Preparing,
            sequence: 0,
            width: 0,
            height: 0,
            feedback: Feedback::Unchanged,
            target: None,
            auto_scroll: Default::default(),
            trim_pending: false,
            axis: Axis::Vertical,
            axis_locked: false,
            auto_trim: false,
            shortcuts: true,
            entry_mode: EntryMode::Vertical,
            pending_capture: None,
            axis_pending: None,
            axis_request: 0,
        });
        return wrap(Command::Prepare {
            session,
            operation: s.operation,
            bounds,
        });
    }
    let (session, operation) = match &event {
        Event::Ready {
            session, operation, ..
        }
        | Event::MoveSource {
            session, operation, ..
        }
        | Event::Progress {
            session, operation, ..
        }
        | Event::SetAutoScroll {
            session, operation, ..
        }
        | Event::ChangeAxis {
            session, operation, ..
        }
        | Event::AxisChanged {
            session, operation, ..
        }
        | Event::Trim {
            session, operation, ..
        }
        | Event::TrimReady { session, operation }
        | Event::AutoScrollStarted {
            session, operation, ..
        }
        | Event::AutoScrollStopped {
            session, operation, ..
        }
        | Event::Pause {
            session, operation, ..
        }
        | Event::ToggleCapture { session, operation }
        | Event::ClearDecision {
            session, operation, ..
        }
        | Event::Cleared {
            session, operation, ..
        }
        | Event::Finish {
            session, operation, ..
        }
        | Event::FinishRecognition { session, operation }
        | Event::SetAutoTrim {
            session, operation, ..
        }
        | Event::OpenEditor {
            session, operation, ..
        }
        | Event::EditorUnavailable { session, operation }
        | Event::Finished {
            session, operation, ..
        }
        | Event::Cancel { session, operation } => (*session, *operation),
        Event::Start { .. } => unreachable!(),
    };
    if session != s.session || s.phase != ScreenshotPhase::Editing {
        return vec![];
    }
    let Some(l) = s.long.as_mut().filter(|l| l.operation == operation) else {
        return vec![];
    };
    if s.quick_directory_pending
        && matches!(
            event,
            Event::Finish { .. }
                | Event::FinishRecognition { .. }
                | Event::Trim { .. }
                | Event::ChangeAxis { .. }
                | Event::MoveSource { .. }
                | Event::SetAutoScroll { .. }
                | Event::ToggleCapture { .. }
                | Event::Cancel { .. }
        )
    {
        return vec![];
    }
    match event {
        Event::MoveSource {
            sequence,
            from,
            delta,
            ..
        } if l.phase == Phase::Stopped && sequence == l.sequence && from == l.capture_source() => {
            if let Some(bounds) = move_source(from, &s.layout, delta) {
                l.moved_source = (bounds != l.source).then_some(bounds);
            }
            vec![]
        }
        Event::ChangeAxis {
            sequence: 0, axis, ..
        } if l.pending_capture.is_some() => {
            l.axis = axis;
            vec![]
        }
        Event::ChangeAxis { sequence, axis, .. }
            if l.phase == Phase::Capturing
                && sequence != 0
                && sequence == l.sequence
                && !l.axis_locked
                && l.axis_pending.is_none()
                && !l.trim_pending
                && l.auto_scroll.mode == Mode::Manual
                && axis != l.axis =>
        {
            l.axis_request += 1;
            l.axis_pending = Some(l.axis_request);
            wrap(Command::ChangeAxis {
                session,
                operation,
                sequence,
                axis,
                request: l.axis_request,
            })
        }
        Event::AxisChanged {
            request,
            sequence,
            axis,
            preview,
            ..
        } if l.axis_pending == Some(request) => {
            l.axis_pending = None;
            let Some(preview) = preview.filter(|_| sequence > l.sequence && !l.axis_locked) else {
                return vec![];
            };
            l.axis = axis;
            l.sequence = sequence;
            l.width = (preview.extent.right - preview.extent.left) as usize;
            l.height = (preview.extent.bottom - preview.extent.top) as usize;
            l.feedback = Feedback::Unchanged;
            wrap(Command::Present {
                session,
                operation,
                sequence,
                first: false,
                axis,
                preview,
            })
        }
        Event::Trim {
            sequence,
            direction,
            ..
        } if l.phase == Phase::Capturing
            && l.axis_pending.is_none()
            && !l.trim_pending
            && (direction.is_none()
                || sequence == l.sequence
                || l.auto_scroll.mode != Mode::Manual) =>
        {
            let direction = if l.auto_scroll.mode == Mode::Manual {
                direction
            } else {
                None
            };
            l.auto_scroll.stop(None);
            l.trim_pending = true;
            wrap(Command::Trim {
                session,
                operation,
                sequence,
                direction,
            })
        }
        Event::TrimReady { .. } => {
            l.trim_pending = false;
            vec![]
        }
        Event::SetAutoScroll {
            generation, active, ..
        } if (matches!(l.phase, Phase::Capturing | Phase::Stopped)
            || (l.phase == Phase::AwaitingFrame && !active))
            && (l.sequence != 0 || l.pending_capture.is_some())
            && !l.trim_pending
            && l.axis_pending.is_none()
            && generation == l.auto_scroll.generation
            && active == (l.auto_scroll.mode == Mode::Manual) =>
        {
            if active {
                l.auto_scroll.generation += 1;
                l.auto_scroll.mode = Mode::Waiting;
                l.auto_scroll.reason = None;
            } else {
                l.auto_scroll.stop(None);
            }
            if l.phase == Phase::Stopped {
                if let Some(setup) = l.pending_capture.take() {
                    return wrap(l.start_worker(session, setup));
                }
                l.phase = Phase::AwaitingFrame;
                wrap(Command::Pause {
                    session,
                    operation,
                    paused: false,
                })
            } else {
                vec![]
            }
        }
        Event::AutoScrollStarted { generation, .. }
            if l.phase == Phase::Capturing
                && l.auto_scroll.generation == generation
                && l.auto_scroll.mode == Mode::Waiting =>
        {
            l.auto_scroll.mode = Mode::Running;
            vec![]
        }
        Event::AutoScrollStopped {
            generation, reason, ..
        } if l.auto_scroll.generation == generation && l.auto_scroll.mode != Mode::Manual => {
            l.auto_scroll.stop(Some(reason));
            vec![]
        }
        Event::Ready {
            excluded,
            control_window,
            preview_size,
            ..
        } if l.phase == Phase::Preparing => {
            let setup = CaptureSetup {
                excluded,
                control_window,
                preview_size,
            };
            if l.entry_mode.waits_for_start() {
                l.pending_capture = Some(setup);
                l.phase = Phase::Stopped;
                vec![]
            } else {
                wrap(l.start_worker(session, setup))
            }
        }
        Event::Progress {
            sequence,
            width,
            height,
            feedback,
            preview,
            ..
        } if sequence > l.sequence
            && matches!(
                l.phase,
                Phase::Preparing
                    | Phase::AwaitingFrame
                    | Phase::Capturing
                    | Phase::Paused
                    | Phase::Finishing
            ) =>
        {
            let first = l.width == 0;
            l.axis_locked |= !first && feedback == Feedback::Accepted;
            l.sequence = sequence;
            l.width = width;
            l.height = height;
            l.feedback = feedback;
            if matches!(l.phase, Phase::Preparing | Phase::AwaitingFrame) {
                l.phase = Phase::Capturing;
            }
            if matches!(feedback, Feedback::Limit | Feedback::CaptureLost)
                && l.phase != Phase::Finishing
            {
                l.auto_scroll.stop(None);
                l.phase = Phase::Paused;
            }
            wrap(Command::Present {
                session,
                operation,
                sequence,
                first,
                axis: l.axis,
                preview,
            })
        }
        Event::Pause { paused, .. }
            if matches!(l.phase, Phase::Capturing | Phase::Paused)
                && !l.trim_pending
                && l.axis_pending.is_none()
                && (paused || l.feedback != Feedback::Limit) =>
        {
            l.auto_scroll.stop(None);
            l.phase = if paused {
                Phase::Paused
            } else {
                Phase::Capturing
            };
            wrap(Command::Pause {
                session,
                operation,
                paused,
            })
        }
        Event::ToggleCapture { .. } if l.phase == Phase::Stopped => {
            if let Some(setup) = l.pending_capture.take() {
                return wrap(l.start_worker(session, setup));
            }
            l.phase = Phase::AwaitingFrame;
            wrap(Command::Pause {
                session,
                operation,
                paused: false,
            })
        }
        Event::ToggleCapture { .. }
            if matches!(l.phase, Phase::Capturing | Phase::Paused)
                && !l.trim_pending
                && l.axis_pending.is_none() =>
        {
            l.auto_scroll.stop(None);
            if skip_clear_confirmation {
                l.phase = Phase::Clearing;
                return wrap(Command::Clear { session, operation });
            }
            let was_paused = l.phase == Phase::Paused;
            l.phase = Phase::ConfirmingClear { was_paused };
            [
                Command::Pause {
                    session,
                    operation,
                    paused: true,
                },
                Command::ConfirmClear { session, operation },
            ]
            .into_iter()
            .map(ScreenshotCommand::Long)
            .collect()
        }
        Event::ClearDecision { confirmed, .. } => {
            let Phase::ConfirmingClear { was_paused } = l.phase else {
                return vec![];
            };
            if confirmed {
                l.phase = Phase::Clearing;
                wrap(Command::Clear { session, operation })
            } else if was_paused {
                l.phase = Phase::Paused;
                vec![]
            } else {
                l.phase = Phase::Capturing;
                wrap(Command::Pause {
                    session,
                    operation,
                    paused: false,
                })
            }
        }
        Event::Cleared { sequence, .. } if l.phase == Phase::Clearing && sequence >= l.sequence => {
            l.phase = Phase::Stopped;
            l.sequence = sequence;
            l.width = 0;
            l.height = 0;
            l.feedback = Feedback::Unchanged;
            l.axis_locked = false;
            vec![]
        }
        Event::FinishRecognition { .. } if l.phase == Phase::Frozen => s
            .recognize_long_capture(None, recognition_strategy())
            .into_iter()
            .collect(),
        Event::FinishRecognition { .. }
            if matches!(l.phase, Phase::Capturing | Phase::Paused)
                && l.width > 0
                && !l.trim_pending
                && l.axis_pending.is_none() =>
        {
            l.auto_scroll.stop(None);
            l.phase = Phase::FinishingRecognition;
            wrap(Command::Finish { session, operation })
        }
        Event::Finish { target, .. }
            if matches!(l.phase, Phase::Capturing | Phase::Paused)
                && !l.trim_pending
                && l.axis_pending.is_none() =>
        {
            l.auto_scroll.stop(None);
            l.target = target;
            l.phase = Phase::Finishing;
            wrap(Command::Finish { session, operation })
        }
        Event::Finished {
            result: Ok(image), ..
        } if l.phase == Phase::FinishingRecognition => {
            l.phase = Phase::Frozen;
            s.bounds = Some(image.bounds);
            s.recognize_long_capture(Some(image), recognition_strategy())
                .into_iter()
                .collect()
        }
        Event::Finished {
            result: Ok(image), ..
        } if l.phase == Phase::Finishing => {
            l.phase = Phase::Frozen;
            s.bounds = Some(image.bounds);
            wrap(Command::Edit {
                session,
                operation,
                image,
                target: l.target,
            })
        }
        Event::EditorUnavailable { .. } if l.phase == Phase::Editing => {
            l.phase = Phase::Frozen;
            s.error = Some("Long capture unavailable. Select a smaller scrolling area.".into());
            vec![]
        }
        Event::OpenEditor { image, .. } if l.phase == Phase::Frozen => {
            l.phase = Phase::Editing;
            wrap(Command::Edit {
                session,
                operation,
                image,
                target: None,
            })
        }
        Event::Finished {
            result: Err(error), ..
        } if !matches!(l.phase, Phase::Editing | Phase::Frozen) => {
            s.error = Some(error.to_string());
            s.long = None;
            wrap(Command::Restore { session, operation })
        }
        Event::Cancel { .. } if l.phase != Phase::Editing => {
            s.bounds = Some(l.source);
            s.long = None;
            wrap(Command::Restore { session, operation })
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reduce(s: &mut ScreenshotState, event: Event) -> Vec<ScreenshotCommand> {
        super::reduce(s, event, false, || {
            crate::domain::ocr::OcrRecognitionStrategy::Automatic
        })
    }
    fn screenshot() -> ScreenshotState {
        let bounds = Rect {
            left: -600,
            top: 20,
            right: -200,
            bottom: 420,
        };
        ScreenshotState {
            session: 9,
            phase: ScreenshotPhase::Editing,
            bounds: Some(bounds),
            layout: vec![Rect {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            }],
            ..Default::default()
        }
    }
    fn start(s: &mut ScreenshotState) -> u64 {
        let b = s.bounds.unwrap();
        assert_eq!(
            reduce(
                s,
                Event::Start {
                    session: 9,
                    bounds: b
                }
            )
            .len(),
            1
        );
        s.long.as_ref().unwrap().operation
    }
    fn thumbnail() -> Arc<CapturedRegion> {
        Arc::new(CapturedRegion {
            bounds: Rect {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            },
            pixels: vec![255; 4],
        })
    }
    fn preview() -> Preview {
        let image = thumbnail();
        Preview {
            extent: image.bounds,
            visible: image.bounds,
            current: image.bounds,
            body: Some(image.bounds),
            image,
        }
    }
    #[test]
    fn stopped_source_moves_keep_size_original_selection_and_request_identity() {
        let mut state = screenshot();
        let original = state.bounds.unwrap();
        let screen = state.layout[0];
        let operation = start(&mut state);
        state.long.as_mut().unwrap().entry_mode = EntryMode::Manual;
        reduce(
            &mut state,
            Event::Ready {
                session: 9,
                operation,
                excluded: vec![],
                control_window: None,
                preview_size: (100, 200, 300),
            },
        );
        let request = |sequence, from, delta| Event::MoveSource {
            session: 9,
            operation,
            sequence,
            from,
            delta,
        };
        let delta = Point {
            x: i32::MAX,
            y: i32::MIN,
        };
        let moved = move_source(original, &[screen], delta).unwrap();
        assert_eq!((moved.right, moved.top), (screen.right, screen.top));
        assert!(reduce(&mut state, request(1, original, delta)).is_empty());
        assert_eq!(state.long.as_ref().unwrap().capture_source(), original);
        assert!(reduce(&mut state, request(0, original, delta)).is_empty());
        assert_eq!(state.long.as_ref().unwrap().capture_source(), moved);
        reduce(&mut state, request(0, original, Point { x: -10, y: 10 }));
        assert_eq!(state.long.as_ref().unwrap().capture_source(), moved);
        assert!(matches!(
            reduce(&mut state, Event::ToggleCapture { session: 9, operation }).as_slice(),
            [ScreenshotCommand::Long(Command::Capture { bounds, .. })] if *bounds == moved
        ));
        reduce(&mut state, request(0, moved, Point { x: -20, y: 30 }));
        assert_eq!(state.long.as_ref().unwrap().capture_source(), moved);
        reduce(
            &mut state,
            Event::Cancel {
                session: 9,
                operation,
            },
        );
        assert_eq!(state.bounds, Some(original));
    }

    #[test]
    fn stopped_source_can_cross_a_monitor_seam_without_accepting_gaps() {
        let mut state = screenshot();
        state.layout = vec![
            Rect {
                left: -100,
                top: 0,
                right: 0,
                bottom: 100,
            },
            Rect {
                left: 0,
                top: 0,
                right: 100,
                bottom: 100,
            },
        ];
        let original = Rect {
            left: -60,
            top: 20,
            right: -20,
            bottom: 60,
        };
        let seam = move_source(original, &state.layout, Point { x: 40, y: 0 }).unwrap();
        assert_eq!(
            seam,
            Rect {
                left: -20,
                right: 20,
                ..original
            }
        );
        let destination = move_source(original, &state.layout, Point { x: 80, y: 0 }).unwrap();
        assert_eq!(
            destination,
            Rect {
                left: 20,
                right: 60,
                ..original
            }
        );
        let mut gapped = state.layout.clone();
        gapped[1].left += 1;
        assert!(move_source(original, &gapped, Point { x: 40, y: 0 }).is_none());

        state.bounds = Some(seam);
        assert!(matches!(
            reduce(&mut state, Event::Start { session: 9, bounds: seam }).as_slice(),
            [ScreenshotCommand::Long(Command::Prepare { bounds, .. })] if *bounds == seam
        ));
    }

    #[test]
    fn entry_modes_choose_axis_and_wait_for_explicit_start() {
        for mode in [
            EntryMode::Manual,
            EntryMode::StartStopButton,
            EntryMode::Vertical,
            EntryMode::Horizontal,
        ] {
            let mut state = screenshot();
            let operation = start(&mut state);
            let long = state.long.as_mut().unwrap();
            long.entry_mode = mode;
            long.axis = mode.initial_axis();
            let ready = Event::Ready {
                session: 9,
                operation,
                excluded: Vec::new(),
                control_window: None,
                preview_size: (100, 200, 300),
            };
            let mut commands = reduce(&mut state, ready.clone());
            if mode.waits_for_start() {
                assert!(commands.is_empty());
                assert_eq!(state.long.as_ref().unwrap().phase, Phase::Stopped);
                assert!(reduce(&mut state, ready.clone()).is_empty());
                assert!(
                    reduce(
                        &mut state,
                        Event::Progress {
                            session: 9,
                            operation,
                            sequence: 1,
                            width: 1,
                            height: 1,
                            feedback: Feedback::Accepted,
                            preview: preview(),
                        }
                    )
                    .is_empty()
                );
                let start = if mode == EntryMode::Manual {
                    Event::ToggleCapture {
                        session: 9,
                        operation,
                    }
                } else {
                    Event::SetAutoScroll {
                        session: 9,
                        operation,
                        generation: 0,
                        active: true,
                    }
                };
                commands = reduce(&mut state, start);
                assert_eq!(
                    state.long.as_ref().unwrap().auto_scroll.mode,
                    if mode == EntryMode::Manual {
                        Mode::Manual
                    } else {
                        Mode::Waiting
                    }
                );
            }
            assert!(matches!(
                commands.as_slice(),
                [ScreenshotCommand::Long(Command::Capture { axis, preview_size: (100, 200, 300), .. })]
                    if *axis == mode.initial_axis()
            ));
            let long = state.long.as_ref().unwrap();
            assert_eq!(long.phase, Phase::AwaitingFrame);
            assert!(long.pending_capture.is_none());
            assert!(reduce(&mut state, ready).is_empty());
        }
    }

    #[test]
    fn recognize_freezes_the_complete_image_and_rejects_stale_results() {
        use crate::domain::{ocr, screenshot::ScreenshotEvent};
        use crate::{AppEvent, AppState};

        let mut state = AppState::default();
        state.screenshot = screenshot();
        let operation = start(&mut state.screenshot);
        let request = Event::FinishRecognition {
            session: 9,
            operation,
        };
        assert!(reduce(&mut state.screenshot, request.clone()).is_empty());
        {
            let long = state.screenshot.long.as_mut().unwrap();
            long.phase = Phase::Capturing;
            long.width = 32;
            long.auto_scroll.mode = Mode::Running;
        }
        assert_eq!(
            reduce(&mut state.screenshot, request.clone()),
            [ScreenshotCommand::Long(Command::Finish {
                session: 9,
                operation
            })]
        );
        assert_eq!(
            state.screenshot.long.as_ref().unwrap().auto_scroll.mode,
            Mode::Manual
        );
        assert!(reduce(&mut state.screenshot, request).is_empty());
        let image = thumbnail();
        let finished = |operation| {
            AppEvent::Screenshot(ScreenshotEvent::Long(Event::Finished {
                session: 9,
                operation,
                result: Ok(image.clone()),
            }))
        };
        assert!(state.reduce(finished(operation + 1)).is_empty());
        let commands = state.reduce(finished(operation));
        let [
            crate::AppCommand::Screenshot(ScreenshotCommand::Recognize {
                session: 9,
                image: Some(input),
                output: ocr::Output::Copy,
                mask: None,
                ..
            }),
        ] = commands.as_slice()
        else {
            panic!("expected recognition of the frozen stitched image");
        };
        assert!(Arc::ptr_eq(input, &image));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Recognizing);
        assert!(state.reduce(finished(operation)).is_empty());
        let result = |operation| {
            AppEvent::Screenshot(ScreenshotEvent::Recognized {
                session: 9,
                operation,
                outcome: ocr::OcrOutcome::Empty,
            })
        };
        assert!(state.reduce(result(operation)).is_empty());
        let commands = state.reduce(result(state.screenshot.operation));
        assert_eq!(
            commands,
            [crate::AppCommand::Screenshot(ScreenshotCommand::Restore {
                session: 9
            })]
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert!(state.screenshot.long.is_none());
    }

    #[test]
    fn cancelling_a_long_recognition_before_freeze_discards_the_image() {
        let mut state = screenshot();
        let operation = start(&mut state);
        let long = state.long.as_mut().unwrap();
        long.phase = Phase::Capturing;
        long.width = 32;
        reduce(
            &mut state,
            Event::FinishRecognition {
                session: 9,
                operation,
            },
        );
        reduce(
            &mut state,
            Event::Cancel {
                session: 9,
                operation,
            },
        );
        assert!(
            reduce(
                &mut state,
                Event::Finished {
                    session: 9,
                    operation,
                    result: Ok(thumbnail())
                }
            )
            .is_empty()
        );
        assert!(state.long.is_none());
    }

    #[test]
    fn axis_request_is_versioned_and_first_append_wins() {
        let mut s = screenshot();
        let operation = start(&mut s);
        let request = |sequence| Event::ChangeAxis {
            session: 9,
            operation,
            sequence,
            axis: Axis::Horizontal,
        };
        let progress = |sequence| Event::Progress {
            session: 9,
            operation,
            sequence,
            width: 400,
            height: 400,
            feedback: Feedback::Accepted,
            preview: preview(),
        };
        assert!(reduce(&mut s, request(0)).is_empty());
        reduce(&mut s, progress(1));
        assert!(matches!(
            &reduce(&mut s, request(1))[..],
            [ScreenshotCommand::Long(Command::ChangeAxis {
                request: 1,
                ..
            })]
        ));
        let changed = |request, sequence, preview| Event::AxisChanged {
            session: 9,
            operation,
            request,
            sequence,
            axis: Axis::Horizontal,
            preview,
        };
        assert!(reduce(&mut s, changed(99, 2, Some(preview()))).is_empty());
        assert_eq!(s.long.as_ref().unwrap().axis_pending, Some(1));
        assert!(
            reduce(
                &mut s,
                Event::SetAutoScroll {
                    session: 9,
                    operation,
                    generation: 0,
                    active: true,
                }
            )
            .is_empty()
        );
        reduce(&mut s, progress(2));
        assert!(reduce(&mut s, changed(1, 3, Some(preview()))).is_empty());
        assert!(reduce(&mut s, request(2)).is_empty());
        let state = s.long.as_ref().unwrap();
        assert!(state.axis_locked);
        assert_eq!(state.axis, Axis::Vertical);
        assert_eq!(state.axis_pending, None);
    }

    #[test]
    fn automatic_scroll_is_owned_by_one_capture_and_one_start() {
        let mut state = screenshot();
        let operation = start(&mut state);
        let set_auto = |generation, active| Event::SetAutoScroll {
            session: 9,
            operation,
            generation,
            active,
        };
        reduce(&mut state, set_auto(0, true));
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Manual);
        let long = state.long.as_mut().unwrap();
        long.phase = Phase::Capturing;
        long.sequence = 1;
        reduce(&mut state, set_auto(0, true));
        let first = state.long.as_ref().unwrap().auto_scroll.generation;
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Waiting);
        // Native target loss can stop the run before the UI click is delivered.
        reduce(
            &mut state,
            Event::AutoScrollStopped {
                session: 9,
                operation,
                generation: first,
                reason: Stop::TargetChanged,
            },
        );
        reduce(&mut state, set_auto(first, false));
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Manual);
        reduce(&mut state, set_auto(first, true));
        let next = state.long.as_ref().unwrap().auto_scroll.generation;
        assert_ne!(first, next);
        reduce(&mut state, set_auto(first, false));
        let started = |generation| Event::AutoScrollStarted {
            session: 9,
            operation,
            generation,
        };
        reduce(&mut state, started(first));
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Waiting);
        reduce(&mut state, started(next));
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Running);
        reduce(
            &mut state,
            Event::Pause {
                session: 9,
                operation,
                paused: true,
            },
        );
        reduce(
            &mut state,
            Event::Pause {
                session: 9,
                operation,
                paused: false,
            },
        );
        reduce(&mut state, started(next));
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Manual);
        reduce(
            &mut state,
            Event::Cancel {
                session: 9,
                operation,
            },
        );
        reduce(&mut state, started(next));
        assert!(state.long.is_none());
    }

    #[test]
    fn horizontal_scroll_waits_for_confirmed_axis_and_blocks_axis_changes_until_stopped() {
        let mut state = screenshot();
        let operation = start(&mut state);
        let long = state.long.as_mut().unwrap();
        long.phase = Phase::Capturing;
        long.sequence = 1;

        let change_axis = |sequence, axis| Event::ChangeAxis {
            session: 9,
            operation,
            sequence,
            axis,
        };
        let set_auto = |generation, active| Event::SetAutoScroll {
            session: 9,
            operation,
            generation,
            active,
        };
        reduce(&mut state, change_axis(1, Axis::Horizontal));
        reduce(&mut state, set_auto(0, true));
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Manual);
        reduce(
            &mut state,
            Event::AxisChanged {
                session: 9,
                operation,
                request: 1,
                sequence: 2,
                axis: Axis::Horizontal,
                preview: Some(preview()),
            },
        );
        reduce(&mut state, set_auto(0, true));
        let long = state.long.as_ref().unwrap();
        assert_eq!(long.axis, Axis::Horizontal);
        assert_eq!(long.auto_scroll.mode, Mode::Waiting);
        let generation = long.auto_scroll.generation;
        let started = Event::AutoScrollStarted {
            session: 9,
            operation,
            generation,
        };
        reduce(&mut state, started.clone());
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Running);
        assert!(reduce(&mut state, change_axis(2, Axis::Vertical)).is_empty());
        reduce(&mut state, set_auto(generation, false));
        assert!(!reduce(&mut state, change_axis(2, Axis::Vertical)).is_empty());
        reduce(&mut state, started);
        assert_eq!(state.long.as_ref().unwrap().auto_scroll.mode, Mode::Manual);
    }

    #[test]
    fn limit_stops_automatic_scrolling_and_pauses_capture() {
        let mut state = screenshot();
        let operation = start(&mut state);
        let long = state.long.as_mut().unwrap();
        long.phase = Phase::Capturing;
        long.auto_scroll.mode = Mode::Running;
        reduce(
            &mut state,
            Event::Progress {
                session: 9,
                operation,
                sequence: 1,
                width: 400,
                height: 600,
                feedback: Feedback::Limit,
                preview: preview(),
            },
        );
        let long = state.long.as_ref().unwrap();
        assert_eq!(long.phase, Phase::Paused);
        assert_eq!(long.auto_scroll.mode, Mode::Manual);
        assert_eq!(long.feedback, Feedback::Limit);
    }

    #[test]
    fn frozen_output_cancel_failure_retry_and_editor_failure_keep_the_owned_result() {
        use crate::domain::{
            annotation::Session,
            annotation_export::{ExportRequest, ExportSnapshot},
        };
        use crate::ports::annotation_save::SaveOutcome;
        use crate::{AppEvent, AppState};
        for target in [
            ScreenshotOutput::Copy,
            ScreenshotOutput::Save,
            ScreenshotOutput::Pin,
        ] {
            let mut screenshot = screenshot();
            let original = screenshot.bounds;
            let op = start(&mut screenshot);
            screenshot.long.as_mut().unwrap().phase = Phase::Capturing;
            reduce(
                &mut screenshot,
                Event::Finish {
                    session: 9,
                    operation: op,
                    target: Some(target),
                },
            );
            let result = thumbnail();
            let commands = reduce(
                &mut screenshot,
                Event::Finished {
                    session: 9,
                    operation: op,
                    result: Ok(result.clone()),
                },
            );
            assert!(
                matches!(&commands[0],ScreenshotCommand::Long(Command::Edit{target:Some(k),..}) if *k==target)
            );
            let mut state = AppState::default();
            state.screenshot = screenshot;
            for outcome in [
                Err(crate::Error::new("fixture output failure")),
                Ok(SaveOutcome::Cancelled),
            ] {
                let operation = state.screenshot.operation + 1;
                let request = ExportRequest {
                    session: 9,
                    request: operation,
                    snapshot: Arc::new(ExportSnapshot {
                        cursor: None,
                        session: Arc::new(Session::new()),
                        monitor: result.bounds,
                        scale: 1.,
                        monitors: vec![(result.bounds, 1.)],
                        excluded: vec![],
                        owner: None,
                        name: String::new(),
                        title: String::new(),
                    }),
                };
                assert!(
                    !state
                        .reduce(AppEvent::Screenshot(
                            crate::domain::screenshot::ScreenshotEvent::Output {
                                session: 9,
                                operation,
                                kind: target,
                                request
                            }
                        ))
                        .is_empty()
                );
                state.reduce(AppEvent::Screenshot(
                    crate::domain::screenshot::ScreenshotEvent::Completed {
                        session: 9,
                        operation,
                        result: outcome,
                    },
                ));
                assert_eq!(state.screenshot.phase, ScreenshotPhase::Editing);
                assert_eq!(state.screenshot.long.as_ref().unwrap().phase, Phase::Frozen);
                assert_eq!(state.screenshot.bounds, Some(result.bounds));
            }
            reduce(
                &mut state.screenshot,
                Event::OpenEditor {
                    session: 9,
                    operation: op,
                    image: result,
                },
            );
            reduce(
                &mut state.screenshot,
                Event::EditorUnavailable {
                    session: 9,
                    operation: op,
                },
            );
            assert_eq!(state.screenshot.long.as_ref().unwrap().phase, Phase::Frozen);
            reduce(
                &mut state.screenshot,
                Event::Cancel {
                    session: 9,
                    operation: op,
                },
            );
            assert_eq!(state.screenshot.bounds, original);
            assert!(state.screenshot.long.is_none());
        }
    }
    #[test]
    fn identity_start_guards_and_cancelled_late_frames() {
        let mut s = screenshot();
        let b = s.bounds.unwrap();
        assert!(
            reduce(
                &mut s,
                Event::Start {
                    session: 8,
                    bounds: b
                }
            )
            .is_empty()
        );
        let op = start(&mut s);
        assert!(
            reduce(
                &mut s,
                Event::Start {
                    session: 9,
                    bounds: b
                }
            )
            .is_empty()
        );
        assert!(!s.editable());
        assert_eq!(
            reduce(
                &mut s,
                Event::Cancel {
                    session: 9,
                    operation: op
                }
            )
            .len(),
            1
        );
        assert!(s.editable());
        assert_eq!(s.bounds, Some(b));
        assert!(
            reduce(
                &mut s,
                Event::Progress {
                    session: 9,
                    operation: op,
                    sequence: 1,
                    width: 400,
                    height: 400,
                    feedback: Feedback::Accepted,
                    preview: preview()
                }
            )
            .is_empty()
        );
    }
    #[test]
    fn progress_pause_finish_and_stale_sequences() {
        let mut s = screenshot();
        let op = start(&mut s);
        assert_eq!(
            reduce(
                &mut s,
                Event::Ready {
                    session: 9,
                    operation: op,
                    excluded: vec![],
                    control_window: None,
                    preview_size: (200, 800, 1200),
                }
            )
            .len(),
            1
        );
        let progress = |seq| Event::Progress {
            session: 9,
            operation: op,
            sequence: seq,
            width: 400,
            height: 600,
            feedback: Feedback::Accepted,
            preview: preview(),
        };
        assert_eq!(reduce(&mut s, progress(2)).len(), 1);
        assert!(reduce(&mut s, progress(1)).is_empty());
        reduce(
            &mut s,
            Event::Pause {
                session: 9,
                operation: op,
                paused: true,
            },
        );
        assert_eq!(s.long.as_ref().unwrap().phase, Phase::Paused);
        reduce(
            &mut s,
            Event::Finish {
                target: None,
                session: 9,
                operation: op,
            },
        );
        assert_eq!(s.long.as_ref().unwrap().phase, Phase::Finishing);
        assert!(
            reduce(
                &mut s,
                Event::Finish {
                    target: None,
                    session: 9,
                    operation: op
                }
            )
            .is_empty()
        );
        let commands = reduce(
            &mut s,
            Event::Finished {
                session: 9,
                operation: op,
                result: Ok(thumbnail()),
            },
        );
        assert_eq!(commands.len(), 1);
        assert!(!s.editable());
        assert_eq!(s.bounds, Some(thumbnail().bounds));
        reduce(
            &mut s,
            Event::OpenEditor {
                session: 9,
                operation: op,
                image: thumbnail(),
            },
        );
        assert!(s.editable());
    }

    #[test]
    fn clearing_long_capture_requires_confirmation_and_a_fresh_frame() {
        let mut s = screenshot();
        let operation = start(&mut s);
        let long = s.long.as_mut().unwrap();
        long.phase = Phase::Capturing;
        long.width = 400;
        long.height = 600;
        long.axis = Axis::Horizontal;
        long.axis_locked = true;
        long.sequence = 3;
        let toggle = || Event::ToggleCapture {
            session: 9,
            operation,
        };
        let decision = |confirmed| Event::ClearDecision {
            session: 9,
            operation,
            confirmed,
            do_not_ask: false,
        };
        let cleared = |sequence| Event::Cleared {
            session: 9,
            operation,
            sequence,
        };
        let progress = |sequence| Event::Progress {
            session: 9,
            operation,
            sequence,
            width: 400,
            height: 400,
            feedback: Feedback::Accepted,
            preview: preview(),
        };

        assert!(matches!(
            &reduce(&mut s, toggle())[..],
            [
                ScreenshotCommand::Long(Command::Pause { paused: true, .. }),
                ScreenshotCommand::Long(Command::ConfirmClear { .. })
            ]
        ));
        assert!(reduce(&mut s, toggle()).is_empty());
        assert!(matches!(
            &reduce(&mut s, decision(false))[..],
            [ScreenshotCommand::Long(Command::Pause {
                paused: false,
                ..
            })]
        ));
        assert_eq!(s.long.as_ref().unwrap().height, 600);
        assert_eq!(s.long.as_ref().unwrap().phase, Phase::Capturing);

        reduce(
            &mut s,
            Event::Pause {
                session: 9,
                operation,
                paused: true,
            },
        );
        reduce(&mut s, toggle());
        assert!(reduce(&mut s, decision(false)).is_empty());
        assert_eq!(s.long.as_ref().unwrap().phase, Phase::Paused);
        reduce(&mut s, toggle());
        assert!(matches!(
            &reduce(&mut s, decision(true))[..],
            [ScreenshotCommand::Long(Command::Clear { .. })]
        ));
        assert!(reduce(&mut s, progress(4)).is_empty());
        assert!(reduce(&mut s, cleared(2)).is_empty());
        reduce(&mut s, cleared(4));
        let long = s.long.as_ref().unwrap();
        assert_eq!(long.phase, Phase::Stopped);
        assert_eq!((long.width, long.height, long.axis_locked), (0, 0, false));
        assert_eq!(long.axis, Axis::Horizontal);
        assert!(reduce(&mut s, progress(5)).is_empty());

        assert!(matches!(
            &reduce(&mut s, toggle())[..],
            [ScreenshotCommand::Long(Command::Pause {
                paused: false,
                ..
            })]
        ));
        assert_eq!(s.long.as_ref().unwrap().phase, Phase::AwaitingFrame);
        assert!(reduce(&mut s, progress(4)).is_empty());
        assert!(!reduce(&mut s, progress(5)).is_empty());
        assert_eq!(s.long.as_ref().unwrap().phase, Phase::Capturing);
    }

    #[test]
    fn automatic_scroll_can_restart_a_cleared_capture() {
        let mut s = screenshot();
        let operation = start(&mut s);
        let long = s.long.as_mut().unwrap();
        long.phase = Phase::Stopped;
        long.sequence = 9;
        let request = |generation, active| Event::SetAutoScroll {
            session: 9,
            operation,
            generation,
            active,
        };
        assert!(matches!(
            &reduce(&mut s, request(0, true))[..],
            [ScreenshotCommand::Long(Command::Pause {
                paused: false,
                ..
            })]
        ));
        let long = s.long.as_ref().unwrap();
        assert_eq!(long.phase, Phase::AwaitingFrame);
        assert_eq!(long.auto_scroll.mode, Mode::Waiting);
        assert_eq!(long.auto_scroll.generation, 1);
        assert!(
            reduce(
                &mut s,
                Event::AutoScrollStarted {
                    session: 9,
                    operation,
                    generation: 1,
                }
            )
            .is_empty()
        );
        assert_eq!(s.long.as_ref().unwrap().auto_scroll.mode, Mode::Waiting);
        reduce(&mut s, request(1, false));
        let long = s.long.as_ref().unwrap();
        assert_eq!(long.phase, Phase::AwaitingFrame);
        assert_eq!(long.auto_scroll.mode, Mode::Manual);
        assert!(reduce(&mut s, request(1, true)).is_empty());
    }

    #[test]
    fn trim_stops_automatic_input_and_serializes_against_finish() {
        let mut s = screenshot();
        let operation = start(&mut s);
        let long = s.long.as_mut().unwrap();
        long.phase = Phase::Capturing;
        long.sequence = 3;
        long.auto_scroll.mode = Mode::Running;
        let trim = |sequence| Event::Trim {
            session: 9,
            operation,
            sequence,
            direction: Some(Trim::Below),
        };
        assert!(matches!(
            reduce(&mut s, trim(2)).as_slice(),
            [ScreenshotCommand::Long(Command::Trim {
                direction: None,
                ..
            })]
        ));
        assert_eq!(s.long.as_ref().unwrap().auto_scroll.mode, Mode::Manual);
        assert!(reduce(&mut s, trim(3)).is_empty());
        assert!(
            reduce(
                &mut s,
                Event::Finish {
                    session: 9,
                    operation,
                    target: None
                }
            )
            .is_empty()
        );
        reduce(
            &mut s,
            Event::TrimReady {
                session: 9,
                operation: operation + 1,
            },
        );
        assert!(s.long.as_ref().unwrap().trim_pending);
        reduce(
            &mut s,
            Event::TrimReady {
                session: 9,
                operation,
            },
        );
        assert!(reduce(&mut s, trim(2)).is_empty());
        assert!(matches!(
            reduce(&mut s, trim(3)).as_slice(),
            [ScreenshotCommand::Long(Command::Trim {
                direction: Some(Trim::Below),
                ..
            })]
        ));
    }
    #[test]
    fn single_screen_and_failure_preserve_original_region() {
        let mut s = screenshot();
        s.bounds.as_mut().unwrap().right = 10;
        let b = s.bounds.unwrap();
        assert!(
            reduce(
                &mut s,
                Event::Start {
                    session: 9,
                    bounds: b
                }
            )
            .is_empty()
        );
        s = screenshot();
        let before = s.bounds;
        let op = start(&mut s);
        assert!(
            reduce(
                &mut s,
                Event::Finished {
                    session: 9,
                    operation: op + 1,
                    result: Err(crate::Error::new("stale"))
                }
            )
            .is_empty()
        );
        assert_eq!(
            reduce(
                &mut s,
                Event::Finished {
                    session: 9,
                    operation: op,
                    result: Err(crate::Error::new("capture"))
                }
            )
            .len(),
            1
        );
        assert_eq!(s.bounds, before);
        assert!(s.long.is_none());
    }
    #[test]
    fn successful_long_output_preserves_previous_desktop_history_and_retires_state() {
        use crate::domain::screenshot::{LastRegion, ScreenshotEvent};
        use crate::{AppEvent, AppState};
        let mut s = screenshot();
        let original = s.bounds.unwrap();
        let layout = s.layout.clone();
        let last = LastRegion {
            bounds: original,
            layout: layout.clone(),
        };
        s.last_region = Some(last.clone());
        let operation = start(&mut s);
        s.phase = ScreenshotPhase::Output;
        s.operation = operation + 1;
        s.long.as_mut().unwrap().phase = Phase::Editing;
        s.bounds = Some(Rect {
            left: 0,
            top: 0,
            right: 400,
            bottom: 2000,
        });
        let mut state = AppState::default();
        state.screenshot = s;
        let commands = state.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
            session: 9,
            operation: operation + 1,
            result: Ok(crate::ports::annotation_save::SaveOutcome::Saved),
        }));
        assert_eq!(commands.len(), 1);
        assert_eq!(state.screenshot.last_region, Some(last));
        assert!(state.screenshot.long.is_none());
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
    }
}

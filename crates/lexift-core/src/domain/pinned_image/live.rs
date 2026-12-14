//! Ownership of the single live window stream and its ordinary pin handoff.
use super::{Command as PinCommand, State as Pin};
use crate::{
    AppCommand, AppState,
    domain::{
        geometry::{Point, Rect},
        screenshot::{ScreenshotCommand, ScreenshotPhase},
    },
    ports::screen_capture::{CapturedRegion, WindowPinPause},
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub source: (u64, u64),
    pub id: Option<u64>,
    pub retired: bool,
    pub finished: bool,
    pub pause: Option<WindowPinPause>,
    return_to: ScreenshotPhase,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Start {
        session: u64,
    },
    StartAt {
        session: u64,
        point: Point,
    },
    StartMask {
        session: u64,
        version: u64,
    },
    Pause {
        source: (u64, u64),
        reason: Option<WindowPinPause>,
    },
    Opened {
        source: (u64, u64),
        id: u64,
    },
    Failed {
        source: (u64, u64),
        reason: Failure,
    },
    Retired {
        source: (u64, u64),
    },
    Freeze {
        id: u64,
        image: Arc<CapturedRegion>,
    },
    Installed {
        id: u64,
        bounds: Rect,
    },
    Closed {
        id: u64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Failure {
    Selection,
    Changed,
    BufferLimit,
    #[default]
    Unavailable,
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Selection => "Select an area entirely inside one window’s content",
            Self::Changed => "The source window changed. Take another screenshot",
            Self::BufferLimit => "The window is too large to capture live",
            Self::Unavailable => "Window capture is unavailable",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Start { source: (u64, u64), target: Target },
    Stop { source: (u64, u64) },
    Install { id: u64, image: Arc<CapturedRegion> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Selection(Rect),
    At(Point),
}

fn can_start(state: &AppState) -> bool {
    let screenshot = &state.screenshot;
    state.live_pin.is_none()
        && state.pin_visibility.pending.is_none()
        && screenshot.history_position.is_none()
        && screenshot.history_request.is_none()
        && screenshot.history_presenting.is_none()
        && screenshot.long.is_none()
        && screenshot.recording.is_none()
        && screenshot.refresh.is_none()
}

pub fn available(state: &AppState) -> bool {
    let screenshot = &state.screenshot;
    can_start(state)
        && screenshot.bounds.is_some()
        && (screenshot.editable()
            || (screenshot.phase == ScreenshotPhase::Editing
                && !screenshot.quick_directory_pending
                && screenshot.mask_revision.is_none()
                && screenshot
                    .masked_edit
                    .as_ref()
                    .is_some_and(|edit| !edit.preparing && !edit.freehand_presentation.hidden())))
}

pub fn available_mask(state: &AppState) -> bool {
    can_start(state)
        && state.screenshot.can_switch_mode()
        && state.screenshot.has_selection_to_discard()
        && !state.screenshot.quick_directory_pending
}

pub fn available_at(state: &AppState) -> bool {
    let screenshot = &state.screenshot;
    can_start(state)
        && screenshot.can_switch_mode()
        && matches!(
            screenshot.selection_mode(),
            crate::domain::screenshot::SelectionMode::Rectangle
                | crate::domain::screenshot::SelectionMode::Windows
        )
        && !screenshot.has_selection_to_discard()
        && screenshot.bounds.is_none()
        && !screenshot.quick_directory_pending
}

pub(super) fn reduce(state: &mut AppState, event: Event) -> Vec<AppCommand> {
    let wrap = |command| AppCommand::PinnedImage(PinCommand::Live(command));
    if matches!(
        event,
        Event::Start { .. } | Event::StartAt { .. } | Event::StartMask { .. }
    ) {
        let (session, target) = match event {
            Event::Start { session } if available(state) => {
                (session, Target::Selection(state.screenshot.bounds.unwrap()))
            }
            Event::StartAt { session, point }
                if available_at(state)
                    && state
                        .screenshot
                        .layout
                        .iter()
                        .any(|bounds| bounds.contains(point)) =>
            {
                (session, Target::At(point))
            }
            Event::StartMask { session, version }
                if available_mask(state) && version == state.screenshot.mode_version =>
            {
                let Some(bounds) = state
                    .screenshot
                    .confirmed_mask()
                    .and_then(|mask| mask.bounds())
                else {
                    return vec![];
                };
                (session, Target::Selection(bounds))
            }
            _ => return vec![],
        };
        if state.screenshot.session != session {
            return vec![];
        }
        state.screenshot.operation = state
            .screenshot
            .operation
            .checked_add(1)
            .expect("screenshot operation exhausted");
        state.screenshot.error = None;
        state.screenshot.element_pending = None;
        let source = (session, state.screenshot.operation);
        let return_to = state.screenshot.phase;
        state.screenshot.phase = ScreenshotPhase::Output;
        state.live_pin = Some(State {
            source,
            id: None,
            retired: false,
            finished: false,
            pause: None,
            return_to,
        });
        return vec![wrap(Command::Start { source, target })];
    }

    let Some(live) = state.live_pin.as_mut() else {
        return match event {
            Event::Opened { id, .. } if !state.pinned_images.contains_key(&id) => {
                vec![AppCommand::PinnedImage(PinCommand::Drop { id })]
            }
            _ => vec![],
        };
    };
    let mut commands = vec![];
    match event {
        Event::Opened { source, id }
            if live.source == source
                && live.id.is_none()
                && !live.finished
                && id > state.last_pin_id
                && state.screenshot.session == source.0
                && state.screenshot.operation == source.1
                && state.screenshot.phase == ScreenshotPhase::Output =>
        {
            live.id = Some(id);
            state.last_pin_id = id;
            state.pinned_images.insert(
                id,
                Pin {
                    live: true,
                    ..Default::default()
                },
            );
            state.screenshot.phase = ScreenshotPhase::Idle;
            commands.push(AppCommand::Screenshot(ScreenshotCommand::Restore {
                session: source.0,
            }));
        }
        Event::Opened { id, .. } if !state.pinned_images.contains_key(&id) => {
            commands.push(AppCommand::PinnedImage(PinCommand::Drop { id }))
        }
        Event::Failed { source, reason }
            if live.source == source && live.id.is_none() && !live.finished =>
        {
            live.finished = true;
            if state.screenshot.session == source.0
                && state.screenshot.operation == source.1
                && state.screenshot.phase == ScreenshotPhase::Output
            {
                state.screenshot.phase = live.return_to;
                state.screenshot.error = Some(reason.message().into());
            }
            commands.push(wrap(Command::Stop { source }));
        }
        Event::Retired { source } if live.source == source => live.retired = true,
        Event::Pause { source, reason }
            if live.source == source && !live.finished && !live.retired =>
        {
            live.pause = reason;
        }
        Event::Freeze { id, image } if live.id == Some(id) && !live.finished => {
            live.finished = true;
            commands.extend([
                wrap(Command::Stop {
                    source: live.source,
                }),
                wrap(Command::Install { id, image }),
            ]);
        }
        Event::Installed { id, bounds } if live.id == Some(id) && live.finished => {
            if let Some(pin) = state.pinned_images.get_mut(&id) {
                pin.source = Some(bounds);
                pin.live = false;
            }
            live.id = None;
        }
        Event::Closed { id } if live.id == Some(id) => {
            live.id = None;
            live.finished = true;
            commands.push(wrap(Command::Stop {
                source: live.source,
            }));
        }
        _ => {}
    }
    if live.retired && live.finished && live.id.is_none() {
        state.live_pin = None;
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::screenshot::{LastRegion, ScreenshotState};

    fn editing() -> AppState {
        let bounds = Rect {
            left: 0,
            top: 0,
            right: 2,
            bottom: 1,
        };
        let mut state = AppState::default();
        state.screenshot = ScreenshotState {
            session: 10,
            phase: ScreenshotPhase::Editing,
            bounds: Some(bounds),
            last_region: Some(LastRegion {
                bounds,
                layout: vec![bounds],
            }),
            ..Default::default()
        };
        state
    }

    #[test]
    fn first_presentation_and_freeze_do_not_record_a_screenshot() {
        let mut state = editing();
        let last = state.screenshot.last_region.clone();
        assert_eq!(reduce(&mut state, Event::Start { session: 10 }).len(), 1);
        let source = state.live_pin.unwrap().source;
        assert!(reduce(&mut state, Event::Start { session: 10 }).is_empty());
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Output);
        assert_eq!(reduce(&mut state, Event::Opened { source, id: 3 }).len(), 1);
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert!(state.pinned_images[&3].live);
        let bounds = state.screenshot.bounds.unwrap();
        let image = Arc::new(CapturedRegion {
            bounds,
            pixels: vec![8; 8],
        });
        let commands = reduce(
            &mut state,
            Event::Freeze {
                id: 3,
                image: image.clone(),
            },
        );
        assert!(
            matches!(&commands[1], AppCommand::PinnedImage(PinCommand::Live(Command::Install { id: 3, image: saved })) if Arc::ptr_eq(saved, &image))
        );
        reduce(&mut state, Event::Installed { id: 3, bounds });
        assert!(!state.pinned_images[&3].live);
        assert!(state.live_pin.is_some());
        reduce(&mut state, Event::Retired { source });
        assert!(state.live_pin.is_none());
        assert_eq!(state.screenshot.last_region, last);
        assert!(state.image_history.cache.entries().is_empty());
    }

    #[test]
    fn failed_first_frame_restores_editing_and_old_callbacks_cannot_open_a_new_pin() {
        let mut state = editing();
        reduce(&mut state, Event::Start { session: 10 });
        let old = state.live_pin.unwrap().source;
        reduce(
            &mut state,
            Event::Failed {
                source: old,
                reason: Failure::Changed,
            },
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Editing);
        assert!(!available(&state));
        reduce(&mut state, Event::Retired { source: old });
        assert!(available(&state));
        reduce(&mut state, Event::Start { session: 10 });
        let new = state.live_pin.unwrap().source;
        assert_ne!(old, new);
        let commands = reduce(&mut state, Event::Opened { source: old, id: 3 });
        assert_eq!(
            commands,
            vec![AppCommand::PinnedImage(PinCommand::Drop { id: 3 })]
        );
        assert!(state.pinned_images.is_empty());
        reduce(&mut state, Event::Retired { source: old });
        assert!(!state.live_pin.unwrap().retired);
    }

    #[test]
    fn hovered_window_pin_can_fail_and_retry_without_creating_a_selection() {
        let mut state = editing();
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.bounds = None;
        let last = state.screenshot.last_region.clone();
        let point = Point { x: 1, y: 0 };
        state.screenshot.layout = last.as_ref().unwrap().layout.clone();
        assert!(reduce(&mut state, Event::StartAt { session: 9, point }).is_empty());
        assert!(
            reduce(
                &mut state,
                Event::StartAt {
                    session: 10,
                    point: Point { x: 2, y: 0 }
                }
            )
            .is_empty()
        );
        let trigger = Event::StartAt { session: 10, point };
        let commands = reduce(&mut state, trigger.clone());
        let source = state.live_pin.unwrap().source;
        assert_eq!(
            commands,
            vec![AppCommand::PinnedImage(PinCommand::Live(Command::Start {
                source,
                target: Target::At(point),
            }))]
        );
        assert!(reduce(&mut state, trigger.clone()).is_empty());
        reduce(
            &mut state,
            Event::Failed {
                source,
                reason: Failure::Selection,
            },
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert_eq!(state.screenshot.bounds, None);
        assert!(reduce(&mut state, trigger.clone()).is_empty());
        reduce(&mut state, Event::Retired { source });
        state.screenshot.windows = Some(Default::default());
        state.screenshot.windows.as_mut().unwrap().mask = state.screenshot.layout.clone();
        assert!(reduce(&mut state, trigger.clone()).is_empty());
        state.screenshot.windows.as_mut().unwrap().mask.clear();
        assert_eq!(reduce(&mut state, trigger).len(), 1);
        let current = state.live_pin.unwrap().source;
        assert_ne!(current, source);
        assert_eq!(
            reduce(
                &mut state,
                Event::Opened {
                    source: current,
                    id: 3
                }
            )
            .len(),
            1
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert_eq!(state.screenshot.last_region, last);
        assert!(state.image_history.cache.entries().is_empty());
    }

    #[test]
    fn confirmed_shape_uses_its_current_bounds_and_keeps_the_mask_if_startup_fails() {
        use crate::domain::{screenshot_mask::Mask, screenshot_polygon::Polygon};

        let mut state = editing();
        let bounds = state.screenshot.bounds.take().unwrap();
        let outline = Arc::new(Mask::from(vec![bounds]));
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.mode_version = 2;
        state.screenshot.polygon = Some(Polygon {
            points: vec![],
            mask: Some(outline.clone()),
        });
        assert!(
            reduce(
                &mut state,
                Event::StartMask {
                    session: 10,
                    version: 1
                }
            )
            .is_empty()
        );
        let commands = reduce(
            &mut state,
            Event::StartMask {
                session: 10,
                version: 2,
            },
        );
        let source = state.live_pin.unwrap().source;
        assert_eq!(
            commands,
            vec![AppCommand::PinnedImage(PinCommand::Live(Command::Start {
                source,
                target: Target::Selection(bounds),
            }))]
        );
        reduce(
            &mut state,
            Event::Failed {
                source,
                reason: Failure::Changed,
            },
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert!(Arc::ptr_eq(
            &outline,
            &state.screenshot.confirmed_mask().unwrap()
        ));
    }
}

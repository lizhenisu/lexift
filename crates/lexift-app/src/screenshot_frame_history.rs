//! Owns immutable desktop pixels used to browse successful screenshot frames.
use super::*;
use lexift_core::domain::{
    geometry::Rect,
    screenshot::{HistoryFrame, ScreenshotEvent, ScreenshotState},
    screenshot_presets::matches_layout,
    window_candidate::WindowCandidate,
};
use std::collections::VecDeque;

const MAX_BYTES: usize = 512 * 1024 * 1024;
const MAX_FRAMES: usize = 100;

#[derive(Clone)]
pub(super) struct Capture {
    meta: HistoryFrame,
    frames: Arc<Vec<CapturedRegion>>,
    raw: Option<Arc<Vec<CapturedRegion>>>,
    windows: Vec<WindowCandidate>,
}

impl Capture {
    fn from_session(
        session: &Session,
        meta: HistoryFrame,
        windows: Vec<WindowCandidate>,
    ) -> Option<Self> {
        Some(Self {
            meta,
            frames: session.frames.clone()?,
            raw: session.raw_frames.clone(),
            windows,
        })
    }

    fn matches(&self, layout: &[Rect]) -> bool {
        matches_layout(
            layout,
            &self
                .frames
                .iter()
                .map(|frame| frame.bounds)
                .collect::<Vec<_>>(),
        )
    }
}

#[derive(Default)]
pub(super) struct Archive(VecDeque<Capture>);

impl Archive {
    pub(super) fn available(&self, frames: &[CapturedRegion]) -> bool {
        let layout: Vec<_> = frames.iter().map(|frame| frame.bounds).collect();
        self.0.iter().any(|capture| capture.matches(&layout))
    }

    pub(super) fn keep(&mut self, session: &Session, meta: HistoryFrame) {
        let Some(capture) = Capture::from_session(session, meta, session.windows.clone()) else {
            return;
        };
        let mut charged = Vec::new();
        let mut bytes = 0usize;
        let charge = |capture: &Capture,
                      charged: &mut Vec<*const Vec<CapturedRegion>>,
                      bytes: &mut usize| {
            for frames in std::iter::once(&capture.frames).chain(capture.raw.iter()) {
                let id = Arc::as_ptr(frames);
                if !charged.contains(&id) {
                    charged.push(id);
                    *bytes = bytes.saturating_add(
                        frames
                            .iter()
                            .map(|frame| frame.pixels.capacity())
                            .sum::<usize>(),
                    );
                }
            }
            *bytes <= MAX_BYTES
        };
        if !charge(&capture, &mut charged, &mut bytes) {
            return;
        }
        self.0.push_front(capture);
        let keep = 1 + self
            .0
            .iter()
            .skip(1)
            .take(MAX_FRAMES - 1)
            .take_while(|capture| charge(capture, &mut charged, &mut bytes))
            .count();
        self.0.truncate(keep);
    }

    fn step(&self, current: Option<u64>, newer: bool, layout: &[Rect]) -> Option<&Capture> {
        let mut matches = self.0.iter().filter(|capture| capture.matches(layout));
        match (current, newer) {
            (None, false) => matches.next(),
            (None, true) => None,
            (Some(id), false) => matches
                .skip_while(|capture| capture.meta.id != Some(id))
                .nth(1),
            (Some(id), true) => matches
                .take_while(|capture| capture.meta.id != Some(id))
                .last(),
        }
    }
}

pub(super) fn prepare(
    runtime: &ScreenshotRuntime,
    controller: &Arc<AppController>,
    session: u64,
    request: u64,
    newer: bool,
) {
    let state = controller.state.lock().unwrap().screenshot.clone();
    if state.session != session || state.history_request != Some(request) {
        return;
    }
    let frame = stage(runtime, &state, request, newer);
    controller.dispatch(AppEvent::Screenshot(
        ScreenshotEvent::HistoryFramePrepared {
            session,
            request,
            frame,
        },
    ));
}

fn stage(
    runtime: &ScreenshotRuntime,
    state: &ScreenshotState,
    request: u64,
    newer: bool,
) -> Option<HistoryFrame> {
    let mut slot = runtime.session.lock().unwrap();
    let session = slot
        .as_mut()
        .filter(|capture| capture.id == state.session)?;
    if state.history_position.is_none() {
        let meta = HistoryFrame {
            cursor: state.cursor.clone(),
            include_cursor: state.include_cursor,
            layers: state.frozen_layers.clone(),
            ..Default::default()
        };
        session.history_live = Capture::from_session(session, meta, session.windows.clone());
    }
    let candidate = runtime
        .frame_archive
        .lock()
        .unwrap()
        .step(state.history_position, newer, &state.layout)
        .cloned()
        .or_else(|| newer.then(|| session.history_live.clone()).flatten())?;
    let meta = candidate.meta.clone();
    session.history_pending = Some((request, candidate));
    Some(meta)
}

pub(super) fn present(
    runtime: &ScreenshotRuntime,
    controller: &Arc<AppController>,
    id: u64,
    request: u64,
) {
    let candidate = {
        let state = controller.state.lock().unwrap();
        if state.screenshot.session != id || state.screenshot.history_presenting != Some(request) {
            return;
        }
        let mut slot = runtime.session.lock().unwrap();
        let Some(session) = slot.as_mut().filter(|session| session.id == id) else {
            return;
        };
        let Some((_, candidate)) = session
            .history_pending
            .take_if(|(pending, _)| *pending == request)
        else {
            return;
        };
        session.frames = Some(candidate.frames.clone());
        session.raw_frames = candidate.raw.clone();
        session.windows = candidate.windows.clone();
        candidate
    };
    let capture = Arc::new(lexift_ui::FrozenCapture::new(candidate.frames.clone()));
    controller.ui.show_screenshot_capture(
        id,
        candidate.frames,
        capture,
        candidate.windows,
        candidate.raw,
        lexift_ui::ScreenshotHistoryView {
            transition: Some(request),
            available: true,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(id: u64, bounds: Rect) -> Capture {
        Capture {
            meta: HistoryFrame {
                id: Some(id),
                ..Default::default()
            },
            frames: Arc::new(vec![CapturedRegion {
                bounds,
                pixels: vec![1, 2, 3, 255],
            }]),
            raw: None,
            windows: Vec::new(),
        }
    }

    #[test]
    fn archived_desktop_order_skips_disconnected_layouts_and_has_a_live_boundary() {
        let left = Rect {
            left: -1,
            top: 0,
            right: 0,
            bottom: 1,
        };
        let right = Rect {
            left: 0,
            right: 1,
            ..left
        };
        let history = Archive([capture(3, left), capture(2, right), capture(1, left)].into());
        let step = |current, newer| {
            history
                .step(current, newer, &[left])
                .and_then(|result| result.meta.id)
        };
        assert_eq!(step(None, false), Some(3));
        assert_eq!(step(Some(3), false), Some(1));
        assert_eq!(step(Some(1), false), None);
        assert_eq!(step(Some(1), true), Some(3));
        assert_eq!(step(Some(3), true), None);
    }
}

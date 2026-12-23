use super::*;
use lexift_capture::{ElementQuery, ElementQueryResult};
use lexift_history::captures::SelectionId;

#[cfg(not(feature = "native-tests"))]
use lexift_platform::clipboard::version;
#[cfg(feature = "native-tests")]
fn version() -> Option<u32> {
    None
}

/// One flag per set of viewports. No UI handles cross the worker boundary.
/// Cancelling or retiring even one screen invalidates the whole source.
#[derive(Clone, Default)]
pub(super) struct Lifetime(Arc<AtomicBool>);

impl Lifetime {
    pub(super) fn retired(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    fn retire(&self) {
        self.0.store(true, Ordering::Release);
    }
    fn input(
        &self,
        id: u64,
        event: Event,
        copy_pin: bool,
        read: impl FnOnce() -> Option<u32>,
    ) -> Input {
        if matches!(event, Event::Cancel | Event::ChangedDisplay) {
            self.retire();
        }
        let copies = matches!(
            event,
            Event::Requested(
                Action::Copy | Action::CopyText | Action::CopyColor | Action::CopyPosition
            )
        ) || (copy_pin && event == Event::Requested(Action::Pin));
        let stamp = if copies && !self.retired() {
            read().filter(|&n| n != 0)
        } else {
            None
        };
        Input::View(id, event, stamp)
    }
}

pub(super) struct Geometry(pub(super) Arc<capture::Scene>);
impl lexift_studio_ui::Elements for Geometry {
    fn prepare(&self, cancel: &AtomicBool) -> bool {
        self.0.prepare_queries(cancel).is_ok()
    }
    fn query(&self, point: ElementQuery, cancel: &AtomicBool) -> Option<ElementQueryResult> {
        self.0.query(point, cancel).ok()
    }
    fn retire(&self) {
        self.0.retire_queries()
    }
}

pub(super) struct Group {
    pub(super) id: u64,
    pub(super) lifetime: Lifetime,
    pub(super) command: CommandId,
    pub(super) scene: Arc<capture::Scene>,
    pub(super) desktop: Option<Arc<lexift_annotation::DesktopInk>>,
    pub(super) board: Entity<Board>,
    pub(super) windows: Vec<(Handle, Rect)>,
    pub(super) region: Option<SelectionId>,
    pub(super) recalled: Option<(SelectionId, lexift_history::captures::Capture)>,
    pub(super) previous: Option<Foreground>,
    pub(super) suspended: bool,
    pub(super) picking: Option<Option<u64>>,
    _events: Subscription,
}

impl Group {
    pub(super) async fn open(
        start: &Freeze,
        prepared: Prepared,
        desktop: &Desktop,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Self> {
        let Prepared {
            scene,
            desktop: desktop_ink,
            frozen,
            surfaces,
        } = prepared;
        let id = start.id;
        let state = lexift_studio_ui::Scene {
            id,
            frozen,
            point: start.point,
            layers: scene.layers.clone().unwrap_or_default(),
            windows: scene.windows.clone(),
            cursor: scene.cursor.clone(),
            elements: Some(Arc::new(Geometry(scene.clone()))),
            sample: desktop.studio.sample,
        };
        let prefs = &desktop.profile.capture;
        let board = cx.new(|cx| Board::new(state, prefs, cx));
        if start.multiple {
            board.update(cx, |b, cx| b.start_multiple(cx));
        }
        let mut picking = None;
        if let Some(plan) = &start.preset {
            anyhow::ensure!(
                plan.prepare(&board, cx),
                "selection does not fit this layout"
            );
            if let super::library::Start::Pick(id) = plan {
                picking = Some(*id)
            }
        }
        if let Some(data) = start.initial {
            anyhow::ensure!(
                board.update(cx, |b, cx| b.initialize_area(data, cx)),
                "invalid capture geometry"
            );
        }
        let send = desktop.dispatch.clone();
        let lifetime = Lifetime::default();
        let owner = lifetime.clone();
        let copy_pin = desktop.profile.capture.pin_copy;
        let events = cx.update(|cx| {
            cx.subscribe(&board, move |_, e: &Event, _| {
                let request = ActionRequest::Studio(owner.input(id, *e, copy_pin, version));
                match e {
                    Event::Cancel | Event::ChangedDisplay => {
                        send.post(Transition::StudioEnd, request)
                    }
                    Event::Focus => send.post(Transition::StudioFocus, request),
                    _ => {
                        let _ = send.try_send(request);
                    }
                }
            })
        });
        let mut group = Self {
            id,
            lifetime,
            command: if start.preset.is_some() {
                lexift_studio_ui::REGIONS
            } else if start.initial.is_some() {
                lexift_studio_ui::CUSTOM
            } else {
                lexift_studio_ui::SCREENSHOT
            },
            scene,
            desktop: desktop_ink,
            board,
            windows: Vec::new(),
            previous: start.previous,
            region: None,
            recalled: None,
            suspended: false,
            picking,
            _events: events,
        };
        if let Err(err) = group.mount(surfaces, cx).await {
            group.close(cx);
            return Err(err);
        }
        Ok(group)
    }

    async fn mount(&mut self, surfaces: Vec<Surface>, cx: &mut AsyncApp) -> anyhow::Result<()> {
        surface::set_rendering(cx, true).await?;
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .label(Msg::CaptureWindow)
        });
        for (index, surface) in surfaces.into_iter().enumerate() {
            anyhow::ensure!(
                self.previous == Foreground::capture(),
                "selection source retired"
            );
            let board = self.board.clone();
            let lifetime = self.lifetime.clone();
            let rect = ocr::overlay::native(surface.bounds());
            let handle = surface::prepare(
                cx,
                WindowRole::Overlay,
                title,
                rect,
                WindowOptions::default(),
                move |w, cx| {
                    windows::sync_appearance(w, cx);
                    cx.new(|cx| {
                        cx.on_release(move |_, _| lifetime.retire()).detach();
                        Viewport::new(index, board, surface, w, cx)
                    })
                },
            )
            .await?;
            self.windows.push((handle, rect));
            AnyWindowHandle::from(handle).update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.refresh();
            })?;
            let ready = handle.update(cx, |root, _, cx| {
                root.view()
                    .clone()
                    .downcast::<Viewport>()
                    .is_ok_and(|v| v.read(cx).painted())
            })?;
            anyhow::ensure!(ready, "incomplete first frame");
        }
        anyhow::ensure!(
            self.valid(cx) && self.previous == Foreground::capture(),
            "capture scope changed"
        );
        self.show(cx)?;
        self.board.update(cx, |b, cx| b.arm(cx));
        Ok(())
    }
    pub(super) fn hide(&mut self, cx: &mut AsyncApp) -> bool {
        if self.suspended || !self.valid(cx) || !self.owns_focus(cx) {
            return false;
        }
        self.suspended = true;
        for (h, _) in &self.windows {
            if !matches!(
                h.update(cx, |_, w, _| NativeWindow::from_window(w)?.hide_auxiliary()),
                Ok(Ok(()))
            ) {
                let _ = self.resume(cx);
                return false;
            }
        }
        true
    }
    pub(super) fn resume(&mut self, cx: &mut AsyncApp) -> bool {
        if !self.suspended {
            return self.valid(cx);
        }
        if !self.valid(cx) {
            return false;
        }
        if self.show(cx).is_err() {
            return false;
        }
        self.suspended = false;
        true
    }
    fn show(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let active = cx.update(|cx| self.board.read(cx).host());
        for (index, (handle, _)) in self.windows.iter().enumerate() {
            if index != active {
                handle.update(cx, |_, w, _| NativeWindow::from_window(w)?.reveal_passive())??;
            }
        }
        let handle = self
            .windows
            .get(active)
            .ok_or_else(|| anyhow::anyhow!("missing display"))?
            .0;
        handle.update(cx, |_, w, _| NativeWindow::from_window(w)?.show())??;
        Ok(())
    }
    pub(super) fn lost(&self, cx: &AsyncApp) -> bool {
        cx.update(|cx| self.windows.iter().any(|(h, _)| h.read(cx).is_err()))
    }
    pub(super) fn valid(&self, cx: &mut AsyncApp) -> bool {
        cx.update(|cx| ocr::overlay::current(self.board.read(cx).selection().frozen()))
            && self.windows.iter().all(|(h, bounds)| {
                h.update(cx, |_, w, _| {
                    NativeWindow::from_window(w).and_then(|n| n.bounds()).ok() == Some(*bounds)
                })
                .unwrap_or(false)
            })
    }
    pub(super) fn foreground(&self, cx: &mut AsyncApp) -> Option<Handle> {
        self.windows.iter().find_map(|(h, _)| {
            h.update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            })
            .ok()
            .and_then(|yes| yes.then_some(*h))
        })
    }
    pub(super) fn owns_focus(&self, cx: &mut AsyncApp) -> bool {
        self.foreground(cx).is_some()
    }
    pub(super) fn activate(&self, index: usize, cx: &mut AsyncApp) {
        if let Some((handle, _)) = self.windows.get(index) {
            let _ = handle.update(cx, |root, w, cx| {
                if let Ok(n) = NativeWindow::from_window(w)
                    && n.show().is_ok()
                    && let Ok(view) = root.view().clone().downcast::<Viewport>()
                {
                    view.update(cx, |v, cx| v.focus_canvas(w, cx));
                }
            });
        }
    }
    pub(super) fn step(&self, dx: i32, dy: i32, cx: &mut AsyncApp) {
        if let Some(h) = self.foreground(cx) {
            let _ = h.update(cx, |_, w, _| {
                NativeWindow::from_window(w)?.step_pointer(dx, dy)
            });
        }
    }
    pub(super) fn close(self, cx: &mut AsyncApp) {
        self.lifetime.retire();
        self.scene.retire_queries();
        for (h, _) in self.windows {
            let _ = h.update(cx, |_, w, _| {
                if let Some(previous) = self.previous
                    && let Ok(native) = NativeWindow::from_window(w)
                {
                    let _ = previous.restore_if_owned(&native);
                }
                w.remove_window();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Event, Input, Lifetime};
    use std::cell::Cell;

    #[test]
    fn versions_are_captured_before_enqueue_and_missing_stamps_stay_missing() {
        let session = Lifetime::default();
        for action in [
            Action::Copy,
            Action::CopyPosition,
            Action::CopyColor,
            Action::CopyText,
            Action::Pin,
        ] {
            let original = Cell::new(Some(72));
            let input = session.input(4, Event::Requested(action), true, || original.get());
            original.set(Some(91));
            let Input::View(4, Event::Requested(queued), stamp) = input else {
                panic!("wrong request")
            };
            assert_eq!(queued, action);
            assert_eq!(stamp, Some(72));
            assert!(!lexift_platform::clipboard::version_matches(
                stamp.unwrap(),
                original.get()
            ));
            for unavailable in [None, Some(0)] {
                let input = session.input(4, Event::Requested(action), true, || unavailable);
                assert!(matches!(input, Input::View(4, _, None)));
            }
        }
    }

    #[test]
    fn non_copy_actions_and_retired_surfaces_never_query_the_clipboard() {
        for event in [Event::Cancel, Event::ChangedDisplay] {
            let session = Lifetime::default();
            let worker = session.clone();
            let no_read = || panic!("clipboard consulted");
            for action in [
                Action::Pin,
                Action::QuickSave,
                Action::Save,
                Action::Recognize,
                Action::Scroll,
                Action::SaveBatch,
            ] {
                let input = session.input(2, Event::Requested(action), false, no_read);
                assert!(matches!(input, Input::View(2, _, None)));
            }
            assert!(!worker.retired());
            session.input(2, event, false, no_read);
            assert!(worker.retired());
            session.input(2, Event::Requested(Action::Copy), true, no_read);
            assert!(!Lifetime::default().retired());
        }
    }
}

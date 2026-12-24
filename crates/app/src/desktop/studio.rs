//! One-shot capture controller. Native surface ownership never crosses the
//! worker boundary. Only identities and small commands enter the dispatcher.
mod batch;
mod custom;
mod display;
mod focus;
mod folder;
mod frames;
mod library;
mod offer;
mod output;

use super::*;
use display::Group;
use lexift_capture::{Frozen, Point as Physical};
use lexift_desktop_capture as capture;
use lexift_platform::{Monitor, NativeWindow, Rect, WindowRole};
use lexift_screen_ui::Surface;
use lexift_studio_ui::{Action, Board, Event, SampleOptions, Viewport};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

type Handle = WindowHandle<Root>;
pub(super) type CaptureWindow = (Handle, Option<Foreground>);
static FREEZING: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
pub(super) enum Input {
    Ready(u64),
    View(u64, Event, Option<u32>),
    Finished(u64, u64),
    Saved(u64, u64),
    Folder(u64, u64),
    Batch(u64, u64),
    Switched(u64, u64),
    Parameters(u64, lexift_studio_ui::parameters::FormEvent),
    SheetFocus(u64),
    Managed(u64),
    Delay(u64, bool),
    Region(u64, lexift_studio_ui::regions::Event),
    Offer(
        offer::Owner,
        lexift_studio_ui::offer::Proposal,
        lexift_studio_ui::offer::Answer,
    ),
}
#[derive(Default)]
pub(super) struct Hub {
    serial: u64,
    pending: Option<Freeze>,
    live: Option<Group>,
    borrowed_focus: Option<u64>,
    write: Option<output::Write>,
    dialog: Option<output::Dialog>,
    folder: Option<folder::Picker>,
    batch: Option<batch::Queue>,
    pins_hidden: bool,
    switching: Option<frames::Switch>,
    sheet: Option<custom::Sheet>,
    library: Option<library::Sheet>,
    offer: Option<offer::Prompt>,
    countdown: Option<custom::Timer>,
    display_cycle: lexift_capture::region::DisplaySelection,
    sample: SampleOptions,
    regions: lexift_history::captures::History,
    pub(super) images: lexift_history::images::History,
}
impl Hub {
    pub(super) fn owns_editor(&self, target: Foreground, cx: &mut AsyncApp) -> bool {
        self.editing(cx)
            && self.live.as_ref().is_some_and(|group| {
                group.windows.iter().any(|(handle, _)| {
                    handle
                        .update(cx, |_, window, _| {
                            NativeWindow::from_window(window)
                                .is_ok_and(|native| Foreground::of_window(&native) == Some(target))
                        })
                        .unwrap_or(false)
                })
            })
    }
    pub(super) fn editing(&self, cx: &AsyncApp) -> bool {
        self.pending.is_none()
            && self.write.is_none()
            && self.dialog.is_none()
            && self.batch.is_none()
            && self.switching.is_none()
            && self.offer.is_none()
            && self.live.as_ref().is_some_and(|group| {
                !group.suspended
                    && group.picking.is_none()
                    && cx.update(|cx| {
                        let board = group.board.read(cx);
                        board.active()
                            && !board.selection().busy()
                            && board.selection().confirmed().is_some()
                    })
            })
    }
    pub(super) fn active(&self) -> bool {
        self.pending.is_some()
            || self.live.is_some()
            || self.sheet.is_some()
            || self.library.is_some()
            || self.countdown.is_some()
    }
    fn next(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
}

struct Prepared {
    scene: Arc<capture::Scene>,
    desktop: Option<Arc<lexift_annotation::DesktopInk>>,
    frozen: Frozen,
    surfaces: Vec<Surface>,
}
impl Prepared {
    fn desktop(
        cancel: &AtomicBool,
        marks: Option<Arc<lexift_annotation::Session>>,
    ) -> Option<Self> {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let mut scene = capture::snapshot(capture::Options {
            windows: true,
            cursor: true,
        })
        .ok()?;
        let marks = marks.filter(|s| s.has_content());
        let desktop = if let Some(document) = &marks {
            let raw = scene.frozen().ok()?;
            Some(Arc::new(
                lexift_annotation::DesktopInk::suspend(document.clone(), &raw, cancel).ok()?,
            ))
        } else {
            None
        };
        super::annotate::flatten(&mut scene, marks.as_deref(), cancel)?;
        let scene = Arc::new(scene);
        let frozen = scene.frozen().ok()?;
        let mut surfaces = Vec::with_capacity(frozen.frames().len());
        for frame in frozen.frames() {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            surfaces.push(Surface::from_frame(frame)?);
        }
        if !ocr::overlay::current(&frozen) {
            return None;
        }
        Some(Self {
            scene,
            desktop,
            frozen,
            surfaces,
        })
    }
}
struct Freeze {
    id: u64,
    initial: Option<lexift_capture::CustomPreferences>,
    preset: Option<library::Start>,
    multiple: bool,
    previous: Option<Foreground>,
    point: Physical,
    stopped: Arc<AtomicBool>,
    result: async_channel::Receiver<Option<Prepared>>,
    _job: Task<()>,
}
impl Drop for Freeze {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

pub(super) struct RecordingScene {
    pub(super) frozen: Frozen,
    pub(super) marks: lexift_annotation::Session,
    pub(super) desktop: Option<Arc<lexift_annotation::DesktopInk>>,
}

impl Desktop {
    pub(super) fn hide_studio_for_recording(&mut self, cx: &mut AsyncApp) -> bool {
        let Some(g) = self.studio.live.as_mut() else {
            return false;
        };
        if g.recalled.is_some()
            || g.lifetime.retired()
            || !cx.update(|cx| g.board.read(cx).can_change_frame(cx))
            || !g.hide(cx)
        {
            return false;
        }
        g.board.update(cx, |b, cx| b.pause(cx));
        self.studio.borrowed_focus = None;
        true
    }
    pub(super) fn recording_scene_current(&self) -> bool {
        self.studio.live.as_ref().is_some_and(|group| {
            group.suspended
                && !group.lifetime.retired()
                && group.recalled.is_none()
                && self.current_desktop_ink(group)
        })
    }
    fn current_desktop_ink(&self, group: &Group) -> bool {
        match (
            self.desktop_marks().filter(|s| s.has_content()),
            &group.desktop,
        ) {
            (Some(document), Some(ink)) => ink.belongs_to(&document),
            (None, None) => true,
            _ => false,
        }
    }
    pub(super) fn studio_recording_scene(&self, cx: &mut AsyncApp) -> Option<RecordingScene> {
        let group = self.studio.live.as_ref()?;
        if group.recalled.is_some() || group.lifetime.retired() || self.studio.switching.is_some() {
            return None;
        }
        // Only the very snapshot suspended for the current live freeze may
        // supply desktop pixels. A closed or replaced owner cannot be replayed.
        if !self.current_desktop_ink(group) {
            return None;
        }
        Some(cx.update(|cx| {
            let board = group.board.read(cx);
            RecordingScene {
                frozen: board.selection().frozen().clone(),
                marks: board.canvas().read(cx).snapshot(),
                desktop: group.desktop.clone(),
            }
        }))
    }
    pub(super) fn restore_studio_after_recording(&mut self, cx: &mut AsyncApp) {
        if let Some(g) = self.studio.live.as_mut()
            && !g.lifetime.retired()
            && g.resume(cx)
        {
            g.board.update(cx, |b, cx| b.arm(cx));
        } else {
            self.end_studio(cx);
        }
    }
    /// The first validated live frame retires the frozen desktop, but keep
    /// filtered pins hidden until the scrolling worker has actually retired.
    pub(super) fn scroll_ready(&mut self, cx: &mut AsyncApp) {
        let hidden = std::mem::take(&mut self.studio.pins_hidden);
        self.end_studio(cx);
        self.studio.pins_hidden = hidden;
    }

    pub(super) fn scroll_back(&mut self, cx: &mut AsyncApp) {
        self.restore_studio_after_recording(cx);
    }

    pub(super) fn recording_media_missing(&self, cx: &mut AsyncApp) {
        if let Some(g) = &self.studio.live {
            g.board.update(cx, |b, cx| {
                b.note(
                    "录屏需要 Windows 媒体组件，请检查媒体功能包",
                    "Recording requires Windows media support. Check the Media Feature Pack.",
                    cx,
                )
            });
        }
    }

    pub(super) fn studio_busy(&self, cx: &mut AsyncApp) {
        if let Some(g) = &self.studio.live {
            g.board.update(cx, |b, cx| {
                b.note(
                    "请先完成或取消截图",
                    "Finish or cancel the screenshot first",
                    cx,
                )
            });
        }
    }

    // Only a confirmed editor can lend focus to the launcher or the
    // read-only image list. Leaving both still retires the frozen desktop.
    fn check_capture_focus(&mut self, id: u64, cx: &mut AsyncApp) {
        self.studio.borrowed_focus = None;
        let Some(group) = self.studio.live.as_ref().filter(|g| g.id == id) else {
            return;
        };
        if group.owns_focus(cx) || self.result_has_focus(cx) {
            return;
        }
        let images = self.history.capture_window().map(|(handle, _)| handle);
        if self.studio.editing(cx)
            && [self.panel, images].into_iter().flatten().any(|handle| {
                handle
                    .update(cx, |_, w, _| {
                        NativeWindow::from_window(w).is_ok_and(|native| native.is_foreground())
                    })
                    .unwrap_or(false)
            })
        {
            self.studio.borrowed_focus = Some(id);
        } else {
            self.end_studio(cx);
        }
    }

    pub(super) fn recheck_capture_focus(&mut self, cx: &mut AsyncApp) {
        if let Some(id) = self.studio.borrowed_focus {
            self.check_capture_focus(id, cx);
        }
    }

    pub(super) fn studio_closed(&mut self, cx: &mut AsyncApp) {
        self.retire_lost_forms(cx);
        self.check_region_library(cx);
        self.retire_offer(cx);
        if self.studio.live.as_ref().is_some_and(|g| g.lost(cx)) {
            self.end_scrolling(cx);
            self.end_studio(cx);
        }
        self.recheck_capture_focus(cx);
    }
    pub(super) fn end_studio(&mut self, cx: &mut AsyncApp) {
        self.studio.borrowed_focus = None;
        // A delayed display notification or closing a suspended screenshot
        // must not restore interactive pins before the capture owner retires.
        if self
            .studio
            .live
            .as_ref()
            .is_some_and(|group| group.suspended)
            && self.defer_studio_end_for_recording()
        {
            return;
        }
        self.close_capture_forms(cx);
        self.close_region_library(cx);
        self.close_offer(cx);
        self.studio.pending = None;
        if self.studio.switching.take().is_some_and(|s| s.exposed) {
            let _ = self.retire_pins_after_refresh(cx);
        }
        self.studio.folder = None;
        self.studio.batch = None;
        self.cancel_studio_write(cx);
        if let Some(dialog) = self.studio.dialog.take() {
            dialog.close(cx)
        }
        if let Some(group) = self.studio.live.take() {
            self.studio.sample = cx.update(|cx| group.board.read(cx).sample_options());
            group.board.update(cx, |b, _| {
                b.swap_display_cycle(&mut self.studio.display_cycle)
            });
            group.close(cx);
            self.capture_status(false, cx);
        }
        if std::mem::take(&mut self.studio.pins_hidden)
            && self.hide_pins_for_capture(false, cx).is_err()
        {
            notify(cx, Msg::ActionFailed);
        }
    }
    pub(super) async fn capture_screen(
        &mut self,
        invocation: Invocation,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.freeze_capture(invocation, None, cx).await
    }
    async fn freeze_capture(
        &mut self,
        invocation: Invocation,
        initial: Option<lexift_capture::CustomPreferences>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.recording_busy() || self.scrolling.active() {
            return Ok(());
        }
        if self.studio.active() {
            self.studio_busy(cx);
            return Ok(());
        }
        if self.standalone {
            return Ok(());
        }
        let invocation = if self.close_offer(cx) {
            Invocation::capture()
        } else {
            invocation
        };
        self.translation.cancel_lookup();
        self.close_bar(cx);
        let mut invocation = self.replace_ocr(invocation, cx);
        if self.panel.is_some() {
            self.dismiss_panel(cx);
            if self.panel.is_some() {
                return Ok(());
            }
            invocation = Invocation::capture();
        }
        let Some(permit) = context::Permit::acquire(&FREEZING, 1) else {
            return self.receipt(Msg::CaptureFailed, cx).await;
        };
        let Ok(previous) = self.capture_source(invocation.source(), cx) else {
            return Ok(());
        };
        self.close_image_history(cx);
        self.close_unpinned_history(cx);
        if previous != Foreground::capture() {
            return Ok(());
        }
        self.pause_annotation(cx)?;
        let marks = self.desktop_marks();
        let id = self.studio.next();
        let (x, y) = invocation
            .cursor()
            .ok_or_else(|| anyhow::anyhow!("pointer missing"))?;
        let point = Physical { x, y };
        if self.pictures.has_pins() {
            if self.hide_pins_for_capture(true, cx).is_err() {
                return self.receipt(Msg::CaptureFailed, cx).await;
            }
            self.studio.pins_hidden = true;
        }
        let stopped = Arc::new(AtomicBool::new(false));
        let cancel = stopped.clone();
        let dispatch = self.dispatch.clone();
        let (tx, result) = async_channel::bounded(1);
        let job = cx.spawn(async move |cx| {
            let payload = cx
                .background_spawn(async move {
                    let _permit = permit;
                    if lexift_platform::flush_compositor().is_err()
                        || previous != Foreground::capture()
                    {
                        return None;
                    }
                    Prepared::desktop(&cancel, marks)
                })
                .await;
            if tx.try_send(payload).is_ok() {
                let _ = dispatch.send(ActionRequest::Studio(Input::Ready(id))).await;
            }
        });
        self.studio.pending = Some(Freeze {
            id,
            initial,
            preset: None,
            multiple: false,
            previous,
            point,
            stopped,
            result,
            _job: job,
        });
        Ok(())
    }
    async fn studio_ready(&mut self, id: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if !self.studio.pending.as_ref().is_some_and(|p| p.id == id) {
            return Ok(());
        }
        let Some(freeze) = self.studio.pending.take() else {
            return Ok(());
        };
        if freeze.previous != Foreground::capture() {
            self.end_studio(cx);
            return Ok(());
        }
        let Some(frame) = freeze.result.try_recv().ok().flatten() else {
            self.end_studio(cx);
            return self.receipt(Msg::CaptureFailed, cx).await;
        };
        let opened = Group::open(&freeze, frame, self, cx).await;
        match opened {
            Ok(group) => {
                group.board.update(cx, |b, _| {
                    b.swap_display_cycle(&mut self.studio.display_cycle)
                });
                self.studio.live = Some(group);
            }
            Err(_) => {
                self.end_studio(cx);
                return self.receipt(Msg::CaptureFailed, cx).await;
            }
        }
        Ok(())
    }
    pub(super) async fn studio_event(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let (id, event, version) = match input {
            Input::Offer(owner, proposal, answer) => {
                return self.save_offer(owner, proposal, answer, cx).await;
            }
            Input::Region(id, action) => return self.region_action(id, action, cx).await,
            Input::Ready(id) => return self.studio_ready(id, cx).await,
            Input::Parameters(id, event) => return self.sheet_action(id, event, cx).await,
            Input::Delay(id, fire) => return self.timer_done(id, fire, cx).await,
            Input::SheetFocus(id) => {
                self.sheet_blur(id, cx);
                return Ok(());
            }
            Input::Managed(id) => {
                self.sheet_managed(id, cx);
                return Ok(());
            }
            Input::Batch(id, request) => return self.batch_ready(id, request, cx).await,
            Input::Folder(id, request) => return self.folder_chosen(id, request, cx).await,
            Input::Saved(id, request) => return self.studio_saved(id, request, cx).await,
            Input::Switched(id, request) => return self.studio_switched(id, request, cx).await,
            Input::Finished(id, request) => return self.studio_finished(id, request, cx).await,
            Input::View(id, e, version) => (id, e, version),
        };
        let Some(group) = self.studio.live.as_ref().filter(|g| g.id == id) else {
            return Ok(());
        };
        match event {
            Event::Cancel | Event::ChangedDisplay => self.end_studio(cx),
            Event::Decoration(decoration) => {
                let board = group.board.clone();
                let mut prefs = self.profile.capture.clone();
                prefs.decoration = decoration;
                let ok = self.profile.save_capture(prefs, cx).await.is_ok();
                self.capture_saved(None, cx);
                board.update(cx, |b, cx| b.decoration_saved(decoration, ok, cx));
            }
            _ if group.suspended
                || self.studio.switching.is_some()
                || self.studio.sheet.is_some()
                || self.studio.library.is_some() =>
            {
                return Ok(());
            }
            Event::Requested(Action::SaveBatch) => self.begin_batch(cx),
            Event::Requested(Action::StopBatch) => self.stop_batch(),
            Event::Requested(Action::SaveRegion) => self.region_library(true, cx).await?,
            Event::Requested(Action::Size) => self.size_sheet(cx).await?,
            Event::Focus => self.check_capture_focus(id, cx),
            Event::Activate(index) => {
                if group.owns_focus(cx) {
                    group.activate(index, cx);
                }
            }
            Event::MovePointer { dx, dy } => group.step(dx, dy, cx),
            Event::Requested(Action::Back) => {
                self.cancel_studio_write(cx);
                self.capture_status(false, cx);
            }
            Event::Requested(action) => self.studio_action(action, version, cx).await?,
            Event::Transparent(_) => {}
        }
        Ok(())
    }
}

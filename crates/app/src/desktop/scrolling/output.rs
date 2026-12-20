//! Freeze only after the final accepted wheel step. The worker retains one
//! immutable result until its source changes, including after picker errors.
use super::super::{
    pictures::save::{Picker, destination::Scope},
    publication,
};
use super::*;
use lexift_capture::Image;
use lexift_history::images;
use lexift_picture::{Document, Origin};
use std::{cell::Cell, path::PathBuf, rc::Rc};
use ui::Output;

type Answer = Result<Outcome, Notice>;
type Ocr = (lexift_ocr::LocalOcr, lexift_ocr::Strategy);

pub(super) struct Plan {
    kind: Option<Output>,
    target: publication::Target,
    owner: Foreground,
    ocr: Option<Ocr>,
    after_folder: AfterFolder,
}
pub(super) struct Job {
    request: u64,
    pub(super) reading: bool,
    opened: Rc<Cell<bool>>,
    stop: Arc<AtomicBool>,
    popup: Rc<Cell<Option<display::Handle>>>,
    done: async_channel::Receiver<Answer>,
    _task: Task<()>,
}
impl Job {
    pub fn opened(&self, request: u64) -> bool {
        self.request == request && self.opened.get()
    }
    pub fn close(self, cx: &mut AsyncApp) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.popup.take() {
            display::remove(h, cx);
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
enum AfterFolder {
    Resume,
    Hold,
    QuickSave,
}
enum Outcome {
    Text,
    Folder(Option<PathBuf>, AfterFolder),
    Image(Box<Record>),
}
struct Record {
    kind: Output,
    document: Document,
    prepared: Option<Result<images::Prepared, images::Error>>,
    warning: Option<Msg>,
    owner: Foreground,
    pin_copy: Option<(publication::Target, Arc<Image>)>,
}

fn failure(error: publication::Error) -> Notice {
    match error {
        publication::Error::Clipboard => Notice::Clipboard,
        publication::Error::Directory => Notice::Directory,
        _ => Notice::Failed,
    }
}
fn copy(
    target: &publication::Target,
    frame: &Arc<Image>,
    owner: Foreground,
    stop: &AtomicBool,
) -> Result<Option<Msg>, Notice> {
    let current = || !stop.load(Ordering::Acquire) && Foreground::capture() == Some(owner);
    target.copy_image(frame, stop, current).map_err(failure)?;
    Ok(target.enqueue_auto_save(frame, false))
}

impl Plan {
    async fn run(
        self,
        image: Option<Arc<Image>>,
        picker: Picker,
        directory: Scope,
        stop: Arc<AtomicBool>,
        cx: &mut AsyncApp,
    ) -> Answer {
        let Some(kind) = self.kind else {
            return directory
                .select(cx)
                .await
                .map(|folder| Outcome::Folder(folder.map(PathBuf::from), self.after_folder))
                .map_err(|_| Notice::Directory);
        };
        let source = image.ok_or(Notice::Failed)?;
        let mut output = source.clone();
        if kind == Output::Save {
            #[cfg(feature = "native-tests")]
            if pictures::inject_fault(directory, "preview", cx).await {
                return Err(Notice::Failed);
            }
            let result = picker.output();
            match picker.run(source.clone(), None, stop.clone(), cx).await {
                Ok(_) => {
                    if let Some(resized) = result.borrow_mut().take() {
                        output = resized;
                    }
                }
                Err(lexift_picture::Error::Cancelled) => return Err(Notice::Normal),
                Err(_) => return Err(Notice::Failed),
            }
        }
        cx.background_spawn(async move {
            let current =
                || !stop.load(Ordering::Acquire) && Foreground::capture() == Some(self.owner);
            if kind != Output::Save && !current() {
                return Err(Notice::Failed);
            }
            let mut warning = None;
            match kind {
                Output::Ocr => {
                    let (engine, strategy) = self.ocr.ok_or(Notice::Unavailable)?;
                    let text = engine
                        .recognize(
                            source.width(),
                            source.height(),
                            &source.pixels,
                            strategy,
                            &stop,
                        )
                        .map_err(|error| match error {
                            lexift_ocr::Error::Required(_) => Notice::Unavailable,
                            _ => Notice::Recognition,
                        })?;
                    if text.trim().is_empty() {
                        return Err(Notice::Recognition);
                    }
                    self.target.copy_text(&text, current).map_err(failure)?;
                    return Ok(Outcome::Text);
                }
                Output::Copy => warning = copy(&self.target, &source, self.owner, &stop)?,
                Output::Quick => self
                    .target
                    .quick(&source, &stop, current)
                    .map_err(failure)?,
                Output::Pin | Output::Edit | Output::Save => {}
            }
            if stop.load(Ordering::Acquire) {
                return Err(Notice::Normal);
            }
            let document = Document::from_image((*source).clone(), Origin::LongCapture)
                .map_err(|_| Notice::Failed)?;
            let prepared = (kind != Output::Edit).then(|| {
                images::Prepared::new(
                    images::Kind::LongImage,
                    document.snapshot(),
                    output,
                    false,
                    &stop,
                )
            });
            let pin_copy = (kind == Output::Pin && self.target.prefs.pin_copy)
                .then_some((self.target, source));
            Ok(Outcome::Image(Box::new(Record {
                kind,
                owner: self.owner,
                document,
                prepared,
                warning,
                pin_copy,
            })))
        })
        .await
    }
}

impl Desktop {
    pub(super) fn plan_scroll(
        &mut self,
        action: Action,
        version: Option<u32>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(owner) = Foreground::capture() else {
            return Ok(());
        };
        let kind = match action {
            Action::Finish(kind) => Some(kind),
            Action::Directory => None,
            _ => return Ok(()),
        };
        let ocr = if kind == Some(Output::Ocr)
            && self.profile.saved.ocr_enabled()
            && !self.ocr.resources_busy
        {
            self.ocr_strategy()
                .ok()
                .map(|strategy| (self.profile.ocr.clone(), strategy))
        } else {
            None
        };
        let Some(s) = self.scrolling.session.as_mut() else {
            return Ok(());
        };
        if kind == Some(Output::Ocr) && ocr.is_none() {
            s.controls.notice = Notice::Unavailable;
            s.sync(cx);
            return Ok(());
        }
        let target = publication::Target::scroll(&self.profile, &self.automatic, version);
        let first_save = kind == Some(Output::Quick) && target.prefs.directory.is_none();
        let after_folder = if first_save {
            AfterFolder::QuickSave
        } else if s.controls.phase == Phase::Running {
            AfterFolder::Resume
        } else {
            AfterFolder::Hold
        };
        s.plan = Some(Plan {
            kind: if first_save { None } else { kind },
            target,
            owner,
            ocr,
            after_folder,
        });
        s.command(
            if first_save {
                Action::Directory
            } else {
                action
            },
            cx,
        );
        Ok(())
    }
    pub(super) fn start_scroll_output(&mut self, packet: worker::Packet, cx: &mut AsyncApp) {
        let last_size = self.last_capture_size();
        let Some(s) = self.scrolling.session.as_mut() else {
            return;
        };
        if packet.state.phase != Phase::Paused || s.job.is_some() {
            return;
        }
        if s.plan
            .as_ref()
            .is_some_and(|p| p.kind.is_some() && packet.image.is_none())
        {
            return;
        }
        let Some(plan) = s.plan.take() else {
            return;
        };
        let reading = plan.ocr.is_some();
        if reading && self.ocr.resources_busy {
            s.controls.notice = Notice::Unavailable;
            s.sync(cx);
            return;
        }
        if Foreground::capture() != Some(plan.owner) || !s.windows.active(cx) {
            s.controls.notice = Notice::Failed;
            s.sync(cx);
            return;
        }
        let Some(request) = s.serial.checked_add(1) else {
            s.controls.notice = Notice::Limit;
            s.sync(cx);
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        if !s.windows.gate.watch(&stop) {
            s.controls.notice = Notice::Failed;
            s.sync(cx);
            return;
        }
        if matches!(plan.kind, None | Some(Output::Save)) && s.windows.hide(cx).is_err() {
            let _ = s.windows.show(cx);
            s.controls.notice = Notice::Failed;
            s.sync(cx);
            return;
        }
        let id = s.id;
        s.serial = request;
        let gate = s.windows.gate.clone();
        let preview_request = stop.clone();
        let opened = Rc::new(Cell::new(false));
        let handoff = opened.clone();
        let send = self.dispatch.clone();
        let picker = Picker::new(&self.profile)
            .last_size(last_size)
            .on_opened(move |_, _| {
                if !gate.transfer(&preview_request) {
                    return;
                }
                handoff.set(true);
                let event = ActionRequest::Scroll(Input::Preview(id, request));
                send.post(Transition::ScrollPreview, event);
            });
        let popup = picker.dialog();
        let directory = Scope::new(&self.profile);
        let dispatch = self.dispatch.clone();
        let (sender, done) = async_channel::bounded(1);
        let cancel = stop.clone();
        let task = cx.spawn(async move |cx| {
            let answer = plan.run(packet.image, picker, directory, cancel, cx).await;
            if sender.try_send(answer).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Scroll(Input::Delivered(id, request)))
                    .await;
            }
        });
        s.job = Some(Job {
            request,
            reading,
            opened,
            stop,
            popup,
            done,
            _task: task,
        });
        s.sync(cx);
        if reading {
            self.refresh_capture_status(cx);
        }
    }

    fn resume_scroll(&mut self, notice: Notice, cx: &mut AsyncApp) {
        let Some(s) = self.scrolling.session.as_mut() else {
            return;
        };
        s.controls.notice = notice;
        s.sync(cx);
        if s.windows.hidden() && s.windows.show(cx).is_err() {
            self.leave_scroll(cx);
        }
    }

    pub(super) async fn deliver_scroll(
        &mut self,
        request: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(s) = self.scrolling.session.as_mut() else {
            return Ok(());
        };
        if s.job.as_ref().is_none_or(|j| j.request != request) {
            return Ok(());
        }
        let Some(job) = s.job.take() else {
            return Ok(());
        };
        if job.reading {
            self.refresh_capture_status(cx);
            self.ocr.schedule(&self.dispatch, cx);
        }
        let answer = job.done.try_recv().unwrap_or(Err(Notice::Failed));
        let mut pin = None;
        let mut warning = None;
        match answer {
            Err(notice) if job.opened(request) => {
                self.leave_scroll(cx);
                if notice != Notice::Normal {
                    self.receipt(Msg::SaveFailed, cx).await?;
                }
                return Ok(());
            }
            Err(notice) => {
                self.resume_scroll(notice, cx);
                return Ok(());
            }
            Ok(Outcome::Folder(folder, after_folder)) => {
                let mut note = Notice::Normal;
                if let Some(folder) = folder {
                    let mut prefs = self.profile.capture.clone();
                    prefs.directory = Some(folder);
                    note = if self.profile.save_capture(prefs, cx).await.is_ok() {
                        Notice::SavedFolder
                    } else {
                        Notice::Preferences
                    };
                    self.capture_saved(None, cx);
                }
                if job.stop.load(Ordering::Acquire) {
                    self.leave_scroll(cx);
                    return Ok(());
                }
                self.resume_scroll(note, cx);
                match after_folder {
                    AfterFolder::QuickSave if note == Notice::SavedFolder => {
                        return self.plan_scroll(Action::Finish(Output::Quick), None, cx);
                    }
                    AfterFolder::Resume => {
                        if let Some(s) = self.scrolling.session.as_mut() {
                            s.command(Action::Resume, cx);
                        }
                    }
                    _ => {}
                }
                return Ok(());
            }
            Ok(Outcome::Text) => {}
            Ok(Outcome::Image(record)) => {
                let origin = self.studio.images.origin();
                let Record {
                    kind,
                    owner,
                    document,
                    prepared,
                    warning: warn,
                    pin_copy,
                } = *record;
                warning = warn;
                if matches!(kind, Output::Edit | Output::Pin) {
                    let as_pin = kind == Output::Pin;
                    let Some(source) = origin else {
                        self.resume_scroll(Notice::Failed, cx);
                        return Ok(());
                    };
                    if !self
                        .scrolling
                        .session
                        .as_ref()
                        .is_some_and(|s| s.windows.active(cx))
                        || self
                            .show_scroll_window(
                                document,
                                as_pin,
                                source,
                                owner,
                                job.stop.clone(),
                                cx,
                            )
                            .await
                            .is_err()
                    {
                        if job.stop.load(Ordering::Acquire) {
                            self.leave_scroll(cx);
                        } else {
                            self.resume_scroll(Notice::Failed, cx);
                        }
                        return Ok(());
                    }
                    if let Some(s) = self.scrolling.session.as_mut() {
                        s.windows.gate.transfer(&job.stop);
                    }
                    if as_pin {
                        pin = origin;
                    }
                }
                if let Some((target, frame)) = pin_copy {
                    let stop = job.stop.clone();
                    warning = cx
                        .background_spawn(async move {
                            Self::copy_pinned_result(&target, &frame, Some(owner), &stop)
                        })
                        .await;
                }
                if let Some(prepared) = prepared {
                    let notice = match origin.and_then(|id| self.studio.images.begin(id)) {
                        Some(ticket) => self.finish_image_history(ticket, prepared, cx),
                        None => Some(Msg::ImageHistoryFailed),
                    };
                    warning = warning.or(notice);
                }
            }
        }
        // Hide the keyboard owner synchronously before raising the exported
        // pin. Removing it alone may reactivate a topmost source one frame later.
        if pin.is_some()
            && let Some(session) = self.scrolling.session.as_mut()
        {
            let _ = session.windows.hide(cx);
        }
        self.leave_scroll(cx);
        if let Some(origin) = pin {
            // Let the shell finish the asynchronous foreground transition
            // before placing our passive result above an always-on-top source.
            let _ = cx
                .background_spawn(async { lexift_platform::flush_compositor() })
                .await;
            self.raise_exported_pin(origin, cx);
        }
        if self
            .profile
            .record(lexift_studio_ui::SCREENSHOT, cx)
            .await
            .is_err()
        {
            warning.get_or_insert(Msg::HistorySaveFailed);
        }
        self.sync_system(None, cx);
        if let Some(warning) = warning {
            self.receipt(warning, cx).await?;
        }
        Ok(())
    }
}

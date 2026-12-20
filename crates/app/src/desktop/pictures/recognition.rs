//! All image editors and pins share one inference lane. Only request IDs
//! enter the desktop dispatcher, never pixels, output text or file names.
use super::super::publication::Target;
use super::*;
use lexift_ocr::{LocalOcr, Strategy};
use lexift_picture::recognition::{Admission, Latest, Queue, Ticket};

#[derive(Default)]
pub(super) struct Reading {
    pub(super) latest: Latest,
    queue: Queue<Work>,
    running: Option<Flight>,
}
impl Reading {
    /// A menu selection can wait behind an older result in the desktop
    /// inbox. Revoke that result when the new command is accepted. Only
    /// the original menu retains a strong reference to this reservation.
    pub(super) fn menu_choice(&self, owner: u64, menu: u64) -> (Ticket, impl Fn() + use<>) {
        let flag = Arc::new(AtomicBool::new(false));
        let weak = Arc::downgrade(&flag);
        let latest = self.latest.clone();
        let posted = std::cell::Cell::new(false);
        (Ticket::new(owner, menu, flag), move || {
            if !posted.replace(true)
                && let Some(pending) = weak.upgrade()
            {
                latest.posted(&pending);
            }
        })
    }
    pub(super) fn cancel(&mut self, window: u64, request: Option<u64>) {
        self.queue.cancel(window, request);
    }
}
impl Hub {
    pub(in crate::desktop) fn recognizing(&self) -> bool {
        self.reading.running.is_some()
    }
}

struct Work {
    job: Output,
    engine: LocalOcr,
    strategy: Strategy,
    destination: Destination,
    #[cfg(feature = "native-tests")]
    scope: save::destination::Scope,
}
enum Destination {
    Copy(Box<Target>, Option<Foreground>),
    View(Option<Foreground>),
}
struct Flight {
    ticket: Ticket,
    reply: async_channel::Receiver<Answer>,
    _task: Task<()>,
}
struct Answer {
    recognized: Result<String, Msg>,
    destination: Destination,
    #[cfg(feature = "native-tests")]
    proof: Option<Proof>,
}

#[cfg(feature = "native-tests")]
struct Proof {
    scope: save::destination::Scope,
    width: u32,
    height: u32,
    rgba: String,
}

#[cfg(feature = "native-tests")]
impl Proof {
    fn prepare(scope: save::destination::Scope, image: &Image, stop: &AtomicBool) -> Self {
        use sha2::{Digest, Sha256};
        let proof = Self {
            rgba: format!("{:x}", Sha256::digest(&image.pixels)),
            width: image.width(),
            height: image.height(),
            scope,
        };
        let ticks = match proof.scope.marker("picture-ocr-delay").ok().as_deref() {
            Some("hold") => 80,
            Some("browse") => 210,
            _ => 0,
        };
        if ticks > 0 {
            use std::io::Write;
            if let Ok(mut out) = proof.writer("picture-ocr-ready") {
                let _ = out.write_all(&[1]);
            }
            for _ in 0..ticks {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        proof
    }
    // The test profile is prevalidated by the launcher. No text, pixel
    // contents, caller-controlled paths or unbounded stream are accepted.
    fn writer(&self, name: &str) -> std::io::Result<std::fs::File> {
        use std::io::{Error, ErrorKind};
        let root = self.scope.root.as_ref().ok_or(ErrorKind::InvalidInput)?;
        let path = root.join(name);
        self.scope
            .verify(&path)
            .map_err(|_| ErrorKind::InvalidInput)?;
        let writer = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        if writer.metadata()?.len() >= 64 * 1024 {
            return Err(Error::other("proof budget exceeded"));
        }
        Ok(writer)
    }
    fn record(self, copied: bool) -> std::io::Result<()> {
        use std::io::Write;
        let mut writer = self.writer("picture-ocr.jsonl")?;
        writeln!(
            writer,
            r#"{{"width":{},"height":{},"rgba":"{}","copied":{}}}"#,
            self.width, self.height, self.rgba, copied
        )
    }
}

fn notice(error: lexift_ocr::Error) -> Msg {
    match error {
        lexift_ocr::Error::Busy => Msg::OcrBusy,
        lexift_ocr::Error::NoText => Msg::PictureNoText,
        lexift_ocr::Error::Required(_) | lexift_ocr::Error::PendingRemoval => {
            Msg::PictureOcrResources
        }
        _ => Msg::OcrFailed,
    }
}

fn unavailable(
    enabled: bool,
    resources_busy: bool,
    publishing: bool,
    valid_strategy: bool,
) -> Option<Msg> {
    if !enabled {
        Some(Msg::OcrUnavailable)
    } else if resources_busy || publishing {
        Some(Msg::OcrBusy)
    } else if !valid_strategy {
        Some(Msg::OcrFailed)
    } else {
        None
    }
}

impl Work {
    fn recognize(self) -> Answer {
        #[cfg(feature = "native-tests")]
        let mut proof = None;
        let result = self
            .job
            .render()
            .map_err(|_| Msg::OcrFailed)
            .and_then(|image| {
                #[cfg(feature = "native-tests")]
                {
                    proof = Some(Proof::prepare(self.scope, &image, &self.job.cancel));
                }
                if self.job.cancelled() {
                    return Err(Msg::OcrFailed);
                }
                let text = self
                    .engine
                    .recognize(
                        image.width(),
                        image.height(),
                        &image.pixels,
                        self.strategy,
                        &self.job.cancel,
                    )
                    .map_err(notice)?;
                if text.trim().is_empty() {
                    return Err(Msg::PictureNoText);
                }
                Ok(text)
            });
        lexift_annotation::clear_render_cache();
        Answer {
            recognized: result,
            destination: self.destination,
            #[cfg(feature = "native-tests")]
            proof,
        }
    }
}

impl Desktop {
    pub(in crate::desktop) fn refresh_picture_ocr(&self, cx: &mut AsyncApp) {
        let enabled = self.profile.saved.ocr_enabled();
        for entry in self.pictures.entries.values() {
            if let Some(owner) = view(entry.handle, cx) {
                owner.update(cx, |editor, cx| {
                    if editor.output_enabled(OutputKind::Ocr) != enabled {
                        editor.set_output_enabled(OutputKind::Ocr, enabled, cx);
                    }
                });
            }
        }
    }

    fn settle_recognition(&self, ticket: &Ticket, outcome: Outcome, cx: &mut AsyncApp) -> bool {
        let Some(entry) = self.pictures.entries.get(&ticket.window) else {
            return false;
        };
        let Some(owner) = view(entry.handle, cx) else {
            return false;
        };
        entry
            .handle
            .update(cx, |_, window, cx| {
                owner.update(cx, |editor, cx| {
                    editor.finish_output(ticket.request, outcome, window, cx)
                })
            })
            .unwrap_or(false)
    }

    fn start_recognition(&mut self, ticket: Ticket, work: Work, cx: &mut AsyncApp) {
        let (sender, reply) = async_channel::bounded(1);
        let dispatch = self.dispatch.clone();
        let message = Input::Recognized(ticket.window, ticket.request);
        let task = cx.spawn(async move |cx| {
            let answer = cx.background_spawn(async move { work.recognize() }).await;
            if sender.try_send(answer).is_ok() {
                let _ = dispatch.send(ActionRequest::Pictures(message)).await;
            }
        });
        self.pictures.reading.running = Some(Flight {
            ticket,
            reply,
            _task: task,
        });
        self.refresh_capture_status(cx);
    }

    /// Keep the initiating foreground, or its own temporary pin menu.
    /// A sibling's menu or an unrelated window cannot inherit the write.
    fn recognition_writer(
        &self,
        id: u64,
        expected: Option<Foreground>,
        cx: &mut AsyncApp,
    ) -> Option<Foreground> {
        let owner = expected?;
        let current = Foreground::capture()?;
        if current == owner {
            return Some(owner);
        }
        let menu = self
            .pictures
            .menu
            .as_ref()
            .filter(|m| m.owner == id && m.foreground == Some(owner))?;
        let focused = menu
            .handle
            .update(cx, |_, w, _| {
                NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            })
            .ok()?;
        (focused && Foreground::capture() == Some(current)).then_some(current)
    }

    pub(super) async fn recognize_picture(
        &mut self,
        id: u64,
        job: Output,
        guard: CopyGuard,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let ticket = Ticket::new(id, job.id, job.cancel.clone());
        if !self.pictures.reading.latest.allows(&ticket) {
            self.settle_recognition(&ticket, Outcome::Cancelled, cx);
            return Ok(());
        }
        let strategy = self.ocr_strategy();
        let rejection = unavailable(
            self.profile.saved.ocr_enabled(),
            self.ocr.resources_busy,
            self.pictures.output,
            strategy.is_ok(),
        );
        if let Some(message) = rejection {
            if self.settle_recognition(&ticket, Outcome::Cancelled, cx) {
                self.receipt(message, cx).await?;
            }
            return Ok(());
        }
        let destination = if job.kind == OutputKind::ViewText {
            Destination::View(guard.foreground)
        } else {
            Destination::Copy(
                Box::new(Target::with_version(
                    &self.profile,
                    &self.automatic,
                    guard.version,
                )),
                guard.foreground,
            )
        };
        let work = Work {
            job,
            engine: self.profile.ocr.clone(),
            strategy: strategy?,
            destination,
            #[cfg(feature = "native-tests")]
            scope: save::destination::Scope::new(&self.profile),
        };
        match self.pictures.reading.queue.submit(ticket, work) {
            Admission::Start(ticket, work) => self.start_recognition(ticket, work, cx),
            Admission::Queued { retired: Some(old) } => {
                self.settle_recognition(&old, Outcome::Cancelled, cx);
            }
            Admission::Queued { retired: None } | Admission::Duplicate => {}
        }
        Ok(())
    }

    pub(super) async fn recognition_ready(
        &mut self,
        id: u64,
        request: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(flight) = self
            .pictures
            .reading
            .running
            .take_if(|f| f.ticket.matches(id, Some(request)))
        else {
            return Ok(());
        };
        let ticket = flight.ticket;
        self.ocr.schedule(&self.dispatch, cx);
        if let Some((next, work)) = self.pictures.reading.queue.returned(&ticket) {
            self.start_recognition(next, work, cx);
        } else {
            self.refresh_capture_status(cx);
        }
        let current = self.pictures.reading.latest.allows(&ticket)
            && self
                .pictures
                .entries
                .get(&id)
                .and_then(|entry| view(entry.handle, cx))
                .and_then(|editor| cx.update(|cx| editor.read(cx).pending_output(request)))
                .is_some();
        let Ok(answer) = flight.reply.try_recv() else {
            if self.settle_recognition(&ticket, Outcome::Cancelled, cx) && current {
                self.receipt(Msg::OcrFailed, cx).await?;
            }
            return Ok(());
        };
        let mut display = None;
        let mut feedback = None;
        if current {
            match (answer.recognized, answer.destination) {
                (Err(problem), _) => feedback = Some(problem),
                (Ok(text), Destination::View(foreground)) => {
                    display = foreground.map(|owner| (owner, text));
                }
                (Ok(text), Destination::Copy(target, expected)) => {
                    if let Some(owner) = self.recognition_writer(id, expected, cx) {
                        let active = ticket.clone();
                        let latest = self.pictures.reading.latest.clone();
                        let copied = cx
                            .background_spawn(async move {
                                target
                                    .copy_text(&text, || {
                                        latest.allows(&active)
                                            && Foreground::capture() == Some(owner)
                                    })
                                    .is_ok()
                            })
                            .await;
                        if copied || Foreground::capture() == Some(owner) {
                            feedback = Some(if copied {
                                Msg::CopySucceeded
                            } else {
                                Msg::CopyFailed
                            });
                        }
                    }
                }
            }
        }
        #[cfg(feature = "native-tests")]
        if let Some(proof) = answer.proof {
            let copied = feedback == Some(Msg::CopySucceeded);
            let _ = cx
                .background_spawn(async move { proof.record(copied) })
                .await;
        }
        let result = if feedback == Some(Msg::CopySucceeded) || display.is_some() {
            Outcome::Done
        } else {
            Outcome::Cancelled
        };
        if !current || !self.pictures.reading.latest.allows(&ticket) {
            self.settle_recognition(&ticket, Outcome::Cancelled, cx);
            return Ok(());
        }
        if !self.settle_recognition(&ticket, result, cx) {
            return Ok(());
        }
        if let Some((owner, text)) = display
            && Foreground::capture() == Some(owner)
        {
            let monitor = Monitor::at_cursor()?;
            if self
                .open_result(lexift_ocr_ui::View::Ready(text), monitor, cx)
                .await
                .is_err()
            {
                feedback = Some(Msg::OcrFailed);
            }
        }
        if let Some(message) = feedback {
            self.receipt(message, cx).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Msg, notice, unavailable};
    use lexift_ocr::{Error, Pack};

    #[test]
    fn an_accepted_menu_reserves_ocr_once_and_an_expired_menu_cannot_replace_it() {
        use super::{Arc, AtomicBool, Reading, Ticket};
        let reading = Reading::default();
        let first = Arc::new(AtomicBool::new(false));
        let prior = Ticket::new(6, 2, first.clone());
        reading.latest.posted(&first);
        let (gone, stale) = reading.menu_choice(7, 13);
        drop(gone);
        stale();
        assert!(reading.latest.allows(&prior));
        let (menu, post) = reading.menu_choice(9, 21);
        assert!(reading.latest.allows(&prior));
        post();
        assert!(!reading.latest.allows(&prior));
        assert!(reading.latest.allows(&menu));
        let fresh = Arc::new(AtomicBool::new(false));
        let next = Ticket::new(9, 3, fresh.clone());
        reading.latest.posted(&fresh);
        post();
        assert!(!reading.latest.allows(&menu));
        assert!(reading.latest.allows(&next));
    }

    #[test]
    fn picture_recognition_checks_resource_and_publication_ownership_before_start() {
        assert_eq!(unavailable(true, false, false, true), None);
        assert_eq!(
            unavailable(false, false, false, true),
            Some(Msg::OcrUnavailable)
        );
        assert_eq!(unavailable(true, true, false, true), Some(Msg::OcrBusy));
        assert_eq!(unavailable(true, false, true, true), Some(Msg::OcrBusy));
        assert_eq!(unavailable(true, false, false, false), Some(Msg::OcrFailed));
        for error in [
            Error::Required(Pack::Base),
            Error::Required(Pack::Korean),
            Error::PendingRemoval,
        ] {
            assert_eq!(notice(error), Msg::PictureOcrResources);
        }
        assert_eq!(notice(Error::Busy), Msg::OcrBusy);
        assert_eq!(notice(Error::NoText), Msg::PictureNoText);
        assert_eq!(notice(Error::Runtime), Msg::OcrFailed);
    }
}

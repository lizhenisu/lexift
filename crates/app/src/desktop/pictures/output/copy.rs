//! Serialize full-resolution image copies without stalling the desktop.
//! A cancelled render can still be winding down. Keep its worker until it
//! acknowledges cancellation, with room for just one live replacement.
use super::*;
use lexift_picture::recognition::{Admission, Queue, Ticket};

#[derive(Default)]
pub(in crate::desktop::pictures) struct Copies {
    queue: Queue<Work>,
    worker: Option<Flight>,
    current: Option<Request>,
}

struct Request {
    ticket: Ticket,
    origin: images::Origin,
    history: Option<images::Ticket>,
}

struct Flight {
    ticket: Ticket,
    answer: async_channel::Receiver<Result<Receipt, Error>>,
    _task: Task<()>,
    _shutdown: Subscription,
}

struct Receipt {
    notice: Msg,
    history: Option<Result<images::Prepared, images::Error>>,
}

struct Work {
    job: Output,
    history: Option<Kind>,
    automatic: Option<Target>,
    #[cfg(feature = "native-tests")]
    scope: save::destination::Scope,
    #[cfg(not(feature = "native-tests"))]
    guard: CopyGuard,
}

impl CopyGuard {
    pub(in crate::desktop::pictures) fn version() -> Option<u32> {
        #[cfg(not(feature = "native-tests"))]
        {
            lexift_platform::clipboard::version()
        }
        #[cfg(feature = "native-tests")]
        {
            None
        }
    }

    /// The foreground while choosing a command is the menu. Its prior
    /// target is the foreground that must still own the result.
    pub(in crate::desktop::pictures) fn menu(
        event: PinMenuEvent,
        target: Option<Foreground>,
        focused: bool,
        version: impl FnOnce() -> Option<u32>,
    ) -> Self {
        if let PinMenuEvent::Choose(ui::PinCommand::Output(kind)) = event
            && focused
        {
            Self::input(kind, false, || target, version)
        } else {
            Self::default()
        }
    }

    pub(in crate::desktop::pictures) fn capture(job: &Output, window: &Window, cx: &App) -> Self {
        let copy_pin = job.kind == OutputKind::Pin
            && job.snapshot.origin() == Origin::LongCapture
            && cx
                .global::<lexift_capture_settings::CaptureStatus>()
                .saved
                .pin_copy;
        Self::input(
            job.kind,
            copy_pin,
            || {
                if job.kind.saves() {
                    // Do not adopt another application's foreground on a late
                    // editor callback. Passive pins use the menu path above.
                    let native = NativeWindow::from_window(window).ok()?;
                    save::active_owner(Foreground::of_window(&native), Foreground::capture)
                } else {
                    Foreground::capture()
                }
            },
            Self::version,
        )
    }

    fn input(
        kind: OutputKind,
        copy_pin: bool,
        owner: impl FnOnce() -> Option<Foreground>,
        version: impl FnOnce() -> Option<u32>,
    ) -> Self {
        if !kind.saves()
            && !matches!(
                kind,
                OutputKind::Copy | OutputKind::Ocr | OutputKind::ViewText | OutputKind::Pin
            )
        {
            return Self::default();
        }
        let copy_pin = kind == OutputKind::Pin && copy_pin;
        let writes = matches!(kind, OutputKind::Copy | OutputKind::Ocr) || copy_pin;
        Self {
            foreground: owner(),
            version: if writes {
                version().filter(|&n| n != 0)
            } else {
                None
            },
            copy_pin,
        }
    }
}

impl Work {
    fn copy(self) -> Result<Receipt, Error> {
        let frame = Arc::new(self.job.render()?);
        if self.job.cancelled() {
            return Err(Error::Cancelled);
        }
        self.publish(&frame)?;
        // A completed copy hands off the same pixels as the clipboard. The
        // optional writer has a separate lifetime from this window.
        let notice = self
            .automatic
            .and_then(|target| target.enqueue_auto_save(&frame, false))
            .unwrap_or(Msg::ImageCopySucceeded);
        let history = self.history.map(|kind| {
            images::Prepared::new(
                kind,
                self.job.snapshot,
                frame,
                !self.job.include_annotations,
                &self.job.cancel,
            )
        });
        Ok(Receipt { notice, history })
    }

    #[cfg(feature = "native-tests")]
    fn publish(&self, frame: &Image) -> Result<(), Error> {
        let path = fixture::copy_path(&self.scope, &self.job.cancel)?;
        SaveTarget::new_file(path, lexift_picture::ImageFormat::Png)?
            .save(frame, &self.job.cancel)
            .map(drop)
    }

    #[cfg(not(feature = "native-tests"))]
    fn publish(&self, frame: &Image) -> Result<(), Error> {
        use lexift_platform::clipboard;
        let version = self.guard.version.ok_or(Error::Conflict)?;
        let owner = self.guard.foreground.ok_or(Error::Conflict)?;
        let bytes =
            lexift_picture::encode(frame, lexift_picture::ImageFormat::Png, &self.job.cancel)?;
        clipboard::write_image_if_checked(
            version,
            frame.width(),
            frame.height(),
            &frame.pixels,
            &bytes,
            || !self.job.cancelled() && Foreground::capture() == Some(owner),
        )
        .map(|_| ())
        .map_err(|failure| match failure {
            clipboard::Error::Busy => Error::Busy,
            clipboard::Error::Changed => Error::Conflict,
            _ => Error::Write,
        })
    }
}

async fn forward(
    dispatch: Dispatch,
    finished: Input,
    sender: async_channel::Sender<Result<Receipt, Error>>,
    outcome: Result<Receipt, Error>,
) {
    if sender.try_send(outcome).is_ok() {
        let _ = dispatch.send(ActionRequest::Pictures(finished)).await;
    }
}

impl Copies {
    pub(super) fn owns(&self, id: u64, request: u64) -> bool {
        self.current
            .as_ref()
            .is_some_and(|active| active.ticket.matches(id, Some(request)))
    }

    fn cancel(&mut self, id: u64, request: Option<u64>) -> Option<Request> {
        self.queue.cancel(id, request);
        let active = self
            .current
            .take_if(|active| active.ticket.matches(id, request))?;
        active.ticket.cancel();
        Some(active)
    }
}

impl Desktop {
    pub(in crate::desktop::pictures) fn cancel_picture_copy(
        &mut self,
        id: u64,
        request: Option<u64>,
        cx: &mut AsyncApp,
    ) {
        if let Some(old) = self.pictures.copying.cancel(id, request) {
            if let Some(history) = old.history {
                self.studio.images.cancel(history);
            }
            self.pictures.output = false;
            self.history_images_changed(cx);
        }
    }

    // A window sets its own flag even when the desktop inbox is full.
    // Reconcile it before accepting work and before consuming any result.
    pub(super) fn retire_cancelled_copy(&mut self, cx: &mut AsyncApp) {
        if let Some(active) = self.pictures.copying.current.as_ref()
            && active.ticket.cancelled()
        {
            self.cancel_picture_copy(active.ticket.window, Some(active.ticket.request), cx);
        }
    }

    pub(super) fn begin_picture_copy(
        &mut self,
        id: u64,
        entry: Entry,
        job: Output,
        _guard: CopyGuard,
        cx: &mut AsyncApp,
    ) {
        let ticket = Ticket::new(id, job.id, job.cancel.clone());
        let history = self.studio.images.begin(entry.source.origin);
        let automatic = (job.snapshot.origin() == Origin::LongCapture
            && self.profile.capture.auto_save)
            .then(|| Target::with_version(&self.profile, &self.automatic, None));
        let work = Work {
            job,
            history: history.map(|_| entry.source.kind),
            automatic,
            #[cfg(feature = "native-tests")]
            scope: save::destination::Scope::new(&self.profile),
            #[cfg(not(feature = "native-tests"))]
            guard: _guard,
        };
        let admission = self.pictures.copying.queue.submit(ticket.clone(), work);
        if matches!(admission, Admission::Duplicate) {
            if let Some(history) = history {
                self.studio.images.cancel(history);
            }
            return;
        }
        self.pictures.copying.current = Some(Request {
            ticket,
            origin: entry.source.origin,
            history,
        });
        self.pictures.output = true;
        self.history_images_changed(cx);
        if let Admission::Start(ticket, work) = admission {
            self.launch_copy(ticket, work, cx);
        }
    }

    fn launch_copy(&mut self, ticket: Ticket, work: Work, cx: &mut AsyncApp) {
        let (sender, answer) = async_channel::bounded(1);
        let (retired, completion) = async_channel::bounded(1);
        let dispatch = self.dispatch.clone();
        let finished = Input::Copied(ticket.window, ticket.request);
        let task = cx.background_spawn(async move {
            let outcome = work.copy();
            lexift_annotation::clear_render_cache();
            // Quit observers run after windows have been removed. They
            // cannot depend on the desktop receiving another message.
            let _ = retired.try_send(());
            forward(dispatch, finished, sender, outcome).await;
        });
        let stop = ticket.clone();
        let shutdown = cx.update(|cx| {
            cx.on_app_quit(move |_| {
                stop.cancel();
                let completion = completion.clone();
                async move {
                    let _ = completion.recv().await;
                }
            })
        });
        self.pictures.copying.worker = Some(Flight {
            ticket,
            answer,
            _task: task,
            _shutdown: shutdown,
        });
    }

    pub(in crate::desktop::pictures) async fn picture_copied(
        &mut self,
        id: u64,
        request: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(flight) = self
            .pictures
            .copying
            .worker
            .take_if(|f| f.ticket.matches(id, Some(request)))
        else {
            return Ok(());
        };
        self.retire_cancelled_copy(cx);
        if let Some((next, work)) = self.pictures.copying.queue.returned(&flight.ticket) {
            self.launch_copy(next, work, cx);
        }
        let Some(current) = self
            .pictures
            .copying
            .current
            .take_if(|p| p.ticket.matches(id, Some(request)))
        else {
            return Ok(());
        };
        self.pictures.output = false;
        let owner = self
            .pictures
            .entries
            .get(&id)
            .filter(|entry| entry.source.origin == current.origin)
            .and_then(|entry| view(entry.handle, cx).map(|owner| (entry.handle, owner)))
            .filter(|(_, owner)| {
                !current.ticket.cancelled()
                    && cx.update(|cx| {
                        owner
                            .read(cx)
                            .pending_output(request)
                            .is_some_and(|job| job.kind == OutputKind::Copy)
                    })
            });
        let Some((handle, owner)) = owner else {
            if let Some(history) = current.history {
                self.studio.images.cancel(history);
            }
            self.history_images_changed(cx);
            return Ok(());
        };
        let answer = flight.answer.try_recv().unwrap_or(Err(Error::Cancelled));
        let (outcome, message) = match answer {
            Ok(receipt) => {
                let warning = current.history.and_then(|ticket| {
                    self.finish_image_history(
                        ticket,
                        receipt.history.unwrap_or(Err(images::Error::Invalid)),
                        cx,
                    )
                });
                (
                    Outcome::Done,
                    publication_notice(Some(receipt.notice), warning),
                )
            }
            Err(error) => {
                if let Some(history) = current.history {
                    self.studio.images.cancel(history);
                }
                if error == Error::Cancelled {
                    (Outcome::Cancelled, None)
                } else {
                    // Passive image pins have no editor feedback row.
                    let message = cx.update(|cx| {
                        (!owner.read(cx).editing() && owner.read(cx).pin_id().is_some()).then_some(
                            match error {
                                Error::Conflict => Msg::SourceChanged,
                                Error::Busy => Msg::ClipboardBusy,
                                _ => Msg::CopyFailed,
                            },
                        )
                    });
                    (Outcome::Failed(error), message)
                }
            }
        };
        self.history_images_changed(cx);
        let accepted = handle
            .update(cx, |_, w, cx| {
                owner.update(cx, |editor, cx| {
                    editor.finish_output(request, outcome, w, cx)
                })
            })
            .unwrap_or(false);
        if accepted && let Some(message) = message {
            self.receipt(message, cx).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

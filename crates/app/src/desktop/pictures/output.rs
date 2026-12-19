use super::super::publication::Target;
use super::*;

struct Delivery(Outcome, Option<Arc<Image>>, Option<Msg>);

fn history_notice(result: Result<images::Admission, images::Error>) -> Option<Msg> {
    match result {
        Ok(images::Admission::TooLarge) | Err(images::Error::TooLarge) => {
            Some(Msg::ImageHistoryFull)
        }
        Err(images::Error::Invalid) => Some(Msg::ImageHistoryFailed),
        Ok(images::Admission::Accepted | images::Admission::Stale)
        | Err(images::Error::Cancelled) => None,
    }
}

fn publication_notice(primary: Option<Msg>, history: Option<Msg>) -> Option<Msg> {
    match primary {
        None | Some(Msg::ImageCopySucceeded | Msg::SaveSucceeded) => history.or(primary),
        _ => primary,
    }
}

impl Desktop {
    // This side effect only runs after a pin has been installed. A failed
    // copy or auto-save must never undo the successful pin or report success.
    pub(in crate::desktop) fn copy_pinned_result(
        target: &Target,
        frame: &Arc<Image>,
        owner: Option<Foreground>,
        stop: &AtomicBool,
    ) -> Option<Msg> {
        let live =
            || owner.is_some() && Foreground::capture() == owner && !stop.load(Ordering::Acquire);
        if target.copy_image(frame, stop, live).is_err() {
            Some(Msg::PinCopyFailed)
        } else {
            target.enqueue_auto_save(frame, true)
        }
    }

    pub(super) async fn picture_output(
        &mut self,
        id: u64,
        request: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(entry) = self.pictures.entries.get(&id).copied() else {
            return Ok(());
        };
        let Some(owner) = view(entry.handle, cx) else {
            return Ok(());
        };
        let Some(job) = cx.update(|cx| owner.read(cx).pending_output(request)) else {
            return Ok(());
        };
        if self.pictures.output {
            entry.handle.update(cx, |_, window, cx| {
                owner.update(cx, |e, cx| {
                    e.finish_output(request, Outcome::Failed(Error::Busy), window, cx)
                })
            })?;
            return Ok(());
        }
        if job.kind.saves() {
            self.begin_picture_save(id, entry, job, cx);
            return Ok(());
        }
        self.pictures.output = true;
        self.history_images_changed(cx);
        let ticket = if matches!(job.kind, OutputKind::Ocr | OutputKind::Folder) {
            None
        } else {
            self.studio.images.begin(entry.source.origin)
        };
        let work = self.publish_picture(entry.source, job.clone(), cx).await;
        let mut receipt = None;
        let result = match work {
            Ok(Delivery(outcome, image, notice)) => {
                let history = match (ticket, image) {
                    (Some(ticket), Some(image)) => {
                        self.record_picture(
                            ticket,
                            entry.source.kind,
                            job.snapshot,
                            image,
                            !job.include_annotations,
                            cx,
                        )
                        .await
                    }
                    (Some(ticket), None) => {
                        self.studio.images.cancel(ticket);
                        None
                    }
                    (None, Some(_)) => Some(Msg::ImageHistoryFailed),
                    (None, None) => None,
                };
                receipt = publication_notice(notice, history);
                outcome
            }
            Err(error) => {
                if let Some(ticket) = ticket {
                    self.studio.images.cancel(ticket);
                }
                match error {
                    Error::Cancelled => Outcome::Cancelled,
                    error => Outcome::Failed(error),
                }
            }
        };
        let completed = matches!(result, Outcome::Done);
        self.pictures.output = false;
        self.history_images_changed(cx);
        let accepted = entry
            .handle
            .update(cx, |_, window, cx| {
                owner.update(cx, |editor, cx| {
                    editor.finish_output(request, result, window, cx)
                })
            })
            .unwrap_or(false);
        if accepted
            && completed
            && let Some(notice) = receipt
        {
            self.receipt(notice, cx).await?;
        }
        Ok(())
    }

    pub(super) async fn record_picture(
        &mut self,
        ticket: images::Ticket,
        kind: Kind,
        snapshot: Snapshot,
        image: Arc<Image>,
        hidden: bool,
        cx: &mut AsyncApp,
    ) -> Option<Msg> {
        let prepared = cx
            .background_spawn(async move {
                images::Prepared::new(kind, snapshot, image, hidden, &AtomicBool::new(false))
            })
            .await;
        self.finish_image_history(ticket, prepared, cx)
    }

    pub(in crate::desktop) fn finish_image_history(
        &mut self,
        ticket: images::Ticket,
        prepared: Result<images::Prepared, images::Error>,
        cx: &mut AsyncApp,
    ) -> Option<Msg> {
        let result = match prepared {
            Ok(record) => Ok(self.studio.images.complete(ticket, record)),
            Err(error) => {
                self.studio.images.cancel(ticket);
                Err(error)
            }
        };
        self.history_images_changed(cx);
        history_notice(result)
    }

    async fn publish_picture(
        &mut self,
        source: Identity,
        job: Output,
        cx: &mut AsyncApp,
    ) -> Result<Delivery, Error> {
        if job.kind == OutputKind::Folder
            || job.kind == OutputKind::Quick && self.profile.capture.directory.is_none()
        {
            let selected = save::destination::Scope::new(&self.profile)
                .select(cx)
                .await?;
            if job.cancelled() {
                return Err(Error::Cancelled);
            }
            let Some(folder) = selected else {
                return Ok(Delivery(Outcome::Cancelled, None, None));
            };
            let mut prefs = self.profile.capture.clone();
            prefs.directory = Some(folder.into());
            self.profile
                .save_capture(prefs, cx)
                .await
                .map_err(|_| Error::Write)?;
            self.capture_saved(None, cx);
            if job.kind == OutputKind::Folder {
                return Ok(Delivery(Outcome::Done, None, None));
            }
        }
        let active = Foreground::capture();
        let mut receipt = None;
        // A retained long-image history entry or an ordinary pin has its own
        // output semantics. Only a live long-capture editor opt-in applies.
        let long_editor = job.snapshot.origin() == Origin::LongCapture;
        let auto_save =
            (job.kind == OutputKind::Copy && long_editor && self.profile.capture.auto_save)
                .then(|| Target::still(&self.profile, &self.automatic));
        let pin_copy =
            (job.kind == OutputKind::Pin && long_editor && self.profile.capture.pin_copy)
                .then(|| Target::still(&self.profile, &self.automatic));
        #[cfg(not(feature = "native-tests"))]
        let stamp = (job.kind == OutputKind::Copy)
            .then(lexift_platform::clipboard::version)
            .flatten();
        let render = job.clone();
        let image = Arc::new(cx.background_spawn(async move { render.render() }).await?);
        if job.cancelled() {
            return Err(Error::Cancelled);
        }
        match job.kind {
            OutputKind::Pin => {
                let document = job.snapshot.reopen(Origin::Pin)?;
                self.mount_picture(document, true, !job.include_annotations, source, cx)
                    .await
                    .map_err(|e| e.downcast::<Error>().unwrap_or(Error::Render))?;
                if let Some(target) = pin_copy {
                    let frame = image.clone();
                    let stop = job.cancel;
                    receipt = cx
                        .background_spawn(async move {
                            Self::copy_pinned_result(&target, &frame, active, &stop)
                        })
                        .await;
                }
            }
            OutputKind::Save | OutputKind::SaveAs | OutputKind::Folder => {
                return Err(Error::InvalidAction);
            }
            OutputKind::Quick => {
                let frame = image.clone();
                let target = Target::still(&self.profile, &self.automatic);
                receipt = Some(Msg::SaveSucceeded);
                let cancel = job.cancel;
                cx.background_spawn(async move {
                    target
                        .quick(&frame, &cancel, || {
                            active.is_some()
                                && Foreground::capture() == active
                                && !cancel.load(Ordering::Acquire)
                        })
                        .map_err(|_| Error::Write)
                })
                .await?;
            }
            OutputKind::Copy => {
                let cancel = job.cancel.clone();
                let frame = image.clone();
                #[cfg(feature = "native-tests")]
                let path = self
                    .profile
                    .evidence
                    .as_ref()
                    .ok_or(Error::InvalidSource)?
                    .join("copied.png");
                cx.background_spawn(async move {
                    #[cfg(feature = "native-tests")]
                    {
                        SaveTarget::new_file(path, lexift_picture::ImageFormat::Png)?
                            .save(&frame, &cancel)
                            .map(|_| ())
                    }
                    #[cfg(not(feature = "native-tests"))]
                    {
                        let bytes = lexift_picture::encode(
                            &frame,
                            lexift_picture::ImageFormat::Png,
                            &cancel,
                        )?;
                        lexift_platform::clipboard::write_image_if_checked(
                            stamp.ok_or(Error::Conflict)?,
                            frame.width(),
                            frame.height(),
                            &frame.pixels,
                            &bytes,
                            || {
                                active.is_some()
                                    && Foreground::capture() == active
                                    && !cancel.load(Ordering::Acquire)
                            },
                        )
                        .map(|_| ())
                        .map_err(|failure| match failure {
                            lexift_platform::clipboard::Error::Busy => Error::Busy,
                            lexift_platform::clipboard::Error::Changed => Error::Conflict,
                            _ => Error::Write,
                        })
                    }
                })
                .await?;
                receipt = auto_save
                    .and_then(|target| target.enqueue_auto_save(&image, false))
                    .or(Some(Msg::ImageCopySucceeded));
            }
            OutputKind::Ocr => {
                if !self.profile.saved.ocr_enabled() || self.ocr.resources_busy {
                    return Err(Error::Busy);
                }
                let engine = self.profile.ocr.clone();
                let strategy = self.ocr_strategy().map_err(|_| Error::InvalidAction)?;
                let stop = job.cancel.clone();
                let text = cx
                    .background_spawn(async move {
                        engine.recognize(
                            image.width(),
                            image.height(),
                            &image.pixels,
                            strategy,
                            &stop,
                        )
                    })
                    .await;
                self.ocr.schedule(&self.dispatch, cx);
                if job.cancelled() || active.is_none() || Foreground::capture() != active {
                    return Err(Error::Cancelled);
                }
                let text = text.map_err(|_| Error::InvalidSource)?;
                if text.trim().is_empty() {
                    return Err(Error::InvalidSource);
                }
                let monitor = Monitor::at_cursor().map_err(|_| Error::Render)?;
                self.open_result(lexift_ocr_ui::View::Ready(text), monitor, cx)
                    .await
                    .map_err(|_| Error::Render)?;
                return Ok(Delivery(Outcome::Done, None, None));
            }
        }
        Ok(Delivery(Outcome::Done, Some(image), receipt))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Msg, history_notice,
        images::{Admission, Error},
        publication_notice,
    };

    #[test]
    fn image_history_reports_partial_failure_without_overriding_an_output_problem() {
        for result in [
            Ok(Admission::Accepted),
            Ok(Admission::Stale),
            Err(Error::Cancelled),
        ] {
            assert_eq!(history_notice(result), None);
        }
        for result in [Ok(Admission::TooLarge), Err(Error::TooLarge)] {
            let failure = history_notice(result);
            assert_eq!(failure, Some(Msg::ImageHistoryFull));
            for success in [
                None,
                Some(Msg::ImageCopySucceeded),
                Some(Msg::SaveSucceeded),
            ] {
                assert_eq!(publication_notice(success, failure), failure);
                assert_eq!(publication_notice(success, None), success);
            }
            for prior in [
                Msg::AutoSaveBusy,
                Msg::PinCopyFailed,
                Msg::PinAutoSaveFailed,
            ] {
                assert_eq!(publication_notice(Some(prior), failure), Some(prior));
            }
        }
        assert_eq!(
            history_notice(Err(Error::Invalid)),
            Some(Msg::ImageHistoryFailed)
        );
    }
}

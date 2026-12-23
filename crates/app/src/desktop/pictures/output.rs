use super::super::publication::Target;
use super::*;

mod copy;
pub(super) use copy::Copies;

#[cfg(feature = "native-tests")]
mod fixture;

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
        guard: CopyGuard,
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
        self.retire_cancelled_copy(cx);
        // The UI revokes the old request even when the desktop queue is
        // saturated. Only a verified replacement from that owner may retire it.
        self.retire_replaced_save(id, request, cx);
        if self.pictures.copying.owns(id, request) {
            return Ok(());
        }
        if job.kind.recognizes() {
            return self.recognize_picture(id, job, guard, cx).await;
        }
        if job.kind.saves() {
            // An unfocused menu, a retired editor or a new foreground owner
            // cannot grant a pending save permission to display a preview.
            let Some(front) = save::active_owner(guard.foreground, Foreground::capture) else {
                entry.handle.update(cx, |_, window, cx| {
                    owner.update(cx, |e, cx| {
                        e.finish_output(request, Outcome::Cancelled, window, cx)
                    })
                })?;
                return Ok(());
            };
            if !self.pictures.output {
                self.begin_picture_save(id, entry, job, front, cx);
                return Ok(());
            }
        }
        if self.pictures.output {
            entry.handle.update(cx, |_, window, cx| {
                owner.update(cx, |e, cx| {
                    e.finish_output(request, Outcome::Failed(Error::Busy), window, cx)
                })
            })?;
            return Ok(());
        }
        if job.kind == OutputKind::Copy {
            self.begin_picture_copy(id, entry, job, guard, cx);
            return Ok(());
        }
        self.pictures.output = true;
        self.history_images_changed(cx);
        let ticket = if job.kind == OutputKind::Folder {
            None
        } else {
            self.studio.images.begin(entry.source.origin)
        };
        let work = self
            .publish_picture(entry.source, job.clone(), guard, cx)
            .await;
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
        guard: CopyGuard,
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
        let pin_copy = (job.kind == OutputKind::Pin
            && long_editor
            && guard.copy_pin
            && self.profile.capture.pin_copy)
            .then(|| Target::with_version(&self.profile, &self.automatic, guard.version));
        let render = job.clone();
        let image = Arc::new(cx.background_spawn(async move { render.render() }).await?);
        if job.cancelled() {
            return Err(Error::Cancelled);
        }
        match job.kind {
            OutputKind::Pin => {
                let document = job.snapshot.reopen(Origin::Pin)?;
                let owner = guard.foreground.ok_or(Error::Stale)?;
                let transfer = display::Transfer::new(owner, job.cancel.clone());
                self.mount_bound_picture(
                    document,
                    true,
                    !job.include_annotations,
                    source,
                    Some(transfer),
                    cx,
                )
                .await
                .map_err(|e| e.downcast::<Error>().unwrap_or(Error::Render))?;
                if let Some(target) = pin_copy {
                    let frame = image.clone();
                    let stop = job.cancel;
                    receipt = cx
                        .background_spawn(async move {
                            Self::copy_pinned_result(&target, &frame, guard.foreground, &stop)
                        })
                        .await;
                }
            }
            OutputKind::Save
            | OutputKind::Copy
            | OutputKind::SaveAs
            | OutputKind::Folder
            | OutputKind::Ocr
            | OutputKind::ViewText => {
                return Err(Error::InvalidAction);
            }
            OutputKind::Quick => {
                let frame = image.clone();
                let target = Target::with_version(&self.profile, &self.automatic, None);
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

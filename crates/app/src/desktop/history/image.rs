use super::super::pictures::save::Picker;
use super::*;
use lexift_history::images::{Admission, Error as AssetError, Prepared};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

static WRITERS: AtomicUsize = AtomicUsize::new(0);
type Preview = Rc<Cell<Option<Handle>>>;
type Updated = Rc<RefCell<Option<Prepared>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Closed,
    Browse,
    Full,
}

impl Access {
    fn for_workflow(blocked: bool, editing: bool, selecting: bool) -> Self {
        if blocked || selecting {
            Self::Closed
        } else if editing {
            Self::Browse
        } else {
            Self::Full
        }
    }
}

// The dispatcher can be waiting on a different window when the click arrives.
// Never use a version observed after that wait as permission to replace data.
#[derive(Clone, Copy)]
pub(in crate::desktop) struct Request {
    event: ImageEvent,
    stamp: Option<u32>,
}

#[cfg(not(feature = "native-tests"))]
use lexift_platform::clipboard::version;
// The isolated receiver accepts a single write into a new fixture file. It
// has no system clipboard and never observes a user's sequence number.
#[cfg(feature = "native-tests")]
const fn version() -> Option<u32> {
    Some(1)
}

impl Request {
    fn capture(event: ImageEvent, read: impl FnOnce() -> Option<u32>) -> Self {
        let stamp = if matches!(event, ImageEvent::Copy(_)) {
            read().filter(|&v| v != 0)
        } else {
            None
        };
        Self { event, stamp }
    }

    fn verify(self, read: impl FnOnce() -> Option<u32>) -> Result<(), Failure> {
        if matches!(self.event, ImageEvent::Copy(_)) {
            let expected = self.stamp.ok_or(Failure::Clipboard)?;
            if !lexift_platform::clipboard::version_matches(expected, read()) {
                return Err(Failure::Changed);
            }
        }
        Ok(())
    }
}

pub(super) struct Output {
    old: Ticket,
    request: Ticket,
    cancel: Arc<AtomicBool>,
    dialog: Option<Preview>,
    resized: Updated,
    _task: Task<()>,
}
impl Drop for Output {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

// Publishing a file may change the output dimensions, but must not replace
// the editable source or store the JPEG background in the history.
async fn save_image(
    picker: Picker,
    asset: Prepared,
    cancel: Arc<AtomicBool>,
    resized: Updated,
    cx: &mut AsyncApp,
) -> Result<bool, Failure> {
    let result = picker.output();
    match picker
        .run(asset.output().clone(), None, cancel.clone(), cx)
        .await
    {
        Ok(_) => {}
        Err(lexift_picture::Error::Cancelled) => return Ok(false),
        Err(_) => return Err(Failure::Image),
    }
    let pixels = result
        .borrow_mut()
        .take()
        .ok_or(Failure::ImageHistoryUpdate)?;
    if !Arc::ptr_eq(asset.output(), &pixels) {
        let prepared = cx
            .background_spawn(async move { resized_entry(&asset, pixels, &cancel) })
            .await?;
        *resized.borrow_mut() = Some(prepared);
    }
    Ok(true)
}

fn resized_entry(
    asset: &Prepared,
    pixels: Arc<lexift_capture::Image>,
    cancel: &AtomicBool,
) -> Result<Prepared, Failure> {
    Prepared::new(
        asset.kind(),
        asset.document().clone(),
        pixels,
        asset.hidden(),
        cancel,
    )
    .map_err(|error| match error {
        AssetError::TooLarge => Failure::ImageHistoryFull,
        AssetError::Cancelled => Failure::Changed,
        AssetError::Invalid => Failure::ImageHistoryUpdate,
    })
}

struct Write {
    image: Arc<lexift_capture::Image>,
    front: Foreground,
    cancel: Arc<AtomicBool>,
    #[cfg(feature = "native-tests")]
    proof: Option<std::path::PathBuf>,
    #[cfg(not(feature = "native-tests"))]
    stamp: Option<u32>,
}
impl Write {
    fn run(self) -> Result<bool, Failure> {
        if self.cancel.load(Ordering::Acquire) || Foreground::capture() != Some(self.front) {
            return Err(Failure::Changed);
        }
        let png = self.image.png().map_err(|_| Failure::Image)?;
        if self.cancel.load(Ordering::Acquire) {
            return Ok(false);
        }
        if Foreground::capture() != Some(self.front) {
            return Err(Failure::Changed);
        }
        #[cfg(not(feature = "native-tests"))]
        {
            lexift_platform::clipboard::write_image_if_checked(
                self.stamp.ok_or(Failure::Clipboard)?,
                self.image.width(),
                self.image.height(),
                &self.image.pixels,
                &png,
                || {
                    !self.cancel.load(Ordering::Acquire)
                        && Foreground::capture() == Some(self.front)
                },
            )
            .map_err(|e| {
                if e == lexift_platform::clipboard::Error::Changed {
                    Failure::Changed
                } else {
                    Failure::Clipboard
                }
            })?;
        }
        #[cfg(feature = "native-tests")]
        fixture::copied(self.proof.as_deref(), &png)?;
        Ok(true)
    }
}

impl Desktop {
    fn image_history_access(&self, cx: &AsyncApp) -> Access {
        let blocked = self.pictures.publishing()
            || self.annotation_publishing()
            || self.recording_screen()
            || self.scrolling.active()
            || cx.update(|cx| {
                cx.try_global::<lexift_ocr_settings::OcrStatus>()
                    .is_some_and(|s| s.capture_busy())
            });
        let screenshot = self.studio.editing(cx);
        Access::for_workflow(
            blocked,
            screenshot || self.pictures.editing(),
            self.studio.active() && !screenshot,
        )
    }

    fn guard_image_history(&mut self, cx: &mut AsyncApp) -> Option<Access> {
        self.history.images?;
        let access = self.image_history_access(cx);
        if access == Access::Closed {
            self.close_image_history(cx);
            return None;
        }
        if access == Access::Browse && self.history.output.is_some() {
            self.cancel_history_output(cx);
        }
        Some(access)
    }

    /// A command may enter another workflow without publishing an image.
    /// Avoid rebuilding the list or clearing a write error on every wake.
    pub(in crate::desktop) fn sync_image_history_availability(&mut self, cx: &mut AsyncApp) {
        let Some(access) = self.guard_image_history(cx) else {
            return;
        };
        let editing = access == Access::Browse;
        let busy = self.history.output.is_some();
        cx.update(|cx| {
            let state = cx.global::<ImageStatus>();
            if state.editing != editing || state.busy != busy {
                let state = cx.global_mut::<ImageStatus>();
                state.editing = editing;
                state.busy = busy;
            }
        });
    }

    pub(in crate::desktop) fn history_images_changed(&mut self, cx: &mut AsyncApp) {
        if self
            .history
            .output
            .as_ref()
            .is_some_and(|work| self.studio.images.get(work.old).is_none())
        {
            self.cancel_history_output(cx);
        }
        let Some(access) = self.guard_image_history(cx) else {
            return;
        };
        let status = ImageStatus {
            snapshot: self.studio.images.snapshot(),
            editing: access == Access::Browse,
            busy: self.history.output.is_some(),
            error: None,
        };
        cx.update(|cx| cx.set_global(status));
    }

    pub(super) fn cancel_history_output(&mut self, cx: &mut AsyncApp) {
        if let Some(output) = self.history.output.take() {
            output.cancel.store(true, Ordering::Release);
            self.studio.images.cancel(output.request);
            if let Some(handle) = output.dialog.as_ref().and_then(|d| d.take()) {
                let _ = handle.update(cx, |_, w, _| w.remove_window());
            }
        }
    }

    /// Ink and frozen screenshot planes stay topmost. Lend that layer to
    /// the focused image browser only until focus or mode changes.
    /// Recheck the actual foreground, since activation messages can arrive late.
    pub(in crate::desktop) fn sync_image_layer(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let Some(handle) = self.history.images else {
            return Ok(());
        };
        let overlay = self.ink_passthrough(cx) || self.studio.editing(cx);
        let raised = self.history.images_raised;
        if !overlay && !raised {
            return Ok(());
        }
        self.history.images_raised =
            handle.update(cx, |_, window, _| -> std::io::Result<bool> {
                let native = NativeWindow::from_window(window)?;
                let above = overlay && native.is_foreground();
                if above || raised {
                    native.set_topmost(above)?;
                }
                Ok(above)
            })??;
        if raised && !self.history.images_raised {
            // Editing a history item temporarily hides the drawing. The
            // original session remains the return target until it retires.
            if !self.pictures.editing() {
                self.history.return_to_ink = None;
            }
            self.restore_ink_order(cx);
        }
        Ok(())
    }

    pub(in crate::desktop) fn close_image_history(&mut self, cx: &mut AsyncApp) {
        self.history.return_to_ink = None;
        self.cancel_history_output(cx);
        if let Some(handle) = self.history.images.take() {
            self.history.images_previous = None;
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            if std::mem::take(&mut self.history.images_raised) {
                self.restore_ink_order(cx);
            }
            cx.update(|cx| cx.set_global(ImageStatus::default()));
        }
    }

    pub(in crate::desktop) async fn open_image_history(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.history_closed(cx);
        if self.image_history_access(cx) == Access::Closed {
            self.close_image_history(cx);
            return Err(lexift_picture::Error::Busy.into());
        }
        let previous = self.auxiliary_source(cx);
        self.history.return_to_ink = self
            .ink_target(cx)
            .filter(|(_, target)| Some(*target) == previous);
        if let Some(handle) = self.history.images {
            handle.update(cx, |_, window, _| {
                NativeWindow::from_window(window)?.activate_for_edit()
            })??;
            self.history.images_previous = previous;
            return self.sync_image_layer(cx);
        }
        #[cfg(feature = "native-tests")]
        if !self.history.seeded
            && let Some(root) = self.profile.evidence.clone()
        {
            self.history.seeded = true;
            let (items, budget) = cx
                .background_spawn(
                    async move { (fixture::images(&root), fixture::image_limit(&root)) },
                )
                .await;
            self.history.image_limit = budget;
            for item in items {
                if let Some(origin) = self.studio.images.origin()
                    && let Some(ticket) = self.studio.images.begin(origin)
                {
                    self.studio.images.complete(ticket, item);
                }
            }
        }
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 图片历史", "Lexift Next · Image history")
        });
        let bounds = Monitor::at_cursor()?.position(ui::IMAGE_WIDTH, ui::IMAGE_HEIGHT, 0.44);
        let dispatch = self.history.dispatch.clone();
        let handle =
            surface::prepare(
                cx,
                WindowRole::Translation,
                title,
                bounds,
                options(),
                move |window, cx| {
                    windows::sync_appearance(window, cx);
                    let focus = dispatch.clone();
                    let content = cx.new(|cx| {
                        cx.observe_window_activation(window, move |_, w, _| {
                            focus.post(
                                Transition::ImageFocus,
                                ActionRequest::History(Input::ImageFocus(w.window_handle())),
                            );
                        })
                        .detach();
                        ImageHistory::new(window, cx)
                    });
                    window
                        .subscribe(&content, cx, move |_, event: &ImageEvent, window, cx| {
                            match event {
                                ImageEvent::Drag => {
                                    let _ = NativeWindow::from_window(window)
                                        .and_then(|n| n.start_drag());
                                }
                                _ => queue(
                                    &dispatch,
                                    Input::Images(
                                        window.window_handle(),
                                        Request::capture(*event, version),
                                    ),
                                    window,
                                    cx,
                                ),
                            }
                        })
                        .detach();
                    content
                },
            )
            .await?;
        self.history.images_previous = previous;
        self.history.images = Some(handle);
        self.history_images_changed(cx);
        if self.history.images != Some(handle) {
            return Err(lexift_picture::Error::Busy.into());
        }
        let result = handle.update(cx, |_, window, _| -> std::io::Result<()> {
            let native = NativeWindow::from_window(window)?;
            native.configure_translation(ui::IMAGE_MIN_WIDTH, ui::IMAGE_MIN_HEIGHT)?;
            // UI proof builds display only synthetic marker-controlled data.
            #[cfg(not(feature = "native-tests"))]
            native.set_capture_exclusion(true)?;
            native.set_topmost(false)?;
            native.show()?;
            native.activate_for_edit()?;
            window.refresh();
            Ok(())
        })?;
        if let Err(error) = result {
            self.close_image_history(cx);
            return Err(error.into());
        }
        self.sync_image_layer(cx)
    }

    pub(super) async fn history_photo_action(
        &mut self,
        request: Request,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let event = request.event;
        if event == ImageEvent::Close {
            // GPUI retires the HWND after this callback. Waiting for Windows
            // to pick the next foreground can put a topmost source over the
            // toolbar after the last restack. Only hand back focus while this
            // same browser still owns it and its originating session lives.
            let ink = self
                .history
                .return_to_ink
                .take()
                .filter(|origin| self.ink_target(cx) == Some(*origin))
                .map(|origin| origin.1);
            let editor = self
                .history
                .images_previous
                .filter(|target| self.studio.owns_editor(*target, cx));
            if let Some(origin) = ink.or(editor)
                && let Some(handle) = self.history.images
            {
                let _ = handle.update(cx, |_, w, _| {
                    origin.restore_if_owned(&NativeWindow::from_window(w)?)
                });
            }
            self.close_image_history(cx);
            return Ok(());
        }
        let Some(access) = self.guard_image_history(cx) else {
            return Ok(());
        };
        if self.history.output.is_some() {
            return Ok(());
        }
        match event {
            ImageEvent::Clear(review) => {
                if !self.studio.images.clear_confirmed(review) {
                    self.history_images_changed(cx);
                    cx.update(|cx| cx.global_mut::<ImageStatus>().error = Some(Failure::Changed));
                    return Ok(());
                }
            }
            ImageEvent::Delete(ticket) => {
                self.studio.images.delete(ticket);
            }
            _ if access != Access::Full => return Ok(()),
            ImageEvent::Edit(ticket) => self.edit_history(ticket, cx).await?,
            ImageEvent::Pin(ticket) => self.pin_history(ticket, cx).await?,
            ImageEvent::Copy(ticket) | ImageEvent::Save(ticket) => {
                if let Err(error) = self.start_history_output(ticket, request, cx) {
                    cx.update(|cx| cx.global_mut::<ImageStatus>().error = Some(error));
                    return Ok(());
                }
            }
            ImageEvent::Drag | ImageEvent::Close => {}
        }
        self.history_images_changed(cx);
        Ok(())
    }

    fn start_history_output(
        &mut self,
        old: Ticket,
        input: Request,
        cx: &mut AsyncApp,
    ) -> Result<(), Failure> {
        let asset = self
            .studio
            .images
            .get(old)
            .ok_or(Failure::Changed)?
            .asset()
            .clone();
        let handle = self.history.images.ok_or(Failure::Changed)?;
        let permit = context::Permit::acquire(&WRITERS, 1).ok_or(Failure::Busy)?;
        let front = Foreground::capture().ok_or(Failure::Changed)?;
        if !handle
            .update(cx, |_, window, _| {
                NativeWindow::from_window(window).is_ok_and(|native| native.is_foreground())
            })
            .unwrap_or(false)
        {
            return Err(Failure::Changed);
        }
        input.verify(version)?;
        let picker = matches!(input.event, ImageEvent::Save(_)).then(|| {
            Picker::new(&self.profile)
                .require_owner(front)
                .last_size(self.last_capture_size())
                .png_only(asset.document().session().image_mask.is_some())
        });
        let dialog = picker.as_ref().map(Picker::dialog);
        let request = self
            .studio
            .images
            .begin(old.origin())
            .ok_or(Failure::Busy)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let work = Write {
            image: asset.output().clone(),
            front,
            cancel: cancel.clone(),
            #[cfg(not(feature = "native-tests"))]
            stamp: input.stamp,
            #[cfg(feature = "native-tests")]
            proof: self.profile.evidence.clone(),
        };
        let resized = Rc::new(RefCell::new(None));
        let result_slot = resized.clone();
        let dispatch = self.history.dispatch.clone();
        let task = cx.spawn(async move |cx| {
            let result = if let Some(picker) = picker {
                let _permit = permit;
                save_image(picker, asset, work.cancel, result_slot, cx).await
            } else {
                cx.background_spawn(async move {
                    let _permit = permit;
                    work.run()
                })
                .await
            };
            let _ = dispatch
                .send(ActionRequest::History(Input::Finished(request, result)))
                .await;
        });
        self.history.output = Some(Output {
            old,
            request,
            cancel,
            dialog,
            resized,
            _task: task,
        });
        Ok(())
    }

    pub(super) fn finish_history_output(
        &mut self,
        ticket: Ticket,
        mut result: Result<bool, Failure>,
        cx: &mut AsyncApp,
    ) {
        let Some(work) = self.history.output.take_if(|o| o.request == ticket) else {
            return;
        };
        if result == Ok(true)
            && !work.cancel.load(Ordering::Acquire)
            && let Some(entry) = self.studio.images.get(work.old)
        {
            let prepared = work
                .resized
                .borrow_mut()
                .take()
                .unwrap_or_else(|| entry.asset().clone());
            #[cfg(feature = "native-tests")]
            let admission = if let Some(limit) = self.history.image_limit {
                self.studio
                    .images
                    .complete_with_test_limit(ticket, prepared, limit)
            } else {
                self.studio.images.complete(ticket, prepared)
            };
            #[cfg(not(feature = "native-tests"))]
            let admission = self.studio.images.complete(ticket, prepared);
            if admission == Admission::TooLarge {
                result = Err(Failure::ImageHistoryFull)
            }
        } else {
            self.studio.images.cancel(ticket);
        }
        self.history_images_changed(cx);
        if let Err(error) = result {
            cx.update(|cx| cx.global_mut::<ImageStatus>().error = Some(error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Access, Failure, ImageEvent, Prepared, Request, Ticket, resized_entry};
    use lexift_capture::{Image, Rect};
    use lexift_history::images::{History, Kind};
    use lexift_picture::{Document, Origin, Snapshot};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn confirmed_editors_can_browse_but_never_during_acquisition_or_publication() {
        assert_eq!(Access::for_workflow(false, false, false), Access::Full);
        assert_eq!(Access::for_workflow(false, true, false), Access::Browse);
        for editing in [true, false] {
            for (blocked, selecting) in [(true, true), (true, false), (false, true)] {
                assert_eq!(
                    Access::for_workflow(blocked, editing, selecting),
                    Access::Closed
                );
            }
        }
    }
    fn ticket() -> Ticket {
        let mut history = History::new();
        let source = history.origin().unwrap();
        history.begin(source).unwrap()
    }

    #[test]
    fn queued_copy_preserves_the_click_version_across_a_competing_write() {
        let event = ImageEvent::Copy(ticket());
        let live = std::cell::Cell::new(Some(17));
        let queued = Request::capture(event, || live.get());
        assert_eq!(queued.verify(|| live.get()), Ok(()));
        for replacement in [Some(18), None, Some(0)] {
            live.set(replacement);
            assert_eq!(queued.verify(|| live.get()), Err(Failure::Changed));
            assert_eq!(queued.stamp, Some(17));
        }
        live.set(Some(19));
        let retried = Request::capture(event, || live.get());
        assert_eq!(retried.verify(|| live.get()), Ok(()));
        assert_eq!(retried.stamp, Some(19));
    }

    #[test]
    fn missing_click_version_cannot_be_recovered_from_a_later_clipboard() {
        for invalid in [None, Some(0)] {
            let queued = Request::capture(ImageEvent::Copy(ticket()), || invalid);
            assert_eq!(queued.stamp, None);
            assert_eq!(
                queued.verify(|| panic!("must not acquire a new version")),
                Err(Failure::Clipboard)
            );
        }
    }

    #[test]
    fn non_copy_actions_never_read_the_clipboard() {
        let key = ticket();
        let no_version = || panic!("unrelated clipboard read");
        for event in [
            ImageEvent::Save(key),
            ImageEvent::Edit(key),
            ImageEvent::Close,
        ] {
            let queued = Request::capture(event, no_version);
            assert_eq!(queued.stamp, None);
            assert_eq!(queued.verify(no_version), Ok(()));
        }
    }

    #[test]
    fn scaled_export_keeps_the_original_editable_pixels_and_does_not_duplicate_the_document() {
        let source = Image::new(Rect::new(0, 0, 6, 4), [40, 100, 200, 255].repeat(24)).unwrap();
        let snapshot = Document::from_image(source.clone(), Origin::File)
            .unwrap()
            .snapshot();
        let stop = AtomicBool::new(false);
        let current =
            Prepared::new(Kind::Imported, snapshot, Arc::new(source), true, &stop).unwrap();
        let pixels =
            Arc::new(Image::new(Rect::new(0, 0, 3, 2), [44, 122, 81, 125].repeat(6)).unwrap());
        let next = resized_entry(&current, pixels.clone(), &stop).unwrap();
        assert!(Arc::ptr_eq(next.output(), &pixels));
        assert!(next.hidden());
        assert_eq!(next.kind(), Kind::Imported);
        assert_eq!(next.document().visible(), Rect::new(0, 0, 6, 4));
        assert_eq!(current.output().width(), 6);
        assert_eq!(
            Snapshot::unique_bytes([current.document(), next.document()]),
            current.document().resident_bytes()
        );
        stop.store(true, Ordering::Release);
        assert!(matches!(
            resized_entry(&current, pixels, &stop),
            Err(Failure::Changed)
        ));
    }
}

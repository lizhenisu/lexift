use super::*;
use lexift_platform::export::{Cancellation, SaveOwner};

static WRITERS: AtomicUsize = AtomicUsize::new(0);
pub(super) struct Output {
    old: Ticket,
    request: Ticket,
    close: bool,
    cancel: Arc<AtomicBool>,
    dialog: Option<Cancellation>,
    _task: Task<()>,
}
impl Output {
    fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(dialog) = &self.dialog {
            dialog.cancel();
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct Write {
    image: Arc<lexift_capture::Image>,
    front: Foreground,
    cancel: Arc<AtomicBool>,
    destination: Option<SaveOwner>,
    chinese: bool,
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
        if let Some(owner) = self.destination {
            let Some(file) = owner.choose_png(self.chinese).map_err(|_| Failure::Image)? else {
                return Ok(false);
            };
            if self.cancel.load(Ordering::Acquire) {
                return Ok(false);
            }
            file.write(&png).map_err(|_| Failure::Image)?;
        } else {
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
        }
        Ok(true)
    }
}

impl Desktop {
    pub(in crate::desktop) fn history_images_changed(&mut self, cx: &mut AsyncApp) {
        if let Some(output) = self.history.output.as_ref()
            && self.studio.images.get(output.old).is_none()
        {
            output.cancel();
        }
        if self.history.images.is_none() {
            return;
        }
        let status = ImageStatus {
            snapshot: self.studio.images.snapshot(),
            editing: self.pictures_busy(),
            busy: self.history.output.is_some(),
            error: None,
        };
        cx.update(|cx| cx.set_global(status));
    }

    pub(super) fn cancel_history_output(&mut self) {
        if let Some(output) = self.history.output.take() {
            self.studio.images.cancel(output.request);
        }
    }

    pub(in crate::desktop) fn close_image_history(&mut self, cx: &mut AsyncApp) {
        if let Some(output) = &mut self.history.output
            && output.dialog.is_some()
        {
            output.close = true;
            output.cancel();
            return;
        }
        self.cancel_history_output();
        if let Some(handle) = self.history.images.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            cx.update(|cx| cx.set_global(ImageStatus::default()));
        }
    }

    pub(in crate::desktop) async fn open_image_history(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.history_closed(cx);
        if self.studio.active()
            || self.scrolling.active()
            || cx.update(|cx| {
                cx.try_global::<lexift_ocr_settings::OcrStatus>()
                    .is_some_and(|s| s.capture_busy())
            })
        {
            self.close_image_history(cx);
            return Ok(());
        }
        if let Some(handle) = self.history.images {
            handle.update(cx, |_, window, _| {
                NativeWindow::from_window(window)?.activate_for_edit()
            })??;
            return Ok(());
        }
        #[cfg(feature = "native-tests")]
        if !self.history.seeded
            && let Some(root) = self.profile.evidence.clone()
        {
            self.history.seeded = true;
            let items = cx
                .background_spawn(async move { fixture::images(&root) })
                .await;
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
                    let content = cx.new(|cx| ImageHistory::new(window, cx));
                    window
                        .subscribe(&content, cx, move |_, event: &ImageEvent, window, cx| {
                            match event {
                                ImageEvent::Drag => {
                                    let _ = NativeWindow::from_window(window)
                                        .and_then(|n| n.start_drag());
                                }
                                _ => queue(
                                    &dispatch,
                                    Input::Images(window.window_handle(), *event),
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
        self.history.images = Some(handle);
        self.history_images_changed(cx);
        let result = handle.update(cx, |_, window, _| -> std::io::Result<()> {
            let native = NativeWindow::from_window(window)?;
            native.configure_translation(ui::IMAGE_MIN_WIDTH, ui::IMAGE_MIN_HEIGHT)?;
            // UI proof builds display only synthetic marker-controlled data.
            #[cfg(not(feature = "native-tests"))]
            native.set_capture_exclusion(true)?;
            native.set_topmost(false)?;
            native.show()?;
            let _ = native.activate_for_edit();
            window.refresh();
            Ok(())
        })?;
        if let Err(error) = result {
            self.close_image_history(cx);
            return Err(error.into());
        }
        Ok(())
    }

    pub(super) async fn history_photo_action(
        &mut self,
        event: ImageEvent,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if event == ImageEvent::Close {
            self.close_image_history(cx);
            return Ok(());
        }
        if self.history.output.is_some() {
            return Ok(());
        }
        match event {
            ImageEvent::Clear => self.studio.images.clear(),
            ImageEvent::Delete(ticket) => {
                self.studio.images.delete(ticket);
            }
            _ if self.pictures_busy() => return Ok(()),
            ImageEvent::Edit(ticket) => self.edit_history(ticket, cx).await?,
            ImageEvent::Pin(ticket) => self.pin_history(ticket, cx).await?,
            ImageEvent::Copy(ticket) | ImageEvent::Save(ticket) => {
                if let Err(error) =
                    self.start_history_output(ticket, matches!(event, ImageEvent::Save(_)), cx)
                {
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
        save: bool,
        cx: &mut AsyncApp,
    ) -> Result<(), Failure> {
        let image = self
            .studio
            .images
            .get(old)
            .ok_or(Failure::Changed)?
            .asset()
            .output()
            .clone();
        let handle = self.history.images.ok_or(Failure::Changed)?;
        let permit = context::Permit::acquire(&WRITERS, 1).ok_or(Failure::Busy)?;
        let front = Foreground::capture().ok_or(Failure::Changed)?;
        let destination = handle
            .update(cx, |_, window, _| -> Result<_, Failure> {
                let native = NativeWindow::from_window(window).map_err(|_| Failure::Changed)?;
                if !native.is_foreground() {
                    return Err(Failure::Changed);
                }
                if save {
                    let owner = SaveOwner::capture(&native).map_err(|_| Failure::Image)?;
                    #[cfg(feature = "native-tests")]
                    let owner = {
                        let id = self
                            .profile
                            .evidence
                            .as_ref()
                            .and_then(|root| root.file_name())
                            .and_then(|n| n.to_str())
                            .ok_or(Failure::Image)?;
                        owner.with_test_directory(id).map_err(|_| Failure::Image)?
                    };
                    Ok(Some(owner))
                } else {
                    Ok(None)
                }
            })
            .map_err(|_| Failure::Changed)??;
        let dialog = destination.as_ref().map(SaveOwner::cancellation);
        let request = self
            .studio
            .images
            .begin(old.origin())
            .ok_or(Failure::Busy)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let work = Write {
            image,
            front,
            cancel: cancel.clone(),
            destination,
            chinese: cx.update(|cx| {
                cx.global::<Appearance>().language() == lexift_ui::Language::SimplifiedChinese
            }),
            #[cfg(not(feature = "native-tests"))]
            stamp: if save {
                None
            } else {
                lexift_platform::clipboard::version()
            },
            #[cfg(feature = "native-tests")]
            proof: self.profile.evidence.clone(),
        };
        let dispatch = self.history.dispatch.clone();
        let task = cx.spawn(async move |cx| {
            let result = cx
                .background_spawn(async move {
                    let _permit = permit;
                    work.run()
                })
                .await;
            let _ = dispatch
                .send(ActionRequest::History(Input::Finished(request, result)))
                .await;
        });
        self.history.output = Some(Output {
            old,
            request,
            cancel,
            dialog,
            close: false,
            _task: task,
        });
        Ok(())
    }

    pub(super) fn finish_history_output(
        &mut self,
        ticket: Ticket,
        result: Result<bool, Failure>,
        cx: &mut AsyncApp,
    ) {
        let Some(work) = self.history.output.take_if(|o| o.request == ticket) else {
            return;
        };
        if result == Ok(true)
            && !work.cancel.load(Ordering::Acquire)
            && let Some(entry) = self.studio.images.get(work.old)
        {
            self.studio.images.complete(ticket, entry.asset().clone());
        } else {
            self.studio.images.cancel(ticket);
        }
        if work.close {
            self.close_image_history(cx);
            return;
        }
        self.history_images_changed(cx);
        if let Err(error) = result {
            cx.update(|cx| cx.global_mut::<ImageStatus>().error = Some(error));
        }
    }
}

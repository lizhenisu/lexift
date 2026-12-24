use super::super::pictures::save::Picker;
use super::super::publication;
use super::*;
use lexift_capture::{Image, Mode as Shape, Output};
use lexift_history::{captures, images};
#[cfg(all(windows, feature = "native-tests"))]
mod mask_proof;

static WRITERS: AtomicUsize = AtomicUsize::new(0);
pub(super) struct Write {
    request: u64,
    target: Option<Output>,
    action: Action,
    done: async_channel::Receiver<Result<Outcome, Failure>>,
    _job: Task<()>,
    stopped: Arc<AtomicBool>,
}
impl Write {
    fn recognizes(&self) -> bool {
        matches!(self.action, Action::CopyText | Action::Recognize)
    }
}
impl Drop for Write {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(out) = &self.target {
            out.cancelled().store(true, Ordering::Release);
        }
    }
}

struct ImageRecord {
    geometry: captures::Capture,
    image: Option<images::Prepared>,
    auto_notice: Option<Msg>,
    pixels: Arc<Image>,
    pin_copy: Option<Box<Request>>,
}

enum Outcome {
    Sample,
    CopiedText,
    Recognized(String),
    Image(Box<ImageRecord>),
}

#[derive(Clone, Copy)]
enum Failure {
    Stale,
    Cancelled,
    Clipboard,
    File,
    Directory,
    Pixels,
    Ocr(lexift_ocr::Error),
}
type Result<T, E = Failure> = std::result::Result<T, E>;
type Recognition = (lexift_ocr::LocalOcr, lexift_ocr::Strategy);
struct Request {
    action: Action,
    lifetime: display::Lifetime,
    foreground: Foreground,
    region: Option<Output>,
    sample: Option<String>,
    shape: Shape,
    session: lexift_annotation::Session,
    scene: Arc<capture::Scene>,
    recalled: Option<captures::Capture>,
    pointer: bool,
    destination: publication::Target,
    #[cfg(all(windows, feature = "native-tests"))]
    mask_probe: Option<mask_proof::Snapshot>,
    engine: Option<Recognition>,
    stop: Arc<AtomicBool>,
}

impl From<publication::Error> for Failure {
    fn from(error: publication::Error) -> Self {
        use publication::Error;
        match error {
            Error::Stale => Self::Stale,
            Error::Clipboard => Self::Clipboard,
            Error::File => Self::File,
            Error::Directory => Self::Directory,
            #[cfg(not(feature = "native-tests"))]
            Error::Pixels => Self::Pixels,
        }
    }
}

impl Request {
    fn active(&self) -> bool {
        !self.lifetime.retired()
            && !self.stop.load(Ordering::Acquire)
            && Foreground::capture() == Some(self.foreground)
            && self
                .region
                .as_ref()
                .is_none_or(|o| !o.cancelled().load(Ordering::Acquire))
    }
    fn copy_text(&self, text: &str) -> Result<()> {
        self.destination
            .copy_text(text, || self.active())
            .map_err(Into::into)
    }
    fn copy_image(&self, image: &Image, cancel: &AtomicBool) -> Result<()> {
        self.destination
            .copy_image(image, cancel, || self.active())
            .map_err(Into::into)
    }
    fn quick(&self, image: &Image, cancel: &AtomicBool) -> Result<()> {
        self.destination
            .quick(image, cancel, || self.active())
            .map_err(Into::into)
    }
    fn run(mut self) -> Result<Outcome> {
        if !self.active() {
            return Err(Failure::Stale);
        }
        if let Some(text) = &self.sample {
            self.copy_text(text)?;
            return Ok(Outcome::Sample);
        }
        let output = self.region.as_ref().ok_or(Failure::Pixels)?;
        let bounds = output.bounds();
        let mask = output.mask();
        let cancelled = output.cancelled();
        let source = output.frozen();
        if !ocr::overlay::current(source) {
            return Err(Failure::Stale);
        }
        if let Some((engine, strategy)) = &self.engine {
            let picture = output.image().map_err(|_| Failure::Pixels)?;
            #[cfg(all(windows, feature = "native-tests"))]
            let text = mask_proof::run(&self, output, &picture, || {
                engine.recognize(
                    picture.width(),
                    picture.height(),
                    &picture.pixels,
                    *strategy,
                    cancelled,
                )
            })?;
            #[cfg(not(all(windows, feature = "native-tests")))]
            let text = engine
                .recognize(
                    picture.width(),
                    picture.height(),
                    &picture.pixels,
                    *strategy,
                    cancelled,
                )
                .map_err(Failure::Ocr)?;
            if text.trim().is_empty() {
                return Err(Failure::Ocr(lexift_ocr::Error::NoText));
            }
            if !self.active() {
                return Err(Failure::Stale);
            }
            if self.action == Action::CopyText {
                self.copy_text(&text)?;
                return Ok(Outcome::CopiedText);
            }
            return Ok(Outcome::Recognized(text));
        }
        self.session.image_mask = mask.clone();
        let cursor = if let Some(old) = &self.recalled {
            old.cursor()
        } else {
            self.scene.cursor.as_ref()
        };
        let pointer = cursor.filter(|_| self.pointer);
        let image = Arc::new(
            lexift_annotation::render_with_cursor(
                &self.session,
                source,
                bounds,
                pointer,
                cancelled,
            )
            .map_err(|_| Failure::Pixels)?,
        );
        if !self.active() {
            return Err(Failure::Stale);
        }
        let mut auto_notice = None;
        match self.action {
            Action::Copy => {
                self.copy_image(&image, cancelled)?;
                auto_notice = self.destination.enqueue_auto_save(&image, false);
            }
            Action::QuickSave => self.quick(&image, cancelled)?,
            Action::Save | Action::Pin => {}
            _ => return Err(Failure::Cancelled),
        }
        let mut geometry = captures::Capture::new(
            source.clone(),
            captures::Region {
                bounds,
                mask,
                mode: self.shape,
            },
        )
        .with_windows(
            self.recalled
                .as_ref()
                .map_or_else(|| self.scene.windows.clone(), |c| c.windows().to_vec()),
        )
        .with_layers(self.recalled.as_ref().map_or_else(
            || self.scene.layers.clone().unwrap_or_default(),
            |c| c.layers().to_vec(),
        ));
        if let Some(cursor) = cursor {
            geometry = geometry.with_cursor(cursor.clone(), self.pointer);
        }
        self.session.image_source = Some(bounds);
        self.session.image_cursor = pointer
            .filter(|c| c.intersects(bounds))
            .cloned()
            .map(Arc::new);
        let image_asset = lexift_picture::Snapshot::from_session(
            source.clone(),
            std::mem::take(&mut self.session),
            lexift_picture::Origin::Screenshot,
        )
        .ok()
        .and_then(|snapshot| {
            images::Prepared::new(
                images::Kind::Screenshot,
                snapshot,
                image.clone(),
                false,
                cancelled,
            )
            .ok()
        });
        Ok(Outcome::Image(Box::new(ImageRecord {
            geometry,
            image: image_asset,
            auto_notice,
            pixels: image,
            pin_copy: (self.action == Action::Pin && self.destination.prefs.pin_copy)
                .then(|| Box::new(self)),
        })))
    }
}

impl Desktop {
    pub(super) fn cancel_studio_write(&mut self, cx: &AsyncApp) {
        // Dropping the task also drops its Finished notification. A model
        // loaded by the first, now cancelled, request still needs retirement.
        if self.studio.write.take().is_some_and(|w| w.recognizes()) {
            self.ocr.schedule(&self.dispatch, cx);
        }
    }

    pub(super) async fn studio_action(
        &mut self,
        action: Action,
        version: Option<u32>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(group) = &self.studio.live else {
            return Ok(());
        };
        if self.studio.write.is_some() || group.suspended || group.lifetime.retired() {
            return Ok(());
        }
        let board = group.board.clone();
        if !group.valid(cx) {
            self.end_studio(cx);
            return self.receipt(Msg::CaptureChanged, cx).await;
        }
        let Some(_) = group.foreground(cx) else {
            return Ok(());
        };
        let Some(foreground) = Foreground::capture() else {
            return Ok(());
        };
        if action == Action::Directory
            || (action == Action::QuickSave && self.profile.capture.directory.is_none())
        {
            self.studio_folder(action == Action::QuickSave, cx);
            return Ok(());
        }
        if action == Action::LivePin {
            if group.recalled.is_some() || !cx.update(|cx| board.read(cx).can_change_frame(cx)) {
                return Ok(());
            }
            let (region, point) = cx.update(|cx| {
                let b = board.read(cx);
                (b.selection().confirmed(), b.pointer())
            });
            let window =
                lexift_capture::window_candidate::pin_target(&group.scene.windows, point, region);
            if let Some(candidate) = window
                && group.scene.is_current(candidate)
                && self.pin_live(candidate, region, cx).await.is_ok()
            {
                self.end_studio(cx);
                self.raise_live_pin(cx);
                self.sync_system(None, cx);
                return Ok(());
            }
            board.update(cx, |b, cx| {
                b.note(
                    "请选择同一窗口内的可见区域，或先关闭已有实时贴图",
                    "Select an area inside one window, or close the existing live pin.",
                    cx,
                )
            });
            return Ok(());
        }
        if action == Action::Scroll {
            let selected = cx.update(|cx| {
                let b = board.read(cx);
                let s = b.selection();
                b.can_change_frame(cx).then(|| s.confirmed()).flatten()
            });
            let Some(bounds) = selected.filter(|_| group.recalled.is_none()) else {
                board.update(cx, |b, cx| {
                    b.note("请先完成选区", "Finish selecting an area first", cx)
                });
                return Ok(());
            };
            let target = group
                .scene
                .windows
                .iter()
                .filter(|w| w.bounds.intersection(bounds).is_some())
                .min_by_key(|w| w.order)
                .copied()
                .filter(|w| group.scene.is_current(*w))
                .map(|w| w.window);
            if !self.hide_studio_for_recording(cx) {
                self.restore_studio_after_recording(cx);
                return Ok(());
            }
            if self.begin_scrolling(bounds, target, cx).await.is_err() {
                self.end_scrolling(cx);
                self.scroll_back(cx);
                board.update(cx, |b, cx| {
                    b.note(
                        "无法开始长截图，请调整选区后重试",
                        "Could not start scrolling. Adjust the selection and retry.",
                        cx,
                    )
                });
            }
            return Ok(());
        }
        if action == Action::Record {
            let bounds = cx.update(|cx| board.read(cx).selection().confirmed());
            if group.recalled.is_some() {
                return Ok(());
            }
            if let Some(bounds) = bounds
                && self.begin_recording(bounds, cx).await.is_err()
            {
                board.update(cx, |b, cx| {
                    b.note(
                        "无法录制，请在单个屏幕内选择有效区域",
                        "Select an area within a single display to record",
                        cx,
                    )
                });
            }
            return Ok(());
        }
        if matches!(
            action,
            Action::Refresh | Action::RepeatRefresh(_) | Action::Frame { .. }
        ) {
            return self.switch_studio(action, cx).await;
        }
        if let Action::Region { newer } = action {
            let cursor = group.region;
            let layout = cx.update(|cx| board.read(cx).selection().frozen().layout());
            let Some((id, region)) = self.studio.regions.region(cursor, newer, &layout) else {
                board.update(cx, |b, cx| {
                    b.note("没有更多选区", "No more recent selections", cx)
                });
                return Ok(());
            };
            if board.update(cx, |b, cx| {
                b.restore(region.bounds, region.mask.clone(), region.mode, cx)
            }) && let Some(group) = self.studio.live.as_mut()
            {
                group.region = Some(id);
            }
            return Ok(());
        }
        let engine = match action {
            Action::Recognize | Action::CopyText => {
                if self.ocr.resources_busy || !self.profile.saved.ocr_enabled() {
                    board.update(cx, |b, cx| {
                        b.note(
                            "请先启用文字识别并安装资源",
                            "Enable text recognition and install its resources first",
                            cx,
                        )
                    });
                    return Ok(());
                }
                Some((self.profile.ocr.clone(), self.ocr_strategy()?))
            }
            Action::Save
            | Action::Pin
            | Action::QuickSave
            | Action::Copy
            | Action::CopyColor
            | Action::CopyPosition => None,
            _ => return Ok(()),
        };
        let Some(permit) = context::Permit::acquire(&WRITERS, 1) else {
            board.update(cx, |b, cx| {
                b.note("上次操作正在结束", "Finishing the previous request", cx)
            });
            return Ok(());
        };
        let (sample, region) = if matches!(action, Action::CopyColor | Action::CopyPosition) {
            let sample =
                cx.update(|cx| board.read(cx).sample_string(action == Action::CopyPosition));
            if sample.is_none() {
                return Ok(());
            }
            (sample, None)
        } else {
            let Some(output) = board.update(cx, |b, cx| b.begin_output(cx)) else {
                return Ok(());
            };
            (None, Some(output))
        };
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let scene = group.scene.clone();
        let lifetime = group.lifetime.clone();
        let recalled = group.recalled.as_ref().map(|(_, c)| c.clone());
        let id = group.id;
        if engine.is_some() {
            self.capture_status(true, cx)
        }
        let message = cx.update(|cx| {
            let b = board.read(cx);
            Request {
                action,
                lifetime,
                foreground,
                region: region.clone(),
                sample,
                shape: b.selection().mode(),
                session: b.export_snapshot(action == Action::Pin, cx),
                scene,
                recalled,
                pointer: b.cursor_visible(),
                destination: publication::Target::with_version(
                    &self.profile,
                    &self.automatic,
                    version,
                ),
                #[cfg(all(windows, feature = "native-tests"))]
                mask_probe: engine
                    .as_ref()
                    .and_then(|_| mask_proof::snapshot(&self.profile, &self.studio)),
                engine,
                stop,
            }
        });
        let request = self.studio.next();
        let dispatch = self.dispatch.clone();
        let (tx, done) = async_channel::bounded(1);
        let job = cx.spawn(async move |cx| {
            let outcome = cx
                .background_spawn(async move {
                    let _permit = permit;
                    message.run()
                })
                .await;
            if tx.try_send(outcome).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Studio(Input::Finished(id, request)))
                    .await;
            }
        });
        self.studio.write = Some(Write {
            request,
            target: region,
            action,
            done,
            _job: job,
            stopped,
        });
        Ok(())
    }

    pub(super) async fn studio_finished(
        &mut self,
        id: u64,
        request: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(group) = self.studio.live.as_ref().filter(|g| g.id == id) else {
            return Ok(());
        };
        if !self
            .studio
            .write
            .as_ref()
            .is_some_and(|w| w.request == request)
        {
            return Ok(());
        }
        let Some(write) = self.studio.write.take() else {
            return Ok(());
        };
        let board = group.board.clone();
        if write.recognizes() {
            self.capture_status(false, cx);
            self.ocr.schedule(&self.dispatch, cx);
        }
        let answer = write.done.try_recv().unwrap_or(Err(Failure::Cancelled));
        if let Some(output) = &write.target
            && !board.update(cx, |b, cx| b.finish_output(output, false, cx))
        {
            return Ok(());
        }
        match answer {
            Ok(Outcome::Recognized(text)) => {
                let monitor = Monitor::at_cursor()?;
                if write.target.as_ref().is_some_and(|o| o.mask().is_none()) {
                    self.end_studio(cx);
                }
                self.open_result(lexift_ocr_ui::View::Ready(text), monitor, cx)
                    .await?;
            }
            Ok(Outcome::CopiedText) => {
                if write.target.as_ref().is_some_and(|o| o.mask().is_none()) {
                    self.end_studio(cx);
                    self.receipt(Msg::CopySucceeded, cx).await?;
                } else {
                    board.update(cx, |b, cx| b.note("文字已复制", "Text copied", cx));
                }
            }
            Ok(Outcome::Image(record)) => {
                if self
                    .studio
                    .live
                    .as_ref()
                    .is_none_or(|g| !g.valid(cx) || !g.owns_focus(cx))
                {
                    self.end_studio(cx);
                    return Ok(());
                }
                if write.action == Action::Save {
                    self.preview_record(id, request, record, cx);
                } else {
                    self.accept_record(Some(record), write.action == Action::Pin, true, cx)
                        .await?;
                }
            }
            Ok(Outcome::Sample) => self.accept_record(None, false, false, cx).await?,
            Err(Failure::Stale) => self.end_studio(cx),
            Err(failure) => board.update(cx, |b, cx| match failure {
                Failure::Clipboard => b.note(
                    "未能复制，剪贴板可能已更改",
                    "Could not copy. Check the clipboard and retry.",
                    cx,
                ),
                Failure::File => b.note(
                    "文件未保存，请检查目标目录",
                    "Not saved. Check the destination folder.",
                    cx,
                ),
                Failure::Directory => b.note(
                    "请先在截图设置中选择快速保存目录",
                    "Choose a quick save folder in Screenshots settings",
                    cx,
                ),
                Failure::Pixels => b.note(
                    "无法合成图像，请缩小选区后重试",
                    "Could not render. Try a smaller selection.",
                    cx,
                ),
                Failure::Ocr(lexift_ocr::Error::NoText) => {
                    b.note("未识别到文字", "No text found", cx)
                }
                Failure::Ocr(lexift_ocr::Error::Required(_)) => b.note(
                    "请先在设置中安装识别资源",
                    "Install text recognition resources in Settings",
                    cx,
                ),
                Failure::Ocr(_) => b.note(
                    "识别失败，请重试",
                    "Could not recognize text. Try again.",
                    cx,
                ),
                Failure::Cancelled | Failure::Stale => {}
            }),
        }
        Ok(())
    }
}

/// A preview retains one immutable output. Closing the screenshot group
/// invalidates both the path picker and any pending encoder completion.
pub(super) struct Dialog {
    pub(super) request: u64,
    window: std::rc::Rc<std::cell::Cell<Option<Handle>>>,
    stop: Arc<AtomicBool>,
    result: async_channel::Receiver<Result<Box<ImageRecord>>>,
    _job: Task<()>,
}
impl Dialog {
    pub(super) fn close(&self, cx: &mut AsyncApp) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.window.take() {
            let _ = h.update(cx, |_, w, _| w.remove_window());
        }
    }
}
impl Drop for Dialog {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}

impl Desktop {
    fn preview_record(
        &mut self,
        id: u64,
        request: u64,
        record: Box<ImageRecord>,
        cx: &mut AsyncApp,
    ) {
        let Some(group) = self.studio.live.as_mut() else {
            return;
        };
        if !group.hide(cx) {
            if group.suspended {
                self.end_studio(cx)
            } else {
                group.board.update(cx, |b, cx| {
                    b.note("无法打开保存预览", "Could not open save preview", cx)
                });
            }
            return;
        }
        let layout = record.geometry.source().layout();
        let last_size = self
            .studio
            .regions
            .region(None, false, &layout)
            .map(|(_, r)| [r.bounds.width(), r.bounds.height()]);
        let picker = Picker::new(&self.profile)
            .png_only(record.geometry.region().mask.is_some())
            .last_size(last_size)
            .restore_focus(group.previous);
        let proposal = lexift_studio_ui::offer::Proposal::new(
            record.geometry.region().mode,
            &self.profile.capture,
        );
        let picker = if let Some(proposal) = proposal {
            let dispatch = self.dispatch.clone();
            picker.on_opened(move |w, cx| {
                super::offer::preview(id, request, proposal, dispatch, w, cx)
            })
        } else {
            picker
        };
        let rendered = picker.output();
        let window = picker.dialog();
        let (send, result) = async_channel::bounded(1);
        let stop = Arc::new(AtomicBool::new(false));
        let guard = stop.clone();
        let dispatch = self.dispatch.clone();
        let job = cx.spawn(async move |cx| {
            let outcome = match picker.run(record.pixels.clone(), None, guard, cx).await {
                Ok(_) => {
                    let mut record = record;
                    let resized = rendered
                        .borrow_mut()
                        .take()
                        .filter(|v| !Arc::ptr_eq(v, &record.pixels));
                    if let Some(output) = resized {
                        record.pixels = output.clone();
                        if let Some(asset) = record.image.take() {
                            record.image = cx
                                .background_spawn(async move {
                                    images::Prepared::new(
                                        asset.kind(),
                                        asset.document().clone(),
                                        output,
                                        asset.hidden(),
                                        &AtomicBool::new(false),
                                    )
                                    .ok()
                                })
                                .await;
                        }
                    }
                    Ok(record)
                }
                Err(lexift_picture::Error::Cancelled) => Err(Failure::Cancelled),
                Err(_) => Err(Failure::File),
            };
            if send.try_send(outcome).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Studio(Input::Saved(id, request)))
                    .await;
            }
        });
        self.studio.dialog = Some(Dialog {
            request,
            window,
            stop,
            result,
            _job: job,
        });
    }
    pub(super) async fn studio_saved(
        &mut self,
        id: u64,
        request: u64,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.studio.live.as_ref().is_none_or(|g| g.id != id)
            || self
                .studio
                .dialog
                .as_ref()
                .is_none_or(|d| d.request != request)
        {
            return Ok(());
        }
        let Some(d) = self.studio.dialog.take() else {
            return Ok(());
        };
        match d.result.try_recv() {
            Ok(Ok(record)) => self.accept_record(Some(record), false, false, cx).await?,
            // Closing the static preview ends this capture. Cancelling only the
            // folder chooser is handled by the picker and keeps its draft.
            Ok(Err(Failure::Cancelled)) => self.end_studio(cx),
            _ => {
                if let Some(group) = self.studio.live.as_mut()
                    && group.resume(cx)
                {
                    group.board.update(cx, |b, cx| {
                        b.note(
                            "未能打开预览，请重试",
                            "Could not open preview. Try again.",
                            cx,
                        )
                    });
                } else {
                    self.end_studio(cx);
                    self.receipt(Msg::SaveFailed, cx).await?;
                }
            }
        }
        Ok(())
    }

    async fn accept_record(
        &mut self,
        record: Option<Box<ImageRecord>>,
        pin: bool,
        direct: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let proposal = record.as_ref().filter(|_| direct).and_then(|record| {
            lexift_studio_ui::offer::Proposal::new(
                record.geometry.region().mode,
                &self.profile.capture,
            )
        });
        let command = self
            .studio
            .live
            .as_ref()
            .map_or(lexift_studio_ui::SCREENSHOT, |g| g.command);
        let mut warn = None;
        let mut exported_pin = None;
        if let Some(mut record) = record {
            let origin = self.studio.images.origin();
            if pin {
                let document = record.image.as_ref().and_then(|asset| {
                    asset
                        .document()
                        .reopen(lexift_picture::Origin::Screenshot)
                        .ok()
                });
                let result = if let Some(doc) = document {
                    self.show_picture(doc, true, origin, cx).await
                } else {
                    Err(anyhow::anyhow!("pin document unavailable"))
                };
                if result.is_err() {
                    if let Some(g) = &self.studio.live {
                        g.board.update(cx, |b, cx| {
                            b.note("未能贴图，请重试", "Could not pin. Try again.", cx)
                        });
                    }
                    return Ok(());
                }
                if self
                    .studio
                    .live
                    .as_ref()
                    .is_some_and(|g| cx.update(|cx| g.board.read(cx).remember_pin()))
                {
                    let mut prefs = self.profile.capture.clone();
                    prefs.confirm_small_pin = false;
                    if self.profile.save_capture(prefs, cx).await.is_err() {
                        warn = Some(Msg::SettingsSaveFailed);
                    }
                    self.capture_saved(None, cx);
                }
                exported_pin = origin;
                if let Some(copy) = record.pin_copy.take() {
                    let image = record.pixels.clone();
                    let failure = cx
                        .background_spawn(async move {
                            let stop = &copy.stop;
                            if copy.copy_image(&image, stop).is_err() {
                                Some(Msg::PinCopyFailed)
                            } else {
                                copy.destination.enqueue_auto_save(&image, true)
                            }
                        })
                        .await;
                    if failure.is_some() {
                        warn = failure;
                    }
                }
            }
            self.studio.regions.record(record.geometry);
            let images = &mut self.studio.images;
            let accepted = record.image.and_then(|asset| {
                let ticket = images.begin(origin?)?;
                Some(images.complete(ticket, asset))
            });
            match accepted {
                Some(images::Admission::TooLarge) => {
                    warn.get_or_insert(Msg::ImageHistoryFull);
                }
                None => {
                    warn.get_or_insert(Msg::ImageHistoryFailed);
                }
                Some(images::Admission::Accepted | images::Admission::Stale) => {}
            }
            self.history_images_changed(cx);
            if let Some(notice) = record.auto_notice {
                warn = Some(notice);
            }
        }
        self.end_studio(cx);
        if let Some(origin) = exported_pin {
            self.raise_exported_pin(origin, cx);
        }
        if self.profile.record(command, cx).await.is_err() {
            warn.get_or_insert(Msg::HistorySaveFailed);
        }
        self.sync_system(None, cx);
        if let Some(proposal) = proposal {
            self.offer_mode(proposal, cx).await?;
        }
        if let Some(message) = warn {
            self.receipt(message, cx).await?;
        }
        Ok(())
    }
}

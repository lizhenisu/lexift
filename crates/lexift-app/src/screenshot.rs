//! Background capture/output of frozen screenshot sessions. No business transitions here.
use crate::controller::AppController;
use lexift_core::domain::pinned_image::{
    Command as PinCommand, Event as PinEvent, Output as PinOutput, States as PinStates,
};
use lexift_core::{
    AppCommand, AppEvent, Error, Result,
    domain::{
        annotation_export::ExportRequest,
        screen_snapshot::crop_frames,
        screenshot::{ScreenshotCommand, ScreenshotEvent, ScreenshotOutput},
    },
    ports::{
        annotation_export::AnnotationExportRenderPort,
        annotation_save::{ImageFilePort, ImageSaveRequest, SaveOutcome},
        clipboard::ClipboardPort,
        screen_capture::{CapturedRegion, ScreenCaptureFrame, ScreenCapturePort},
    },
};
use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
#[path = "screenshot_auto_save.rs"]
mod auto_save;
#[path = "screenshot_history.rs"]
mod history;
#[path = "image_import.rs"]
mod import;
#[path = "screenshot_long.rs"]
mod long;
#[path = "screenshot_recording.rs"]
mod recording;
#[path = "screenshot_refresh.rs"]
mod refresh;
#[path = "window_pin.rs"]
pub(crate) mod window_pin;
type CaptureFactory = fn() -> Option<Arc<dyn ScreenCapturePort>>;
struct PreparedScreenshot {
    cursor: Option<Arc<lexift_core::domain::screenshot_cursor::Cursor>>,
    raw_frames: Option<Arc<Vec<CapturedRegion>>>,
    layers: Vec<lexift_core::domain::screenshot_windows::Layer>,
    frames: Vec<CapturedRegion>,
    windows: Vec<lexift_core::domain::window_candidate::WindowCandidate>,
}
type MultiSaveJob = (u64, u64, Arc<AtomicBool>);

struct Session {
    id: u64,
    source: ExportRequest,
    cancelled: Arc<AtomicBool>,
    frames: Option<Arc<Vec<CapturedRegion>>>,
    raw_frames: Option<Arc<Vec<CapturedRegion>>>,
    long_source_frames: Option<Arc<Vec<CapturedRegion>>>,
    element_port: Option<Arc<dyn ScreenCapturePort>>,
    windows: Vec<lexift_core::domain::window_candidate::WindowCandidate>,
    history_live: Option<frame_history::Capture>,
    history_pending: Option<(u64, frame_history::Capture)>,
}
impl Session {
    /// Retire native preparation and accessibility ownership outside the session lock.
    fn retire(self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(port) = self.element_port {
            port.cancel_screenshot_elements(self.id);
        }
        lexift_platform::clear_screenshot_surface_pixels(self.id);
    }
}
#[path = "screenshot_frame_history.rs"]
mod frame_history;
#[path = "image_ocr.rs"]
mod image_ocr;
struct PendingPin {
    base: Arc<CapturedRegion>,
    samples: Arc<ScreenCaptureFrame>,
    clipboard_image: Option<Arc<CapturedRegion>>,
}

pub(crate) struct ScreenshotRuntime {
    recording: Mutex<recording::Runtime>,
    imports: Mutex<BTreeMap<u64, import::Job>>,
    recognition: Mutex<Option<MultiSaveJob>>,
    auto_save: Mutex<auto_save::Queue>,
    multi_save: Mutex<Option<MultiSaveJob>>,
    delay: Mutex<Option<(u64, tokio::task::JoinHandle<()>)>>,
    refresh: Mutex<Option<refresh::Job>>,
    history: Mutex<history::Cache>,
    long: Mutex<Option<long::Job>>,
    capture: CaptureFactory,
    save: Arc<dyn ImageFilePort>,
    render: Arc<dyn AnnotationExportRenderPort>,
    clipboard: Arc<dyn ClipboardPort>,
    session: Mutex<Option<Session>>,
    frame_archive: Mutex<frame_history::Archive>,
    color_job: Mutex<Option<(u64, u64, Arc<AtomicBool>)>>,
    color_serial: tokio::sync::Mutex<()>,
    pin_pending: Mutex<BTreeMap<(u64, u64), PendingPin>>,
    pin_copy_shutdown: AtomicBool,
    live_job: Mutex<Option<window_pin::Job>>,
    pin_restore_job: Mutex<Option<(u64, Arc<AtomicBool>)>>,
    pin_images: Mutex<BTreeMap<u64, Arc<CapturedRegion>>>,
    pin_jobs: Mutex<BTreeMap<u64, Arc<AtomicBool>>>,
    pin_samples: Mutex<BTreeMap<u64, Arc<ScreenCaptureFrame>>>,
    pin_previews: Mutex<BTreeMap<u64, (u64, Arc<AtomicBool>)>>,
    image_ocr: Mutex<image_ocr::Queue>,
}
fn ocr_image(
    frames: &[CapturedRegion],
    bounds: lexift_core::domain::geometry::Rect,
    mask: Option<&lexift_core::domain::screenshot_mask::Mask>,
    cancel: &AtomicBool,
) -> Result<CapturedRegion> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::new("Screenshot cancelled"));
    }
    let Some(mask) = mask else {
        return crop_frames(frames, bounds);
    };
    let mut image = mask.compose(frames, cancel)?;
    let stride = (image.bounds.right - image.bounds.left) as usize * 4;
    for row in image.pixels.chunks_exact_mut(stride) {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::new("Screenshot cancelled"));
        }
        for [r, g, b, a] in row.as_chunks_mut::<4>().0 {
            let white = 255 - *a;
            *r = r.saturating_add(white);
            *g = g.saturating_add(white);
            *b = b.saturating_add(white);
            *a = 255;
        }
    }
    Ok(image)
}

enum PreviewSaveOutcome {
    Saved(Arc<CapturedRegion>),
    Cancelled,
    Dismissed,
}

fn save_screenshot_with_preview(
    controller: &AppController,
    save: &dyn ImageFilePort,
    clipboard: &dyn ClipboardPort,
    owner: (u64, u64),
    request: ImageSaveRequest,
    cancelled: Arc<AtomicBool>,
) -> Result<PreviewSaveOutcome> {
    use lexift_core::ports::annotation_save::{DirectSaveOutcome, screenshot_save_filename};
    use lexift_ui::{
        ScreenshotSavePreviewAction::{
            Browse, BrowseTag, Cancel, Dismiss, Native, PasteDestination, Save, UseDirectory,
        },
        ScreenshotSavePreviewRequest, ScreenshotSavePreviewUpdate as Update,
    };
    request.validate()?;
    let bounds = request.image.bounds;
    let original = [
        (i64::from(bounds.right) - i64::from(bounds.left)) as u32,
        (i64::from(bounds.bottom) - i64::from(bounds.top)) as u32,
    ];
    let thumbnail =
        lexift_core::domain::image_history::thumbnail::create(&request.image, 1000, 800)?;
    let mut directory = save.default_image_directory();
    let (send, receive) = std::sync::mpsc::channel();
    let display_directory = |directory: &Option<std::path::PathBuf>| {
        directory
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
    };
    controller
        .ui
        .choose_screenshot_save_preview(ScreenshotSavePreviewRequest {
            owner,
            frame: thumbnail,
            original,
            choices: screenshot_save_sizes(controller),
            anchor: lexift_core::domain::geometry::Point {
                x: bounds.left,
                y: bounds.top,
            },
            directory: display_directory(&directory).unwrap_or_default(),
            name: request.default_name.clone(),
            options: request.options.clone(),
            actions: send,
        });

    // Native dialogs, pixel processing and file publication share this owned
    // output worker. UI allows only one action in flight.
    let mut conflict = None;
    while let Ok(action) = receive.recv() {
        if cancelled.load(Ordering::Acquire) {
            return Ok(PreviewSaveOutcome::Cancelled);
        }
        let update = match action {
            Cancel => return Ok(PreviewSaveOutcome::Cancelled),
            Dismiss => return Ok(PreviewSaveOutcome::Dismissed),
            Native => {
                return save
                    .save_image_with_sizes(request, screenshot_save_sizes(controller), cancelled)
                    .map(|image| {
                        image.map_or(PreviewSaveOutcome::Cancelled, PreviewSaveOutcome::Saved)
                    });
            }
            Browse(picker) => match save.choose_directory(picker, cancelled.clone()) {
                Ok(Some(path)) => {
                    tracing::debug!(
                        session = owner.0,
                        operation = owner.1,
                        "Screenshot save folder accepted"
                    );
                    conflict = None;
                    directory = Some(path);
                    Update::Directory(display_directory(&directory))
                }
                Ok(None) => Update::Directory(None),
                Err(_) => Update::Failed,
            },
            BrowseTag(picker) => match save.choose_directory(picker, cancelled.clone()) {
                Ok(path) => Update::TagDirectory(display_directory(&path)),
                Err(_) => Update::DirectoryUnavailable,
            },
            UseDirectory(path) => {
                let target = std::path::PathBuf::from(path);
                if target.is_absolute() && target.is_dir() {
                    conflict = None;
                    directory = Some(target);
                    Update::Directory(display_directory(&directory))
                } else {
                    Update::DirectoryUnavailable
                }
            }
            PasteDestination(text) => {
                use lexift_core::domain::screenshot_save_paths::pasted_destination;
                let text = match text {
                    Some(text) => Some(text),
                    None => clipboard.read_single_file_path().ok().flatten(),
                };
                if text.is_none() {
                    controller
                        .ui
                        .update_screenshot_save_preview(owner, Update::Directory(None));
                    continue;
                }
                let candidate = text
                    .as_deref()
                    .and_then(pasted_destination)
                    .and_then(|target| {
                        let directory = std::path::PathBuf::from(target.directory);
                        if directory.join(&target.file_name).is_dir() {
                            return None;
                        }
                        let (name, format) = request.options.pasted_file_name(&target.file_name)?;
                        Some((directory, name, format))
                    });
                match candidate {
                    Some((target, name, format)) if target.is_absolute() && target.is_dir() => {
                        conflict = None;
                        directory = Some(target);
                        Update::PastedDestination {
                            directory: display_directory(&directory).unwrap_or_default(),
                            name,
                            format,
                        }
                    }
                    Some(_) => Update::DirectoryUnavailable,
                    None => Update::InvalidName,
                }
            }
            Save {
                size,
                name,
                format,
                replace,
            } => {
                tracing::debug!(
                    session = owner.0,
                    operation = owner.1,
                    ?size,
                    ?format,
                    replace,
                    "Screenshot save preview submitted"
                );
                let Some(path) = directory.as_ref().and_then(|dir| {
                    screenshot_save_filename(&name, format).map(|name| dir.join(name))
                }) else {
                    controller
                        .ui
                        .update_screenshot_save_preview(owner, Update::InvalidName);
                    continue;
                };
                let replace = replace && conflict.take().as_ref() == Some(&path);
                conflict = None;
                // Check a usual collision before paying for resize and encoding.
                // The publisher still detects concurrent creation atomically.
                if !replace && path.is_file() {
                    tracing::debug!(
                        session = owner.0,
                        operation = owner.1,
                        "Screenshot save awaiting replacement confirmation"
                    );
                    conflict = Some(path);
                    controller
                        .ui
                        .update_screenshot_save_preview(owner, Update::Conflict);
                    continue;
                }
                let result = (|| {
                    let image = if size == original {
                        request.image.clone()
                    } else {
                        Arc::new(lexift_core::domain::image_resize::resize_to(
                            &request.image,
                            size,
                            &cancelled,
                        )?)
                    };
                    let target = ImageSaveRequest {
                        image: image.clone(),
                        owner: request.owner,
                        default_name: String::new(),
                        title: String::new(),
                        options: request.options.clone(),
                    };
                    save.save_image_at(&target, &path, format, replace, &cancelled)
                        .map(|outcome| (outcome, image))
                })();
                match result {
                    Ok((DirectSaveOutcome::Finished(SaveOutcome::Saved), image)) => {
                        return Ok(PreviewSaveOutcome::Saved(image));
                    }
                    Ok((DirectSaveOutcome::Finished(SaveOutcome::Cancelled), _)) => {
                        return Ok(PreviewSaveOutcome::Cancelled);
                    }
                    Ok((DirectSaveOutcome::Conflict, _)) => {
                        conflict = Some(path);
                        Update::Conflict
                    }
                    Err(_) if cancelled.load(Ordering::Acquire) => {
                        return Ok(PreviewSaveOutcome::Cancelled);
                    }
                    Err(_) => {
                        tracing::debug!(
                            session = owner.0,
                            operation = owner.1,
                            "Screenshot save publication failed"
                        );
                        Update::Failed
                    }
                }
            }
        };
        controller.ui.update_screenshot_save_preview(owner, update);
    }
    Ok(PreviewSaveOutcome::Cancelled)
}

fn screenshot_save_sizes(
    controller: &AppController,
) -> lexift_core::ports::annotation_save::SaveSizeChoices {
    let state = controller.state.lock().unwrap_or_else(|e| e.into_inner());
    let last_size = state.screenshot.last_region.as_ref().and_then(|region| {
        let bounds = region.bounds;
        Some([
            u32::try_from(i64::from(bounds.right) - i64::from(bounds.left)).ok()?,
            u32::try_from(i64::from(bounds.bottom) - i64::from(bounds.top)).ok()?,
        ])
    });
    lexift_ui::image_save_size_choices(
        state.settings.ui_language,
        &state.settings.custom_screenshot_presets,
        last_size,
    )
}

#[cfg(test)]
#[test]
fn masked_ocr_flattens_only_visible_source_pixels_over_white() {
    use lexift_core::domain::geometry::Rect;
    let span = |left, right| Rect {
        left,
        right,
        top: -7,
        bottom: -6,
    };
    let frames = [
        CapturedRegion {
            bounds: span(-3, 0),
            pixels: vec![10, 20, 30, 255, 0, 0, 0, 255, 20, 30, 40, 128],
        },
        CapturedRegion {
            bounds: span(1, 2),
            pixels: vec![90, 80, 70, 255],
        },
    ];
    let mask = lexift_core::domain::screenshot_mask::Mask::from(vec![
        span(-3, -2),
        span(-1, 0),
        span(1, 2),
    ]);
    let result = ocr_image(&frames, span(-3, 2), Some(&mask), &AtomicBool::new(false)).unwrap();
    assert_eq!(result.bounds, span(-3, 2));
    assert_eq!(
        result.pixels,
        [
            10, 20, 30, 255, 255, 255, 255, 255, 147, 157, 167, 255, 255, 255, 255, 255, 90, 80,
            70, 255
        ]
    );
}

impl ScreenshotRuntime {
    pub async fn wait_for_recording_shutdown(&self) {
        recording::wait_for_shutdown(self).await;
    }
    pub fn new(
        capture: CaptureFactory,
        save: Arc<dyn ImageFilePort>,
        render: Arc<dyn AnnotationExportRenderPort>,
        clipboard: Arc<dyn ClipboardPort>,
    ) -> Self {
        Self {
            recording: Default::default(),
            imports: Default::default(),
            recognition: Default::default(),
            auto_save: Default::default(),
            multi_save: Default::default(),
            delay: Default::default(),
            refresh: Default::default(),
            history: Default::default(),
            long: Default::default(),
            capture,
            save,
            render,
            clipboard,
            session: Mutex::new(None),
            frame_archive: Default::default(),
            color_job: Mutex::new(None),
            color_serial: Default::default(),
            pin_pending: Default::default(),
            pin_copy_shutdown: Default::default(),
            live_job: Default::default(),
            pin_restore_job: Default::default(),
            pin_images: Default::default(),
            pin_jobs: Default::default(),
            pin_previews: Default::default(),
            image_ocr: Default::default(),
            pin_samples: Default::default(),
        }
    }
    /// Crop the immutable capture, infer off-thread, then serialize the final clipboard write.
    #[cfg(test)]
    fn recognize_text(
        &self,
        frames: &[CapturedRegion],
        bounds: lexift_core::domain::geometry::Rect,
        cancel: &AtomicBool,
        recognize: impl FnOnce(
            CapturedRegion,
        ) -> std::result::Result<
            String,
            lexift_core::domain::screenshot::OcrOutcome,
        >,
    ) -> Option<lexift_core::domain::screenshot::OcrOutcome> {
        self.deliver_recognition(
            frames,
            bounds,
            cancel,
            lexift_core::domain::ocr::Output::Copy,
            recognize,
        )
        .map(|result| result.expect_err("copy-only OCR cannot produce a view"))
    }

    fn deliver_recognition(
        &self,
        frames: &[CapturedRegion],
        bounds: lexift_core::domain::geometry::Rect,
        cancel: &AtomicBool,
        output: lexift_core::domain::ocr::Output,
        recognize: impl FnOnce(
            CapturedRegion,
        )
            -> std::result::Result<String, lexift_core::domain::ocr::OcrOutcome>,
    ) -> Option<
        std::result::Result<
            lexift_core::domain::ocr::ResultText,
            lexift_core::domain::ocr::OcrOutcome,
        >,
    > {
        self.deliver_recognition_image(
            ocr_image(frames, bounds, None, cancel),
            cancel,
            output,
            recognize,
        )
    }

    fn deliver_recognition_image(
        &self,
        image: Result<CapturedRegion>,
        cancel: &AtomicBool,
        output: lexift_core::domain::ocr::Output,
        recognize: impl FnOnce(
            CapturedRegion,
        )
            -> std::result::Result<String, lexift_core::domain::ocr::OcrOutcome>,
    ) -> Option<
        std::result::Result<
            lexift_core::domain::ocr::ResultText,
            lexift_core::domain::ocr::OcrOutcome,
        >,
    > {
        use lexift_core::domain::ocr::{OcrOutcome, Output, ResultText};
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let recognized = image
            .map_err(|_| OcrOutcome::RecognitionFailed)
            .and_then(recognize);
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let result = match recognized {
            Ok(text) if text.trim().is_empty() => Err(OcrOutcome::Empty),
            Ok(text) if output == Output::View => Ok(ResultText(text)),
            Ok(text) => Err(match self.copy_recognition(&text, cancel)? {
                true => OcrOutcome::Copied,
                false => OcrOutcome::CopyFailed,
            }),
            Err(outcome) => Err(outcome),
        };
        (!cancel.load(Ordering::Acquire)).then_some(result)
    }

    fn copy_recognition(&self, text: &str, cancel: &AtomicBool) -> Option<bool> {
        let _serial = self.color_serial.blocking_lock();
        (!cancel.load(Ordering::Acquire)).then(|| self.clipboard.write_text(text).is_ok())
    }

    fn present_recognition(
        self: &Arc<Self>,
        c: &Arc<AppController>,
        text: lexift_core::domain::ocr::ResultText,
        masked: Option<(u64, u64)>,
    ) {
        let owner = self.clone();
        let runtime = c.runtime.clone();
        let copy: lexift_ui::CopyResultText = Arc::new(move |text, cancel, done| {
            let owner = owner.clone();
            runtime.spawn_blocking(move || {
                if let Some(success) = owner.copy_recognition(&text, &cancel) {
                    done(success);
                }
            });
        });
        if let Some(identity) = masked {
            c.ui.show_masked_recognition_result(identity, text, copy);
        } else {
            c.ui.show_recognition_result(text, copy);
        }
    }
    pub fn sync(&self, state: &lexift_core::domain::screenshot::ScreenshotState, quitting: bool) {
        {
            let mut job = self.recognition.lock().unwrap();
            if job.as_ref().is_some_and(|(session, operation, _)| {
                quitting
                    || state.session != *session
                    || state.operation != *operation
                    || state.phase != lexift_core::domain::screenshot::ScreenshotPhase::Recognizing
            }) && let Some((_, _, cancel)) = job.take()
            {
                cancel.store(true, Ordering::Release);
            }
        }
        if let Some((session, request, stop)) = self.multi_save.lock().unwrap().as_ref()
            && (quitting
                || *session != state.session
                || state
                    .multi
                    .as_ref()
                    .is_none_or(|batch| !batch.running || batch.request != *request))
        {
            stop.store(true, Ordering::Release);
        }
        {
            let mut delay = self.delay.lock().unwrap();
            if delay.as_ref().is_some_and(|(id, _)| {
                quitting
                    || *id != state.session
                    || state.phase != lexift_core::domain::screenshot::ScreenshotPhase::CountingDown
            }) && let Some((_, task)) = delay.take()
            {
                task.abort();
            }
        }
        auto_save::sync(self, state, quitting);
        refresh::sync(self, state, quitting);
        recording::sync(self, quitting);
        long::sync(self, state, quitting);
        let mut color = self.color_job.lock().unwrap_or_else(|p| p.into_inner());
        if color.as_ref().is_some_and(|(s, id, _)| {
            quitting
                || *s != state.session
                || !matches!(
                    state.phase,
                    lexift_core::domain::screenshot::ScreenshotPhase::Selecting
                        | lexift_core::domain::screenshot::ScreenshotPhase::Editing
                )
                || state.color_pending.is_none_or(|p| p.id != *id)
        }) && let Some((_, _, cancel)) = color.take()
        {
            cancel.store(true, Ordering::Release);
        }
        drop(color);
        if quitting {
            self.pin_copy_shutdown.store(true, Ordering::Release);
        }
        self.pin_pending.lock().unwrap().retain(|key, _| {
            !quitting && state.active() && *key == (state.session, state.operation)
        });
        if state.phase != lexift_core::domain::screenshot::ScreenshotPhase::Selecting {
            let port = self
                .session
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|s| (s.id, s.element_port.clone()));
            if let Some((id, Some(port))) = port {
                port.cancel_screenshot_elements(id);
            }
        }
        let retired = {
            let mut session = self.session.lock().unwrap_or_else(|p| p.into_inner());
            if session
                .as_ref()
                .is_some_and(|s| quitting || s.id != state.session || !state.active())
            {
                session.take()
            } else {
                None
            }
        };
        if let Some(s) = retired {
            if !quitting
                && let Some(frame) = state
                    .published_capture
                    .as_ref()
                    .filter(|frame| frame.id == Some(s.id))
            {
                self.frame_archive.lock().unwrap().keep(&s, frame.clone());
            }
            s.retire();
        }
    }
    pub(crate) fn sync_closed_pin(
        &self,
        state: &lexift_core::AppState,
        commands: &[AppCommand],
        quitting: bool,
    ) {
        {
            let mut job = self.pin_restore_job.lock().unwrap();
            if job.as_ref().is_some_and(|(request, _)| {
                quitting
                    || state
                        .pin_restore
                        .is_none_or(|(_, pending)| pending != *request)
            }) && let Some((_, cancel)) = job.take()
            {
                cancel.store(true, Ordering::Release);
            }
        }
        for command in commands {
            if let AppCommand::PinnedImage(PinCommand::AdoptRestored { source, id }) = command {
                let mut images = self.pin_images.lock().unwrap();
                if let Some(image) = images.remove(source) {
                    images.insert(*id, image);
                }
                let mut samples = self.pin_samples.lock().unwrap();
                if let Some(sample) = samples.remove(source) {
                    samples.insert(*id, sample);
                }
            }
        }
        self.sync_pin_resources(
            &state.pinned_images,
            state.closed_pin.as_ref().map(|pin| pin.id),
            quitting,
        );
    }
    #[cfg(test)]
    pub fn sync_pins(&self, pins: &PinStates, quitting: bool) {
        self.sync_pin_resources(pins, None, quitting);
    }
    pub(crate) fn sync_pin_resources(&self, pins: &PinStates, closed: Option<u64>, quitting: bool) {
        self.pin_previews
            .lock()
            .unwrap()
            .retain(|id, (revision, cancel)| {
                let keep = !quitting && pins.get(id).is_some_and(|p| p.revision == *revision);
                if !keep {
                    cancel.store(true, Ordering::Release);
                }
                keep
            });
        self.pin_samples
            .lock()
            .unwrap()
            .retain(|id, _| !quitting && (pins.contains_key(id) || closed == Some(*id)));
        self.pin_images
            .lock()
            .unwrap()
            .retain(|id, _| !quitting && (pins.contains_key(id) || closed == Some(*id)));
        self.pin_jobs.lock().unwrap().retain(|id, cancel| {
            let keep = !quitting && pins.get(id).is_some_and(|p| p.busy);
            if !keep {
                cancel.store(true, Ordering::Release);
            }
            keep
        });
    }
    #[cfg(test)]
    pub(crate) fn install_test_pin_source(&self, id: u64, image: Arc<CapturedRegion>) {
        self.pin_images.lock().unwrap().insert(id, image);
    }
    pub fn execute_pin(self: &Arc<Self>, controller: &Arc<AppController>, command: PinCommand) {
        match command {
            PinCommand::Live(command) => window_pin::execute(self, controller, command),
            PinCommand::CheckClosed { id } => {
                let base = self.pin_images.lock().unwrap().get(&id).cloned();
                let sample = self.pin_samples.lock().unwrap().get(&id).cloned();
                let retained = base.is_some_and(|base| {
                    let mut seen = std::collections::HashSet::new();
                    std::iter::once(base.as_ref())
                        .chain(sample.iter().flat_map(|frame| frame.regions.iter()))
                        .filter(|region| seen.insert(region.pixels.as_ptr()))
                        .try_fold(0usize, |total, region| {
                            total.checked_add(region.pixels.capacity())
                        })
                        .is_some_and(|bytes| bytes <= 512 * 1024 * 1024)
                });
                controller.dispatch(AppEvent::PinnedImage(PinEvent::ClosedResources {
                    id,
                    retained,
                }));
            }
            PinCommand::RestoreClosed {
                pin,
                request,
                anchor,
            } => {
                let cancel = Arc::new(AtomicBool::new(false));
                {
                    let state = controller.state.lock().unwrap();
                    if state.pin_restore != Some((pin.id, request)) {
                        return;
                    }
                    *self.pin_restore_job.lock().unwrap() = Some((request, cancel.clone()));
                }
                let base = self.pin_images.lock().unwrap().get(&pin.id).cloned();
                let samples = self.pin_samples.lock().unwrap().get(&pin.id).cloned();
                let this = self.clone();
                let c = controller.clone();
                controller.runtime.spawn_blocking(move || {
                    if let Some(base) = base
                        && let Ok(image) = this.compose_pin(
                            &base,
                            samples.clone(),
                            pin.document.as_ref(),
                            pin.hidden,
                            &cancel,
                        )
                        && !cancel.load(Ordering::Acquire)
                        && c.state.lock().unwrap().pin_restore == Some((pin.id, request))
                        && c.ui.show_restored_pin(
                            pin.clone(),
                            request,
                            anchor,
                            Arc::new(image),
                            base,
                            samples,
                        )
                    {
                        return;
                    }
                    c.dispatch(AppEvent::PinnedImage(PinEvent::RestoreFinished {
                        source: pin.id,
                        request,
                        id: None,
                    }));
                });
            }
            PinCommand::AdoptRestored { id, .. } => {
                let bounds = self
                    .pin_images
                    .lock()
                    .unwrap()
                    .get(&id)
                    .map(|image| image.bounds);
                if let Some(bounds) = bounds {
                    controller
                        .dispatch(AppEvent::PinnedImage(PinEvent::SourceReady { id, bounds }));
                }
            }
            PinCommand::ApplyVisibility(request) => {
                if !controller.ui.apply_pinned_visibility(request) {
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::WindowVisibility(
                        lexift_core::domain::pinned_image::visibility::Event::Applied {
                            request,
                            result: Err(lexift_core::Error::new("Window unavailable")),
                        },
                    )));
                }
            }
            PinCommand::ApplyInteraction {
                id,
                request,
                policy,
            } => {
                if !controller.ui.apply_pinned_interaction(id, request, policy) {
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::InteractionApplied {
                        id,
                        request,
                        result: Err(lexift_core::Error::new("Window unavailable")),
                    }));
                }
            }
            PinCommand::RetainHistory { id, ticket } => {
                let asset = self.history.lock().unwrap().assets.get(&ticket).cloned();
                if let Some(asset) = asset {
                    self.pin_images
                        .lock()
                        .unwrap()
                        .insert(id, asset.base.clone());
                    self.pin_samples
                        .lock()
                        .unwrap()
                        .insert(id, asset.samples.clone());
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::SourceReady {
                        id,
                        bounds: asset.base.bounds,
                    }));
                }
            }
            PinCommand::PresentRecognition(text) => {
                self.present_recognition(controller, text, None)
            }
            PinCommand::Recognize {
                id,
                request,
                strategy,
            } => {
                let base = self.pin_images.lock().unwrap().get(&id).cloned();
                let Some(base) = base else {
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::Recognized {
                        id,
                        operation: request.operation,
                        revision: request.revision,
                        outcome: lexift_core::domain::ocr::OcrOutcome::RecognitionFailed,
                    }));
                    return;
                };
                self.enqueue_image_ocr(
                    controller,
                    image_ocr::Identity::Pin { id, request },
                    request.bounds,
                    strategy,
                    image_ocr::Source::Single(base),
                );
            }
            PinCommand::BeginEdit { id, edit } => controller.ui.begin_pinned_edit(id, edit),
            PinCommand::EndEdit { id, edit } => controller.ui.end_pinned_edit(id, edit),
            PinCommand::Render {
                id,
                revision,
                document,
                hidden,
            } => {
                let Some(base) = self.pin_images.lock().unwrap().get(&id).cloned() else {
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::PreviewFailed {
                        id,
                        revision,
                        error: "Screenshot unavailable".into(),
                    }));
                    return;
                };
                let samples = self.pin_samples.lock().unwrap().get(&id).cloned();
                let cancel = Arc::new(AtomicBool::new(false));
                if let Some((_, old)) = self
                    .pin_previews
                    .lock()
                    .unwrap()
                    .insert(id, (revision, cancel.clone()))
                {
                    old.store(true, Ordering::Release);
                }
                let this = self.clone();
                let c = controller.clone();
                let spawned = std::thread::Builder::new()
                    .name("pinned-image-preview".into())
                    .spawn(move || {
                        let result =
                            this.compose_pin(&base, samples, Some(&document), hidden, &cancel);
                        if !cancel.load(Ordering::Acquire) {
                            match result {
                                Ok(image) => {
                                    c.dispatch(AppEvent::PinnedImage(PinEvent::Rendered {
                                        id,
                                        revision,
                                    }));
                                    c.ui.present_pinned_image(id, revision, Arc::new(image))
                                }
                                Err(error) => {
                                    c.dispatch(AppEvent::PinnedImage(PinEvent::PreviewFailed {
                                        id,
                                        revision,
                                        error: error.to_string(),
                                    }))
                                }
                            }
                        }
                    });
                if let Err(error) = spawned {
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::PreviewFailed {
                        id,
                        revision,
                        error: error.to_string(),
                    }));
                }
            }
            PinCommand::Retain { id, source } => {
                let pending = self.pin_pending.lock().unwrap().remove(&source);
                if let Some(PendingPin {
                    base,
                    samples,
                    clipboard_image,
                }) = pending
                {
                    let bounds = base.bounds;
                    self.pin_images.lock().unwrap().insert(id, base);
                    self.pin_samples.lock().unwrap().insert(id, samples);
                    controller
                        .dispatch(AppEvent::PinnedImage(PinEvent::SourceReady { id, bounds }));
                    if let Some(image) = clipboard_image {
                        self.copy_presented_pin(controller, id, image);
                    }
                }
            }
            PinCommand::Drop { id } => {
                controller.ui.close_pinned_image(id);
                if controller
                    .state
                    .lock()
                    .unwrap()
                    .closed_pin
                    .as_ref()
                    .is_none_or(|pin| pin.id != id)
                {
                    self.pin_images.lock().unwrap().remove(&id);
                    self.pin_samples.lock().unwrap().remove(&id);
                }
                if let Some(cancel) = self.pin_jobs.lock().unwrap().remove(&id) {
                    cancel.store(true, Ordering::Release);
                }
            }
            PinCommand::Output {
                id,
                operation,
                kind,
                owner,
                title,
                document,
                hidden,
            } => {
                let image = self.pin_images.lock().unwrap().get(&id).cloned();
                let Some(image) = image else {
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::Completed {
                        id,
                        operation,
                        result: Err(Error::new("Screenshot unavailable")),
                    }));
                    return;
                };
                let cancel = Arc::new(AtomicBool::new(false));
                self.pin_jobs.lock().unwrap().insert(id, cancel.clone());
                let samples = self.pin_samples.lock().unwrap().get(&id).cloned();
                let this = self.clone();
                let c = controller.clone();
                let spawned = std::thread::Builder::new()
                    .name("pinned-image-output".into())
                    .spawn(move || {
                        let result = this
                            .compose_pin(&image, samples.clone(), document.as_ref(), hidden, &cancel)
                            .and_then(|output| {
                                let result = this.output_pin_image(&output, kind, owner, title, &cancel, crate::annotation_export::save_options(&c));
                                if matches!(result, Ok(SaveOutcome::Saved)) {
                                    this.retain_history(&c,
                                        lexift_core::domain::image_history::workflow::OutputKey::Pin { id, operation },
                                        lexift_core::domain::image_history::ImageSnapshot {
                                            base:image.clone(), samples:samples.unwrap_or_else(|| Arc::new(ScreenCaptureFrame { revision: 0, serial: 0, regions: vec![] })),
                                            document:history::retained_document(document.as_ref(),image.bounds), hidden }, Arc::new(output));
                                }
                                result
                            });
                        c.dispatch(AppEvent::PinnedImage(PinEvent::Completed {
                            id,
                            operation,
                            result,
                        }));
                    });
                if let Err(e) = spawned {
                    controller.dispatch(AppEvent::PinnedImage(PinEvent::Completed {
                        id,
                        operation,
                        result: Err(Error::new(e.to_string())),
                    }));
                }
            }
        }
    }
    /// Background-only output of unchanged source pixels; view scale and glow are irrelevant.
    fn compose_pin(
        &self,
        base: &Arc<CapturedRegion>,
        samples: Option<Arc<ScreenCaptureFrame>>,
        document: Option<&ExportRequest>,
        hidden: bool,
        cancel: &AtomicBool,
    ) -> Result<CapturedRegion> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::new("Screenshot cancelled"));
        }
        let visible = document.map_or(base.bounds, |d| {
            d.snapshot.session.image_crop.unwrap_or(base.bounds)
        });
        let orientation =
            document.map_or(Default::default(), |d| d.snapshot.session.image_orientation);
        let color = document.map_or(Default::default(), |d| d.snapshot.session.image_color);
        let image_scale = document.map_or(Default::default(), |d| d.snapshot.session.image_scale);
        let radius = document.map_or(0, |d| d.snapshot.session.image_corner_radius);
        let Some(document) = document.filter(|_| !hidden) else {
            let mut pixels = crop_frames(std::slice::from_ref(base.as_ref()), visible)?;
            if let Some(mask) = document.and_then(|d| d.snapshot.session.image_mask.as_ref()) {
                mask.clip(&mut pixels.pixels, visible, cancel)?;
            }
            lexift_core::domain::screenshot_rounding::apply(
                &mut pixels.pixels,
                visible,
                visible,
                radius,
                None,
                cancel,
            )?;
            return lexift_core::domain::image_transform::finish_scaled(
                pixels,
                base.bounds,
                orientation,
                color,
                image_scale,
                cancel,
            );
        };
        let mut snapshot = (*document.snapshot).clone();
        snapshot.monitor = base.bounds;
        snapshot.monitors = document.snapshot.monitors.clone();
        let capture = Arc::new(ScreenCaptureFrame {
            revision: document.request,
            serial: document.request,
            regions: std::iter::once((**base).clone())
                .chain(samples.iter().flat_map(|s| s.regions.iter().cloned()))
                .collect(),
        });
        let mut rendered = Vec::new();
        for (monitor, scale) in lexift_core::domain::screen_snapshot::render_partitions(
            base.bounds,
            &snapshot.monitors,
            snapshot.scale,
        ) {
            snapshot.monitor = monitor;
            snapshot.scale = scale;
            rendered.push(self.render.compose(&snapshot, capture.clone(), cancel)?);
        }
        let mut image = crop_frames(&rendered, visible)?;
        lexift_core::domain::screenshot_rounding::apply(
            &mut image.pixels,
            visible,
            visible,
            radius,
            None,
            cancel,
        )?;
        lexift_core::domain::image_transform::finish_scaled(
            image,
            base.bounds,
            orientation,
            color,
            image_scale,
            cancel,
        )
    }

    fn output_pin_image(
        &self,
        image: &CapturedRegion,
        kind: PinOutput,
        owner: Option<lexift_core::ports::magnifier::WindowToken>,
        title: String,
        cancel: &Arc<AtomicBool>,
        options: lexift_core::ports::annotation_save::ImageSaveOptions,
    ) -> Result<SaveOutcome> {
        if cancel.load(Ordering::Acquire) {
            return Ok(SaveOutcome::Cancelled);
        }
        match kind {
            PinOutput::Copy => self.write_image(image, cancel).map(|_| SaveOutcome::Saved),
            PinOutput::Save => self.save.save_image(
                ImageSaveRequest {
                    image: Arc::new(image.clone()),
                    owner,
                    default_name: "Lexift.png".into(),
                    title,
                    options,
                },
                cancel.clone(),
            ),
        }
    }
    /// A service gate orders writes; no runtime-state lock is held across the clipboard Port.
    async fn write_color(
        &self,
        value: lexift_core::domain::screenshot::PickerValue,
        cancel: Arc<AtomicBool>,
    ) -> Result<()> {
        let _gate = self.color_serial.lock().await;
        let clipboard = self.clipboard.clone();
        tokio::task::spawn_blocking(move || {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::new("Color copy cancelled"));
            }
            clipboard.write_text(&value.text())
        })
        .await
        .unwrap_or_else(|_| Err(Error::new("Color copy worker failed")))
    }
    /// Image output follows any color write that has already entered the clipboard Port.
    fn write_image(&self, image: &CapturedRegion, cancelled: &AtomicBool) -> Result<()> {
        let _gate = self.color_serial.blocking_lock();
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::new("Screenshot cancelled"));
        }
        self.clipboard.write_image(image)
    }
    /// A successfully opened pin owns this copy after the screenshot session retires.
    fn copy_presented_pin(
        self: &Arc<Self>,
        controller: &Arc<AppController>,
        id: u64,
        image: Arc<CapturedRegion>,
    ) {
        let runtime = self.clone();
        let controller = controller.clone();
        controller.clone().runtime.spawn_blocking(move || {
            let result = runtime.write_image(&image, &runtime.pin_copy_shutdown);
            if result.is_err() && !runtime.pin_copy_shutdown.load(Ordering::Acquire) {
                tracing::warn!(pin = id, "Could not copy pinned screenshot");
                controller
                    .ui
                    .show_pin_copy_failure(lexift_core::domain::geometry::Point {
                        x: image.bounds.left,
                        y: image.bounds.top,
                    });
            }
        });
    }

    pub fn execute(self: &Arc<Self>, controller: &Arc<AppController>, command: ScreenshotCommand) {
        match command {
            ScreenshotCommand::PickSaveDirectory {
                owner,
                request,
                enable,
            } => {
                auto_save::choose_directory(self, controller, owner, request, enable);
            }
            ScreenshotCommand::AutoSave {
                session,
                operation,
                name,
                directory,
                image,
            } => {
                auto_save::enqueue(
                    self,
                    controller,
                    auto_save::Job {
                        session,
                        operation,
                        name,
                        directory,
                        image,
                    },
                );
            }
            ScreenshotCommand::PrepareMaskEditor {
                session,
                mode,
                edit,
            } => {
                let source = self
                    .session
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|s| s.id == session)
                    .and_then(|s| {
                        Some((
                            if mode == lexift_core::domain::screenshot::SelectionMode::Windows {
                                s.raw_frames.as_ref().or(s.frames.as_ref())?.clone()
                            } else {
                                s.frames.clone()?
                            },
                            s.cancelled.clone(),
                        ))
                    });
                let controller = controller.clone();
                controller.clone().runtime.spawn_blocking(move || {
                    let result = (|| {
                        let (frames, cancelled) =
                            source.ok_or_else(|| Error::new("Screenshot unavailable"))?;
                        let bytes = frames.iter().map(|frame| frame.pixels.len()).sum::<usize>();
                        if bytes.checked_mul(5).is_none_or(|n| n > 512 * 1024 * 1024) {
                            return Err(Error::new("Window selection is too large"));
                        }
                        let mut regions = Vec::with_capacity(frames.len());
                        for frame in frames.iter() {
                            if cancelled.load(Ordering::Acquire) {
                                return Err(Error::new("Screenshot unavailable"));
                            }
                            let mut frame = frame.clone();
                            if mode != lexift_core::domain::screenshot::SelectionMode::Rectangle {
                                lexift_core::domain::screenshot_windows::clip_pixels(
                                    &mut frame.pixels,
                                    frame.bounds,
                                    &edit.mask,
                                    &cancelled,
                                )?;
                            }
                            regions.push(frame);
                        }
                        Ok(Arc::new(ScreenCaptureFrame {
                            revision: session,
                            serial: edit.request,
                            regions,
                        }))
                    })();
                    controller
                        .ui
                        .prepare_mask_editor(session, edit.request, result);
                });
            }
            ScreenshotCommand::OutputMask {
                session,
                operation,
                mask,
                mode,
                target,
                quick_save_prefix,
                decoration,
                cursor,
            } => {
                let pin = matches!(target, lexift_core::domain::screenshot::MaskTarget::Pin);
                let copy_pin = pin
                    && controller
                        .state
                        .lock()
                        .unwrap()
                        .settings
                        .screenshot_pin_copy;
                let multi_window = mode == lexift_core::domain::screenshot::SelectionMode::Windows;
                let current = self
                    .session
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|job| job.id == session)
                    .and_then(|job| {
                        Some((
                            if multi_window {
                                job.raw_frames.as_ref().or(job.frames.as_ref())?.clone()
                            } else {
                                job.frames.clone()?
                            },
                            job.source.clone(),
                            job.cancelled.clone(),
                        ))
                    });
                let controller = controller.clone();
                let this = self.clone();
                controller.clone().runtime.spawn_blocking(move || {
                    let mut dismissed = false;
                    let result = (|| {
                        let (frames, source, cancelled) = current.ok_or_else(|| Error::new("Screenshot is unavailable"))?;
                        let image = if let Some(cursor) = cursor {
                            let mut image = mask.compose_frozen_pixels(&frames, &cancelled)?;
                            cursor.paint_desktop(&mut image, &frames, Some(&mask));
                            mask.clip(&mut image.pixels, image.bounds, &cancelled)?;
                            image
                        } else {
                            mask.compose(&frames, &cancelled)?
                        };
                        let image = if let Some(decoration) = decoration {
                            decoration.compose(image, 0, &cancelled)?
                        } else {
                            image
                        };
                        let image = Arc::new(image);
                        use lexift_core::domain::screenshot::MaskTarget;
                        let mut saved_image = None;
                        let result = match target {
                            MaskTarget::Pin => {
                                let mut document = history::retained_document(None, image.bounds);
                                let snapshot = Arc::make_mut(&mut document.snapshot);
                                snapshot.scale = source.snapshot.scale;
                                // The masked image is a single editable surface, including
                                // transparent holes between physical displays.
                                snapshot.monitors = vec![(image.bounds, snapshot.scale)];
                                let samples = Arc::new(ScreenCaptureFrame { revision: 0, serial: 0, regions: vec![] });
                                this.retain_history(&controller,
                                    lexift_core::domain::image_history::workflow::OutputKey::Screenshot { session, operation },
                                    lexift_core::domain::image_history::ImageSnapshot {
                                        base: image.clone(), samples: samples.clone(),
                                        document: document.clone(), hidden: false,
                                    }, image.clone());
                                let current = this.session.lock().unwrap();
                                if current.as_ref().is_some_and(|job| job.id == session && !cancelled.load(Ordering::Acquire)) {
                                    this.pin_pending.lock().unwrap().insert((session, operation), PendingPin {
                                        base: image.clone(),
                                        samples: samples.clone(),
                                        clipboard_image: copy_pin.then(|| image.clone()),
                                    });
                                    drop(current);
                                    controller.ui.show_editable_pinned_screenshot(session, operation,
                                        image.clone(), image, samples, document);
                                }
                                return Ok(SaveOutcome::Cancelled);
                            }
                            MaskTarget::Copy => {
                                this.write_image(&image, &cancelled)?;
                                SaveOutcome::Saved
                            }
                            MaskTarget::QuickSave { owner } => {
                                let prefix = quick_save_prefix.ok_or_else(|| Error::new("Missing quick save filename"))?;
                                quick_save_screenshot(
                                    &controller,
                                    this.save.as_ref(),
                                    (session, operation),
                                    ImageSaveRequest {
                                        image: image.clone(),
                                        owner,
                                        default_name: prefix.for_snapshot(&source.snapshot.name),
                                        title: source.snapshot.title.clone(),
                                        options: crate::annotation_export::save_options(&controller),
                                    },
                                    &cancelled,
                                )?
                            }
                            MaskTarget::Save { owner, title } => {
                                let mut options = crate::annotation_export::save_options(&controller);
                                options.formats.retain(|format| *format == options.default_format);
                                match save_screenshot_with_preview(&controller, this.save.as_ref(), this.clipboard.as_ref(), (session, operation), ImageSaveRequest {
                                    image: image.clone(), owner, default_name: source.snapshot.name.clone(), title, options,
                                }, cancelled)? {
                                    PreviewSaveOutcome::Saved(image) => {
                                        saved_image = Some(image);
                                        SaveOutcome::Saved
                                    }
                                    PreviewSaveOutcome::Cancelled => SaveOutcome::Cancelled,
                                    PreviewSaveOutcome::Dismissed => {
                                        dismissed = true;
                                        SaveOutcome::Cancelled
                                    }
                                }
                            }
                        };
                        if result == SaveOutcome::Saved {
                            this.retain_history(&controller,
                                lexift_core::domain::image_history::workflow::OutputKey::Screenshot { session, operation },
                                lexift_core::domain::image_history::ImageSnapshot {
                                    base: image.clone(),
                                    samples: Arc::new(ScreenCaptureFrame { revision: 0, serial: 0, regions: vec![] }),
                                    document: history::retained_document(None, image.bounds),
                                    hidden: false,
                                }, saved_image.unwrap_or(image));
                        }
                        Ok(result)
                    })();
                    if dismissed {
                        controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::SavePreviewDismissed { session, operation }));
                    } else if !pin || result.is_err() {
                        controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::MaskedOutputFinished(session, operation, result)));
                    }
                });
            }
            ScreenshotCommand::SaveRegions {
                session,
                request,
                areas,
                owner,
                title,
                cursor,
            } => {
                use lexift_core::domain::screenshot_multi::Action;
                let current = self
                    .session
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|job| job.id == session)
                    .and_then(|job| Some((job.frames.clone()?, job.source.clone())));
                let Some((frames, source)) = current else {
                    controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::Multi(
                        session,
                        Action::Finished(request, Some("Screenshot is unavailable".into())),
                    )));
                    return;
                };
                let stop = Arc::new(AtomicBool::new(false));
                *self.multi_save.lock().unwrap() = Some((session, request, stop.clone()));
                let this = self.clone();
                let controller = controller.clone();
                controller.clone().runtime.spawn_blocking(move || {
                    let emit = |action| {
                        controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::Multi(
                            session, action,
                        )))
                    };
                    let directory = this.save.choose_directory(
                        lexift_core::ports::annotation_save::ImageOpenRequest {
                            owner,
                            title: title.clone(),
                        },
                        stop.clone(),
                    );
                    let mut error = None;
                    match directory {
                        Ok(Some(directory)) if !stop.load(Ordering::Acquire) => {
                            emit(Action::DirectoryAccepted(request));
                            let stem = std::path::Path::new(&source.snapshot.name)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("Lexift");
                            for (number, area) in areas {
                                if stop.load(Ordering::Acquire) {
                                    break;
                                }
                                let result = crop_frames(&frames, area.bounds).and_then(|mut image| {
                                    if let Some(cursor) = &cursor {
                                        cursor.paint_desktop(&mut image, &frames, None);
                                    }
                                    let image = Arc::new(image);
                                    this.save
                                        .quick_save_png(
                                            ImageSaveRequest {
                                                image: image.clone(),
                                                owner,
                                                default_name: format!("{stem}-{number}.png"),
                                                title: title.clone(),
                                                options: crate::annotation_export::save_options(
                                                    &controller,
                                                ),
                                            },
                                            &directory,
                                            stop.clone(),
                                        )
                                        .map(|outcome| (outcome, image))
                                });
                                match result {
                                    Ok((SaveOutcome::Saved, image)) => {
                                        this.retain_history(
                                            &controller,
                                            lexift_core::domain::image_history::workflow::OutputKey::MultiRegion {
                                                session,
                                                request,
                                                id: area.id,
                                            },
                                            lexift_core::domain::image_history::ImageSnapshot {
                                                base: image.clone(),
                                                samples: Arc::new(ScreenCaptureFrame { revision: 0, serial: 0, regions: vec![] }),
                                                document: history::retained_document(
                                                    None,
                                                    area.bounds,
                                                ),
                                                hidden: false,
                                            },
                                            image,
                                        );
                                        emit(Action::Item(request, area.id, Ok(())))
                                    }
                                    Ok((SaveOutcome::Cancelled, _)) => break,
                                    Err(error) => {
                                        emit(Action::Item(request, area.id, Err(error.to_string())))
                                    }
                                }
                            }
                        }
                        Ok(_) => {}
                        Err(failure) => error = Some(failure.to_string()),
                    }
                    {
                        let mut job = this.multi_save.lock().unwrap();
                        if job
                            .as_ref()
                            .is_some_and(|(s, r, _)| (*s, *r) == (session, request))
                        {
                            job.take();
                        }
                    }
                    emit(Action::Finished(request, error));
                });
            }
            ScreenshotCommand::StopRegions(session, request) => {
                if let Some((_, _, stop)) = self
                    .multi_save
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|(s, r, _)| (*s, *r) == (session, request))
                {
                    stop.store(true, Ordering::Release);
                }
            }
            ScreenshotCommand::Recording(command) => recording::execute(self, controller, command),
            ScreenshotCommand::Refresh(command) => refresh::execute(self, controller, command),
            ScreenshotCommand::FreezeShortcut { id, trigger } => {
                controller.ui.freeze_screenshot_shortcut(id, trigger)
            }
            ScreenshotCommand::Long(command) => long::execute(self, controller, command),
            ScreenshotCommand::PresentRecognition(text) => {
                self.present_recognition(controller, text, None)
            }
            ScreenshotCommand::PresentMaskedRecognition(session, operation, text) => {
                self.present_recognition(controller, text, Some((session, operation)));
            }
            ScreenshotCommand::Recognize {
                output,
                session,
                operation,
                bounds,
                image,
                strategy,
                mask,
                raw,
            } => {
                let frames = if image.is_none() {
                    self.session
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .filter(|s| s.id == session)
                        .and_then(|s| {
                            if raw {
                                s.raw_frames.as_ref().or(s.frames.as_ref())
                            } else {
                                s.frames.as_ref()
                            }
                        })
                        .cloned()
                } else {
                    None
                };
                if image.is_none() && frames.is_none() {
                    controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::Recognized {
                        session,
                        operation,
                        outcome: lexift_core::domain::ocr::OcrOutcome::RecognitionFailed,
                    }));
                    return;
                }
                let cancel = Arc::new(AtomicBool::new(false));
                {
                    let state = controller.state.lock().unwrap();
                    if state.screenshot.session != session
                        || state.screenshot.operation != operation
                        || state.screenshot.phase
                            != lexift_core::domain::screenshot::ScreenshotPhase::Recognizing
                    {
                        return;
                    }
                    *self.recognition.lock().unwrap() = Some((session, operation, cancel.clone()));
                }
                let this = self.clone();
                let c = controller.clone();
                controller.runtime.spawn_blocking(move || {
                    let image = match (image, frames) {
                        (Some(image), _) => Ok(Arc::unwrap_or_clone(image)),
                        (None, Some(frames)) => {
                            ocr_image(&frames, bounds, mask.as_deref(), &cancel)
                        }
                        (None, None) => return,
                    };
                    let outcome = this.deliver_recognition_image(image, &cancel, output, |image| {
                        c.ocr
                            .as_ref()
                            .ok_or(
                                lexift_core::domain::screenshot::OcrOutcome::ResourcesUnavailable,
                            )
                            .and_then(|ocr| ocr.recognize_for_copy(&c, image, &strategy, &cancel))
                    });
                    if let Some(outcome) = outcome {
                        c.dispatch(AppEvent::Screenshot(match outcome {
                            Ok(text) => ScreenshotEvent::RecognitionText {
                                session,
                                operation,
                                text,
                            },
                            Err(outcome) => ScreenshotEvent::Recognized {
                                session,
                                operation,
                                outcome,
                            },
                        }));
                    }
                });
            }
            ScreenshotCommand::CopyColor { session, request } => {
                let cancel = Arc::new(AtomicBool::new(false));
                if let Some((_, _, old)) = self
                    .color_job
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .replace((session, request.id, cancel.clone()))
                {
                    old.store(true, Ordering::Release);
                }
                let runtime = self.clone();
                let controller = controller.clone();
                let task_runtime = controller.runtime.clone();
                task_runtime.spawn(async move {
                    let result = runtime.write_color(request.value, cancel).await;
                    controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::ColorCopied {
                        session,
                        request: request.id,
                        result,
                    }));
                });
            }

            ScreenshotCommand::QueryElements(query) => {
                let owned = self
                    .session
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .filter(|s| s.id == query.session && !s.cancelled.load(Ordering::Acquire))
                    .and_then(|s| s.element_port.clone().map(|p| (p, s.cancelled.clone())));
                if let Some((port, cancelled)) = owned {
                    let controller = controller.clone();
                    let _ = port.query_screenshot_elements(
                        query,
                        cancelled,
                        Box::new(move |result| {
                            controller.dispatch(AppEvent::Screenshot(
                                ScreenshotEvent::ElementsPrepared(result),
                            ));
                        }),
                    );
                }
            }
            ScreenshotCommand::CancelElements { session } => {
                let port = self
                    .session
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .filter(|s| s.id == session)
                    .and_then(|s| s.element_port.clone());
                if let Some(port) = port {
                    port.cancel_screenshot_elements(session);
                }
            }
            ScreenshotCommand::ReuseRegion {
                session,
                host,
                request,
                bounds,
            } => {
                controller
                    .ui
                    .reuse_screenshot_region(session, host, request, bounds);
            }
            ScreenshotCommand::ApplyEditedRegion { session, bounds } => {
                controller
                    .ui
                    .apply_screenshot_history_region(session, bounds);
            }
            ScreenshotCommand::PrepareHistoryFrame {
                session,
                request,
                newer,
            } => {
                frame_history::prepare(self, controller, session, request, newer);
            }
            ScreenshotCommand::PresentHistoryFrame { session, request } => {
                frame_history::present(self, controller, session, request);
            }
            ScreenshotCommand::UpdateElements(result) => {
                controller.ui.update_screenshot_elements(result);
            }
            ScreenshotCommand::Restore { session } => {
                if let Some((_, _, stop)) = self
                    .multi_save
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|(s, _, _)| *s == session)
                {
                    stop.store(true, Ordering::Release);
                }
                controller.ui.restore_screenshot(session);
            }
            ScreenshotCommand::Show { session } => {
                let frames = self
                    .session
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .filter(|s| s.id == session)
                    .and_then(|s| {
                        s.frames
                            .clone()
                            .map(|f| (f, s.windows.clone(), s.raw_frames.clone()))
                    });
                if let Some((frames, windows, raw_frames)) = frames {
                    let capture = Arc::new(lexift_ui::FrozenCapture::new(frames.clone()));
                    let history = lexift_ui::ScreenshotHistoryView {
                        transition: None,
                        available: self.frame_archive.lock().unwrap().available(&frames),
                    };
                    controller.ui.show_screenshot_capture(
                        session, frames, capture, windows, raw_frames, history,
                    );
                }
            }
            ScreenshotCommand::Countdown {
                session,
                delay,
                request,
            } => {
                let this = self.clone();
                let c = controller.clone();
                controller.ui.begin_screenshot_delay(session, delay, Box::new(move |result| {
                    match result {
                        Err(error) => c.dispatch(AppEvent::Screenshot(ScreenshotEvent::Failed { session, error: error.to_string() })),
                        Ok(deadline) => {
                            let c2 = c.clone();
                            let state = c.state.lock().unwrap();
                            if state.screenshot.session != session || state.screenshot.phase != lexift_core::domain::screenshot::ScreenshotPhase::CountingDown { return; }
                            let mut slot = this.delay.lock().unwrap();
                            let task = c.runtime.spawn(async move {
                                tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
                                tracing::debug!(session, lateness_ms=deadline.elapsed().as_secs_f64()*1000., "Screenshot countdown deadline reached");
                                c2.dispatch(AppEvent::Screenshot(ScreenshotEvent::DelayElapsed { session, request }));
                            });
                            *slot = Some((session, task));
                        }
                    }
                }));
            }
            ScreenshotCommand::Prepare { session, request } => {
                let cancelled = Arc::new(AtomicBool::new(false));
                let multi_window = controller
                    .state
                    .lock()
                    .unwrap()
                    .screenshot
                    .windows
                    .is_some();
                let element_port = (self.capture)();
                let old = self
                    .session
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .replace(Session {
                        source: request.clone(),
                        id: session,
                        cancelled: cancelled.clone(),
                        frames: None,
                        raw_frames: None,
                        long_source_frames: None,
                        element_port,
                        windows: Vec::new(),
                        history_live: None,
                        history_pending: None,
                    });
                if let Some(old) = old {
                    old.retire();
                }
                let this = self.clone();
                let worker_controller = controller.clone();
                controller.ui.suspend_for_screenshot(
                    session,
                    Box::new(move |ready| {
                        if cancelled.load(Ordering::Acquire) {
                            return;
                        }
                        let pointer = match ready {
                            Ok(pointer) => pointer,
                            Err(error) => {
                                worker_controller.dispatch(AppEvent::Screenshot(
                                    ScreenshotEvent::Prepared {
                                        session,
                                        result: Err(error),
                                    },
                                ));
                                return;
                            }
                        };
                        let failure_controller = worker_controller.clone();
                        let spawned = std::thread::Builder::new()
                            .name("screenshot-prepare".into())
                            .spawn(move || {
                                let started = std::time::Instant::now();
                                let result = this.prepare(
                                    &request,
                                    &cancelled,
                                    pointer,
                                    session,
                                    multi_window,
                                );
                                match result {
                                    Ok(prepared) => {
                                        if !prepared.layers.is_empty() || multi_window {
                                            worker_controller.dispatch(AppEvent::Screenshot(
                                                ScreenshotEvent::WindowLayers(
                                                    session,
                                                    prepared.layers,
                                                ),
                                            ));
                                        }
                                        let layout =
                                            prepared.frames.iter().map(|f| f.bounds).collect();
                                        {
                                            let mut slot = this
                                                .session
                                                .lock()
                                                .unwrap_or_else(|p| p.into_inner());
                                            let Some(s) = slot.as_mut().filter(|s| {
                                                s.id == session
                                                    && !s.cancelled.load(Ordering::Acquire)
                                            }) else {
                                                return;
                                            };
                                            s.frames = Some(Arc::new(prepared.frames));
                                            s.raw_frames = prepared.raw_frames;
                                            s.windows = prepared.windows;
                                        }
                                        worker_controller.dispatch(AppEvent::Screenshot(
                                            ScreenshotEvent::CursorFrozen(session, prepared.cursor),
                                        ));
                                        tracing::debug!(
                                            session,
                                            elapsed_ms = started.elapsed().as_millis(),
                                            "Screenshot first frame dispatched"
                                        );
                                        worker_controller.dispatch(AppEvent::Screenshot(
                                            ScreenshotEvent::Prepared {
                                                session,
                                                result: Ok(layout),
                                            },
                                        ));
                                    }
                                    Err(error) => worker_controller.dispatch(AppEvent::Screenshot(
                                        ScreenshotEvent::Prepared {
                                            session,
                                            result: Err(error),
                                        },
                                    )),
                                }
                            });
                        if let Err(error) = spawned {
                            failure_controller.dispatch(AppEvent::Screenshot(
                                ScreenshotEvent::Failed {
                                    session,
                                    error: error.to_string(),
                                },
                            ));
                        }
                    }),
                );
            }

            ScreenshotCommand::ChooseQuickDirectory {
                session,
                operation,
                owner,
                title,
            } => {
                let cancelled = self
                    .session
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|job| job.id == session)
                    .map(|job| job.cancelled.clone());
                let this = self.clone();
                let controller = controller.clone();
                controller.clone().runtime.spawn_blocking(move || {
                    let result = match cancelled {
                        Some(cancelled) => select_quick_directory(
                            &controller,
                            this.save.as_ref(),
                            session,
                            operation,
                            owner,
                            &title,
                            &cancelled,
                        )
                        .map(|_| ()),
                        None => Ok(()),
                    };
                    controller.dispatch(AppEvent::Screenshot(
                        ScreenshotEvent::QuickDirectoryChosen {
                            session,
                            operation,
                            result,
                        },
                    ));
                });
            }
            ScreenshotCommand::Output {
                session,
                operation,
                kind,
                request,
                quick_save_name,
            } => {
                let shaped = request.snapshot.session.image_mask.is_some();
                let copy_pin = kind == ScreenshotOutput::Pin
                    && controller
                        .state
                        .lock()
                        .unwrap()
                        .settings
                        .screenshot_pin_copy;
                let use_raw = shaped
                    && controller
                        .state
                        .lock()
                        .unwrap()
                        .screenshot
                        .windows
                        .is_some();
                let job = self
                    .session
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .filter(|s| s.id == session)
                    .and_then(|s| {
                        if use_raw {
                            s.raw_frames.as_ref().or(s.frames.as_ref())
                        } else {
                            s.frames.as_ref()
                        }
                        .map(|frames| (frames.clone(), s.cancelled.clone()))
                    });
                let Some((frames, cancelled)) = job else {
                    return;
                };
                let this = self.clone();
                let worker_controller = controller.clone();
                let spawned = std::thread::Builder::new()
                    .name("screenshot-output".into())
                    .spawn(move || {
                        let mut copied = None;
                        let mut dismissed = false;
                        let result = this
                            .output_image(&request, frames.clone(), &cancelled)
                            .and_then(|image| {
                                if cancelled.load(Ordering::Acquire) {
                                    return Ok(SaveOutcome::Cancelled);
                                }
                                let image = Arc::new(image);
                                let mut saved_image = None;
                                let outcome = match kind {
                                    ScreenshotOutput::Copy => {
                                        this.write_image(&image, &cancelled)?;
                                        copied = Some(image.clone());
                                        Ok(SaveOutcome::Saved)
                                    }
                                    ScreenshotOutput::Save => {
                                        match save_screenshot_with_preview(
                                            &worker_controller, this.save.as_ref(), this.clipboard.as_ref(), (session, operation),
                                            ImageSaveRequest {
                                                image: image.clone(), owner: request.snapshot.owner,
                                                default_name: request.snapshot.name.clone(), title: request.snapshot.title.clone(),
                                                options: {
                                                    let mut options = crate::annotation_export::save_options(&worker_controller);
                                                    if shaped { options.formats.retain(|format| *format == options.default_format); }
                                                    options
                                                },
                                            }, cancelled.clone(),
                                        )? {
                                            PreviewSaveOutcome::Saved(image) => {
                                                saved_image = Some(image);
                                                Ok(SaveOutcome::Saved)
                                            }
                                            PreviewSaveOutcome::Cancelled => Ok(SaveOutcome::Cancelled),
                                            PreviewSaveOutcome::Dismissed => {
                                                dismissed = true;
                                                Ok(SaveOutcome::Cancelled)
                                            }
                                        }
                                    }
                                    ScreenshotOutput::QuickSave => {
                                        quick_save_screenshot(
                                            &worker_controller,
                                            this.save.as_ref(),
                                            (session, operation),
                                            ImageSaveRequest {
                                                image: image.clone(),
                                                owner: request.snapshot.owner,
                                                default_name: quick_save_name.ok_or_else(|| Error::new("Missing quick save filename"))?,
                                                title: request.snapshot.title.clone(),
                                                options: crate::annotation_export::save_options(&worker_controller),
                                            },
                                            &cancelled,
                                        )
                                    }
                                    ScreenshotOutput::Pin => {
                                        let (base, samples, pin_request) = this.retained_source(&frames, &request, operation, &image)?;
                                        this.retain_history(&worker_controller,
                                            lexift_core::domain::image_history::workflow::OutputKey::Screenshot { session, operation },
                                            lexift_core::domain::image_history::ImageSnapshot {base:base.clone(),samples:samples.clone(),document:pin_request.clone(),hidden:false}, image.clone());
                                        let current = this.session.lock().unwrap();
                                        if current.as_ref().is_some_and(|s| {
                                            s.id == session && !s.cancelled.load(Ordering::Acquire)
                                        }) {
                                            this.pin_pending.lock().unwrap().insert((session, operation), PendingPin {
                                                base: base.clone(),
                                                samples: samples.clone(),
                                                clipboard_image: copy_pin.then(|| image.clone()),
                                            });
                                            drop(current);
                                            worker_controller.ui.show_editable_pinned_screenshot(
                                                session,
                                                operation,
                                                image.clone(),
                                                base,
                                                samples,
                                                pin_request,
                                            );
                                        }
                                        Ok(SaveOutcome::Cancelled)
                                    }
                                };
                                if kind != ScreenshotOutput::Pin && matches!(outcome, Ok(SaveOutcome::Saved)) {
                                    let key = lexift_core::domain::image_history::workflow::OutputKey::Screenshot { session, operation };
                                    match this.retained_source(&frames, &request, operation, &image) {
                                        Ok((base, samples, document)) => this.retain_history(&worker_controller,
                                            key, lexift_core::domain::image_history::ImageSnapshot {base,samples,document,hidden:false}, saved_image.unwrap_or(image)),
                                        Err(_) => {
                                            let ticket = worker_controller.state.lock().unwrap().image_history.ticket(key);
                                            if let Some((ticket, _)) = ticket {
                                                worker_controller.dispatch(AppEvent::ImageHistory(
                                                    lexift_core::domain::image_history::workflow::Event::Unavailable { key, ticket }));
                                            }
                                        }
                                    }
                                }
                                outcome
                            });
                        if dismissed {
                            worker_controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::SavePreviewDismissed { session, operation }));
                        } else if let Some(image) = copied {
                            worker_controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::ImageCopied {
                                session,
                                operation,
                                name: request.snapshot.name.clone(),
                                image: lexift_core::domain::screenshot::CopiedImage(image),
                            }));
                        } else if kind != ScreenshotOutput::Pin || result.is_err() {
                            worker_controller.dispatch(AppEvent::Screenshot(
                                ScreenshotEvent::Completed {
                                    session,
                                    operation,
                                    result,
                                },
                            ));
                        }
                    });
                if let Err(error) = spawned {
                    controller.dispatch(AppEvent::Screenshot(ScreenshotEvent::Completed {
                        session,
                        operation,
                        result: Err(Error::new(error.to_string())),
                    }));
                }
            }
        }
    }
    fn retained_source(
        &self,
        frames: &[CapturedRegion],
        request: &ExportRequest,
        operation: u64,
        image: &Arc<CapturedRegion>,
    ) -> Result<(Arc<CapturedRegion>, Arc<ScreenCaptureFrame>, ExportRequest)> {
        if request.snapshot.session.screenshot_decoration.is_some() {
            // A decorated capture becomes a new image with the padded dimensions.
            // Sharing its composed pixels avoids baking the effect again in a pin.
            let mut snapshot = (*request.snapshot).clone();
            snapshot.monitor = image.bounds;
            snapshot.monitors = vec![(image.bounds, 1.)];
            snapshot.scale = 1.;
            snapshot.cursor = None;
            snapshot.session = Arc::new(lexift_core::domain::annotation::Session::new());
            return Ok((
                image.clone(),
                Arc::new(ScreenCaptureFrame {
                    revision: operation,
                    serial: operation,
                    regions: Vec::new(),
                }),
                ExportRequest {
                    snapshot: Arc::new(snapshot),
                    ..request.clone()
                },
            ));
        }
        let mut base = if let Some(mask) = &request.snapshot.session.image_mask {
            Arc::new(lexift_core::domain::screenshot_windows::compose(
                frames, mask,
            )?)
        } else {
            Arc::new(crop_frames(
                frames,
                if request.snapshot.session.image_crop.is_some() {
                    request
                        .snapshot
                        .session
                        .image_source
                        .unwrap_or(request.snapshot.monitor)
                } else {
                    request.snapshot.monitor
                },
            )?)
        };
        let mut pin_snapshot = (*request.snapshot).clone();
        if let Some(cursor) = pin_snapshot.cursor.take() {
            cursor.paint_desktop(
                Arc::make_mut(&mut base),
                frames,
                pin_snapshot
                    .session
                    .image_mask
                    .as_deref()
                    .map(|mask| mask.as_slice()),
            );
        }
        if request.snapshot.session.image_crop.is_none() {
            pin_snapshot.monitors = lexift_core::domain::screen_snapshot::render_partitions(
                base.bounds,
                &pin_snapshot.monitors,
                pin_snapshot.scale,
            );
        }
        let pin_request = ExportRequest {
            session: request.session,
            request: request.request,
            snapshot: Arc::new(pin_snapshot),
        };
        let mut required = if pin_request.snapshot.session.image_mask.is_some() {
            Vec::new()
        } else {
            self.render.regions(&pin_request.snapshot)
        };
        // Keep complete frozen sampling pixels for effects crossing a crop edge.
        if request.snapshot.session.image_crop.is_some() {
            required.extend(frames.iter().map(|f| f.bounds));
        }
        let samples = Arc::new(ScreenCaptureFrame {
            revision: operation,
            serial: operation,
            regions: required
                .into_iter()
                .filter(|b| {
                    !(b.left >= base.bounds.left
                        && b.top >= base.bounds.top
                        && b.right <= base.bounds.right
                        && b.bottom <= base.bounds.bottom)
                })
                .map(|b| crop_frames(frames, b))
                .collect::<Result<Vec<_>>>()?,
        });
        Ok((base, samples, pin_request))
    }
    fn prepare(
        &self,
        request: &ExportRequest,
        cancelled: &AtomicBool,
        pointer: Option<lexift_core::domain::geometry::Point>,
        session: u64,
        multi_window: bool,
    ) -> Result<PreparedScreenshot> {
        let snapshot = &request.snapshot;
        let prepared = crate::annotation_export::capture_screenshot_frame(
            self.capture,
            snapshot.monitors.iter().map(|(r, _)| *r).collect(),
            snapshot.excluded.clone(),
            cancelled,
            pointer,
            if multi_window {
                crate::annotation_export::WindowEvidence::RequiredLayers
            } else {
                crate::annotation_export::WindowEvidence::Switchable
            },
        )?
        .ok_or_else(|| Error::new("Screenshot cancelled"))?;
        let captured = prepared.capture;
        let mut has_annotations = !snapshot.session.objects.is_empty();
        let bytes: usize = captured.frame.regions.iter().map(|r| r.pixels.len()).sum();
        const DUAL_BACKDROP_BUDGET: usize = 512 * 1024 * 1024;
        if multi_window && bytes > DUAL_BACKDROP_BUDGET / 4 {
            has_annotations = false;
        }
        let full_displays = captured.frame.regions.len() == snapshot.monitors.len()
            && snapshot
                .monitors
                .iter()
                .all(|(bounds, _)| captured.frame.regions.iter().any(|f| f.bounds == *bounds));
        let frames = if has_annotations || !full_displays {
            snapshot
                .monitors
                .iter()
                .map(|(bounds, scale)| {
                    if cancelled.load(Ordering::Acquire) {
                        return Err(Error::new("Screenshot cancelled"));
                    }
                    let mut snapshot = (**snapshot).clone();
                    snapshot.monitor = *bounds;
                    snapshot.scale = *scale;
                    self.render
                        .compose(&snapshot, captured.frame.clone(), cancelled)
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            captured.frame.regions.clone()
        };
        // Raw and annotated sources each coexist with a full UI or native presentation copy.
        let layers = if !multi_window
            && (!full_displays || has_annotations && bytes > DUAL_BACKDROP_BUDGET / 4)
        {
            Vec::new()
        } else {
            prepared.layers
        };
        let raw_frames = (has_annotations && !layers.is_empty())
            .then(|| Arc::new(captured.frame.regions.clone()));
        lexift_platform::prepare_screenshot_surface_pixels(
            session,
            raw_frames
                .as_deref()
                .filter(|_| multi_window)
                .map_or(&frames, |raw| raw),
            cancelled,
        )?;
        Ok(PreparedScreenshot {
            cursor: prepared.cursor,
            layers,
            raw_frames,
            frames,
            windows: captured.windows,
        })
    }
    fn output_image(
        &self,
        request: &ExportRequest,
        frames: Arc<Vec<CapturedRegion>>,
        cancelled: &AtomicBool,
    ) -> Result<CapturedRegion> {
        let capture = Arc::new(ScreenCaptureFrame {
            revision: request.request,
            serial: request.request,
            regions: frames
                .iter()
                .map(|source| {
                    let mut frame = source.clone();
                    if let Some(mask) = &request.snapshot.session.image_mask {
                        lexift_core::domain::screenshot_windows::clip_pixels(
                            &mut frame.pixels,
                            frame.bounds,
                            mask,
                            cancelled,
                        )?;
                    }
                    Ok(frame)
                })
                .collect::<Result<_>>()?,
        });
        let partitions = if request.snapshot.session.image_mask.is_some() {
            lexift_core::domain::screen_snapshot::render_partitions(
                request.snapshot.monitor,
                &request.snapshot.monitors,
                request.snapshot.scale,
            )
        } else {
            request.snapshot.monitors.clone()
        };
        let mut rendered = Vec::new();
        for (monitor, scale) in partitions {
            if cancelled.load(Ordering::Acquire) {
                return Err(Error::new("Screenshot cancelled"));
            }
            let mut snapshot = (*request.snapshot).clone();
            snapshot.monitor = monitor;
            snapshot.scale = scale;
            rendered.push(self.render.compose(&snapshot, capture.clone(), cancelled)?);
        }
        let mut cropped = crop_frames(&rendered, request.snapshot.monitor)?;
        lexift_core::domain::screenshot_rounding::apply(
            &mut cropped.pixels,
            cropped.bounds,
            cropped.bounds,
            request.snapshot.session.image_corner_radius,
            None,
            cancelled,
        )?;
        let completed = lexift_core::domain::image_transform::finish_scaled(
            cropped,
            request
                .snapshot
                .session
                .image_source
                .unwrap_or(request.snapshot.monitor),
            request.snapshot.session.image_orientation,
            request.snapshot.session.image_color,
            request.snapshot.session.image_scale,
            cancelled,
        )?;
        if let Some(effect) = request.snapshot.session.screenshot_decoration {
            effect.compose(
                completed,
                request.snapshot.session.image_corner_radius,
                cancelled,
            )
        } else {
            Ok(completed)
        }
    }
}
impl Drop for ScreenshotRuntime {
    fn drop(&mut self) {
        if let Some((_, _, cancel)) = self
            .color_job
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            cancel.store(true, Ordering::Release);
        }
        if let Some(s) = self
            .session
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            s.retire();
        }
    }
}

fn quick_save_screenshot(
    controller: &Arc<AppController>,
    port: &dyn lexift_core::ports::annotation_save::ImageFilePort,
    (session, operation): (u64, u64),
    request: ImageSaveRequest,
    cancelled: &Arc<AtomicBool>,
) -> Result<SaveOutcome> {
    if cancelled.load(Ordering::Acquire) {
        return Ok(SaveOutcome::Cancelled);
    }
    let (directory, language) = {
        let state = controller.state.lock().unwrap();
        (
            state.settings.quick_save_directory.clone(),
            state.settings.ui_language,
        )
    };
    let directory = if let Some(directory) = directory {
        std::path::PathBuf::from(directory)
    } else {
        let title = lexift_ui::quick_save_directory_title(language);
        let Some(directory) = select_quick_directory(
            controller,
            port,
            session,
            operation,
            request.owner,
            &title,
            cancelled,
        )?
        else {
            return Ok(SaveOutcome::Cancelled);
        };
        directory
    };
    port.quick_save_png(request, &directory, cancelled.clone())
}

fn select_quick_directory(
    controller: &Arc<AppController>,
    port: &dyn lexift_core::ports::annotation_save::ImageFilePort,
    session: u64,
    operation: u64,
    owner: Option<lexift_core::ports::magnifier::WindowToken>,
    title: &str,
    cancelled: &Arc<AtomicBool>,
) -> Result<Option<std::path::PathBuf>> {
    let Some(directory) = port.choose_directory(
        lexift_core::ports::annotation_save::ImageOpenRequest {
            owner,
            title: title.to_owned(),
        },
        cancelled.clone(),
    )?
    else {
        return Ok(None);
    };
    let value = directory
        .to_str()
        .ok_or_else(|| Error::new("Invalid quick save directory"))?
        .to_owned();
    {
        let state = controller.state.lock().unwrap();
        if cancelled.load(Ordering::Acquire)
            || state.screenshot.session != session
            || state.screenshot.operation != operation
            || !state.screenshot.active()
        {
            return Ok(None);
        }
    }
    controller.dispatch(AppEvent::SettingsChangeRequested {
        change: lexift_core::domain::settings::SettingsChange::QuickSaveDirectory {
            directory: value.clone(),
            session,
            operation,
        },
    });
    controller
        .runtime
        .block_on(controller.wait_for_quick_save_settings());
    if controller
        .state
        .lock()
        .unwrap()
        .settings
        .quick_save_directory
        .as_ref()
        != Some(&value)
    {
        return Err(Error::new("Could not save the quick save directory"));
    }
    Ok((!cancelled.load(Ordering::Acquire)).then_some(directory))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_pin_resource_is_transferred_before_pruning_live_pins() {
        use lexift_core::domain::pinned_image::{ClosedGeometry, ClosedPin};
        let runtime = ScreenshotRuntime::new(
            || None,
            Arc::new(Save),
            Arc::new(lexift_ui::SoftwareExportRenderer),
            Arc::new(Clipboard),
        );
        let image = Arc::new(CapturedRegion {
            bounds: lexift_core::domain::geometry::Rect {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            },
            pixels: vec![255; 4],
        });
        let mut state = lexift_core::AppState::default();
        runtime.install_test_pin_source(1, image.clone());
        state.closed_pin = Some(ClosedPin {
            id: 1,
            geometry: ClosedGeometry {
                content: image.bounds,
                topmost: true,
                shadow: true,
            },
            document: None,
            hidden: false,
            policy: Default::default(),
            ready: true,
        });
        runtime.sync_closed_pin(&state, &[], false);
        assert!(runtime.pin_images.lock().unwrap().contains_key(&1));
        state.closed_pin = None;
        state.pinned_images.insert(2, Default::default());
        runtime.sync_closed_pin(
            &state,
            &[AppCommand::PinnedImage(PinCommand::AdoptRestored {
                source: 1,
                id: 2,
            })],
            false,
        );
        {
            let images = runtime.pin_images.lock().unwrap();
            assert!(!images.contains_key(&1));
            assert!(Arc::ptr_eq(&image, &images[&2]));
        }
        runtime.sync_closed_pin(&state, &[], true);
        assert!(runtime.pin_images.lock().unwrap().is_empty());
    }
    use lexift_core::{
        domain::{annotation::Session, annotation_export::ExportSnapshot, geometry::Rect},
        ports::annotation_save::ImageSaveRequest,
    };
    struct Save;
    #[test]
    fn screenshot_ocr_uses_frozen_cross_screen_pixels_and_never_copies_empty_failed_or_cancelled_text()
     {
        use lexift_core::domain::{geometry::Rect, screenshot::OcrOutcome};
        struct Texts(Mutex<Vec<String>>, AtomicBool);
        impl ClipboardPort for Texts {
            fn read_text(&self) -> Result<Option<String>> {
                Ok(None)
            }
            fn write_text(&self, text: &str) -> Result<()> {
                if self.1.load(Ordering::Acquire) {
                    return Err(Error::new("fixture"));
                }
                self.0.lock().unwrap().push(text.into());
                Ok(())
            }
        }
        let clipboard = Arc::new(Texts(Mutex::new(vec![]), AtomicBool::new(false)));
        let runtime = ScreenshotRuntime::new(
            || None,
            Arc::new(Save),
            Arc::new(lexift_ui::SoftwareExportRenderer),
            clipboard.clone(),
        );
        let bounds = Rect {
            left: -1,
            top: 0,
            right: 1,
            bottom: 1,
        };
        let frames = vec![
            CapturedRegion {
                bounds: Rect {
                    left: -2,
                    top: 0,
                    right: 0,
                    bottom: 1,
                },
                pixels: [10, 20, 30, 255].repeat(2),
            },
            CapturedRegion {
                bounds: Rect {
                    left: 0,
                    top: 0,
                    right: 2,
                    bottom: 1,
                },
                pixels: [40, 50, 60, 255].repeat(2),
            },
        ];
        let cancel = AtomicBool::new(false);
        let viewed = runtime.deliver_recognition(
            &frames,
            bounds,
            &cancel,
            lexift_core::domain::ocr::Output::View,
            |_| Ok("前\nOCR".into()),
        );
        assert_eq!(
            viewed,
            Some(Ok(lexift_core::domain::ocr::ResultText("前\nOCR".into())))
        );
        let result = runtime.recognize_text(&frames, bounds, &cancel, |image| {
            assert_eq!(image.bounds, bounds);
            assert_eq!(image.pixels, [10, 20, 30, 255, 40, 50, 60, 255]);
            Ok("line one\nline two".into())
        });
        assert_eq!(result, Some(OcrOutcome::Copied));
        assert_eq!(&*clipboard.0.lock().unwrap(), &["line one\nline two"]);
        for result in [
            Ok(" \r\n\t".into()),
            Err(OcrOutcome::RecognitionFailed),
            Err(OcrOutcome::ResourcesUnavailable),
        ] {
            let expected = match &result {
                Ok(_) => OcrOutcome::Empty,
                Err(e) => *e,
            };
            assert_eq!(
                runtime.recognize_text(&frames, bounds, &cancel, |_| result),
                Some(expected)
            );
        }
        clipboard.1.store(true, Ordering::Release);
        assert_eq!(
            runtime.recognize_text(&frames, bounds, &cancel, |_| Ok("text".into())),
            Some(OcrOutcome::CopyFailed)
        );
        clipboard.1.store(false, Ordering::Release);
        assert_eq!(
            runtime.recognize_text(&frames, bounds, &cancel, |_| {
                cancel.store(true, Ordering::Release);
                Ok("stale".into())
            }),
            None
        );
        assert_eq!(
            runtime.recognize_text(&frames, bounds, &cancel, |_| panic!("cancelled inference")),
            None
        );
        assert_eq!(clipboard.0.lock().unwrap().len(), 1);
    }
    #[test]
    fn color_writes_run_off_thread_and_cancel_before_the_service_gate() {
        use lexift_core::domain::{screen_snapshot::Rgb, screenshot::PickerValue};
        struct Colors(Mutex<Vec<(String, std::thread::ThreadId)>>, AtomicBool);
        impl ClipboardPort for Colors {
            fn read_text(&self) -> Result<Option<String>> {
                Ok(None)
            }
            fn write_text(&self, text: &str) -> Result<()> {
                if self.1.load(Ordering::Acquire) {
                    return Err(Error::new("fixture"));
                }
                self.0
                    .lock()
                    .unwrap()
                    .push((text.into(), std::thread::current().id()));
                Ok(())
            }
        }
        let clipboard = Arc::new(Colors(Mutex::new(vec![]), AtomicBool::new(false)));
        let runtime = Arc::new(ScreenshotRuntime::new(
            || None,
            Arc::new(Save),
            Arc::new(lexift_ui::SoftwareExportRenderer),
            clipboard.clone(),
        ));
        let origin = std::thread::current().id();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                runtime
                    .write_color(
                        PickerValue::Hex(Rgb(1, 2, 3)),
                        Arc::new(AtomicBool::new(false)),
                    )
                    .await
                    .unwrap();
                assert_eq!(clipboard.0.lock().unwrap()[0].0, "#010203");
                assert_ne!(clipboard.0.lock().unwrap()[0].1, origin);
                let gate = runtime.color_serial.lock().await;
                let cancel = Arc::new(AtomicBool::new(false));
                *runtime.color_job.lock().unwrap() = Some((1, 2, cancel.clone()));
                let worker = runtime.clone();
                let task = tokio::spawn(async move {
                    worker
                        .write_color(PickerValue::Rgb(Rgb(4, 5, 6)), cancel)
                        .await
                });
                runtime.sync(
                    &lexift_core::domain::screenshot::ScreenshotState::default(),
                    false,
                );
                drop(gate);
                assert!(task.await.unwrap().is_err());
                assert_eq!(clipboard.0.lock().unwrap().len(), 1);
                clipboard.1.store(true, Ordering::Release);
                assert!(
                    runtime
                        .write_color(
                            PickerValue::Rgb(Rgb(7, 8, 9)),
                            Arc::new(AtomicBool::new(false))
                        )
                        .await
                        .is_err()
                );
            });
    }
    impl ImageFilePort for Save {
        fn is_available(&self) -> bool {
            true
        }
        fn save_image(&self, _: ImageSaveRequest, _: Arc<AtomicBool>) -> Result<SaveOutcome> {
            panic!("composition must not save")
        }
    }
    struct Clipboard;
    impl ClipboardPort for Clipboard {
        fn read_text(&self) -> Result<Option<String>> {
            Ok(None)
        }
        fn write_text(&self, _: &str) -> Result<()> {
            panic!("image composition must not write text")
        }
    }
    struct Render;
    impl AnnotationExportRenderPort for Render {
        fn regions(&self, snapshot: &ExportSnapshot) -> Vec<Rect> {
            vec![snapshot.monitor]
        }
        fn compose(
            &self,
            snapshot: &ExportSnapshot,
            _: Arc<ScreenCaptureFrame>,
            cancelled: &AtomicBool,
        ) -> Result<CapturedRegion> {
            if cancelled.load(Ordering::Acquire) {
                return Err(Error::new("cancelled"));
            }
            let b = snapshot.monitor;
            Ok(CapturedRegion {
                bounds: b,
                pixels: [(snapshot.scale * 40.) as u8, 0, 0, 255]
                    .repeat(((b.right - b.left) * (b.bottom - b.top)) as usize),
            })
        }
    }
    #[test]
    fn cross_dpi_output_composes_each_monitor_before_cropping_and_cancel_has_no_output() {
        let left = Rect {
            left: -20,
            top: 0,
            right: 0,
            bottom: 20,
        };
        let right = Rect {
            left: 0,
            top: 0,
            right: 20,
            bottom: 20,
        };
        let crop = Rect {
            left: -10,
            top: 5,
            right: 10,
            bottom: 15,
        };
        let request = ExportRequest {
            session: 1,
            request: 2,
            snapshot: Arc::new(ExportSnapshot {
                cursor: None,
                session: Arc::new(Session::new()),
                monitor: crop,
                scale: 1.,
                monitors: vec![(left, 1.), (right, 1.25)],
                excluded: vec![],
                owner: None,
                name: String::new(),
                title: String::new(),
            }),
        };
        let frames = Arc::new(vec![
            CapturedRegion {
                bounds: left,
                pixels: vec![255; 20 * 20 * 4],
            },
            CapturedRegion {
                bounds: right,
                pixels: vec![255; 20 * 20 * 4],
            },
        ]);
        let runtime = ScreenshotRuntime::new(
            || None,
            Arc::new(Save),
            Arc::new(Render),
            Arc::new(Clipboard),
        );
        let image = runtime
            .output_image(&request, frames.clone(), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(image.bounds, crop);
        assert_eq!(image.pixels[0], 40);
        assert_eq!(image.pixels[10 * 4], 50);
        assert_eq!(image.pixels.len(), 20 * 10 * 4);
        assert!(
            runtime
                .output_image(&request, frames, &AtomicBool::new(true))
                .is_err()
        );
    }
    #[test]
    fn long_image_crop_outputs_exact_full_composition_slice_and_retains_effect_sampling() {
        use lexift_core::domain::annotation::{
            Bounds, Extra, Kind, MagnifierConnector, MosaicAnnotation, MosaicEffect, Object, Style,
        };
        let full = Rect {
            left: 0,
            top: 0,
            right: 200,
            bottom: 300,
        };
        let crop = Rect {
            left: 80,
            top: 90,
            right: 170,
            bottom: 260,
        };
        let pixels = (0..200 * 300)
            .flat_map(|n| {
                [
                    (n % 251) as u8,
                    (n * 7 % 253) as u8,
                    (n * 13 % 255) as u8,
                    255,
                ]
            })
            .collect();
        let frames = Arc::new(vec![CapturedRegion {
            bounds: full,
            pixels,
        }]);
        for effect in [MosaicEffect::Pixelate, MosaicEffect::Blur] {
            let mut doc = Session::new();
            doc.image_source = Some(full);
            let mut mosaic = MosaicAnnotation::new(effect, 60, 12., 1.);
            mosaic.id = 1;
            doc.add(Object {
                image_basis: Default::default(),
                id: Default::default(),
                kind: Kind::MosaicArea,
                bounds: Bounds::from_corners((50., 50.), (140., 190.)),
                points: vec![],
                erased: vec![],
                style: Style::default(),
                extra: Extra::Mosaic(mosaic),
            });
            doc.add(Object {
                image_basis: Default::default(),
                id: Default::default(),
                kind: Kind::Magnifier,
                bounds: Bounds::from_corners((50., 50.), (70., 70.)),
                points: vec![],
                erased: vec![],
                style: Style::default(),
                extra: Extra::Magnifier {
                    output: Bounds::from_corners((145., 220.), (180., 255.)),
                    zoom: 2.,
                    erase_annotations: false,
                    ellipse: false,
                    connector: MagnifierConnector::None,
                    antialias: true,
                    shadow: false,
                },
            });
            let mut snapshot = ExportSnapshot {
                cursor: None,
                session: Arc::new(doc),
                monitor: full,
                scale: 1.,
                monitors: vec![(full, 1.)],
                excluded: vec![],
                owner: None,
                name: String::new(),
                title: String::new(),
            };
            let runtime = ScreenshotRuntime::new(
                || None,
                Arc::new(Save),
                Arc::new(lexift_ui::SoftwareExportRenderer),
                Arc::new(Clipboard),
            );
            let original = runtime
                .output_image(
                    &ExportRequest {
                        session: 1,
                        request: 1,
                        snapshot: Arc::new(snapshot.clone()),
                    },
                    frames.clone(),
                    &AtomicBool::new(false),
                )
                .unwrap();
            Arc::make_mut(&mut snapshot.session).set_image_crop(crop, full);
            snapshot.monitor = crop;
            let actual = runtime
                .output_image(
                    &ExportRequest {
                        session: 1,
                        request: 2,
                        snapshot: Arc::new(snapshot.clone()),
                    },
                    frames.clone(),
                    &AtomicBool::new(false),
                )
                .unwrap();
            let expected = crop_frames(&[original], crop).unwrap();
            assert_eq!(actual.pixels, expected.pixels);
            assert_eq!(actual.bounds, crop);
            for direction in lexift_core::domain::image_transform::Orientation::ALL {
                let mut turned = snapshot.clone();
                Arc::make_mut(&mut turned.session).image_orientation = direction;
                let output = runtime
                    .output_image(
                        &ExportRequest {
                            session: 1,
                            request: 3,
                            snapshot: Arc::new(turned),
                        },
                        frames.clone(),
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                let reference = direction
                    .pixels(&expected, full, &AtomicBool::new(false))
                    .unwrap();
                assert_eq!(
                    output, reference,
                    "compose effects before crop and direction: {direction:?}"
                );
                for scale in [
                    lexift_core::domain::image_resize::ImageScale::new(1, 2).unwrap(),
                    lexift_core::domain::image_resize::ImageScale::new(3, 2).unwrap(),
                ] {
                    let mut resized = snapshot.clone();
                    let doc = Arc::make_mut(&mut resized.session);
                    doc.image_orientation = direction;
                    assert!(doc.resize_image(scale).unwrap());
                    let result = runtime
                        .output_image(
                            &ExportRequest {
                                session: 1,
                                request: 4,
                                snapshot: Arc::new(resized),
                            },
                            frames.clone(),
                            &AtomicBool::new(false),
                        )
                        .unwrap();
                    assert_eq!(
                        result,
                        scale
                            .pixels(reference.clone(), &AtomicBool::new(false))
                            .unwrap(),
                        "resize after original effect composition, crop and orientation"
                    );
                }
                for grayscale in [false, true] {
                    for inverted in [false, true] {
                        // Pair representative levels here; exhaustive combinations are pure-pixel tests.
                        for (index, brightness) in lexift_core::domain::image_color::Brightness::ALL
                            .into_iter()
                            .enumerate()
                        {
                            let contrast = lexift_core::domain::image_color::Contrast::levels()
                                [(index + 3) % 9];
                            let mut colored = snapshot.clone();
                            let session = Arc::make_mut(&mut colored.session);
                            session.image_orientation = direction;
                            session.image_color = lexift_core::domain::image_color::Color {
                                grayscale,
                                inverted,
                                brightness,
                                contrast,
                            };
                            let output = runtime
                                .output_image(
                                    &ExportRequest {
                                        session: 1,
                                        request: 4,
                                        snapshot: Arc::new(colored),
                                    },
                                    frames.clone(),
                                    &AtomicBool::new(false),
                                )
                                .unwrap();
                            let mut expected = reference.clone();
                            for p in expected.pixels.as_chunks_mut::<4>().0.iter_mut() {
                                let y = ((54 * u32::from(p[0])
                                    + 183 * u32::from(p[1])
                                    + 19 * u32::from(p[2])
                                    + 128)
                                    / 256) as u8;
                                if grayscale {
                                    p[..3].fill(y);
                                }
                                if inverted {
                                    let a = p[3];
                                    for c in &mut p[..3] {
                                        *c = a - *c;
                                    }
                                }
                                let mid = f64::from(p[3]) / 2.;
                                for c in &mut p[..3] {
                                    *c = ((f64::from(*c) - mid)
                                        * (1. + f64::from(contrast.value()) / 100.)
                                        + mid)
                                        .round()
                                        .clamp(0., 2. * mid)
                                        as u8;
                                }
                                let delta = (f64::from(p[3]) * f64::from(brightness.value())
                                    / 100.)
                                    .round();
                                let alpha = f64::from(p[3]);
                                for c in &mut p[..3] {
                                    *c = (f64::from(*c) + delta).clamp(0., alpha) as u8;
                                }
                            }
                            assert_eq!(
                                output, expected,
                                "color after all effects, crop and direction"
                            );
                        }
                    }
                }
            }

            let base = Arc::new(crop_frames(&frames, full).unwrap());
            let samples = Arc::new(ScreenCaptureFrame {
                revision: 1,
                serial: 1,
                regions: frames.as_ref().clone(),
            });
            let pinned = runtime
                .compose_pin(
                    &base,
                    Some(samples),
                    Some(&ExportRequest {
                        session: 1,
                        request: 3,
                        snapshot: Arc::new(snapshot.clone()),
                    }),
                    false,
                    &AtomicBool::new(false),
                )
                .unwrap();
            assert_eq!(pinned.pixels, expected.pixels);
            let mut request = ExportRequest {
                session: 1,
                request: 4,
                snapshot: Arc::new(snapshot),
            };
            let hidden = runtime
                .compose_pin(&base, None, Some(&request), true, &AtomicBool::new(false))
                .unwrap();
            assert_eq!(
                hidden,
                crop_frames(&frames, crop).unwrap(),
                "hiding annotations retains crop"
            );
            let restored = Arc::make_mut(&mut request.snapshot);
            Arc::make_mut(&mut restored.session).set_image_crop(full, full);
            restored.monitor = full;
            let expanded = runtime
                .compose_pin(
                    &base,
                    Some(Arc::new(ScreenCaptureFrame {
                        revision: 1,
                        serial: 1,
                        regions: frames.as_ref().clone(),
                    })),
                    Some(&request),
                    false,
                    &AtomicBool::new(false),
                )
                .unwrap();
            assert_eq!(
                expanded.pixels,
                runtime
                    .output_image(&request, frames.clone(), &AtomicBool::new(false))
                    .unwrap()
                    .pixels
            );
            assert_eq!(expanded.bounds, full, "pin can restore complete long image");
        }
    }
    #[test]
    fn pin_output_preserves_source_pixels_and_cancellation_prevents_both_ports() {
        #[derive(Default)]
        struct Outputs(Mutex<Vec<Vec<u8>>>);
        impl ClipboardPort for Outputs {
            fn read_text(&self) -> Result<Option<String>> {
                Ok(None)
            }
            fn write_text(&self, _: &str) -> Result<()> {
                panic!("not text")
            }
            fn write_image(&self, image: &CapturedRegion) -> Result<()> {
                self.0.lock().unwrap().push(image.pixels.clone());
                Ok(())
            }
        }
        impl ImageFilePort for Outputs {
            fn is_available(&self) -> bool {
                true
            }
            fn save_image(
                &self,
                request: ImageSaveRequest,
                _: Arc<AtomicBool>,
            ) -> Result<SaveOutcome> {
                assert_eq!(
                    request.owner,
                    Some(lexift_core::ports::magnifier::WindowToken(42))
                );
                self.0.lock().unwrap().push(request.image.pixels.clone());
                Ok(SaveOutcome::Cancelled)
            }
        }
        let ports = Arc::new(Outputs::default());
        let runtime =
            ScreenshotRuntime::new(|| None, ports.clone(), Arc::new(Render), ports.clone());
        let image = CapturedRegion {
            bounds: Rect {
                left: 0,
                top: 0,
                right: 2,
                bottom: 1,
            },
            pixels: vec![20, 30, 40, 255, 50, 60, 70, 255],
        };
        let cancel = Arc::new(AtomicBool::new(false));
        assert_eq!(
            runtime
                .output_pin_image(
                    &image,
                    PinOutput::Copy,
                    None,
                    String::new(),
                    &cancel,
                    crate::annotation_export::test_save_options()
                )
                .unwrap(),
            SaveOutcome::Saved
        );
        assert_eq!(
            runtime
                .output_pin_image(
                    &image,
                    PinOutput::Save,
                    Some(lexift_core::ports::magnifier::WindowToken(42)),
                    String::new(),
                    &cancel,
                    crate::annotation_export::test_save_options(),
                )
                .unwrap(),
            SaveOutcome::Cancelled
        );
        assert_eq!(
            *ports.0.lock().unwrap(),
            vec![image.pixels.clone(), image.pixels.clone()]
        );
        cancel.store(true, Ordering::Release);
        for kind in [PinOutput::Copy, PinOutput::Save] {
            assert_eq!(
                runtime
                    .output_pin_image(
                        &image,
                        kind,
                        None,
                        String::new(),
                        &cancel,
                        crate::annotation_export::test_save_options()
                    )
                    .unwrap(),
                SaveOutcome::Cancelled
            );
        }
        assert_eq!(ports.0.lock().unwrap().len(), 2);
        let image = Arc::new(image);
        let weak = Arc::downgrade(&image);
        runtime.pin_images.lock().unwrap().insert(5, image);
        runtime.pin_jobs.lock().unwrap().insert(5, cancel.clone());
        runtime.sync_pins(&PinStates::new(), false);
        assert!(weak.upgrade().is_none());
        assert!(runtime.pin_jobs.lock().unwrap().is_empty());
        let preview = Arc::new(AtomicBool::new(false));
        runtime
            .pin_previews
            .lock()
            .unwrap()
            .insert(5, (7, preview.clone()));
        let mut pins = PinStates::new();
        pins.insert(
            5,
            lexift_core::domain::pinned_image::State {
                revision: 7,
                ..Default::default()
            },
        );
        runtime.sync_pins(&pins, false);
        assert!(!preview.load(Ordering::Acquire));
        pins.get_mut(&5).unwrap().revision = 8;
        runtime.sync_pins(&pins, false);
        assert!(preview.load(Ordering::Acquire));
        assert!(runtime.pin_previews.lock().unwrap().is_empty());
    }
    #[test]
    fn pin_composition_preserves_source_dpi_and_hidden_output_is_exact_base() {
        let runtime = ScreenshotRuntime::new(
            || None,
            Arc::new(Save),
            Arc::new(Render),
            Arc::new(Clipboard),
        );
        let bounds = Rect {
            left: -2,
            top: 0,
            right: 2,
            bottom: 1,
        };
        let base = Arc::new(CapturedRegion {
            bounds,
            pixels: [21, 31, 41, 255].repeat(4),
        });
        let document = ExportRequest {
            session: 1,
            request: 1,
            snapshot: Arc::new(ExportSnapshot {
                cursor: None,
                session: Arc::new(Session::new()),
                monitor: bounds,
                scale: 1.,
                monitors: vec![
                    (
                        Rect {
                            left: -2,
                            top: 0,
                            right: 0,
                            bottom: 1,
                        },
                        1.,
                    ),
                    (
                        Rect {
                            left: 0,
                            top: 0,
                            right: 2,
                            bottom: 1,
                        },
                        1.25,
                    ),
                ],
                excluded: vec![],
                owner: None,
                name: String::new(),
                title: String::new(),
            }),
        };
        let cancel = AtomicBool::new(false);
        let shown = runtime
            .compose_pin(&base, None, Some(&document), false, &cancel)
            .unwrap();
        assert_eq!(
            shown.pixels,
            [
                vec![40, 0, 0, 255, 40, 0, 0, 255],
                vec![50, 0, 0, 255, 50, 0, 0, 255]
            ]
            .concat()
        );
        let hidden = runtime
            .compose_pin(&base, None, Some(&document), true, &cancel)
            .unwrap();
        assert_eq!(hidden.pixels, base.pixels);
        assert_eq!(hidden.bounds, bounds);
        cancel.store(true, Ordering::Release);
        assert!(
            runtime
                .compose_pin(&base, None, Some(&document), true, &cancel)
                .is_err()
        );
    }
    #[test]
    fn pin_keeps_only_required_external_magnifier_samples() {
        use lexift_core::domain::annotation::{
            Bounds, Extra, Kind, MagnifierConnector, Object, ObjectId, Style,
        };
        let runtime = ScreenshotRuntime::new(
            || None,
            Arc::new(Save),
            Arc::new(lexift_ui::SoftwareExportRenderer),
            Arc::new(Clipboard),
        );
        let bounds = Rect {
            left: 0,
            top: 0,
            right: 20,
            bottom: 20,
        };
        let base = Arc::new(CapturedRegion {
            bounds,
            pixels: [220, 220, 220, 255].repeat(400),
        });
        let mut session = Session::new();
        session.add(Object {
            image_basis: Default::default(),
            id: ObjectId::DRAFT,
            kind: Kind::Magnifier,
            bounds: Bounds::from_corners((30., 0.), (40., 10.)),
            style: Style {
                width: 0.,
                ..Default::default()
            },
            points: vec![],
            erased: vec![],
            extra: Extra::Magnifier {
                output: Bounds::from_corners((4., 4.), (14., 14.)),
                zoom: 1.,
                ellipse: false,
                connector: MagnifierConnector::None,
                erase_annotations: false,
                antialias: false,
                shadow: false,
            },
        });
        let document = ExportRequest {
            session: 1,
            request: 1,
            snapshot: Arc::new(ExportSnapshot {
                cursor: None,
                session: Arc::new(session),
                monitor: bounds,
                scale: 1.,
                monitors: vec![(
                    Rect {
                        left: 0,
                        top: 0,
                        right: 40,
                        bottom: 20,
                    },
                    1.,
                )],
                excluded: vec![],
                owner: None,
                name: String::new(),
                title: String::new(),
            }),
        };
        let samples = Arc::new(ScreenCaptureFrame {
            revision: 1,
            serial: 1,
            regions: vec![CapturedRegion {
                bounds: Rect {
                    left: 30,
                    top: 0,
                    right: 40,
                    bottom: 10,
                },
                pixels: [20, 50, 220, 255].repeat(100),
            }],
        });
        let shown = runtime
            .compose_pin(
                &base,
                Some(samples),
                Some(&document),
                false,
                &AtomicBool::new(false),
            )
            .unwrap();
        let pixel = &shown.pixels[(8 * 20 + 8) * 4..][..4];
        assert!(
            pixel[2] > pixel[0] + 100,
            "outside source samples must survive without retaining full monitor frames"
        );
    }
}

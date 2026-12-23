//! Keep native picking, publication and the preview separate from the main
//! dispatcher. Closing a source expires its pending prompt and all late replies.
use super::*;
use lexift_capture::{presets::CustomPresets, save::SavePaths};
use lexift_capture_settings::presets::Current;
use lexift_picture::{ImageFormat, screenshot_save_filename};
use lexift_storage::{PreferenceFile, Store};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};
use ui::{SaveEvent, SaveReply};
pub(in crate::desktop) mod destination;
mod output;
use destination::{Scope, display};

mod presets;
pub(in crate::desktop) use presets::manage;

type Dialog = Rc<Cell<Option<Handle>>>;
type Opened = Box<dyn FnOnce(&mut Window, &mut App)>;
type Saved = Result<(SaveTarget, Arc<Image>), Error>;

/// A queued editor or pin action always needs a positively identified owner.
/// Missing identities never match, even during a foreground transition.
pub(super) fn active_owner<T: Copy + Eq>(
    origin: Option<T>,
    read: impl FnOnce() -> Option<T>,
) -> Option<T> {
    origin.filter(|owner| read() == Some(*owner))
}

fn can_reveal<T: Copy + Eq>(
    origin: Option<T>,
    stop: &AtomicBool,
    read: impl FnOnce() -> Option<T>,
) -> bool {
    // A capture may intentionally hide its own plane before publication.
    // Such callers specify only a return target, never a visible owner.
    !stop.load(Ordering::Acquire) && (origin.is_none() || active_owner(origin, read).is_some())
}

/// The configured prefix belongs to quick save and automatic export.
/// Manual exports retain the standard suggestion even when it changes.
#[cfg(any(test, not(feature = "native-tests")))]
fn manual_name(time: time::OffsetDateTime) -> String {
    lexift_capture::filename::Prefix::default().filename(&format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        time.year(),
        time.month() as u8,
        time.day(),
        time.hour(),
        time.minute(),
        time.second()
    ))
}

pub(super) struct Pending {
    id: u64,
    job: Output,
    entry: Entry,
    ticket: Option<images::Ticket>,
    dialog: Dialog,
    done: async_channel::Receiver<Saved>,
    _task: Task<()>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.job.cancel.store(true, Ordering::Release);
    }
}
pub(in crate::desktop) struct Picker {
    opened: Cell<Option<Opened>>,
    origin: Option<Foreground>,
    directory: Option<PathBuf>,
    proposed: String,
    dialog: Dialog,
    previous: Option<Foreground>,
    store: Option<Store>,
    result: Rc<RefCell<Option<Arc<Image>>>>,
    last_size: Option<[u32; 2]>,
    png_only: bool,
    scope: Scope,
}
impl Picker {
    /// Callers with a still-visible owner must not take the foreground
    /// back if the user moved away while the thumbnail was being prepared.
    pub(in crate::desktop) fn require_owner(mut self, owner: Foreground) -> Self {
        self.origin = Some(owner);
        self.previous = Some(owner);
        self
    }

    fn can_show(&self, stop: &AtomicBool) -> bool {
        can_reveal(self.origin, stop, Foreground::capture)
    }

    /// Attach one prompt to this preview only, after the native handoff.
    pub(in crate::desktop) fn on_opened(
        self,
        callback: impl FnOnce(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.opened.set(Some(Box::new(callback)));
        self
    }
    pub(in crate::desktop) fn png_only(mut self, required: bool) -> Self {
        self.png_only = required;
        self
    }
    pub(in crate::desktop) fn last_size(mut self, previous: Option<[u32; 2]>) -> Self {
        self.last_size = previous;
        self
    }
    pub(in crate::desktop) fn output(&self) -> Rc<RefCell<Option<Arc<Image>>>> {
        self.result.clone()
    }
    pub(in crate::desktop) fn restore_focus(mut self, previous: Option<Foreground>) -> Self {
        self.previous = previous;
        self
    }
    pub(in crate::desktop) fn dialog(&self) -> Rc<Cell<Option<Handle>>> {
        self.dialog.clone()
    }
    pub(in crate::desktop) fn new(profile: &Profile) -> Self {
        #[cfg(feature = "native-tests")]
        let (directory, proposed) = (profile.evidence.clone(), String::from("output.png"));
        #[cfg(not(feature = "native-tests"))]
        let (directory, proposed) = {
            let time = time::OffsetDateTime::now_local()
                .unwrap_or_else(|_| time::OffsetDateTime::now_utc());
            // The quick-save directory is independent from manual exports.
            (None, manual_name(time))
        };
        Self {
            opened: Cell::new(None),
            origin: None,
            directory,
            proposed,
            dialog: Rc::new(Cell::new(None)),
            previous: None,
            store: profile.preference_store(),
            png_only: false,
            last_size: None,
            result: Rc::new(RefCell::new(None)),
            scope: Scope::new(profile),
        }
    }

    async fn options(&self, target: Option<&SaveTarget>, cx: &mut AsyncApp) -> ui::SaveOptions {
        let folder = target
            .and_then(|p| p.path().parent())
            .or(self.directory.as_deref())
            .map(Path::to_owned);
        let scope = self.scope.clone();
        let store = self.store.clone();
        let prior = cx.update(|cx| Current::read(cx));
        let (directory, tags, presets) = cx
            .background_spawn(async move {
                let folder = match folder.as_deref() {
                    Some(path) => scope.validate(path).ok(),
                    None => lexift_platform::paths::default_image_directory()
                        .as_deref()
                        .and_then(display),
                };
                let tags = store
                    .as_ref()
                    .and_then(|s| s.preferences::<SavePaths>(PreferenceFile::SavePaths).ok())
                    .filter(SavePaths::valid);
                let presets = prior
                    .or_else(|| {
                        store
                            .as_ref()?
                            .preferences::<CustomPresets>(PreferenceFile::CustomPresets)
                            .ok()
                    })
                    .filter(CustomPresets::valid);
                (folder, tags, presets)
            })
            .await;
        let presets = cx.update(|cx| {
            Current::read(cx).or_else(|| {
                if let Some(data) = presets.as_ref() {
                    Current::publish(data.clone(), cx);
                }
                presets
            })
        });
        // If the original directory is no longer a verified local folder,
        // require a fresh pick. Never offer replacement without a location.
        let replace = directory.is_some() && target.is_some_and(SaveTarget::is_replace);
        ui::SaveOptions {
            directory,
            tags,
            presets,
            last_size: self.last_size,
            png_only: self.png_only,
            isolated: cfg!(feature = "native-tests"),
            replace,
        }
    }
    async fn choose(
        &self,
        directory: Option<String>,
        name: String,
        format: ImageFormat,
        cancel: Arc<AtomicBool>,
        cx: &mut AsyncApp,
    ) -> Result<SaveTarget, Error> {
        if self.png_only && format != ImageFormat::Png {
            return Err(Error::InvalidName);
        }
        let folder = match directory {
            Some(d) => d,
            None => self.scope.select(cx).await?.ok_or(Error::Cancelled)?,
        };
        let scope = self.scope.clone();
        let name = screenshot_save_filename(&name, format).ok_or(Error::InvalidName)?;
        cx.background_spawn(async move {
            let path = PathBuf::from(folder).join(name);
            scope.verify(&path)?;
            let target = SaveTarget::confirmed(path, format, &cancel)?;
            scope.verify(target.path())?;
            Ok(target)
        })
        .await
    }
    async fn handle_aux(
        &self,
        event: SaveEvent,
        stamp: Option<u32>,
        cx: &mut AsyncApp,
    ) -> SaveReply {
        let scope = self.scope.clone();
        match event {
            SaveEvent::Browse => match scope.select(cx).await {
                Ok(Some(dir)) => SaveReply::Directory(dir),
                Ok(None) | Err(Error::Cancelled) => SaveReply::Ready,
                Err(_) => SaveReply::UnknownDirectory,
            },
            SaveEvent::Directory(dir) => {
                cx.background_spawn(async move {
                    match scope.validate(Path::new(&dir)) {
                        Ok(value) => SaveReply::Directory(value),
                        _ => SaveReply::UnknownDirectory,
                    }
                })
                .await
            }
            SaveEvent::Tags { expected, next } => {
                let Some(mut db) = self.store.clone() else {
                    return SaveReply::Tags(None);
                };
                cx.background_spawn(async move {
                    if !next.valid() || !expected.valid() {
                        return SaveReply::Tags(None);
                    }
                    for tag in next
                        .entries
                        .iter()
                        .filter(|tag| !expected.entries.contains(tag))
                    {
                        if scope.validate(Path::new(&tag.directory)).is_err() {
                            return SaveReply::UnknownDirectory;
                        }
                    }
                    let ok = db
                        .replace_preferences(PreferenceFile::SavePaths, &expected, &next)
                        .is_ok();
                    SaveReply::Tags(ok.then_some(next))
                })
                .await
            }
            SaveEvent::Paste => {
                let png_only = self.png_only;
                cx.background_spawn(async move { scope.paste(stamp, png_only) })
                    .await
            }
            SaveEvent::Manage(adding) => {
                let current = cx.update(|cx| Current::read(cx)).unwrap_or_default();
                SaveReply::Presets(manage(adding, current, self.store.clone(), cx).await)
            }
            _ => SaveReply::Ready,
        }
    }
    pub(in crate::desktop) async fn run(
        &self,
        image: Arc<Image>,
        target: Option<SaveTarget>,
        stop: Arc<AtomicBool>,
        cx: &mut AsyncApp,
    ) -> Result<SaveTarget, Error> {
        if !self.can_show(&stop) {
            return Err(Error::Cancelled);
        }
        let target = target.filter(|p| !self.png_only || p.format() == ImageFormat::Png);
        let (frame, guard) = (image.clone(), stop.clone());
        let thumb = cx
            .background_spawn(async move { ui::Thumbnail::prepare(&frame, &guard) })
            .await?;
        if !self.can_show(&stop) {
            return Err(Error::Cancelled);
        }
        let options = self.options(target.as_ref(), cx).await;
        if !self.can_show(&stop) {
            return Err(Error::Cancelled);
        }
        let title = surface::Title::new("Lexift Next · 保存图片", "Lexift Next · Save image");
        let suggestion = target
            .as_ref()
            .and_then(name_of)
            .unwrap_or_else(|| self.proposed.clone());
        let (publish, events) = async_channel::bounded(2);
        let area = Monitor::at_cursor()
            .map_err(|_| Error::Render)?
            .position(848, 548, 0.42);
        let token = stop.clone();
        let handle = surface::prepare(
            cx,
            WindowRole::Translation,
            title,
            area,
            WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let form = cx.new(|cx| {
                    let mut form = ui::SavePreview::new(thumb, suggestion, options, w, cx);
                    Current::bind(&mut form, w, cx, ui::SavePreview::refresh_presets);
                    form
                });
                let weak = form.downgrade();
                w.on_window_should_close(cx, move |w, cx| {
                    weak.update(cx, |v, cx| v.request_close(w, cx)).is_err()
                });
                w.subscribe(&form, cx, move |_, event: &SaveEvent, w, _| {
                    if matches!(event, SaveEvent::Drag) {
                        let _ = NativeWindow::from_window(w).and_then(|n| n.start_drag());
                        return;
                    }
                    if matches!(event, SaveEvent::Cancel) {
                        token.store(true, Ordering::Release)
                    }
                    #[cfg(not(feature = "native-tests"))]
                    let stamp = if matches!(event, SaveEvent::Paste) {
                        lexift_platform::clipboard::version()
                    } else {
                        None
                    };
                    #[cfg(feature = "native-tests")]
                    let stamp = None;
                    let _ = publish.try_send((event.clone(), stamp));
                })
                .detach();
                form
            },
        )
        .await
        .map_err(|_| Error::Render)?;
        if !self.can_show(&stop) {
            remove(handle, cx);
            return Err(Error::Cancelled);
        }
        self.dialog.set(Some(handle));
        let opened = handle.update(cx, |_, window, cx| -> std::io::Result<bool> {
            let native = NativeWindow::from_window(window)?;
            native.configure_translation(610, 440)?;
            #[cfg(not(feature = "native-tests"))]
            native.set_capture_exclusion(true)?;
            if !self.can_show(&stop) {
                return Ok(false);
            }
            native.show()?;
            // Translation-style windows show passively. Native placement can
            // reenter the message loop before the explicit activation below.
            if !self.can_show(&stop) {
                return Ok(false);
            }
            let activation = native.activate_for_edit();
            if self.origin.is_some() && (activation.is_err() || !native.is_foreground()) {
                return Ok(false);
            }
            if let Some(open) = self.opened.take() {
                open(window, cx);
            }
            window.refresh();
            Ok(true)
        });
        if !matches!(opened, Ok(Ok(true))) {
            self.dialog.set(None);
            remove(handle, cx);
            return Err(if matches!(opened, Ok(Ok(false))) {
                Error::Cancelled
            } else {
                Error::Render
            });
        }
        let mut current = target;
        let result = loop {
            if stop.load(Ordering::Acquire) {
                break Err(Error::Cancelled);
            }
            let Ok((event, stamp)) = events.recv().await else {
                break Err(Error::Cancelled);
            };
            let (candidate, size) = match event {
                SaveEvent::Cancel => break Err(Error::Cancelled),
                SaveEvent::Replace { size } => (current.take().ok_or(Error::Stale), size),
                SaveEvent::Select {
                    directory,
                    name,
                    format,
                    size,
                } => {
                    current = None;
                    let selected = self.choose(directory, name, format, stop.clone(), cx).await;
                    if let Ok(existing) = &selected
                        && existing.is_replace()
                    {
                        let (Some(name), Some(directory)) = (
                            name_of(existing),
                            existing.path().parent().and_then(display),
                        ) else {
                            break Err(Error::InvalidName);
                        };
                        if !reply(handle, SaveReply::Replace { directory, name }, cx) {
                            break Err(Error::Cancelled);
                        }
                        current = selected.ok();
                        continue;
                    }
                    (selected, size)
                }
                other => {
                    let response = self.handle_aux(other, stamp, cx).await;
                    if stop.load(Ordering::Acquire) || !reply(handle, response, cx) {
                        break Err(Error::Cancelled);
                    }
                    continue;
                }
            };
            let outcome = match candidate {
                Ok(target) => {
                    let (scope, frame, guard) = (self.scope.clone(), image.clone(), stop.clone());
                    cx.background_spawn(
                        async move { output::save(target, scope, frame, size, &guard) },
                    )
                    .await
                }
                Err(error) => Err(error),
            };
            match outcome {
                Ok((saved, frame)) => {
                    *self.result.borrow_mut() = Some(frame);
                    break Ok(saved);
                }
                Err(error) => {
                    let response = match error {
                        Error::Cancelled => SaveReply::Ready,
                        Error::InvalidSource => SaveReply::UnknownDirectory,
                        other => SaveReply::Failed(other),
                    };
                    if stop.load(Ordering::Acquire) || !reply(handle, response, cx) {
                        break Err(Error::Cancelled);
                    }
                }
            }
        };
        if let Some(handle) = self.dialog.take() {
            if let Some(previous) = self.previous {
                let _ = handle.update(cx, |_, window, _| {
                    if let Ok(native) = NativeWindow::from_window(window) {
                        let _ = previous.restore_if_owned(&native);
                    }
                });
            }
            remove(handle, cx)
        }
        result
    }
}

fn name_of(target: &SaveTarget) -> Option<String> {
    target.path().file_name()?.to_str().map(str::to_owned)
}
fn reply(handle: Handle, response: SaveReply, cx: &mut AsyncApp) -> bool {
    handle
        .update(cx, |root, w, cx| {
            let Ok(form) = root.view().clone().downcast::<ui::SavePreview>() else {
                return false;
            };
            form.update(cx, |page, cx| page.reply(response, w, cx));
            true
        })
        .unwrap_or(false)
}
impl Desktop {
    pub(super) fn begin_picture_save(
        &mut self,
        id: u64,
        entry: Entry,
        job: Output,
        front: Foreground,
        cx: &mut AsyncApp,
    ) {
        let route = Picker::new(&self.profile)
            .require_owner(front)
            .png_only(job.snapshot.session().image_mask.is_some())
            .last_size(self.last_capture_size());
        let output = route.output();
        let dialog = route.dialog();
        let ticket = self.studio.images.begin(entry.source.origin);
        let worker = job.clone();
        let dispatch = self.dispatch.clone();
        let (tx, done) = async_channel::bounded(1);
        let task = cx.spawn(async move |cx| {
            let source = worker.clone();
            #[cfg(feature = "native-tests")]
            let scope = route.scope.clone();
            let rendered = cx
                .background_spawn(async move {
                    let image = source.render()?;
                    #[cfg(feature = "native-tests")]
                    scope.before_save_preview(&source.cancel)?;
                    Ok(image)
                })
                .await;
            let outcome = match rendered {
                Ok(image) => {
                    let image = Arc::new(image);
                    route
                        .run(image.clone(), worker.target, worker.cancel, cx)
                        .await
                        .map(|target| (target, output.borrow_mut().take().unwrap_or(image)))
                }
                Err(error) => Err(error),
            };
            if tx.try_send(outcome).is_ok() {
                let _ = dispatch
                    .send(ActionRequest::Pictures(Input::Saved(id, worker.id)))
                    .await;
            }
        });
        self.pictures.saving = Some(Pending {
            id,
            job,
            entry,
            ticket,
            dialog,
            done,
            _task: task,
        });
        self.pictures.output = true;
        self.history_images_changed(cx);
    }
    pub(super) fn cancel_picture_save(&mut self, id: u64, request: Option<u64>, cx: &mut AsyncApp) {
        if self
            .pictures
            .saving
            .as_ref()
            .is_none_or(|p| p.id != id || request.is_some_and(|token| p.job.id != token))
        {
            return;
        }
        if let Some(pending) = self.pictures.saving.take() {
            if let Some(handle) = pending.dialog.take() {
                remove(handle, cx);
            }
            if let Some(ticket) = pending.ticket {
                self.studio.images.cancel(ticket);
            }
        }
        self.pictures.output = false;
        self.history_images_changed(cx);
    }
    pub(super) fn retire_replaced_save(&mut self, id: u64, request: u64, cx: &mut AsyncApp) {
        if let Some(pending) = &self.pictures.saving
            && pending.id == id
            && pending.job.id != request
            && pending.job.cancelled()
        {
            self.cancel_picture_save(id, Some(pending.job.id), cx);
        }
    }
    pub(super) async fn picture_saved(&mut self, id: u64, request: u64, cx: &mut AsyncApp) {
        if self
            .pictures
            .saving
            .as_ref()
            .is_none_or(|p| p.id != id || p.job.id != request)
        {
            return;
        }
        let Some(pending) = self.pictures.saving.take() else {
            return;
        };
        let result = if pending.job.cancelled() {
            Err(Error::Cancelled)
        } else {
            pending.done.try_recv().unwrap_or(Err(Error::Cancelled))
        };
        let mut warning = None;
        if let Some(ticket) = pending.ticket {
            if let Ok((_, image)) = &result {
                warning = self
                    .record_picture(
                        ticket,
                        pending.entry.source.kind,
                        pending.job.snapshot.clone(),
                        image.clone(),
                        !pending.job.include_annotations,
                        cx,
                    )
                    .await;
            } else {
                self.studio.images.cancel(ticket);
            }
        } else if result.is_ok() {
            warning = Some(Msg::ImageHistoryFailed);
        }
        self.pictures.output = false;
        self.history_images_changed(cx);
        let handle = pending.entry.handle;
        let outcome = match result {
            Ok((target, _)) => Outcome::Saved(target),
            Err(Error::Cancelled) => Outcome::Cancelled,
            Err(e) => Outcome::Failed(e),
        };
        if let Some(owner) = view(handle, cx) {
            let accepted = handle
                .update(cx, |_, w, cx| {
                    owner.update(cx, |editor, cx| {
                        editor.finish_output(request, outcome, w, cx)
                    })
                })
                .unwrap_or(false);
            if accepted && let Some(message) = warning {
                let _ = self.receipt(message, cx).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AtomicBool, Ordering, active_owner, can_reveal};

    #[test]
    fn an_editor_or_menu_save_cannot_borrow_an_unrelated_foreground() {
        for expected in [None, Some(41), Some(42)] {
            for current in [None, Some(41), Some(42)] {
                let owner = active_owner(expected, || current);
                assert_eq!(owner, expected.filter(|id| Some(*id) == current));
            }
        }
        assert_eq!(active_owner::<u8>(None, || panic!("absent owner")), None);
    }

    #[test]
    fn delayed_preview_requires_the_original_owner_and_a_live_request() {
        let stop = AtomicBool::new(false);
        let owner = active_owner(Some(31), || Some(31)).unwrap();
        for current in [Some(31), None, Some(32)] {
            assert_eq!(
                can_reveal(Some(owner), &stop, || current),
                current == Some(31)
            );
        }
        stop.store(true, Ordering::Release);
        assert!(!can_reveal(Some(owner), &stop, || panic!("cancelled")));
        let retry = AtomicBool::new(false);
        assert!(can_reveal(Some(owner), &retry, || Some(31)));
        assert!(!can_reveal(Some(owner), &stop, || Some(31)));
        // The screenshot owner intentionally retires before its save dialog.
        assert!(can_reveal::<u8>(None, &retry, || panic!(
            "no visible owner"
        )));
        assert!(!can_reveal::<u8>(None, &stop, || None));
    }

    #[test]
    fn manual_exports_keep_the_standard_name_and_second_precision() {
        let instant = time::OffsetDateTime::from_unix_timestamp(1_735_689_599).unwrap();
        assert_eq!(
            super::manual_name(instant + time::Duration::milliseconds(911)),
            "Lexift-20241231-235959.png"
        );
        assert_eq!(
            super::manual_name(instant + time::Duration::SECOND),
            "Lexift-20250101-000000.png"
        );
    }
}

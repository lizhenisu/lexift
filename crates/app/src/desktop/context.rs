//! One controller per invocation. The panel owns this entity, and all
//! callbacks have only weak access to that exact panel and its window.
mod acquire;
mod data;
mod tools;

use super::*;
pub(super) use data::Permit;
use data::{Backend, Item, Read};
use lexift_panel::{ACQUIRE, PREVIEW, Panel, PanelEvent, PanelRequest, Preview, SourceInfo};
use lexift_platform::NativeWindow;
use lexift_tools::{COPY_PLAIN, COUNT, SAVE_PNG, TRIM};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

static SESSION: AtomicU64 = AtomicU64::new(1);
static SELECTION_READS: AtomicUsize = AtomicUsize::new(0);
static CLIPBOARD_READS: AtomicUsize = AtomicUsize::new(0);
static PREVIEWS: AtomicUsize = AtomicUsize::new(0);
static ACQUISITIONS: AtomicUsize = AtomicUsize::new(0);
static SAVES: AtomicUsize = AtomicUsize::new(0);
static WRITES: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Session {
    backend: Backend,
    dispatch: Dispatch,
    panel: WeakEntity<Panel>,
    selection: Option<Item>,
    clipboard: Option<Item>,
    revision: u64,
    clipboard_epoch: u64,
    waiting: u8,
    _events: Subscription,
    reads: Vec<Task<()>>,
    operation: Option<Task<()>>,
    save: Option<tools::CancelOnDrop>,
    dismiss_after_save: Option<Dismissal>,
    #[cfg(feature = "native-tests")]
    test_id: Option<String>,
}

/// A modal save window and its overwrite prompt must retire before their
/// owner. The original foreground is never restored over a new application.
#[derive(Clone, Copy)]
pub(super) struct Dismissal(pub Option<Foreground>);

impl Dismissal {
    pub(super) fn request(self, panel: &Entity<Panel>, window: &mut Window, cx: &mut App) -> bool {
        let held = panel.read(cx).session::<Session>().is_some_and(|owner| {
            owner.update(cx, |this, _| {
                let Some(cancel) = &this.save else {
                    return false;
                };
                this.dismiss_after_save = Some(self);
                cancel.0.cancel();
                true
            })
        });
        if !held {
            self.finish(window);
        }
        held
    }

    fn finish(self, window: &mut Window) {
        if let Some(previous) = self.0
            && let Ok(native) = NativeWindow::from_window(window)
        {
            let _ = previous.restore_if_owned(&native);
        }
        window.remove_window();
    }
}

/// The driver samples only native identity and the current sequence number.
/// The UI appears without waiting for UIA, clipboard, file or image work.
pub(super) fn backend(
    invocation: Invocation,
    profile: &Profile,
    standalone: bool,
) -> Option<Backend> {
    Backend::new(invocation, profile, standalone)
}

impl Session {
    pub(super) fn attach(
        panel: &Entity<Panel>,
        backend: Backend,
        dispatch: Dispatch,
        window: &mut Window,
        cx: &mut App,
    ) {
        let owner = cx.new(|cx: &mut Context<Self>| {
            let events = cx.subscribe_in(
                panel,
                window,
                |this, panel, event: &PanelEvent, window, cx| {
                    if let PanelEvent::Context(request) = *event
                        && panel.read(cx).is_current(request)
                    {
                        this.perform(request, panel, window, cx);
                    }
                },
            );
            Self {
                #[cfg(feature = "native-tests")]
                test_id: match &backend {
                    Backend::Test { directory, .. } => Some(
                        directory
                            .file_name()
                            .and_then(|id| id.to_str())
                            .unwrap_or_default()
                            .into(),
                    ),
                    _ => None,
                },
                backend,
                dispatch,
                panel: panel.downgrade(),
                selection: None,
                clipboard: None,
                revision: SESSION.fetch_add(1, Ordering::Relaxed),
                clipboard_epoch: 0,
                waiting: 0,
                _events: events,
                reads: Vec::with_capacity(3),
                operation: None,
                save: None,
                dismiss_after_save: None,
            }
        });
        panel.update(cx, |view, cx| {
            view.attach_session(owner.clone().into_any(), cx)
        });
        owner.update(cx, |this, cx| this.start(window, cx));
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "native-tests")]
        if matches!(self.backend, Backend::Test { live: true, .. }) {
            let test = self.backend.clone();
            self.reads.push(cx.spawn_in(window, async move |owner, cx| {
                let state = cx.background_spawn(async move { test.live_source() }).await;
                if let Some((backend, explicit)) = state {
                    let _ = cx.update(|window, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            this.backend = backend;
                            if explicit {
                                this.selection = Some(Item::request(this.revision));
                            }
                            this.start(window, cx);
                        });
                    });
                }
            }));
            return;
        }
        for (lane, gate) in [
            (Read::Selection, &SELECTION_READS),
            (Read::Clipboard, &CLIPBOARD_READS),
        ] {
            if matches!(lane, Read::Selection) && self.selection.is_some() {
                continue;
            }
            let Some(permit) = Permit::acquire(gate, 2) else {
                continue;
            };
            self.waiting += 1;
            let backend = self.backend.clone();
            let revision = self.revision;
            let epoch = self.clipboard_epoch;
            self.reads.push(cx.spawn_in(window, async move |weak, cx| {
                let read = cx.background_spawn(async move {
                    let _permit = permit;
                    backend.read(lane, revision)
                });
                // A remote clipboard owner can block a system read. Stop
                // waiting in the panel, but hold its permit until it returns.
                let timer = cx.background_executor().timer(Duration::from_millis(1400));
                let answer = futures_lite::future::or(read, async move {
                    timer.await;
                    match lane {
                        Read::Clipboard => Err(Msg::ClipboardBusy),
                        Read::Selection => Ok(None),
                    }
                })
                .await;
                let _ = cx.update(|_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.waiting = this.waiting.saturating_sub(1);
                        let error = answer.as_ref().err().copied();
                        let item = answer.ok().flatten();
                        let mut current = true;
                        match lane {
                            Read::Selection if this.revision == revision => this.selection = item,
                            Read::Clipboard if this.clipboard_epoch == epoch => {
                                this.clipboard = item
                            }
                            _ => current = false,
                        }
                        let sources = this.sources();
                        if let Some(panel) = this.panel.upgrade() {
                            panel.update(cx, |view, cx| {
                                view.set_sources(sources, cx);
                                if current && let Some(error) = error {
                                    view.load_failed(error, cx);
                                }
                                if this.waiting == 0 {
                                    view.set_loading(false, cx);
                                }
                            });
                        }
                    });
                });
            }));
        }
        if self.waiting > 0 {
            self.reads.push(cx.spawn_in(window, async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(180))
                    .await;
                let _ = cx.update(|_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if this.waiting > 0
                            && let Some(panel) = this.panel.upgrade()
                        {
                            panel.update(cx, |view, cx| view.set_loading(true, cx));
                        }
                    });
                });
            }));
        }
    }

    fn items(&self) -> impl Iterator<Item = &Item> {
        self.selection.iter().chain(self.clipboard.iter())
    }

    fn sources(&self) -> Vec<SourceInfo> {
        self.items().map(|item| item.meta).collect()
    }

    pub(super) fn translation_text(&self, request: PanelRequest) -> Result<Arc<str>, Msg> {
        let source = request.target.source;
        self.backend.check_version(source)?;
        let item = self
            .items()
            .find(|item| item.source() == source)
            .ok_or(Msg::SourceChanged)?;
        if let data::Content::Text(text) = &item.content
            && !text.trim().is_empty()
        {
            return Ok(text.clone());
        }
        Err(Msg::SelectAgain)
    }

    fn perform(
        &mut self,
        request: PanelRequest,
        panel: &Entity<Panel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self
            .items()
            .find(|item| item.source() == request.target.source)
            .cloned()
        else {
            panel.update(cx, |view, cx| view.stale(request, cx));
            return;
        };
        let work = match request.target.id {
            actions::PIN_TEXT => {
                if self
                    .dispatch
                    .try_send(ActionRequest::PinText(window.window_handle(), request))
                    .is_err()
                {
                    panel.update(cx, |view, cx| view.fail(request, Msg::QueueFull, cx));
                }
                return;
            }
            lexift_translate_ui::TRANSLATE => {
                let input = translate::Input::Panel(window.window_handle(), request);
                if self
                    .dispatch
                    .try_send(ActionRequest::Translation(input))
                    .is_err()
                {
                    panel.update(cx, |view, cx| view.fail(request, Msg::QueueFull, cx));
                }
                return;
            }
            PREVIEW => Work::Preview(item),
            COUNT => Work::Count(item),
            COPY_PLAIN | TRIM => {
                let front = Foreground::capture();
                let Some(panel_identity) = front.filter(|_| {
                    NativeWindow::from_window(window).is_ok_and(|w| w.is_foreground())
                        && Foreground::capture() == front
                }) else {
                    panel.update(cx, |view, cx| view.fail(request, Msg::SelectAgain, cx));
                    return;
                };
                Work::Copy(item, panel_identity)
            }
            SAVE_PNG => match tools::Save::prepare(
                window,
                cx.global::<Appearance>().language(),
                #[cfg(feature = "native-tests")]
                self.test_id.as_deref(),
            ) {
                Ok(save) => Work::Save(item, save),
                Err(problem) => {
                    panel.update(cx, |view, cx| view.fail(request, problem, cx));
                    return;
                }
            },
            ACQUIRE => match acquire::Action::prepare(&self.backend, window, cx) {
                Ok(action) => Work::Acquire(action),
                Err(message) => {
                    panel.update(cx, |view, cx| view.fail(request, message, cx));
                    return;
                }
            },
            _ => {
                panel.update(cx, |view, cx| view.fail(request, Msg::ActionFailed, cx));
                return;
            }
        };
        let mut backend = self.backend.clone();
        let revision = self.revision.wrapping_add(1);
        let acquired = matches!(work, Work::Acquire(_));
        let save = matches!(work, Work::Save(..));
        let permit = match &work {
            Work::Acquire(_) => Permit::acquire(&ACQUISITIONS, 1),
            Work::Copy(..) => Permit::acquire(&WRITES, 1),
            Work::Save(..) => Permit::acquire(&SAVES, 1),
            _ => Permit::acquire(&PREVIEWS, 2),
        };
        let Some(permit) = permit else {
            panel.update(cx, |view, cx| view.fail(request, Msg::QueueFull, cx));
            return;
        };
        if let Work::Save(_, save) = &work {
            self.save = Some(save.cancellation());
            panel.update(cx, |view, _| view.set_keep_on_blur(true));
        }
        let handoff = if let Work::Acquire(action) = &work {
            panel.update(cx, |view, _| view.set_keep_on_blur(true));
            Some(action.return_guard())
        } else {
            None
        };
        self.operation = Some(cx.spawn_in(window, async move |owner, cx| {
            let response = cx
                .background_spawn(async move {
                    let _permit = permit;
                    let result = match work {
                        Work::Preview(item) => backend.preview(item).map(Outcome::Preview),
                        Work::Acquire(action) => action.run(revision).map(Outcome::Acquired),
                        Work::Count(item) => tools::count(item),
                        Work::Save(item, save) => save.run(&backend, item),
                        Work::Copy(item, front) => backend
                            .copy(request.target.id, item, front)
                            .map(|()| Outcome::Committed),
                    };
                    if acquired || matches!(result, Err(Msg::SourceChanged)) {
                        let refreshed = backend.refresh();
                        (result, Some((backend, refreshed)))
                    } else {
                        (result, None)
                    }
                })
                .await;
            let _ = cx.update(|window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    let Some(panel) = this.panel.upgrade() else {
                        return;
                    };
                    if save {
                        this.save.take();
                        panel.update(cx, |view, _| view.set_keep_on_blur(false));
                        if let Some(close) = this.dismiss_after_save.take()
                            && !matches!(response.0, Ok(Outcome::Committed))
                        {
                            close.finish(window);
                            return;
                        }
                    }
                    if let Some(handoff) = handoff {
                        panel.update(cx, |view, _| view.set_keep_on_blur(false));
                        let Ok(native) = NativeWindow::from_window(window) else {
                            return;
                        };
                        if !native.is_foreground()
                            && (!handoff.can_return() || native.show().is_err())
                        {
                            window.remove_window();
                            return;
                        }
                    }
                    if !panel.read(cx).is_current(request) {
                        return;
                    }
                    let (result, refreshed) = response;
                    if let Some((backend, item)) = refreshed {
                        this.backend = backend;
                        this.clipboard_epoch = this.clipboard_epoch.wrapping_add(1);
                        this.clipboard = item;
                    }
                    let ok = panel.update(cx, |view, cx| match result {
                        Ok(Outcome::Committed) => view.commit_and_close(request, cx),
                        Ok(Outcome::Cancelled) => {
                            view.finish_action(request, cx);
                            false
                        }
                        Ok(Outcome::Preview(preview)) => view.finish_preview(request, preview, cx),
                        Ok(Outcome::Acquired(item)) => {
                            this.selection = Some(item);
                            this.revision = revision;
                            view.acquired(request, this.sources(), window, cx);
                            true
                        }
                        Err(error) => {
                            if error == Msg::SourceChanged {
                                view.stale(request, cx);
                            } else {
                                view.fail(request, error, cx);
                            }
                            view.set_sources(this.sources(), cx);
                            false
                        }
                    });
                    if save && !ok {
                        if NativeWindow::from_window(window)
                            .is_ok_and(|native| native.is_foreground())
                        {
                            panel.focus_handle(cx).focus(window, cx);
                        } else {
                            window.remove_window();
                        }
                    }
                    if ok
                        && this
                            .dispatch
                            .try_send(ActionRequest::Completed(
                                window.window_handle(),
                                request.target.id,
                            ))
                            .is_err()
                    {
                        // Never lock the panel in a permanent "closing" state
                        // when the bounded command dispatcher is saturated.
                        panel.update(cx, |view, cx| view.dispatch_failed(cx));
                        window.push_notification(
                            feedback(
                                NotificationType::Error,
                                cx.global::<Appearance>()
                                    .language()
                                    .label(Msg::HistorySaveFailed),
                            ),
                            cx,
                        );
                    }
                });
            });
        }));
    }
}

enum Work {
    Preview(Item),
    Acquire(acquire::Action),
    Count(Item),
    Copy(Item, Foreground),
    Save(Item, tools::Save),
}

enum Outcome {
    Preview(Preview),
    Acquired(Item),
    Committed,
    Cancelled,
}

impl Desktop {
    fn text_pin_error(error: &anyhow::Error) -> Msg {
        match error.downcast_ref::<lexift_picture::Error>() {
            Some(lexift_picture::Error::Limit) => Msg::TextPinLimit,
            Some(lexift_picture::Error::TooLarge) => Msg::TextPinTooLarge,
            _ => Msg::ActionFailed,
        }
    }

    pub(super) async fn pin_clipboard_text(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        #[cfg(feature = "native-tests")]
        let payload = self
            .profile
            .evidence
            .as_ref()
            .map(|_| String::from("  Lexift\r\n中英 🚀\r\nLine 3  "));
        #[cfg(not(feature = "native-tests"))]
        let payload = {
            use lexift_platform::clipboard::{self, Snapshot};
            let Some(version) = clipboard::version() else {
                return self.receipt(Msg::ClipboardUnavailable, cx).await;
            };
            let before = Foreground::capture();
            let item = cx
                .background_spawn(async move { clipboard::snapshot(version) })
                .await;
            if before != Foreground::capture()
                || !clipboard::version_matches(version, clipboard::version())
            {
                return Ok(());
            }
            if let Ok(Some(Snapshot::Text(text))) = item {
                Some(text)
            } else {
                None
            }
        };
        if let Some(text) = payload.filter(|s| !s.trim().is_empty()) {
            if let Err(error) = self.pin_text(text, cx).await {
                return self.receipt(Self::text_pin_error(&error), cx).await;
            }
            if self.profile.record(actions::PIN_TEXT, cx).await.is_err() {
                notify(cx, Msg::HistorySaveFailed);
            }
            self.sync_system(None, cx);
            Ok(())
        } else {
            self.receipt(Msg::ClipboardUnavailable, cx).await
        }
    }
    pub(super) async fn pin_panel_text(
        &mut self,
        owner: AnyWindowHandle,
        request: PanelRequest,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(h) = self.panel.filter(|h| AnyWindowHandle::from(*h) == owner) else {
            return Ok(());
        };
        let Ok(Some((panel, text))) = h.update(cx, |root, w, cx| {
            let panel = root.view().clone().downcast::<Panel>().ok()?;
            let state = panel.read(cx);
            if request.target.id != actions::PIN_TEXT
                || !state.is_current(request)
                || !NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
            {
                return None;
            }
            let session = state.session::<Session>()?;
            match session.read(cx).translation_text(request) {
                Ok(text) => Some((panel, text)),
                Err(msg) => {
                    panel.update(cx, |v, cx| {
                        if msg == Msg::SourceChanged {
                            v.stale(request, cx)
                        } else {
                            v.fail(request, msg, cx)
                        }
                    });
                    None
                }
            }
        }) else {
            return Ok(());
        };
        if let Err(error) = self.pin_text(text.to_string(), cx).await {
            let feedback = Self::text_pin_error(&error);
            panel.update(cx, |v, cx| v.fail(request, feedback, cx));
            return Ok(());
        }
        if cx.update(|cx| panel.read(cx).is_current(request)) {
            self.dismiss_panel(cx);
        }
        if self.profile.record(actions::PIN_TEXT, cx).await.is_err() {
            notify(cx, Msg::HistorySaveFailed);
        }
        self.sync_system(None, cx);
        Ok(())
    }
}

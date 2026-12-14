//! One settings store, one hotkey host and one speech channel. Each document
//! owns all text, cancellation tokens, transient notices and focus observers.
mod bindings;
mod document;
mod placement;
mod selection;
mod voice;
use super::*;
use gpui_kit::base::Root;
use lexift_panel::{Panel, PanelRequest};
use lexift_platform::{
    DismissWatcher, FeatureHotkeyEvent, FeatureHotkeys, FeatureKey, Monitor, NativeWindow, Rect,
    WindowRole, clipboard,
    selection::{SelectionGesture, SelectionMonitor, SelectionTarget},
};
use lexift_settings::shortcuts::TranslationStatus;
use lexift_translate_ui::{
    self as ui, Document, Event, Notice, SelectionAction, SelectionBar, Side, Translator,
};
use lexift_translation::{self as service, Cancel, Client, Config, Store};
use std::{io, sync::atomic::AtomicUsize};
use voice::Voice;

#[derive(Clone, Copy)]
pub(super) enum Input {
    Key(FeatureHotkeyEvent),
    KeysLost(u64),
    Shortcut(ShortcutEvent),
    Toolbar(bool),
    Selection(u64, SelectionGesture),
    Ready(u64),
    Bar(AnyWindowHandle),
    Copied(Result<(), Notice>),
    Panel(AnyWindowHandle, PanelRequest),
    Settings(AnyWindowHandle),
    Success(AnyWindowHandle),
}

type WindowIdHandle = WindowHandle<Root>;
struct External {
    native: FeatureHotkeys,
    _events: Task<()>,
    _shutdown: Subscription,
}

struct MonitorFeed {
    _monitor: SelectionMonitor,
    _events: Task<()>,
}

struct OpenDocument {
    window: WindowIdHandle,
    view: WeakEntity<Translator>,
}

pub(super) struct Hub {
    physical: bool,
    keys: Option<External>,
    keys_id: u64,
    feed: Option<MonitorFeed>,
    feed_id: u64,
    documents: Vec<OpenDocument>,
    bar: Option<selection::Bar>,
    pending: Option<selection::Lookup>,
    serial: u64,
    voice: Entity<Voice>,
    client: service::Result<Client>,
}

impl Hub {
    pub(super) fn new(profile: &Profile, cx: &mut App) -> Self {
        #[cfg(feature = "native-tests")]
        let physical = profile.test_selection;
        #[cfg(not(feature = "native-tests"))]
        let physical = !profile.translations.is_isolated();
        Self {
            physical,
            keys: None,
            keys_id: 0,
            feed: None,
            feed_id: 0,
            documents: Vec::new(),
            bar: None,
            pending: None,
            serial: 0,
            voice: cx.new(|_| Voice::default()),
            client: Client::new(),
        }
    }

    pub(super) fn prune(&mut self, cx: &mut App) {
        self.documents
            .retain(|entry| entry.window.read(cx).is_ok() && entry.view.upgrade().is_some());
        if self
            .bar
            .as_ref()
            .is_some_and(|bar| bar.window.read(cx).is_err())
        {
            self.bar = None;
        }
        if self.documents.is_empty() {
            self.voice.update(cx, |voice, cx| voice.retire(cx));
        }
    }

    fn next(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
}

fn options() -> WindowOptions {
    WindowOptions {
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

impl Desktop {
    pub(super) async fn translation_input(
        &mut self,
        input: Input,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        match input {
            Input::Key(event) if event.key == FeatureKey::Translate && !self.is_recording(cx) => {
                self.read_selection(event.invocation, cx);
            }
            Input::KeysLost(id) if self.translation.keys_id == id => {
                self.translation.keys = None;
                self.publish_translation(Some(ShortcutError::Unavailable), cx);
            }
            Input::Selection(id, gesture)
                if self.translation.feed_id == id && self.translation.feed.is_some() =>
            {
                self.gesture(gesture, cx)
            }
            Input::Key(_) | Input::KeysLost(_) | Input::Selection(..) => {}
            Input::Shortcut(event) => self.translation_shortcut(event, cx).await,
            Input::Toolbar(enabled) => self.toggle_toolbar(enabled, cx).await,
            Input::Ready(id) => self.selection_ready(id, cx).await?,
            Input::Bar(owner) => self.open_from_bar(owner, cx).await?,
            Input::Copied(result) => {
                let message = match result {
                    Ok(()) => {
                        let saved = self
                            .profile
                            .record(lexift_tools::COPY_PLAIN, cx)
                            .await
                            .is_ok();
                        self.sync_system(None, cx);
                        if saved {
                            Msg::CopySucceeded
                        } else {
                            Msg::HistorySaveFailed
                        }
                    }
                    Err(Notice::ClipboardChanged) => Msg::SourceChanged,
                    Err(_) => Msg::CopyFailed,
                };
                self.receipt(message, cx).await?;
            }
            Input::Panel(owner, request) => self.translate_panel(owner, request, cx).await?,
            Input::Settings(owner) => {
                if self
                    .translation
                    .documents
                    .iter()
                    .any(|e| AnyWindowHandle::from(e.window) == owner)
                    && cx.update(|cx| cx.windows().contains(&owner))
                {
                    self.open_settings(Some(Page::Translation), cx).await?;
                }
            }
            Input::Success(window) => {
                if self.profile.record(ui::TRANSLATE, cx).await.is_err() {
                    let _ = window.update(cx, |_, window, cx| {
                        let msg = cx
                            .global::<Appearance>()
                            .language()
                            .label(Msg::HistorySaveFailed);
                        window.push_notification(feedback(NotificationType::Error, msg), cx);
                    });
                } else {
                    self.update_recents(cx);
                }
                self.sync_system(None, cx);
            }
        }
        Ok(())
    }

    async fn translation_defaults(&self, cx: &mut AsyncApp) -> Config {
        let store = self.profile.translations.clone();
        // Read only non-secret preferences for an empty document. On failure
        // the submit path reloads, fails closed and presents the exact error.
        cx.background_spawn(async move { store.load() })
            .await
            .unwrap_or_default()
    }

    pub(super) async fn manual_translation(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        self.translation.pending = None;
        let monitor = Monitor::at_cursor()?;
        let config = self.translation_defaults(cx).await;
        let document = doc(&config, String::new(), None);
        self.open_translation(document, monitor, None, cx).await
    }

    async fn translate_panel(
        &mut self,
        owner: AnyWindowHandle,
        request: PanelRequest,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(handle) = self.panel.filter(|h| AnyWindowHandle::from(*h) == owner) else {
            return Ok(());
        };
        let config = self.translation_defaults(cx).await;
        let Ok(Some((text, monitor))) = handle.update(cx, |root, window, cx| {
            let panel = root.view().clone().downcast::<Panel>().ok()?;
            let state = panel.read(cx);
            if !state.is_current(request)
                || !NativeWindow::from_window(window).is_ok_and(|n| n.is_foreground())
            {
                return None;
            }
            let session = state.session::<context::Session>()?;
            match session.read(cx).translation_text(request) {
                Ok(text) => {
                    let rect = NativeWindow::from_window(window).ok()?.bounds().ok()?;
                    let screen = Monitor::at_point(
                        rect.x() + rect.width() / 2,
                        rect.y() + rect.height() / 2,
                    )
                    .ok()?;
                    Some((text, screen))
                }
                Err(err) => {
                    panel.update(cx, |view, cx| {
                        if err == Msg::SourceChanged {
                            view.stale(request, cx)
                        } else {
                            view.fail(request, err, cx)
                        }
                    });
                    None
                }
            }
        }) else {
            return Ok(());
        };
        self.translation.pending = None;
        self.dismiss_panel(cx);
        self.open_translation(doc(&config, text.to_string(), None), monitor, None, cx)
            .await
    }

    async fn open_translation(
        &mut self,
        document: Document,
        monitor: Monitor,
        cursor: Option<(i32, i32)>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let mut occupied = Vec::new();
        cx.update(|cx| {
            self.translation.prune(cx);
            for slot in &self.translation.documents {
                if let Some(view) = slot.view.upgrade() {
                    let pinned = view.read(cx).pinned();
                    let _ = slot.window.update(cx, |_, window, _| {
                        if pinned {
                            if let Ok(rect) =
                                NativeWindow::from_window(window).and_then(|n| n.bounds())
                            {
                                occupied.push(rect);
                            }
                        } else {
                            window.remove_window();
                        }
                    });
                }
            }
        });
        if occupied.len() >= 16 {
            if let Some(last) = self
                .translation
                .documents
                .last()
                .and_then(|e| e.view.upgrade())
            {
                cx.update(|cx| last.update(cx, |view, cx| view.report(Notice::WindowLimit, cx)));
            }
            anyhow::bail!("too many pinned translators")
        }
        let bounds = placement::initial(monitor, cursor, &occupied);
        let manual = document.text.is_empty();
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .label(Msg::TranslationWindow)
        });
        let session = document::Services {
            id: self.translation.next(),
            store: self.profile.translations.clone(),
            client: self.translation.client.clone(),
            voice: self.translation.voice.clone(),
            dispatch: self.dispatch.clone(),
            #[cfg(feature = "native-tests")]
            evidence: self.profile.evidence.clone(),
        };
        let window = surface::open(
            cx,
            WindowRole::Translation,
            title,
            bounds,
            options(),
            move |window, cx| {
                windows::sync_appearance(window, cx);
                let view = cx.new(|cx| Translator::new(document, window, cx));
                document::Controller::attach(&view, session, window, cx);
                view
            },
        )
        .await?;
        let view = window.update(cx, |root, window, cx| {
            let result = (|| -> anyhow::Result<_> {
                let native = NativeWindow::from_window(window)?;
                native.configure_translation(ui::MIN_WIDTH, ui::MIN_HEIGHT)?;
                let view = root
                    .view()
                    .clone()
                    .downcast::<Translator>()
                    .map_err(|_| anyhow::anyhow!("invalid translator view"))?;
                if manual {
                    let _ = native.activate_for_edit();
                    view.focus_handle(cx).focus(window, cx);
                }
                let controller = view
                    .read(cx)
                    .controller::<document::Controller>()
                    .ok_or_else(|| anyhow::anyhow!("missing translator owner"))?;
                controller.update(cx, |owner, cx| owner.watch(window, cx))?;
                if !manual {
                    view.update(cx, |view, cx| view.submit(window, cx));
                }
                Ok(view.downgrade())
            })();
            if result.is_err() {
                window.remove_window();
            }
            result
        })??;
        self.translation
            .documents
            .push(OpenDocument { window, view });
        Ok(())
    }
}

fn doc(config: &Config, text: String, notice: Option<Notice>) -> Document {
    Document {
        text,
        source: config.source,
        target: config.target,
        provider: config.provider,
        notice,
    }
}

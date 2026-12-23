use super::*;
use lexift_platform::Speech;
use lexift_service_settings::TranslationServices;
use std::sync::Mutex;

#[cfg(feature = "native-tests")]
mod handoff;

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static COPYING: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Services {
    pub id: u64,
    pub store: Store,
    pub client: service::Result<Client>,
    pub voice: Entity<Voice>,
    pub dispatch: Dispatch,
    #[cfg(feature = "native-tests")]
    pub evidence: Option<std::path::PathBuf>,
}

struct Work {
    cancel: Cancel,
    _stream: Task<()>,
    _finish: Task<()>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub(super) struct Controller {
    services: Services,
    _events: Subscription,
    _settings: Subscription,
    close: Option<(DismissWatcher, Task<()>)>,
    work: Option<Work>,
    copying: Option<Task<()>>,
    voice: Option<Speech>,
    size: placement::Automatic,
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.invalidate();
    }
}

impl Controller {
    pub(super) fn attach(
        view: &Entity<Translator>,
        services: Services,
        window: &mut Window,
        cx: &mut App,
    ) {
        let controller = cx.new(|cx: &mut Context<Self>| {
            let events = cx.subscribe_in(view, window, |this, view, event: &Event, window, cx| {
                this.perform(view, *event, window, cx);
            });
            let translator = view.downgrade();
            let settings = cx.observe_global_in::<TranslationServices>(window, move |_, _, cx| {
                if let Some(current) = cx.global::<TranslationServices>().committed() {
                    let _ = translator.update(cx, |doc, cx| doc.set_service(current, cx));
                }
            });
            Self {
                services,
                _events: events,
                _settings: settings,
                close: None,
                work: None,
                copying: None,
                voice: None,
                size: Default::default(),
            }
        });
        view.update(cx, |view, _| view.attach(controller.into_any()));
    }

    pub(super) fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) -> io::Result<()> {
        let watcher = NativeWindow::from_window(window)?.watch_dismissal()?;
        let events = watcher.events();
        let job = cx.spawn_in(window, async move |owner, cx| {
            if events.recv().await.is_ok() {
                let _ = cx.update(|window, cx| {
                    let _ = owner.update(cx, |controller, _| {
                        if controller.close.is_some() {
                            window.remove_window();
                        }
                    });
                });
            }
        });
        self.close = Some((watcher, job));
        Ok(())
    }

    fn invalidate(&mut self) {
        self.work = None;
        self.copying = None;
        if let Some(engine) = self.voice.take() {
            engine.stop(self.services.id);
        }
    }

    fn pin(&mut self, value: bool, window: &mut Window, cx: &mut Context<Self>) -> io::Result<()> {
        if value {
            NativeWindow::from_window(window)?.set_topmost(true)?;
            self.close = None;
        } else {
            self.watch(window, cx)?;
            if let Err(err) = NativeWindow::from_window(window)?.set_topmost(false) {
                self.close = None;
                return Err(err);
            }
        }
        Ok(())
    }

    fn perform(
        &mut self,
        view: &Entity<Translator>,
        event: Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Close => {
                self.invalidate();
                window.remove_window();
            }
            Event::Invalidate => self.invalidate(),
            Event::Settings => {
                if self
                    .services
                    .dispatch
                    .try_send(ActionRequest::Translation(Input::Settings(
                        window.window_handle(),
                    )))
                    .is_err()
                {
                    queue_full(window, cx);
                }
            }
            Event::Pin(value) => {
                if self.pin(value, window, cx).is_ok() {
                    view.update(cx, |doc, cx| doc.set_pinned(value, cx));
                } else {
                    feedback::show(NotificationType::Error, Msg::ActionFailed, window, cx);
                }
            }
            Event::Drag => {
                let _ = NativeWindow::from_window(window).and_then(|n| n.start_drag());
            }
            Event::Resize(wanted) => {
                let _ = self.size.resize(wanted, window, cx);
            }
            Event::Speak(side) => {
                self.voice = self.services.voice.update(cx, |engine, cx| {
                    engine.speak(self.services.id, view, side, cx)
                });
            }
            Event::Copy(side) => self.copy(view, side, window, cx),
            Event::Start(ticket) => self.start(view, ticket, window, cx),
        }
    }

    fn start(
        &mut self,
        view: &Entity<Translator>,
        ticket: ui::Ticket,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = view.read(cx).request(ticket) else {
            return;
        };
        let Some(permit) = context::Permit::acquire(&ACTIVE, 8) else {
            view.update(cx, |view, cx| {
                view.complete(ticket, None, Err(service::Error::Busy), window, cx)
            });
            return;
        };
        let store = self.services.store.clone();
        let client = self.services.client.clone();
        let cancel = Cancel::new();
        let signal = cancel.clone();
        let dispatch = self.services.dispatch.clone();
        let weak = view.downgrade();
        let (wake, receiver) = async_channel::bounded(1);
        let pending = Arc::new(Mutex::new(String::new()));
        let data = pending.clone();
        let watch = weak.clone();
        // Keep only one unpublished snapshot. A slow renderer never feeds
        // back into the network deadline, and a long stream has a fixed queue.
        let stream = cx.spawn_in(window, async move |_, cx| {
            while receiver.recv().await.is_ok() {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                let _ = receiver.try_recv();
                let snapshot = data.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if cx
                    .update(|window, cx| {
                        watch
                            .update(cx, |doc, cx| doc.partial(ticket, snapshot, window, cx))
                            .is_ok()
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        });
        #[cfg(feature = "native-tests")]
        let mut receipt = handoff::Receipt::begin(&self.services, view.read(cx).revision(), cx);
        let finish = cx.spawn_in(window, async move |_, cx| {
            let (outcome, refreshed) = cx
                .background_spawn(async move {
                    let _permit = permit;
                    let answer = (|| {
                        if signal.is_cancelled() {
                            return Err(service::Error::Cancelled);
                        }
                        let prepared = ticket.service().prepare(&store)?;
                        if signal.is_cancelled() {
                            return Err(service::Error::Cancelled);
                        }
                        client?.translate(prepared, request, &signal, |delta| {
                            if !signal.is_cancelled() {
                                pending
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push_str(delta);
                                let _ = wake.try_send(());
                            }
                        })
                    })();
                    let refreshed = if matches!(answer, Err(service::Error::Conflict))
                        && !signal.is_cancelled()
                    {
                        store.load().ok().map(|current| current.binding())
                    } else {
                        None
                    };
                    (answer, refreshed)
                })
                .await;
            #[cfg(feature = "native-tests")]
            if let Some(receipt) = &mut receipt {
                receipt.resumed = true;
            }
            let _ = cx.update(|window, cx| {
                let _ = weak.update(cx, |view, cx| {
                    let accepted = view.complete(ticket, refreshed, outcome, window, cx);
                    #[cfg(feature = "native-tests")]
                    if let Some(receipt) = &mut receipt {
                        receipt.callback = Some(accepted);
                    }
                    if accepted
                        && dispatch
                            .try_send(ActionRequest::Translation(Input::Success(
                                window.window_handle(),
                            )))
                            .is_err()
                    {
                        view.report(Notice::History, cx);
                    }
                });
            });
        });
        self.work = Some(Work {
            cancel,
            _stream: stream,
            _finish: finish,
        });
    }

    fn copy(
        &mut self,
        view: &Entity<Translator>,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = view.read(cx).content(side, cx) else {
            return;
        };
        let Some(permit) = context::Permit::acquire(&COPYING, 1) else {
            queue_full(window, cx);
            return;
        };
        let Some(front) = Foreground::capture()
            .filter(|_| NativeWindow::from_window(window).is_ok_and(|w| w.is_foreground()))
        else {
            view.update(cx, |view, cx| view.report(Notice::FailedCopy, cx));
            return;
        };
        let destination = Destination::new(
            &self.services.store,
            front,
            #[cfg(feature = "native-tests")]
            self.services.evidence.clone(),
        );
        let revision = view.read(cx).revision();
        let weak = view.downgrade();
        self.copying = Some(cx.spawn_in(window, async move |_, cx| {
            let result = cx
                .background_spawn(async move {
                    let _permit = permit;
                    destination.write(&text)
                })
                .await;
            let _ = weak.update(cx, |doc, cx| {
                if doc.revision() == revision {
                    match result {
                        Ok(()) => doc.copied(side, cx),
                        Err(msg) => doc.report(msg, cx),
                    }
                }
            });
        }));
    }
}

fn queue_full(window: &mut Window, cx: &mut App) {
    feedback::show(NotificationType::Error, Msg::QueueFull, window, cx);
}

pub(super) struct Destination {
    front: Foreground,
    stamp: Option<u32>,
    #[cfg(feature = "native-tests")]
    fixture: Option<std::path::PathBuf>,
}

impl Destination {
    pub(super) fn new(
        store: &Store,
        front: Foreground,
        #[cfg(feature = "native-tests")] fixture: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            front,
            stamp: (!store.is_isolated()).then(clipboard::version).flatten(),
            #[cfg(feature = "native-tests")]
            fixture,
        }
    }
    pub(super) fn write(&self, text: &str) -> Result<(), Notice> {
        if Foreground::capture() != Some(self.front) {
            return Err(Notice::FailedCopy);
        }
        #[cfg(feature = "native-tests")]
        if let Some(dir) = &self.fixture {
            use sha2::{Digest, Sha256};
            let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
            return std::fs::write(dir.join("translation-copy.sha256"), digest)
                .map_err(|_| Notice::FailedCopy);
        }
        let stamp = self.stamp.ok_or(Notice::FailedCopy)?;
        clipboard::write_text_if_active(stamp, text, self.front)
            .map(|_| ())
            .map_err(|error| match error {
                clipboard::Error::Changed => Notice::ClipboardChanged,
                _ => Notice::FailedCopy,
            })
    }
}

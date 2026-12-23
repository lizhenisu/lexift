use super::*;
use lexift_picture::{MAX_TEXT_PINS, PinnedText};
use ui::{TextCommand, TextPin};

#[cfg(feature = "native-tests")]
mod fixture;

#[derive(Clone, Copy)]
pub(in crate::desktop) struct Request {
    command: TextCommand,
    copy: Option<Destination>,
}

/// Capture the destination on the input turn, before the desktop dispatcher
/// can wait behind another operation. Never queue the selection itself.
#[derive(Clone, Copy)]
struct Destination {
    owner: Foreground,
    #[cfg(not(feature = "native-tests"))]
    version: u32,
}

impl Destination {
    fn capture(window: &Window) -> Option<Self> {
        #[cfg(not(feature = "native-tests"))]
        let version = lexift_platform::clipboard::version()?;
        let owner = Foreground::capture()?;
        let native = NativeWindow::from_window(window).ok()?;
        (native.is_foreground() && Foreground::capture() == Some(owner)).then_some(Self {
            owner,
            #[cfg(not(feature = "native-tests"))]
            version,
        })
    }

    fn current(self, stop: &AtomicBool) -> bool {
        !stop.load(Ordering::Acquire) && Foreground::capture() == Some(self.owner)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub handle: Handle,
    pub hidden: bool,
    pub suspended: bool,
    pub topmost: bool,
}
impl Entry {
    pub(super) fn set_visibility(
        &mut self,
        hidden: bool,
        temporary: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let mut next = *self;
        if temporary {
            next.suspended = hidden;
        } else {
            next.hidden = hidden;
        }
        if (self.hidden || self.suspended) != (next.hidden || next.suspended) {
            self.handle.update(cx, |_, w, _| {
                let n = NativeWindow::from_window(w)?;
                // The text role is a resizable popup which reveals passively
                // and can be focused explicitly by clicking its text area.
                lexift_platform::pictures::apply(
                    &n,
                    n.bounds()?,
                    self.topmost,
                    false,
                    true,
                    !next.hidden && !next.suspended,
                    false,
                )
            })??;
        }
        *self = next;
        Ok(())
    }
}
impl Desktop {
    pub(in crate::desktop) async fn pin_text(
        &mut self,
        text: String,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if self.pictures.text.len() >= MAX_TEXT_PINS {
            return Err(Error::Limit.into());
        }
        let content = PinnedText::new(text)?;
        let id = self.pictures.next()?;
        let sender = self.dispatch.clone();
        let title = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 文字贴图", "Lexift Next · Text pin")
        });
        let monitor = Monitor::at_cursor()?;
        let lines = content
            .display()
            .lines()
            .map(|line| line.chars().count().max(1).div_ceil(37))
            .sum::<usize>();
        let height = 92 + i32::try_from(lines.clamp(3, 16))? * 22;
        let bounds = monitor.position(404, height, 0.4);
        let handle = surface::prepare(
            cx,
            WindowRole::TextPin,
            title,
            bounds,
            WindowOptions::default(),
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let pin = cx.new(|cx| TextPin::new(content, w, cx));
                pin.focus_handle(cx).focus(w, cx);
                w.subscribe(
                    &pin,
                    cx,
                    move |owner, event: &TextCommand, w, cx| match *event {
                        TextCommand::Drag => {
                            let _ = NativeWindow::from_window(w).and_then(|n| n.start_drag());
                        }
                        TextCommand::Close => w.remove_window(),
                        command => {
                            let message = Request {
                                command,
                                copy: match command {
                                    TextCommand::Copy(_) => Destination::capture(w),
                                    _ => None,
                                },
                            };
                            if sender
                                .try_send(ActionRequest::Pictures(Input::Text(id, message)))
                                .is_err()
                                && let TextCommand::Copy(request) = command
                            {
                                owner.update(cx, |view, cx| view.finish(request, false, cx));
                            }
                        }
                    },
                )
                .detach();
                pin
            },
        )
        .await?;
        let result = handle.update(cx, |_, w, _| {
            let native = NativeWindow::from_window(w)?;
            native.configure_translation(276, 140)?;
            native.show()
        })?;
        if let Err(error) = result {
            remove(handle, cx);
            return Err(error.into());
        }
        self.pictures.text.insert(
            id,
            Entry {
                handle,
                hidden: false,
                suspended: false,
                topmost: true,
            },
        );
        self.refresh_manager(cx);
        Ok(())
    }
    pub(super) fn text_visibility(
        &mut self,
        hidden: bool,
        temporary: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let mut failure = None;
        for entry in self.pictures.text.values_mut() {
            if let Err(e) = entry.set_visibility(hidden, temporary, cx) {
                failure = Some(e);
            }
        }
        failure.map_or(Ok(()), Err)
    }
    pub(super) async fn text_action(
        &mut self,
        id: u64,
        message: Request,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(entry) = self.pictures.text.get_mut(&id) else {
            return Ok(());
        };
        let handle = entry.handle;
        let Some(view) = handle.update(cx, |root, _, _| {
            root.view().clone().downcast::<TextPin>().ok()
        })?
        else {
            return Ok(());
        };
        if entry.suspended {
            if let TextCommand::Copy(request) = message.command {
                view.update(cx, |v, cx| v.finish(request, false, cx));
            }
            return Ok(());
        }
        match message.command {
            TextCommand::Top(value) => {
                handle.update(cx, |_, w, _| {
                    NativeWindow::from_window(w)?.set_topmost(value)
                })??;
                entry.topmost = value;
                view.update(cx, |v, cx| v.set_pinned(value, cx));
            }
            TextCommand::Copy(request) => {
                let Some(text) = cx.update(|cx| view.read(cx).pending(request)) else {
                    return Ok(());
                };
                let cancel = Arc::new(AtomicBool::new(false));
                let flag = cancel.clone();
                let _closed = view.update(cx, |_, cx| {
                    cx.on_release(move |_, _| flag.store(true, Ordering::Release))
                });
                let recipient = view.downgrade();
                drop(view);
                let success = match message.copy {
                    Some(destination) if destination.current(&cancel) => {
                        self.publish_text_pin(text, destination, cancel, cx).await
                    }
                    _ => false,
                };
                let _ = handle.update(cx, |_, _, cx| {
                    let _ = recipient.update(cx, |v, cx| v.finish(request, success, cx));
                });
            }
            TextCommand::Close | TextCommand::Drag => {}
        }
        Ok(())
    }
    async fn publish_text_pin(
        &self,
        text: Arc<str>,
        destination: Destination,
        stop: Arc<AtomicBool>,
        cx: &mut AsyncApp,
    ) -> bool {
        #[cfg(not(feature = "native-tests"))]
        {
            use lexift_platform::clipboard;
            let history = cx.update(|cx| history::temporary_provider(cx));
            cx.background_spawn(async move {
                let scope = history.upgrade().map(|service| service.begin_temporary());
                let sequence =
                    clipboard::write_private_text_if_checked(destination.version, &text, || {
                        destination.current(&stop)
                    });
                if let Some(scope) = scope {
                    scope.finish(sequence.as_ref().ok().copied(), None);
                }
                sequence.is_ok()
            })
            .await
        }
        #[cfg(feature = "native-tests")]
        {
            let scope = save::destination::Scope::new(&self.profile);
            cx.background_spawn(async move { fixture::copy(scope, &text, destination, &stop) })
                .await
        }
    }
}

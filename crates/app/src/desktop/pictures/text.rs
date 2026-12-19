use super::*;
use lexift_picture::{MAX_TEXT_PINS, PinnedText};
use ui::{TextCommand, TextPin};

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
                            if sender
                                .try_send(ActionRequest::Pictures(Input::Text(id, command)))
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
        command: TextCommand,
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
        match command {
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
                let focused = handle.update(cx, |_, w, _| {
                    NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
                })?;
                let success = focused && self.publish_text_pin(text, cx).await;
                view.update(cx, |v, cx| v.finish(request, success, cx));
            }
            TextCommand::Close | TextCommand::Drag => {}
        }
        Ok(())
    }
    async fn publish_text_pin(&self, text: Arc<str>, cx: &mut AsyncApp) -> bool {
        #[cfg(not(feature = "native-tests"))]
        {
            use lexift_platform::clipboard;
            let (Some(stamp), Some(front)) = (clipboard::version(), Foreground::capture()) else {
                return false;
            };
            let history = cx.update(|cx| history::temporary_provider(cx));
            cx.background_spawn(async move {
                let scope = history.upgrade().map(|service| service.begin_temporary());
                let sequence = clipboard::write_text_if_checked(stamp, &text, || {
                    Foreground::capture() == Some(front)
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
            use sha2::{Digest, Sha256};
            let Some(path) = self.profile.evidence.clone() else {
                return false;
            };
            cx.background_spawn(async move {
                let phase = match text.as_ref() {
                    "  Lexift\r\n中英 🚀\r\nLine 3  " => "text-full",
                    "Lexift" | "中英" | "Line" => "text-part",
                    // Match the independently computed hash of the fixed 2,048
                    // line UTF-8 fixture. No text or digest is written to disk.
                    s if s.len() == 65_536
                        && format!("{:X}", Sha256::digest(s.as_bytes()))
                            == "381B6AD16D314F60C5AD061C30F8EF6A7CC7AA23F66E49EEF76ABBBDA0D809FF" =>
                    {
                        "text-boundary"
                    }
                    _ => return false,
                };
                std::fs::File::create_new(path.join(phase)).is_ok()
            })
            .await
        }
    }
}

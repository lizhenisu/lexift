//! A quit request may overlap a settings write outside the desktop inbox.
//! Keep one waiter for the owning window and write, never the draft or key.
use super::*;
use lexift_service_settings::{SaveState, ServiceSettings};
use std::time::Instant;

const WAIT: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(in crate::desktop) struct ExitState {
    waiting: Option<Wait>,
    cancelled: Option<(AnyWindowHandle, u64)>,
}

struct Wait {
    owner: AnyWindowHandle,
    serial: u64,
    deadline: Instant,
    _receipt: Subscription,
    _timeout: Task<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Waiting,
    RetryQuit,
    Failed,
    Timeout,
    Superseded,
}

fn outcome(serial: u64, state: SaveState, expired: bool) -> Next {
    match state {
        SaveState::Failed(id, _) if id == serial => Next::Failed,
        SaveState::Writing(id) | SaveState::Committed(id) if id == serial && expired => {
            Next::Timeout
        }
        SaveState::Writing(id) if id == serial => Next::Waiting,
        SaveState::Committed(id) if id == serial => Next::RetryQuit,
        _ => Next::Superseded,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Admission {
    Hold,
    Watch(u64),
    Warn(u64),
    Confirm,
    Finish,
}

fn admission(
    state: SaveState,
    cancelled: Option<u64>,
    dirty: bool,
    locked: bool,
    approved: bool,
) -> Admission {
    if locked && !approved {
        // A second menu command cannot consume a queued confirmation.
        return Admission::Hold;
    }
    match state {
        SaveState::Writing(id) if cancelled == Some(id) => Admission::Hold,
        SaveState::Writing(id) => Admission::Watch(id),
        _ if locked => Admission::Finish,
        SaveState::Failed(id, _) if cancelled != Some(id) => Admission::Warn(id),
        SaveState::Committed(id) | SaveState::Failed(id, _) if cancelled == Some(id) => {
            Admission::Confirm
        }
        _ if dirty => Admission::Confirm,
        _ => Admission::Finish,
    }
}

// A relative timer can wake just before our monotonic deadline. Posting
// the only timeout then would leave a still-writing receipt with no wake.
async fn await_deadline<F: Future<Output = ()>>(
    deadline: Instant,
    now: impl Fn() -> Instant,
    mut timer: impl FnMut(Duration) -> F,
) {
    loop {
        let remaining = deadline.saturating_duration_since(now());
        if remaining.is_zero() {
            return;
        }
        timer(remaining.max(Duration::from_millis(1))).await;
    }
}

impl Wait {
    fn start(
        owner: AnyWindowHandle,
        service: &Entity<ServiceSettings>,
        serial: u64,
        dispatch: &Dispatch,
        cx: &mut AsyncApp,
    ) -> Self {
        let deadline = Instant::now() + WAIT;
        let wake = dispatch.clone();
        let receipt = cx.update(|cx| {
            cx.subscribe(service, move |_, _: &SaveState, _| {
                wake.post(Transition::SettingsExit, ActionRequest::CheckSettingsExit);
            })
        });
        // A wake is just a hint. Re-read the current owner and receipt when
        // dequeued, including after a saturated inbox or a cancelled timer.
        if cx.update(|cx| service.read(cx).save_state()) != SaveState::Writing(serial) {
            dispatch.post(Transition::SettingsExit, ActionRequest::CheckSettingsExit);
        }
        let wake = dispatch.clone();
        let timeout = cx.spawn(async move |cx| {
            await_deadline(deadline, Instant::now, |delay| {
                cx.background_executor().timer(delay)
            })
            .await;
            wake.post(Transition::SettingsExit, ActionRequest::CheckSettingsExit);
        });
        Self {
            owner,
            serial,
            deadline,
            _receipt: receipt,
            _timeout: timeout,
        }
    }
}

impl Desktop {
    pub(in crate::desktop) fn unlock_settings_exit(&self, cx: &mut AsyncApp) {
        if let Some(editor) = self.editor(cx) {
            cx.update(|cx| editor.update(cx, |view, cx| view.lock_exit(false, cx)));
        }
    }

    async fn abort_settings_exit(
        &mut self,
        owner: AnyWindowHandle,
        serial: u64,
        timeout: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.settings_exit.cancelled = Some((owner, serial));
        self.unlock_settings_exit(cx);
        // Leave the error on the original window even when Windows refuses
        // an automatic attempt to bring the window to the foreground.
        let _ = self.open_settings(None, cx).await;
        if self.settings.map(Into::into) == Some(owner) {
            owner.update(cx, |_, window, cx| {
                let message = if timeout {
                    Msg::TranslationExitTimedOut
                } else {
                    Msg::TranslationExitSaveFailed
                };
                feedback::show(NotificationType::Error, message, window, cx);
            })?;
        }
        Ok(())
    }

    pub(in crate::desktop) async fn resume_settings_exit(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        let Some(wait) = self.settings_exit.waiting.as_ref() else {
            return Ok(());
        };
        let owner = wait.owner;
        let serial = wait.serial;
        let status = if self.settings.map(Into::into) == Some(owner) {
            self.editor(cx).and_then(|editor| {
                cx.update(|cx| {
                    editor
                        .read(cx)
                        .translation_editor()
                        .map(|e| e.read(cx).save_state())
                })
            })
        } else {
            None
        };
        let next = outcome(
            serial,
            status.unwrap_or_default(),
            Instant::now() >= wait.deadline,
        );
        if next == Next::Waiting {
            return Ok(());
        }
        self.settings_exit.waiting = None;
        match next {
            // Recheck recording, the current drafts and every other exit
            // condition. A previous approval cannot cover newly edited text.
            Next::RetryQuit => self.command(None, QUIT, cx).await,
            Next::Failed | Next::Timeout => {
                self.abort_settings_exit(owner, serial, next == Next::Timeout, cx)
                    .await
            }
            Next::Superseded | Next::Waiting => Ok(()),
        }
    }

    pub(in crate::desktop) async fn confirm_quit(
        &mut self,
        approved: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<bool> {
        let (Some(editor), Some(handle)) = (self.editor(cx), self.settings) else {
            return Ok(approved);
        };
        let owner = AnyWindowHandle::from(handle);
        if let Some(wait) = &self.settings_exit.waiting {
            if wait.owner == owner {
                if approved {
                    self.unlock_settings_exit(cx);
                }
                self.open_settings(None, cx).await?;
                return Ok(true);
            }
            self.settings_exit.waiting = None;
        }
        let (locked, dirty, service, state) = cx.update(|cx| {
            let settings = editor.read(cx);
            let service = settings.translation_editor();
            let state = service
                .as_ref()
                .map(|e| e.read(cx).save_state())
                .unwrap_or_default();
            (settings.exiting(), settings.has_draft(cx), service, state)
        });
        let cancelled = self
            .settings_exit
            .cancelled
            .filter(|(window, _)| *window == owner)
            .map(|(_, serial)| serial);
        match admission(state, cancelled, dirty, locked, approved) {
            Admission::Hold => return Ok(true),
            Admission::Watch(serial) => {
                let Some(service) = service else {
                    return Ok(true);
                };
                self.settings_exit.waiting =
                    Some(Wait::start(owner, &service, serial, &self.dispatch, cx));
                self.open_settings(None, cx).await?;
                #[cfg(feature = "native-tests")]
                self.profile.mark("exit-waiting-for-settings", cx).await;
                return Ok(true);
            }
            Admission::Warn(serial) => {
                self.abort_settings_exit(owner, serial, false, cx).await?;
                return Ok(true);
            }
            Admission::Confirm => {
                self.open_settings(None, cx).await?;
                // The dialog itself needs Kit's Root, so do not hold a typed
                // mutable Root lease while asking about pre-existing edits.
                owner.update(cx, |_, window, cx| {
                    editor.update(cx, |view, cx| view.request_quit(window, cx))
                })?;
                return Ok(true);
            }
            Admission::Finish => {}
        }
        if !cx.update(|cx| editor.update(cx, |view, cx| view.lock_exit(true, cx))) {
            return Ok(true);
        }
        if locked && approved {
            self.reset_editors(cx);
        }
        self.settings_exit.cancelled = None;
        Ok(false)
    }
}

#[cfg(feature = "native-tests")]
pub(in crate::desktop) fn install_save_gate(
    services: lexift_service_settings::TranslationServices,
    profile: &Profile,
) -> lexift_service_settings::TranslationServices {
    use lexift_translation::Error;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let Some(root) = profile.evidence.clone().filter(|path| {
        path.file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|name| {
                name.strip_prefix("exitwrite-")
                    .is_some_and(|id| id.len() == 32 && id.bytes().all(|v| v.is_ascii_hexdigit()))
            })
    }) else {
        return services;
    };
    let attempts = AtomicUsize::new(0);
    services.with_isolated_save_gate(move || {
        let serial = attempts.fetch_add(1, Ordering::Relaxed) + 1;
        std::fs::write(root.join(format!("save-attempt-{serial}")), b"started")
            .map_err(|_| Error::Storage)?;
        let hold = root.join("hold-save");
        let release = root.join("release-save");
        let end = Instant::now() + Duration::from_secs(24);
        while hold.is_file() && !release.is_file() {
            if Instant::now() >= end {
                return Err(Error::Timeout);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests;

//! Explicit compatibility action. An unavailable or partial backup is a
//! hard stop. Once the source has copied, finish restoration even if the
//! panel closes. A later writer always wins.
use super::*;
use lexift_platform::{
    clipboard,
    selection::{self, CopyTarget},
};

pub(super) struct Action {
    target: CopyTarget,
    version: u32,
    pid: u32,
    history: std::sync::Weak<lexift_history_native::Service>,
}

impl Action {
    pub(super) fn return_guard(&self) -> selection::CopyReturn {
        self.target.return_guard()
    }

    pub(super) fn prepare(backend: &Backend, window: &Window, cx: &App) -> Result<Self, Msg> {
        let Backend::Native {
            target: Some(source),
            version: Some(version),
        } = backend
        else {
            return Err(Msg::CopyManually);
        };
        let native = NativeWindow::from_window(window).map_err(|_| Msg::SelectAgain)?;
        let target = source.prepare_copy(&native).map_err(|_| Msg::SelectAgain)?;
        Ok(Self {
            target,
            version: *version,
            pid: source.process_id(),
            history: history::temporary_provider(cx),
        })
    }

    pub(super) fn run(self, revision: u64) -> Result<Item, Msg> {
        let backup = clipboard::backup(self.version).map_err(|e| match e {
            clipboard::Error::Changed => Msg::SourceChanged,
            _ => Msg::CopyManually,
        })?;
        // Failed backup or a cancelled dispatcher permit never starts a copy.
        let history = self
            .history
            .upgrade()
            .map(|service| service.begin_selection(self.version, self.pid))
            .transpose()
            .map_err(|_| Msg::CopyManually)?;
        let confirmed = match self.target.request(&backup, self.version) {
            Ok(()) => true,
            Err(selection::Error::CopyUnconfirmed) => false,
            // request() reports CopyUnconfirmed as soon as it has attempted
            // WM_COPY. Every other refusal is before dispatch.
            Err(e) => {
                if let Some(scope) = history {
                    scope.finish(None, None);
                }
                return Err(match e {
                    selection::Error::Protected => Msg::SelectionProtected,
                    selection::Error::Stale => Msg::SelectAgain,
                    _ => Msg::CopyManually,
                });
            }
        };
        let version = match wait_for_copy(self.version, self.pid) {
            Ok(version) => version,
            Err(error) => {
                if let Some(scope) = history {
                    scope.finish_unattributed();
                }
                return Err(error);
            }
        };
        if let Some(scope) = &history {
            scope.exclude(version);
        }
        let captured = if confirmed {
            clipboard::copied_text(version, self.pid)
        } else {
            Ok(None)
        };
        // Do not early-return after reading the copy: even unsupported or
        // empty text must give the original formats back to their owner.
        let restored = backup.restore_if_current(version, self.pid);
        if let Some(scope) = history {
            if let Ok(sequence) = &restored {
                scope.finish(Some(version), Some(*sequence));
            } else {
                // The temporary sequence was already excluded. Preserve
                // proven external changes while fencing a partial restore.
                scope.finish_unattributed();
            }
        }
        restored.map_err(|e| match e {
            clipboard::Error::Changed => Msg::SourceChanged,
            _ => Msg::ClipboardRestoreFailed,
        })?;
        match captured {
            Ok(Some(text)) if !text.trim().is_empty() => Ok(Item::selection(text, revision)),
            _ => Err(Msg::CopyManually),
        }
    }
}

fn wait_for_copy(expected: u32, pid: u32) -> Result<u32, Msg> {
    let started = std::time::Instant::now();
    loop {
        match clipboard::copied_version(expected, pid) {
            Ok(Some(version)) => return Ok(version),
            Ok(None) | Err(clipboard::Error::Busy)
                if started.elapsed() < Duration::from_millis(450) =>
            {
                std::thread::sleep(Duration::from_millis(15))
            }
            Err(clipboard::Error::Changed) => return Err(Msg::SourceChanged),
            _ => return Err(Msg::CopyManually),
        }
    }
}

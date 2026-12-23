//! A terminal receipt belongs to the actual finish future. Dropping it before
//! the transport resumes is distinct from rejecting an obsolete UI callback.
//! No request or response content, credentials or window handles are retained.
use super::Services;
use gpui_kit::{App, AppContext};
use std::sync::atomic::{AtomicUsize, Ordering};

static SEQUENCE: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Receipt {
    terminal: async_channel::Sender<(bool, Option<bool>)>,
    pub(super) resumed: bool,
    pub(super) callback: Option<bool>,
}

fn is_fixture(label: &str) -> bool {
    label.strip_prefix("compoundhandoff-").is_some_and(|id| {
        id.len() == 32
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

impl Receipt {
    pub(super) fn begin(services: &Services, revision: u64, cx: &App) -> Option<Self> {
        let directory = services.evidence.as_deref()?;
        if !services.store.is_isolated() || !is_fixture(directory.file_name()?.to_str()?) {
            return None;
        }
        // The case issues exactly four requests. One extra receipt is enough
        // to expose a duplicate, without an unbounded set of writers.
        let index = SEQUENCE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 5).then_some(n + 1)
            })
            .ok()?
            + 1;
        let destination = directory.join(format!("ime-handoff-{index}.json"));
        let session = services.id;
        let (terminal, report) = async_channel::bounded::<(bool, Option<bool>)>(1);
        cx.background_spawn(async move {
            if let Ok((resumed, callback)) = report.recv().await
                && let Ok(file) = std::fs::File::create_new(destination)
            {
                let _ = serde_json::to_writer(
                    file,
                    &serde_json::json!({
                        "index": index, "session": session, "revision": revision,
                        "resumed": u8::from(resumed),
                        "callbacks": u8::from(callback.is_some()),
                        "accepted": u8::from(callback == Some(true)),
                    }),
                );
            }
        })
        .detach();
        Some(Self {
            terminal,
            resumed: false,
            callback: None,
        })
    }
}

impl Drop for Receipt {
    fn drop(&mut self) {
        let _ = self.terminal.try_send((self.resumed, self.callback));
    }
}

#[cfg(test)]
#[test]
fn receipt_is_scoped_to_the_dedicated_anonymous_fixture() {
    assert!(is_fixture(
        "compoundhandoff-0123456789abcdef0123456789abcdef"
    ));
    for invalid in [
        "compoundime-0123456789abcdef0123456789abcdef",
        "compoundhandoff-",
        "compoundhandoff-0123456789abcdef0123456789abcdeg",
        "compoundhandoff-0123456789abcdef0123456789abcdef-copy",
    ] {
        assert!(!is_fixture(invalid));
    }
}

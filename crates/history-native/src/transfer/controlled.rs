//! Native-test editor metadata with a strictly in-memory destination. No
//! clipboard, character input or injected keyboard chords are available here.
use super::*;
use focus::Focus;
use lexift_platform::selection::EditableIdentity;
use std::cell::Cell;

/// Snapshot on the row activation turn. The launcher restricts the platform
/// to the single live fixture process before opening the history window.
pub struct EditorProbe(Result<Focus>);

pub struct ProbeResult {
    pub attempts: u8,
    pub approved: u8,
    pub writes: u8,
    pub pastes: u8,
    pub result: Result<[u8; 32]>,
}

struct Probe<F> {
    focus: Focus,
    first: Cell<Option<F>>,
    attempts: Cell<u8>,
    approved: Cell<u8>,
    memory: simulated::Target,
}

impl EditorProbe {
    pub fn capture() -> Self {
        Self(Focus::capture(Action::Paste))
    }

    /// The optional pause after the first proof lets the fixture exercise
    /// changes to the focused child or the lifetime of the passive window.
    pub fn perform(
        self,
        item: &Entry,
        cancel: &AtomicBool,
        first: impl FnOnce() -> Result<()>,
    ) -> ProbeResult {
        let Ok(focus) = self.0 else {
            return ProbeResult {
                attempts: 0,
                approved: 0,
                writes: 0,
                pastes: 0,
                result: Err(Error::UnsupportedTarget),
            };
        };
        let probe = Probe {
            focus,
            first: Cell::new(Some(first)),
            attempts: Cell::new(0),
            approved: Cell::new(0),
            memory: simulated::Target::new(true),
        };
        let result = perform(&probe, Action::Paste, item.text(), cancel)
            .and_then(|_| probe.memory.digest(Action::Paste));
        let (writes, pastes) = probe.memory.side_effects();
        ProbeResult {
            attempts: probe.attempts.get(),
            approved: probe.approved.get(),
            writes,
            pastes,
            result,
        }
    }
}

impl<F: FnOnce() -> Result<()>> Endpoint for Probe<F> {
    type Identity = EditableIdentity;

    fn active(&self) -> bool {
        self.focus.active()
    }
    fn current(&self) -> Option<u32> {
        self.memory.current()
    }
    fn captured(&self) -> u32 {
        self.memory.captured()
    }
    fn identity(&self) -> Result<EditableIdentity> {
        self.attempts.set(self.attempts.get() + 1);
        let id = self.focus.identity()?;
        self.approved.set(self.approved.get() + 1);
        if let Some(first) = self.first.take() {
            first()?;
        }
        Ok(id)
    }
    fn publish(&self, text: &str, check: impl Fn() -> bool) -> Result<u32> {
        self.memory.publish(text, check)
    }
    fn paste(&self, check: impl FnOnce() -> Result<()>) -> Result<()> {
        if !self.focus.can_paste() {
            return Err(Error::UnsupportedTarget);
        }
        self.memory.paste(check)
    }
}

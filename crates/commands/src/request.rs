//! One in-flight action per owning window session.
use crate::{CommandId, Source, Target};
use std::sync::atomic::{AtomicU64, Ordering};

/// Opaque completion token, never reused even if a panel closes and reopens.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Request {
    target: Target,
    serial: u64,
}

impl Request {
    pub const fn id(self) -> CommandId {
        self.target.id
    }

    pub const fn source(self) -> Source {
        self.target.source
    }

    pub const fn target(self) -> Target {
        self.target
    }
}

/// Owned by one invocation surface. Dropping it invalidates all its requests.
/// Keep the actual task with the window so cancellation also stops the work.
#[derive(Debug, Default)]
pub struct InFlight {
    pending: Option<Request>,
}

impl InFlight {
    /// Call after looking up the command and checking its current availability.
    /// A second action cannot replace the target of a pending action.
    pub fn begin(&mut self, id: CommandId, source: Source) -> Option<Request> {
        self.begin_target(Target::new(id, source))
    }

    /// Preserve the exact command and source that the user confirmed.
    pub fn begin_target(&mut self, target: Target) -> Option<Request> {
        if self.pending.is_some() {
            return None;
        }
        // A counter local to the window would restart at zero when reopened.
        // Ordering is immaterial here: the token only establishes identity.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let serial = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?;
        let request = Request { target, serial };
        self.pending = Some(request);
        Some(request)
    }

    pub const fn pending(&self) -> Option<Request> {
        self.pending
    }

    /// Only the current request can release this slot and apply its outcome.
    pub fn finish(&mut self, request: Request) -> bool {
        if self.pending != Some(request) {
            return false;
        }
        self.pending = None;
        true
    }

    pub fn cancel(&mut self) -> Option<Request> {
        self.pending.take()
    }
}

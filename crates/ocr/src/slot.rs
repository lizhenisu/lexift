//! Exactly one operation can borrow the model state. Never hold this mutex
//! across file I/O, network waits, inference or a caller's progress callback.
use super::{Error, Pack, Result, State};
use std::{
    ops::{Deref, DerefMut},
    sync::{Mutex, TryLockError},
};

struct Inner {
    idle: Option<State>,
    release: Option<Pack>,
}
pub(super) struct Slot(Mutex<Inner>);
impl Default for Slot {
    fn default() -> Self {
        Self(Mutex::new(Inner {
            idle: Some(State::default()),
            release: None,
        }))
    }
}

fn clear(state: &mut State, which: Pack) {
    match which {
        Pack::Base => state.clear(),
        Pack::Korean =>
        {
            #[cfg(all(windows, target_arch = "x86_64"))]
            if let Some(engine) = state.engine.as_mut() {
                engine.release_korean()
            }
        }
    }
}

impl Slot {
    pub fn borrow(&self) -> Result<Lease<'_>> {
        let mut inner = self.0.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => Error::Busy,
            TryLockError::Poisoned(_) => Error::Runtime,
        })?;
        Ok(Lease {
            slot: self,
            state: inner.idle.take().ok_or(Error::Busy)?,
        })
    }
    pub fn retire(&self, which: Pack) {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = inner.idle.as_mut() {
            clear(state, which);
        } else if inner.release != Some(Pack::Base) {
            inner.release = Some(which);
        }
    }
}

pub(super) struct Lease<'a> {
    slot: &'a Slot,
    state: State,
}
impl Deref for Lease<'_> {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}
impl DerefMut for Lease<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        let mut inner = self.slot.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(kind) = inner.release.take() {
            clear(&mut self.state, kind);
        }
        if std::thread::panicking() {
            self.state.clear();
        }
        inner.idle = Some(std::mem::take(&mut self.state));
    }
}

#[cfg(test)]
mod tests {
    use crate::{Error, LocalOcr};
    #[test]
    fn deferred_release_does_not_deadlock_or_let_a_later_partial_request_win() {
        let tmp = tempfile::tempdir().unwrap();
        let engine = LocalOcr::new(tmp.path().join("ocr"));
        engine.resources().unwrap();
        let state = engine.lock().unwrap();
        engine.release_korean();
        engine.release();
        engine.release_korean();
        assert!(state.cache.is_some());
        assert_eq!(engine.resources(), Err(Error::Busy));
        drop(state);
        assert!(engine.lock().unwrap().cache.is_none());
    }
}

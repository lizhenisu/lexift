//! Compiled exclusively in tests. No USER32, real clipboard or UIA handle.
use super::*;
use std::cell::{Cell, RefCell};
use zeroize::Zeroizing;

pub(super) struct Target {
    version: Cell<u32>,
    active: Cell<bool>,
    identities: Cell<u8>,
    fail_at: u8,
    change_at: u8,
    steal_at: u8,
    lose_before_write: bool,
    copied: RefCell<Zeroizing<String>>,
    pastes: Cell<u8>,
}

impl Target {
    #[cfg(all(windows, feature = "native-tests"))]
    pub(super) fn side_effects(&self) -> (u8, u8) {
        (
            u8::from(!self.copied.borrow().is_empty()),
            self.pastes.get(),
        )
    }
    pub(super) fn digest(&self, action: Action) -> Result<[u8; 32]> {
        use sha2::{Digest, Sha256};
        if self.copied.borrow().is_empty() || self.pastes.get() != u8::from(action == Action::Paste)
        {
            return Err(Error::Paste);
        }
        Ok(Sha256::digest(self.copied.borrow().as_bytes()).into())
    }
    pub(super) fn new(writable: bool) -> Self {
        Self {
            version: Cell::new(10),
            active: Cell::new(true),
            identities: Cell::new(0),
            fail_at: if writable { 0 } else { 1 },
            change_at: 0,
            steal_at: 0,
            lose_before_write: false,
            copied: RefCell::new(Zeroizing::new(String::new())),
            pastes: Cell::new(0),
        }
    }
}
impl Endpoint for Target {
    type Identity = u32;
    fn active(&self) -> bool {
        self.active.get()
    }
    fn current(&self) -> Option<u32> {
        Some(self.version.get())
    }
    fn captured(&self) -> u32 {
        10
    }
    fn identity(&self) -> Result<u32> {
        let n = self.identities.get() + 1;
        self.identities.set(n);
        if n == self.fail_at {
            return Err(Error::UnsupportedTarget);
        }
        if n == self.steal_at {
            self.version.set(100);
        }
        Ok(if n == self.change_at { 8 } else { 7 })
    }
    fn publish(&self, text: &str, check: impl Fn() -> bool) -> Result<u32> {
        if self.lose_before_write {
            self.active.set(false);
        }
        if !check() || self.current() != Some(10) {
            return Err(Error::Changed);
        }
        *self.copied.borrow_mut() = Zeroizing::new(text.to_owned());
        self.version.set(11);
        Ok(11)
    }
    fn paste(&self) -> Result<()> {
        self.pastes.set(self.pastes.get() + 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "  早上好🙂\r\nsecond line  ";
    #[test]
    fn aperture_remains_closed_until_both_identity_checks_and_final_commit_guard_pass() {
        for index in 0..7 {
            let mut test = Target::new(true);
            let cancel = AtomicBool::new(false);
            match index {
                0 => test.fail_at = 1,
                1 => test.fail_at = 2,
                2 => test.change_at = 2,
                3 => test.steal_at = 2,
                4 => test.lose_before_write = true,
                5 => test.active.set(false),
                _ => cancel.store(true, Ordering::Release),
            }
            assert!(perform(&test, Action::Paste, SAMPLE, &cancel).is_err());
            assert!(test.copied.borrow().is_empty());
            assert_eq!(test.pastes.get(), 0);
        }
    }
    #[test]
    fn late_focus_or_clipboard_change_does_not_inject_or_retry() {
        for i in 0..3 {
            let mut test = Target::new(true);
            match i {
                0 => test.steal_at = 3,
                1 => test.change_at = 3,
                _ => test.fail_at = 3,
            }
            assert!(perform(&test, Action::Paste, SAMPLE, &AtomicBool::new(false)).is_err());
            assert_eq!(test.pastes.get(), 0);
        }
    }
    #[test]
    fn copy_and_paste_have_distinct_single_use_side_effects() {
        for action in [Action::Copy, Action::Paste] {
            assert!(matches!(Transfer::capture(action), Err(Error::Unavailable)));
            let test = Target::new(action == Action::Paste);
            perform(&test, action, SAMPLE, &AtomicBool::new(false)).unwrap();
            assert_eq!(test.version.get(), 11);
            assert_eq!(test.pastes.get(), u8::from(action == Action::Paste));
            assert!(test.copied.borrow().as_str() == SAMPLE);
            assert!(perform(&test, action, SAMPLE, &AtomicBool::new(false)).is_err());
        }
    }
}

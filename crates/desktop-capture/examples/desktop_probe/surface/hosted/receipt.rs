//! One source-owned, tagged L pair. No text, key history or candidate data.
use windows_sys::Win32::UI::{
    Input::{
        Ime::*,
        KeyboardAndMouse::{VK_L, VK_PROCESSKEY},
    },
    WindowsAndMessaging::*,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Receipt {
    pub pointer: bool,
    pub context: bool,
    pub sent: bool,
    pub down: bool,
    pub up: bool,
    pub processed: bool,
    pub started: bool,
    pub updated: bool,
    pub painted: bool,
    pub cancel: bool,
    pub ended: bool,
    pub cleared: bool,
    pub fault: &'static str,
}

impl Receipt {
    pub fn reject(&mut self, reason: &'static str) {
        if self.fault.is_empty() {
            self.fault = reason;
        }
    }

    pub fn clean(self) -> bool {
        self.fault.is_empty()
    }

    pub fn armed(self) -> bool {
        self.clean() && self.pointer && self.context && !self.sent && !self.started
    }

    pub fn key(&mut self, down: bool, original: u32, processed: bool, tagged: bool, lp: isize) {
        let bits = lp as u32;
        if !self.sent || self.cancel || !tagged {
            self.reject("unmarked");
        } else if bits & 0xffff != 1
            || !(original == u32::from(VK_L)
                || (!down && self.processed && processed && original == u32::from(VK_PROCESSKEY)))
        {
            self.reject("unexpected-key");
        } else if down && !self.down && bits >> 30 == 0 {
            self.down = true;
            self.processed = processed;
        } else if !down && self.down && !self.up && bits >> 30 == 3 {
            self.up = true;
        } else {
            self.reject("key-order");
        }
    }

    pub fn event(&mut self, msg: u32, flags: u32) {
        if !self.sent || self.ended {
            self.reject("unexpected-composition");
            return;
        }
        match msg {
            WM_IME_STARTCOMPOSITION if !self.started && !self.cancel => self.started = true,
            WM_IME_COMPOSITION if self.started => {
                if flags & GCS_RESULTSTR != 0 {
                    self.reject("committed");
                } else if flags & GCS_COMPSTR != 0 && !self.cancel {
                    self.updated = true;
                }
            }
            WM_IME_ENDCOMPOSITION if self.cancel => self.ended = true,
            _ => self.reject("composition-order"),
        }
    }

    pub fn active(self) -> bool {
        self.clean()
            && self.pointer
            && self.context
            && self.sent
            && self.down
            && self.up
            && self.started
            && self.updated
            && !self.cancel
            && !self.ended
    }

    pub fn done(self) -> bool {
        self.clean()
            && self.pointer
            && self.context
            && self.sent
            && self.down
            && self.up
            && self.started
            && self.updated
            && self.painted
            && self.cancel
            && self.ended
            && self.cleared
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: isize = 0xc0000001_u32 as isize;

    fn marked() -> Receipt {
        let mut state = Receipt {
            context: true,
            pointer: true,
            ..Default::default()
        };
        assert!(state.armed());
        state.sent = true;
        state.key(true, 76, true, true, 1);
        state.event(WM_IME_STARTCOMPOSITION, 0);
        state.event(WM_IME_COMPOSITION, GCS_COMPSTR);
        state.key(false, 76, false, true, UP);
        state
    }

    #[test]
    fn requires_real_composition_round_trip_and_visible_cancellation() {
        let mut state = marked();
        assert!(state.active() && state.processed);
        state.painted = true;
        state.cancel = true;
        assert!(!state.active() && !state.done());
        state.event(WM_IME_ENDCOMPOSITION, 0);
        assert!(!state.done());
        state.cleared = true;
        assert!(state.done());
        let checks: [fn(&mut Receipt); 10] = [
            |s: &mut Receipt| s.context = false,
            |s: &mut Receipt| s.pointer = false,
            |s: &mut Receipt| s.sent = false,
            |s: &mut Receipt| s.down = false,
            |s: &mut Receipt| s.up = false,
            |s: &mut Receipt| s.started = false,
            |s: &mut Receipt| s.updated = false,
            |s: &mut Receipt| s.painted = false,
            |s: &mut Receipt| s.cancel = false,
            |s: &mut Receipt| s.ended = false,
        ];
        for clear in checks {
            let mut broken = state;
            clear(&mut broken);
            assert!(!broken.done());
        }
    }

    #[test]
    fn untagged_repeated_foreign_or_committed_input_is_never_confirmation() {
        for (down, code, tagged, bits) in [
            (true, 76, false, 1),
            (true, 76, true, 1 << 30 | 1),
            (true, 76, true, 2),
            (true, 0xe5, true, 1),
            (false, 76, true, UP),
        ] {
            let mut s = Receipt {
                sent: true,
                ..Default::default()
            };
            s.key(down, code, false, tagged, bits);
            assert!(!s.clean());
        }
        for (message, flags) in [
            (WM_IME_COMPOSITION, GCS_RESULTSTR),
            (WM_IME_STARTCOMPOSITION, 0),
            (WM_IME_ENDCOMPOSITION, 0),
        ] {
            let mut s = marked();
            s.event(message, flags);
            assert!(!s.active());
        }
        let mut s = marked();
        s.key(true, 76, true, true, 1);
        assert!(!s.active());
    }

    #[test]
    fn processed_release_requires_the_same_tag_and_a_resolved_l_down() {
        for tagged in [false, true] {
            let mut r = Receipt {
                sent: true,
                ..Default::default()
            };
            r.key(true, 76, true, true, 1);
            r.key(false, u32::from(VK_PROCESSKEY), true, tagged, UP);
            assert_eq!((r.clean(), r.up), (tagged, tagged));
        }
    }
}

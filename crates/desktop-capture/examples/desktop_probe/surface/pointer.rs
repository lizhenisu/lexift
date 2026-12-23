//! Receipts for the single scripted click, drag and wheel on our own card.
//! Keep only counters and progress. Never store cursor positions or install hooks.
use super::{Check, HWND, LPARAM, WPARAM, answer, require};
use std::cell::Cell;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) const BEGIN: isize = -4;
pub(super) const FINISH: isize = -5;
const LEFT: usize = 1;

#[derive(Clone, Copy, Default)]
struct Receipt {
    downs: u32,
    ups: u32,
    moves: u32,
    wheels: u32,
    vertical: i32,
    horizontal: i32,
    invalid: bool,
}

impl Receipt {
    fn observe(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) {
        let x = lp as i16;
        let y = (lp >> 16) as i16;
        let held = wp & LEFT != 0;
        let near = |a: i16, b: i16| x.abs_diff(a) <= 2 && y.abs_diff(b) <= 2;
        match msg {
            WM_LBUTTONDOWN => {
                self.invalid |= !held
                    || !match (self.downs, self.ups) {
                        (0, 0) => near(808, 527),
                        (1, 1) => near(820, 503),
                        _ => false,
                    };
                self.downs = self.downs.saturating_add(1);
            }
            WM_LBUTTONUP => {
                self.invalid |= held
                    || !match (self.downs, self.ups) {
                        (1, 0) => near(808, 527),
                        (2, 1) => near(856, 537) && self.moves > 0,
                        _ => false,
                    };
                self.ups = self.ups.saturating_add(1);
            }
            WM_LBUTTONDBLCLK => self.invalid = true,
            WM_MOUSEMOVE if held => match (self.downs, self.ups) {
                (1, 0) if near(808, 527) => {}
                (2, 1) if (818..=858).contains(&x) && (501..=539).contains(&y) => {
                    // Mouse moves may coalesce. Require actual travel while held.
                    if x >= 840 && y >= 523 {
                        self.moves = self.moves.saturating_add(1);
                    }
                }
                _ => self.invalid = true,
            },
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                self.invalid |= held || self.ups != 2 || self.wheels != 0;
                self.wheels = self.wheels.saturating_add(1);
                let delta = (wp >> 16) as i16 as i32;
                if msg == WM_MOUSEWHEEL {
                    self.vertical = self.vertical.saturating_add(delta);
                } else {
                    self.horizontal = self.horizontal.saturating_add(delta);
                }
            }
            _ => {}
        }
    }

    fn complete(self) -> bool {
        !self.invalid
            && self.downs == 2
            && self.ups == 2
            && self.moves > 0
            && self.wheels == 1
            && matches!((self.vertical, self.horizontal), (-40, 0) | (0, 40))
    }
}

thread_local! {
    static ACTIVE: Cell<Option<(HWND, Receipt)>> = const { Cell::new(None) };
}

pub(super) fn observe(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
    if let Some((target, mut receipt)) = ACTIVE.get().filter(|(target, _)| *target == hwnd) {
        receipt.observe(msg, wp, lp);
        ACTIVE.set(Some((target, receipt)));
    }
}

pub(super) fn retire(hwnd: HWND) {
    if ACTIVE.get().is_some_and(|(target, _)| target == hwnd) {
        ACTIVE.set(None);
    }
}

pub(super) fn command(target: HWND, code: isize) -> Check<()> {
    if code == BEGIN {
        require(ACTIVE.get().is_none(), "pointer probe active")?;
        ACTIVE.set(Some((target, Receipt::default())));
        return answer(r#"{"Ok":true}"#);
    }
    require(code == FINISH, "pointer probe action")?;
    let (owner, r) = ACTIVE.take().ok_or("no pointer probe")?;
    require(owner == target, "pointer probe target")?;
    super::hosted::pointer(target, r.complete());
    answer(&format!(
        concat!(
            r#"{{"Ok":true,"Sequence":{},"Downs":{},"Ups":{},"DragMoves":{},"#,
            r#""Wheels":{},"Vertical":{},"Horizontal":{}}}"#
        ),
        r.complete(),
        r.downs,
        r.ups,
        r.moves,
        r.wheels,
        r.vertical,
        r.horizontal
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(x: i16, y: i16) -> LPARAM {
        ((y as u16 as isize) << 16) | x as u16 as isize
    }

    fn events() -> [(u32, WPARAM, LPARAM); 6] {
        [
            (WM_LBUTTONDOWN, LEFT, position(808, 527)),
            (WM_LBUTTONUP, 0, position(808, 527)),
            (WM_LBUTTONDOWN, LEFT, position(820, 503)),
            (WM_MOUSEMOVE, LEFT, position(846, 527)),
            (WM_LBUTTONUP, 0, position(856, 537)),
            (WM_MOUSEWHEEL, (-40i16 as u16 as usize) << 16, 0),
        ]
    }

    #[test]
    fn receipt_requires_every_action_in_order_and_signed_axis_delta() {
        let valid = |input: &[(u32, WPARAM, LPARAM)]| {
            let mut r = Receipt::default();
            for &(msg, wp, lp) in input {
                r.observe(msg, wp, lp);
            }
            r.complete()
        };
        let mut stream = events();
        assert!(valid(&stream));
        for idx in 0..stream.len() {
            let mut partial = stream.to_vec();
            partial.remove(idx);
            assert!(!valid(&partial));
        }
        stream[5] = (WM_MOUSEHWHEEL, 40 << 16, 0);
        assert!(valid(&stream));
        stream[5] = (WM_MOUSEWHEEL, 40 << 16, 0);
        assert!(!valid(&stream));
        for (idx, event) in [
            (0, (WM_LBUTTONDBLCLK, LEFT, position(808, 527))),
            (1, (WM_LBUTTONUP, 0, position(-1, 527))),
            (3, (WM_MOUSEMOVE, 0, position(856, 537))),
            (3, (WM_MOUSEMOVE, LEFT, position(820, 503))),
            (4, (WM_LBUTTONUP, 0, position(820, 503))),
        ] {
            let mut changed = events();
            changed[idx] = event;
            assert!(!valid(&changed));
        }
        let mut duplicate = events().to_vec();
        duplicate.push(events()[5]);
        assert!(!valid(&duplicate));
    }

    #[test]
    fn another_card_cannot_complete_or_retire_a_receipt() {
        // Opaque identities for pure routing only. No Win32 calls are made.
        let mut cards = [0u8; 2];
        let card = cards.as_mut_ptr().cast();
        let other = cards[1..].as_mut_ptr().cast();
        ACTIVE.set(Some((card, Receipt::default())));
        for (msg, wp, lp) in events() {
            observe(other, msg, wp, lp);
        }
        retire(other);
        assert_eq!(ACTIVE.get().unwrap().1.downs, 0);
        for (msg, wp, lp) in events() {
            observe(card, msg, wp, lp);
        }
        assert!(ACTIVE.get().unwrap().1.complete());
        retire(card);
        assert!(ACTIVE.get().is_none());
    }
}

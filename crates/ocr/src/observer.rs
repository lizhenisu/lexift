//! Observe the detector input on this synchronous worker only. A digest
//! covers every strip in order, including overlapping rows. Never retain RGB.
use sha2::{Digest, Sha256};
use std::cell::RefCell;

#[derive(Default)]
struct Active {
    strips: Vec<(u32, u32)>,
    hash: Sha256,
}

thread_local! {
    static OBSERVER: RefCell<Option<Active>> = const { RefCell::new(None) };
}

pub struct Detection {
    pub strips: Vec<(u32, u32)>,
    pub sha256: String,
}

struct Scope;
impl Drop for Scope {
    fn drop(&mut self) {
        OBSERVER.set(None);
    }
}

/// An already-active observation on this worker may not be replaced.
pub fn measure<T>(run: impl FnOnce() -> T) -> Option<(T, Detection)> {
    if OBSERVER.with_borrow(Option::is_some) {
        return None;
    }
    let _scope = Scope;
    OBSERVER.set(Some(Active::default()));
    let value = run();
    let active = OBSERVER.take()?;
    Some((
        value,
        Detection {
            strips: active.strips,
            sha256: format!("{:x}", active.hash.finalize()),
        },
    ))
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub(crate) fn record(top: u32, bottom: u32, rgb: &[u8]) {
    OBSERVER.with_borrow_mut(|slot| {
        if let Some(active) = slot {
            if active.strips.len() == 16 {
                *slot = None;
                return;
            }
            active.strips.push((top, bottom));
            active.hash.update(rgb);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detector_digest_tracks_raw_strips_and_keeps_the_real_outcome() {
        record(4, 6, &[99]);
        let (result, seen) = measure(|| {
            record(0, 2, &[1, 2, 3, 4, 5, 6]);
            assert!(measure(|| panic!("nested call")).is_none());
            record(1, 3, &[4, 5, 6, 7, 8, 9]);
            17
        })
        .unwrap();
        assert_eq!(result, 17);
        assert_eq!(seen.strips, [(0, 2), (1, 3)]);
        assert_eq!(
            seen.sha256,
            format!("{:x}", Sha256::digest([1, 2, 3, 4, 5, 6, 4, 5, 6, 7, 8, 9]))
        );
    }

    #[test]
    fn overflow_and_unwinding_cannot_contaminate_the_next_request() {
        assert!(
            measure(|| {
                for _ in 0..17 {
                    record(0, 1, &[0; 3]);
                }
            })
            .is_none()
        );
        assert!(std::panic::catch_unwind(|| measure(|| panic!("controlled failure"))).is_err());
        assert!(measure(|| ()).unwrap().1.strips.is_empty());
    }
}

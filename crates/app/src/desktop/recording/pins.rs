//! Borrow only currently suspended, user-visible pin HWNDs. Their model
//! remains hidden so no pin command, edit, or live frame can mutate the scene.
use super::*;
use lexift_platform::pictures::RecordingPin;

const LIMIT: usize = lexift_picture::MAX_IMAGE_PINS + lexift_picture::MAX_TEXT_PINS;

#[derive(Default)]
pub(super) struct Group {
    owners: Vec<(Handle, RecordingPin)>,
}

#[derive(Clone, Copy)]
enum Change {
    Reveal,
    Retire,
    Verify,
}

fn apply(
    (owner, pin): &(Handle, RecordingPin),
    change: Change,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    owner.update(cx, |_, window, _| {
        let native = NativeWindow::from_window(window)?;
        match change {
            Change::Reveal => pin.reveal(&native),
            Change::Retire => pin.retire(&native),
            Change::Verify => pin.verify(&native),
        }
    })??;
    Ok(())
}

// Retain a failed owner for a bounded retry during teardown. Never restore
// interaction while visible or stop retiring other members after one error.
fn retire<T>(owners: &mut Vec<T>, mut update: impl FnMut(&T, Change) -> anyhow::Result<()>) {
    owners.retain(|owner| update(owner, Change::Retire).is_err());
}

fn reveal<T>(
    owners: &mut Vec<T>,
    mut update: impl FnMut(&T, Change) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    anyhow::ensure!(owners.len() <= LIMIT, "too many suspended pins");
    for index in 0..owners.len() {
        if let Err(error) = update(&owners[index], Change::Reveal) {
            // Include the failing member. Its style may have already changed.
            owners.truncate(index + 1);
            retire(owners, update);
            return Err(error);
        }
    }
    Ok(())
}

impl Group {
    pub(super) fn open(
        &mut self,
        targets: Vec<(Handle, bool)>,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.owners.is_empty() && targets.len() <= LIMIT,
            "invalid pin group"
        );
        self.owners = targets
            .into_iter()
            .map(|(owner, through)| {
                let pin = owner.update(cx, |_, window, _| {
                    RecordingPin::inspect(&NativeWindow::from_window(window)?, through)
                })??;
                Ok::<_, anyhow::Error>((owner, pin))
            })
            .collect::<anyhow::Result<_>>()?;
        reveal(&mut self.owners, |pin, change| apply(pin, change, cx))
    }
    pub(super) fn present(&self, cx: &mut AsyncApp) -> bool {
        self.owners
            .iter()
            .all(|pin| apply(pin, Change::Verify, cx).is_ok())
    }
    pub(super) fn retire(&mut self, cx: &mut AsyncApp) {
        retire(&mut self.owners, |pin, change| apply(pin, change, cx));
    }
    pub(super) fn retired(&self) -> bool {
        self.owners.is_empty()
    }
}

impl Desktop {
    pub(in crate::desktop) fn borrowed_pin(&self, owner: Handle) -> bool {
        self.recording.current.as_ref().is_some_and(|session| {
            session
                .pins
                .owners
                .iter()
                .any(|(h, _)| h.window_id() == owner.window_id())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, LIMIT, retire, reveal};
    #[test]
    fn recording_pins_partial_reveal_retires_even_the_failing_window() {
        let mut owners = vec![1, 2, 3, 4];
        let mut calls = Vec::new();
        let error = reveal(&mut owners, |&id, change| {
            let opening = matches!(change, Change::Reveal);
            calls.push((id, opening));
            anyhow::ensure!(!opening || id != 3, "controlled partial failure");
            Ok(())
        });
        assert!(error.is_err());
        assert_eq!(
            calls,
            [
                (1, true),
                (2, true),
                (3, true),
                (1, false),
                (2, false),
                (3, false)
            ]
        );
        assert!(owners.is_empty());
        retire(&mut owners, |_, _| panic!("double cleanup"));
    }
    #[test]
    fn recording_pins_retry_only_failed_retirements_and_bound_the_group() {
        let mut owners: Vec<_> = (0..=LIMIT).collect();
        assert!(reveal(&mut owners, |_, _| panic!("must not touch oversized group")).is_err());
        owners.pop();
        reveal(&mut owners, |_, _| Ok(())).unwrap();
        let mut tried = 0;
        retire(&mut owners, |&id, _| {
            tried += 1;
            anyhow::ensure!(id != 1, "controlled hide failure");
            Ok(())
        });
        assert_eq!(tried, LIMIT);
        assert_eq!(owners, [1]);
        retire(&mut owners, |_, _| Ok(()));
        assert!(owners.is_empty());
    }
}

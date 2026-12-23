//! Capture may be invoked in a window that has to disappear before freezing.
//! Resolve its original source while every HWND is still available. Never
//! adopt the unrelated window that Windows happens to activate on destruction.
use super::{AsyncApp, Desktop, Foreground, Handle, NativeWindow};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Interrupted;

#[derive(Clone, Copy)]
struct Link<W, T> {
    window: W,
    owner: T,
    previous: Option<T>,
}

// A menu, manager or image browser may be on top of an annotation toolbar
// or input plane. Skip intermediates without raising them and abort if the
// recorded chain loops or was lost. The live ink session caps its displays.
fn route<W: Copy, T: Copy + Eq>(
    invoked: Option<T>,
    now: Option<T>,
    links: &[Option<Link<W, T>>],
) -> Result<Option<(W, T)>, Interrupted> {
    if invoked != now {
        return Err(Interrupted);
    }
    let Some(mut target) = invoked else {
        return Ok(None);
    };
    let mut first = None;
    for _ in 0..=links.len() {
        let Some(link) = links.iter().flatten().find(|link| link.owner == target) else {
            return Ok(first.map(|window| (window, target)));
        };
        first.get_or_insert(link.window);
        target = link.previous.ok_or(Interrupted)?;
    }
    Err(Interrupted)
}

// Resolve before revealing an auxiliary. Reopening it from itself, directly
// or through a peer, must not create cycles. Never retain an earlier caller
// if the new invocation has no trustworthy source.
fn return_target<W: Copy, T: Copy + Eq>(
    invoked: Option<T>,
    now: Option<T>,
    links: &[Option<Link<W, T>>],
) -> Option<T> {
    match route(invoked, now, links).ok()? {
        Some((_, target)) => Some(target),
        None => invoked,
    }
}

impl Desktop {
    fn capture_links(&self, cx: &mut AsyncApp) -> Vec<Option<Link<Handle, Foreground>>> {
        let [menu, manager] = self.pictures.capture_windows();
        let images = self.history.capture_window();
        [menu, manager, images]
            .into_iter()
            .flatten()
            .chain(self.ink_capture_windows())
            .map(|(window, previous)| {
                let owner = window
                    .update(cx, |_, window, _| {
                        Foreground::of_window(&NativeWindow::from_window(window).ok()?)
                    })
                    .ok()??;
                Some(Link {
                    window,
                    owner,
                    previous,
                })
            })
            .collect()
    }

    pub(in crate::desktop) fn auxiliary_source(&self, cx: &mut AsyncApp) -> Option<Foreground> {
        let invoked = Foreground::capture();
        let links = self.capture_links(cx);
        return_target(invoked, Foreground::capture(), &links)
    }

    pub(super) fn capture_source(
        &self,
        invoked: Option<Foreground>,
        cx: &mut AsyncApp,
    ) -> Result<Option<Foreground>, Interrupted> {
        let links = self.capture_links(cx);
        let Some((window, target)) = route(invoked, Foreground::capture(), &links)? else {
            return Ok(invoked);
        };
        let restored = window
            .update(cx, |_, window, _| {
                Foreground::capture() == invoked
                    && NativeWindow::from_window(window)
                        .is_ok_and(|w| target.restore_if_owned(&w).unwrap_or(false))
            })
            .unwrap_or(false);
        if !restored || Foreground::capture() != Some(target) {
            return Err(Interrupted);
        }
        Ok(Some(target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn link(window: u8, owner: u8, previous: Option<u8>) -> Option<Link<u8, u8>> {
        Some(Link {
            window,
            owner,
            previous,
        })
    }
    #[test]
    fn shortcuts_outside_auxiliaries_never_redirect() {
        let links = [link(1, 7, Some(8)), None, link(3, 3, Some(9))];
        assert_eq!(route(None, None, &links), Ok(None));
        assert_eq!(route(Some(8), Some(8), &links), Ok(None));
        assert_eq!(route(Some(7), Some(7), &links), Ok(Some((1, 8))));
        assert_eq!(route(Some(3), Some(3), &links), Ok(Some((3, 9))));
    }

    #[test]
    fn capture_hands_control_back_before_hiding_the_focused_ink_window() {
        let links = [
            link(1, 8, Some(9)),
            link(2, 9, Some(10)),
            link(3, 7, Some(10)),
        ];
        assert_eq!(route(Some(9), Some(9), &links), Ok(Some((2, 10))));
        assert_eq!(route(Some(8), Some(8), &links), Ok(Some((1, 10))));
        assert_eq!(route(Some(7), Some(7), &links), Ok(Some((3, 10))));
        assert_eq!(route(Some(7), Some(11), &links), Err(Interrupted));
    }

    #[test]
    fn renewed_history_and_manager_follow_the_latest_distinct_owner() {
        for index in [1, 2] {
            let mut links = [None; 3];
            links[index] = link(7, 11, Some(21));
            let latest = return_target(Some(22), Some(22), &links);
            assert_eq!(latest, Some(22));
            links[index] = link(7, 11, latest);
            assert_eq!(route(Some(11), Some(11), &links), Ok(Some((7, 22))));
            assert_eq!(return_target(Some(11), Some(11), &links), Some(22));
        }
    }

    #[test]
    fn reopening_from_either_peer_or_an_existing_menu_cannot_create_a_loop() {
        let mut links = [
            link(1, 6, Some(7)),
            link(2, 7, Some(8)),
            link(3, 8, Some(9)),
        ];
        for (source, renewed) in [(6, 2), (8, 1), (7, 2), (6, 1)] {
            let owner = links[renewed].unwrap().owner;
            let target = return_target(Some(source), Some(source), &links);
            assert_eq!(target, Some(9));
            links[renewed].as_mut().unwrap().previous = target;
            assert_eq!(
                route(Some(owner), Some(owner), &links),
                Ok(Some((links[renewed].unwrap().window, 9)))
            );
        }
    }

    #[test]
    fn unavailable_reactivation_never_keeps_an_older_capture_target() {
        let mut links = [None, link(2, 7, Some(9)), link(3, 8, None)];
        for (invoked, now) in [
            (None, None),
            (Some(8), Some(8)),
            (Some(10), Some(11)),
            (Some(10), None),
        ] {
            let replacement = return_target(invoked, now, &links);
            assert_eq!(replacement, None);
            links[1] = link(2, 7, replacement);
            assert_eq!(route(Some(7), Some(7), &links), Err(Interrupted));
        }
        links = [None, link(2, 7, Some(8)), link(3, 8, Some(7))];
        assert_eq!(return_target(Some(8), Some(8), &links), None);
    }

    #[test]
    fn nested_pin_menu_returns_only_to_the_original_source() {
        let links = [
            link(1, 6, Some(7)),
            link(2, 7, Some(8)),
            link(3, 8, Some(9)),
        ];
        assert_eq!(route(Some(6), Some(6), &links), Ok(Some((1, 9))));
        assert_eq!(route(Some(8), Some(8), &links), Ok(Some((3, 9))));
        for later in [None, Some(9), Some(10)] {
            assert_eq!(route(Some(6), later, &links), Err(Interrupted));
        }
    }

    #[test]
    fn missing_owner_or_loop_cannot_authorize_a_new_capture() {
        for links in [
            [link(1, 6, None), None],
            [link(1, 6, Some(7)), link(2, 7, None)],
            [link(1, 6, Some(6)), None],
            [link(1, 6, Some(7)), link(2, 7, Some(6))],
        ] {
            assert_eq!(route(Some(6), Some(6), &links), Err(Interrupted));
        }
    }
}

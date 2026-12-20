//! Capture may be invoked in a window that has to disappear before freezing.
//! Resolve its original source while every HWND is still available. Never
//! adopt the unrelated window that Windows happens to activate on destruction.
use super::{AsyncApp, Desktop, Foreground, NativeWindow};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Interrupted;

#[derive(Clone, Copy)]
struct Link<W, T> {
    window: W,
    owner: T,
    previous: Option<T>,
}

// At most one menu, a manager and the image browser. A menu may have been
// opened while another one of these windows was active. Skip intermediates
// without raising them and abort if the recorded chain loops or was lost.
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

impl Desktop {
    pub(super) fn capture_source(
        &self,
        invoked: Option<Foreground>,
        cx: &mut AsyncApp,
    ) -> Result<Option<Foreground>, Interrupted> {
        let [menu, manager] = self.pictures.capture_windows();
        let images = self.history.capture_window();
        let links = [menu, manager, images].map(|item| {
            let (window, previous) = item?;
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
        });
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

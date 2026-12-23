//! An image editor borrows the screen, not the desktop drawing. A clipboard
//! pin needs mouse input only when its first frame can really be shown.
use super::*;

pub(super) enum Pause {
    Capture(Marks),
    Picture,
}

impl Pause {
    pub(super) fn marks(&self) -> Option<Marks> {
        match self {
            Self::Capture(marks) => Some(Arc::clone(marks)),
            Self::Picture => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::desktop) struct ImportOwner {
    focus: Option<Foreground>,
    drawing: Option<(u64, u64, Tool)>,
}

impl Desktop {
    pub(in crate::desktop) fn import_owner(&self, cx: &AsyncApp) -> ImportOwner {
        ImportOwner {
            focus: Foreground::capture(),
            drawing: self
                .annotation
                .session
                .as_ref()
                .filter(|s| s.paused.is_none())
                .map(|s| {
                    cx.update(|cx| {
                        let canvas = s.canvas.read(cx);
                        (s.id, canvas.revision(), canvas.tool())
                    })
                }),
        }
    }

    pub(in crate::desktop) fn pause_for_picture(
        &mut self,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<Option<Foreground>> {
        let mut previous = Foreground::capture();
        if let Some(s) = &mut self.annotation.session {
            // The input plane can own focus just after a stroke. It will be
            // hidden, so return to the source that the plane was borrowing.
            if s.handles().any(|h| {
                h.update(cx, |_, w, _| {
                    NativeWindow::from_window(w).is_ok_and(|n| n.is_foreground())
                })
                .unwrap_or(false)
            }) {
                previous = s.previous;
            }
            s.pause(cx, |_| Pause::Picture)?;
        }
        Ok(previous)
    }

    pub(in crate::desktop) fn reveal_clipboard_pin(
        &self,
        cx: &mut AsyncApp,
        reveal: impl FnOnce(&mut AsyncApp) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let Some(s) = self
            .annotation
            .session
            .as_ref()
            .filter(|s| s.paused.is_none())
        else {
            return reveal(cx);
        };
        if !s.valid(cx) || !s.settle(cx) {
            return Err(lexift_picture::Error::Busy.into());
        }
        if cx.update(|cx| s.canvas.read(cx).tool() == Tool::Select) {
            return reveal(cx);
        }

        // Leave keyboard ownership and the document untouched until the pin
        // can actually be displayed. A failed reveal only rolls back hit tests.
        let result = s.plane_input(false, cx).and_then(|_| reveal(cx));
        if result.is_ok() {
            s.canvas.update(cx, |canvas, cx| {
                canvas.set_tool(Tool::Select, cx);
            });
            s.restore_owned(cx);
            if s.restack(cx).is_err() {
                send(&self.dispatch, s.id, Signal::Lost);
            }
        } else if s.input(true, cx).is_err() {
            send(&self.dispatch, s.id, Signal::Lost);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, ImportOwner, Pause, Tool};

    #[test]
    fn a_hidden_picture_does_not_contribute_old_desktop_strokes_to_a_new_capture() {
        let ink = Arc::new(lexift_annotation::Session::default());
        let frozen = Pause::Capture(ink.clone());
        assert!(Arc::ptr_eq(&frozen.marks().unwrap(), &ink));
        assert!(Pause::Picture.marks().is_none());
    }

    #[test]
    fn a_new_tool_or_reopened_desktop_invalidates_the_pending_import() {
        let owner = |drawing| ImportOwner {
            focus: None,
            drawing,
        };
        let requested = owner(Some((11, 4, Tool::Rectangle)));
        assert!(requested == owner(Some((11, 4, Tool::Rectangle))));
        assert!(requested != owner(Some((11, 4, Tool::Select))));
        assert!(requested != owner(Some((12, 4, Tool::Rectangle))));
        assert!(requested != owner(Some((11, 6, Tool::Rectangle))));
        assert!(requested != owner(None));
    }
}

//! A save preview owns its modal prompt. Direct outputs receive an independent
//! short-lived prompt after a successful publish and after all capture windows
//! have retired. Replies contain the originating request, never image data.
use super::*;
use lexift_studio_ui::offer::{Answer, Proposal, Question};

#[derive(Clone, Copy)]
pub(in crate::desktop) enum Owner {
    Preview(u64, u64),
    Direct(u64),
}

pub(super) struct Prompt {
    serial: u64,
    proposal: Proposal,
    window: Handle,
    previous: Option<Foreground>,
}
fn make(
    owner: Owner,
    proposal: Proposal,
    dispatch: Dispatch,
    w: &mut Window,
    cx: &mut App,
) -> Entity<Question> {
    let view = cx.new(|cx| Question::new(proposal, matches!(owner, Owner::Preview(..)), w, cx));
    w.subscribe(&view, cx, move |_, answer: &Answer, _, cx| {
        super::custom::enqueue(&dispatch, Input::Offer(owner, proposal, *answer), cx)
    })
    .detach();
    view
}

pub(super) fn preview(
    id: u64,
    request: u64,
    proposal: Proposal,
    dispatch: Dispatch,
    w: &mut Window,
    cx: &mut App,
) {
    // The typed window update still holds the root. Opening a Kit dialog
    // must wait until that borrow ends and the same window can be acquired.
    w.defer(cx, move |w, cx| {
        if !w.has_active_dialog(cx) {
            let view = make(Owner::Preview(id, request), proposal, dispatch, w, cx);
            Question::show(view, w, cx);
        }
    });
}

impl Desktop {
    pub(super) fn close_offer(&mut self, cx: &mut AsyncApp) -> bool {
        if let Some(p) = self.studio.offer.take() {
            super::custom::retire(p.window, p.previous, cx);
            return true;
        }
        false
    }
    pub(super) fn retire_offer(&mut self, cx: &mut AsyncApp) {
        if self
            .studio
            .offer
            .as_ref()
            .is_some_and(|p| cx.update(|cx| p.window.read(cx).is_err()))
        {
            self.studio.offer = None;
        }
    }
    pub(super) async fn offer_mode(
        &mut self,
        proposal: Proposal,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        self.close_offer(cx);
        let serial = self.studio.next();
        let previous = Foreground::capture();
        let tx = self.dispatch.clone();
        let area = Monitor::at_cursor()?.position(388, 164, 0.4);
        let name = cx.update(|cx| {
            cx.global::<Appearance>()
                .language()
                .text("Lexift Next · 截图模式", "Lexift Next · Screenshot mode")
        });
        let window = surface::prepare(
            cx,
            WindowRole::PinMenu,
            name,
            area,
            WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            },
            move |w, cx| {
                windows::sync_appearance(w, cx);
                let owner = Owner::Direct(serial);
                let focus = tx.clone();
                let view = make(owner, proposal, tx, w, cx);
                view.update(cx, |_, cx| {
                    cx.observe_window_activation(w, move |_, w, cx| {
                        if !w.is_window_active() {
                            super::custom::enqueue(
                                &focus,
                                Input::Offer(owner, proposal, Answer::Dismiss),
                                cx,
                            )
                        }
                    })
                    .detach()
                });
                view
            },
        )
        .await?;
        if previous != Foreground::capture()
            || !matches!(
                window.update(cx, |_, w, _| NativeWindow::from_window(w)?.show()),
                Ok(Ok(()))
            )
        {
            super::custom::retire(window, None, cx);
            return Ok(());
        }
        self.studio.offer = Some(Prompt {
            serial,
            proposal,
            window,
            previous,
        });
        Ok(())
    }

    pub(super) async fn save_offer(
        &mut self,
        owner: Owner,
        proposal: Proposal,
        answer: Answer,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        match owner {
            Owner::Preview(id, request) => {
                if self.studio.live.as_ref().is_none_or(|g| g.id != id)
                    || self
                        .studio
                        .dialog
                        .as_ref()
                        .is_none_or(|d| d.request != request)
                {
                    return Ok(());
                }
            }
            Owner::Direct(serial) => {
                if self
                    .studio
                    .offer
                    .as_ref()
                    .is_none_or(|p| p.serial != serial || p.proposal != proposal)
                {
                    return Ok(());
                }
                self.close_offer(cx);
            }
        }
        let Some(next) = proposal.resolve(answer, &self.profile.capture) else {
            return Ok(());
        };
        let saved = self.profile.save_capture(next, cx).await.is_ok();
        self.capture_saved(None, cx);
        if !saved {
            self.receipt(Msg::SettingsSaveFailed, cx).await?
        }
        Ok(())
    }
}

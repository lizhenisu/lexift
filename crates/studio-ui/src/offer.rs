//! The choice affects only future captures. The saved image is immutable.
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex, v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use lexift_capture::{Mode, preferences::Preferences};
use lexift_ui::{Appearance, Language};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Proposal {
    previous: Mode,
    mode: Mode,
}
impl Proposal {
    pub fn new(mode: Mode, prefs: &Preferences) -> Option<Self> {
        (prefs.ask_mode && mode != Mode::Rectangle && prefs.mode != mode).then_some(Self {
            previous: prefs.mode,
            mode,
        })
    }
    pub fn resolve(self, answer: Answer, prefs: &Preferences) -> Option<Preferences> {
        if !prefs.ask_mode || prefs.mode != self.previous {
            return None;
        }
        let Answer::Apply { same, silent } = answer else {
            return None;
        };
        let mut next = prefs.clone();
        next.mode = if same { self.mode } else { Mode::Rectangle };
        next.ask_mode = !silent;
        Some(next)
    }
    fn title(self, lang: Language) -> &'static str {
        match self.mode {
            Mode::Freehand => lang.text("下次继续使用自由手绘？", "Use freehand next time?"),
            Mode::Polygon => lang.text("下次继续使用多边形？", "Use polygon next time?"),
            Mode::Windows => lang.text("下次继续使用多窗口？", "Use multiple windows next time?"),
            Mode::Rectangle => lang.text("下次使用矩形？", "Use a rectangle next time?"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Dismiss,
    Apply { same: bool, silent: bool },
}

pub struct Question {
    proposal: Proposal,
    modal: bool,
    silent: bool,
    focus: FocusHandle,
    done: bool,
}
impl EventEmitter<Answer> for Question {}
impl Question {
    pub fn new(proposal: Proposal, modal: bool, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        if !modal {
            focus.focus(w, cx);
        }
        Self {
            proposal,
            modal,
            silent: false,
            focus,
            done: false,
        }
    }
    pub fn show(view: Entity<Self>, w: &mut Window, cx: &mut App) {
        let proposal = view.read(cx).proposal;
        w.open_dialog(cx, move |dialog, _, cx| {
            let lang = cx.global::<Appearance>().language();
            dialog
                .centered()
                .width(px(408.))
                .title(proposal.title(lang))
                .child(view.clone())
        });
    }
    fn finish(&mut self, choice: Option<bool>, w: &mut Window, cx: &mut Context<Self>) {
        if self.done {
            return;
        }
        self.done = true;
        let answer = choice.map_or(Answer::Dismiss, |same| Answer::Apply {
            same,
            silent: self.silent,
        });
        cx.emit(answer);
        if self.modal {
            w.close_dialog(cx)
        }
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let ask = lang.text("不再询问", "Don't ask again");
        let close = lang.text("关闭", "Close");
        let reset = lang.text("使用矩形", "Use rectangle");
        let keep = lang.text("继续使用", "Keep mode");
        v_flex()
            .w_full()
            .gap_4()
            .track_focus(&self.focus)
            .when(!self.modal, |card| {
                card.h_full()
                    .justify_between()
                    .p_4()
                    .rounded_lg()
                    .bg(cx.theme().popover)
                    .border_1()
                    .border_color(cx.theme().border)
                    .text_color(cx.theme().popover_foreground)
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.proposal.title(lang)),
                            )
                            .child(
                                Button::new("capture-offer-close")
                                    .accessibility_id("capture-offer-close")
                                    .accessibility_label(close)
                                    .ghost()
                                    .small()
                                    .icon(Icon::default().path(IconName::X.path()).size_4())
                                    .on_click(cx.listener(|q, _, w, cx| q.finish(None, w, cx))),
                            ),
                    )
            })
            .child(
                Checkbox::new("capture-offer-silent")
                    .label(ask)
                    .checked(self.silent)
                    .on_click(cx.listener(|q, checked, _, cx| {
                        q.silent = *checked;
                        cx.notify()
                    })),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("capture-offer-reset")
                            .accessibility_id("capture-offer-reset")
                            .label(reset)
                            .outline()
                            .on_click(cx.listener(|q, _, w, cx| q.finish(Some(false), w, cx))),
                    )
                    .child(
                        Button::new("capture-offer-keep")
                            .accessibility_id("capture-offer-keep")
                            .label(keep)
                            .primary()
                            .on_click(cx.listener(|q, _, w, cx| q.finish(Some(true), w, cx))),
                    ),
            )
            .on_key_down(cx.listener(|q, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && !e.is_held {
                    q.finish(None, w, cx);
                    cx.stop_propagation()
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, Mode, Preferences, Proposal};
    #[test]
    fn prompt_is_one_way_and_never_resets_other_preferences_or_consumes_escape() {
        let mut prefs = Preferences::default();
        assert!(Proposal::new(Mode::Rectangle, &prefs).is_none());
        for mode in [Mode::Freehand, Mode::Polygon, Mode::Windows] {
            let proposal = Proposal::new(mode, &prefs).unwrap();
            assert!(proposal.resolve(Answer::Dismiss, &prefs).is_none());
            prefs.pin_copy = true;
            let next = proposal
                .resolve(
                    Answer::Apply {
                        same: true,
                        silent: false,
                    },
                    &prefs,
                )
                .unwrap();
            assert!(next.pin_copy && next.ask_mode && next.mode == mode);
            assert!(Proposal::new(mode, &next).is_none());
            assert!(
                proposal
                    .resolve(
                        Answer::Apply {
                            same: false,
                            silent: true
                        },
                        &next
                    )
                    .is_none()
            );
            let reset = proposal
                .resolve(
                    Answer::Apply {
                        same: false,
                        silent: true,
                    },
                    &prefs,
                )
                .unwrap();
            assert!(reset.pin_copy && !reset.ask_mode && reset.mode == Mode::Rectangle);
            assert!(Proposal::new(mode, &reset).is_none());
        }
    }
}

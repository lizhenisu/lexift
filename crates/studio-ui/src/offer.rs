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
#[cfg(test)]
mod language_tests;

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
    dialog: Option<gpui_kit::component::dialog::DialogId>,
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
            dialog: None,
            silent: false,
            focus,
            done: false,
        }
    }
    pub fn show(view: Entity<Self>, w: &mut Window, cx: &mut App) {
        let proposal = view.read(cx).proposal;
        let owner = view.clone();
        let dialog = w.open_dialog(cx, move |dialog, _, cx| {
            let lang = cx.global::<Appearance>().language();
            dialog
                .centered()
                .width(px(408.))
                .close_button(false)
                .title(proposal.title(lang))
                // DialogContent is a clipped scroller. These three actions
                // belong together in the fixed footer, outside that clip.
                .footer(view.clone())
        });
        owner.update(cx, |q, _| q.dialog = Some(dialog));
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
        if let Some(dialog) = self.dialog.take() {
            // The event subscription is weak. Keep its emitter alive until
            // the queued reply runs, then retire only this particular dialog.
            let owner = cx.entity();
            w.defer(cx, move |window, cx| {
                window.close_dialog_by_id(dialog, cx);
                drop(owner);
            });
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
            .relative()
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
            .when(self.modal, |card| {
                // The Kit dialog's built-in trigger hard-codes its accessible
                // name. Keep the dialog's plain-text title and its own Cancel
                // action, including keyboard dispatch and focus restoration.
                // Place the dismiss target beside the title, above the
                // footer's 16 px gap and centered on the title line.
                card.child(
                    gpui_kit::base::DialogClose::new()
                        .absolute()
                        .right_0()
                        .top(-px(38.))
                        .trigger(|button| {
                            button
                                .accessibility_id("capture-offer-close")
                                .accessibility_label(close)
                                .size_6()
                                .rounded(cx.theme().radius)
                                .hover(|s| s.bg(cx.theme().accent))
                                .active(|s| s.bg(cx.theme().muted))
                                .focus_visible(|s| s.border_1().border_color(cx.theme().ring))
                                .child(Icon::default().path(IconName::X.path()).size_4())
                        }),
                )
            })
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
    #[gpui_kit::test]
    fn saving_a_choice_delivers_one_answer_before_the_modal_owner_is_released(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::{
            AppContext, Empty, base::Root, component::WindowExt, px, size, test::TestWindowExt,
        };
        use std::{cell::RefCell, rc::Rc};
        cx.update(|cx| {
            gpui_kit::init(cx);
            lexift_ui::Appearance::default().install(cx);
            cx.set_reduce_motion(true);
        });
        let window = cx.open_window(size(px(760.), px(500.)), |w, cx| {
            let host = cx.new(|_| Empty);
            w.activate_window();
            Root::new(host, w, cx)
        });
        let replies = Rc::new(RefCell::new(Vec::new()));
        let sink = replies.clone();
        cx.update_window(window.into(), |_, w, cx| {
            let proposal = Proposal::new(Mode::Freehand, &Preferences::default()).unwrap();
            let view = cx.new(|cx| super::Question::new(proposal, true, w, cx));
            w.subscribe(&view, cx, move |_, answer: &Answer, _, _| {
                sink.borrow_mut().push(*answer);
            })
            .detach();
            super::Question::show(view, w, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("capture-offer-keep", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(matches!(
            replies.borrow().as_slice(),
            [Answer::Apply {
                same: true,
                silent: false
            }]
        ));
        cx.update_window(window.into(), |_, w, cx| {
            assert!(!w.has_active_dialog(cx));
            w.remove_window();
        })
        .unwrap();
    }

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

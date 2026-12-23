use super::{Answer, Appearance, Language, Mode, Preferences, Proposal, Question};
use gpui_kit::{
    AnyWindowHandle, AppContext, Context, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, Render, Role, Styled, TestAppContext, Window,
    base::Root,
    component::WindowExt,
    div, px, size,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use std::{cell::Cell, rc::Rc};

struct Host(FocusHandle);
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.0)
    }
}

#[gpui_kit::test]
fn language_switch_keeps_dialog_title_focus_and_cancel_semantics(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default()
            .with_language(Language::English)
            .install(cx);
        cx.set_reduce_motion(true);
    });
    let window: AnyWindowHandle = cx
        .open_window(size(px(760.), px(500.)), |w, cx| {
            let focus = cx.focus_handle();
            w.activate_window();
            focus.focus(w, cx);
            let host = cx.new(|_| Host(focus));
            Root::new(host, w, cx)
        })
        .into();
    cx.run_until_parked();
    let parent = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.focused(cx).unwrap()
        })
        .unwrap();
    let proposal = Proposal::new(Mode::Windows, &Preferences::default()).unwrap();
    let applied = Rc::new(Cell::new(0));
    for (language, click) in [
        (Language::SimplifiedChinese, true),
        (Language::English, false),
    ] {
        let seen = applied.clone();
        cx.update_window(window, |_, w, cx| {
            let view = cx.new(|cx| Question::new(proposal, true, w, cx));
            w.subscribe(&view, cx, move |_, answer: &Answer, _, _| {
                if matches!(answer, Answer::Apply { .. }) {
                    seen.set(seen.get() + 1);
                }
            })
            .detach();
            Question::show(view, w, cx);
        })
        .unwrap();
        cx.run_until_parked();
        let dialog_focus = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.has_active_dialog(cx));
                w.focused(cx).unwrap()
            })
            .unwrap();
        cx.update(|cx| {
            cx.global::<Appearance>()
                .with_language(language)
                .install(cx)
        });
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(dialog_focus.is_focused(w));
            assert_eq!(
                w.find_by_label(proposal.title(language)).role(),
                Some(Role::Dialog)
            );
            let close = w.find_by_label(language.text("关闭", "Close"));
            assert_eq!(close.role(), Some(Role::Button));
            assert!(close.visible());
            let option = w.find_by_label(language.text("不再询问", "Don't ask again"));
            assert!(close.bounds().bottom() <= option.bounds().top() + px(2.));
            if click {
                let at = close.bounds().center();
                w.pointer_down(at, MouseButton::Left, cx);
                w.pointer_up(at, MouseButton::Left, cx);
            } else {
                w.press("escape", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(!w.has_active_dialog(cx));
            assert!(parent.is_focused(w));
        })
        .unwrap();
        assert_eq!(applied.get(), 0);
    }
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
}

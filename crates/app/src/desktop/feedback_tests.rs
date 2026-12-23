use super::{Appearance, Msg, NotificationType, Root, WindowExt, feedback};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Context, IntoElement, Render, Role, Styled, TestAppContext,
    Window, div, px, size,
};
use lexift_ui::Language::{English, SimplifiedChinese};
use std::time::Duration;

struct Host;
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

#[gpui_kit::test]
fn app_feedback_tracks_language_without_replacing_the_toast_or_resetting_its_lifetime(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().with_language(English).install(cx);
    });
    let window: AnyWindowHandle = cx
        .open_window(size(px(820.), px(560.)), |w, cx| {
            let view = cx.new(|_| Host);
            w.activate_window();
            Root::new(view, w, cx)
        })
        .into();
    let advance = |cx: &mut TestAppContext, seconds| {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
    };
    for (kind, message, role) in [
        (NotificationType::Success, Msg::HistoryCleared, Role::Status),
        (NotificationType::Error, Msg::QueueFull, Role::Alert),
        (
            NotificationType::Error,
            Msg::TranslationExitTimedOut,
            Role::Alert,
        ),
        (
            NotificationType::Error,
            Msg::TranslationExitSaveFailed,
            Role::Alert,
        ),
    ] {
        let id = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.push_notification(feedback(kind, message), cx);
                let notes = w.notifications(cx);
                assert_eq!(notes.len(), 1);
                notes[0].entity_id()
            })
            .unwrap();
        for (seconds, language) in [(1, English), (1, SimplifiedChinese), (2, English)] {
            advance(cx, seconds);
            cx.update(|cx| {
                cx.global::<Appearance>()
                    .with_language(language)
                    .install(cx)
            });
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let notes = w.notifications(cx);
                assert_eq!(notes.len(), 1);
                assert_eq!(notes[0].entity_id(), id);
                let item = w.find("app-feedback");
                assert_eq!(item.role(), Some(role));
                assert_eq!(item.label(), Some(language.label(message)));
            })
            .unwrap();
        }
        // Five seconds plus GPUI Kit's entrance and exit animations, measured
        // from the original push. The last language switch was at four seconds.
        advance(cx, 2);
        advance(cx, 1);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.notifications(cx).is_empty());
            assert!(w.try_find("app-feedback").is_none());
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
}

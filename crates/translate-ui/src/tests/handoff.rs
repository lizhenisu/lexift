use super::*;
use gpui_kit::{
    ElementInputHandler,
    test::{TestInput, TestQueryExt},
};
use lexift_ui::Language;

// Native cancellation may drop the entire finish future. Explicitly deliver
// a partial and final result here to exercise the *other* side of that race.
#[gpui_kit::test]
fn active_preedit_survives_language_changes_and_late_translation(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, "Seed-");
    let stale = f.submit(cx);
    let input = cx.update(|cx| f.view.read(cx).input.clone());
    f.frame(cx, |window, cx| {
        let bounds = window.find_by_label("Source text").bounds();
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, input.clone()), window);
        ime.compose_text(Some(5..5), "shezhi", Some(6..6), cx);
        assert_eq!(ime.marked_text_range(cx), Some(5..11));
    });
    cx.run_until_parked();
    let caret = cx.update(|cx| input.read(cx).selected_range());
    for (language, label, hint) in [
        (Language::SimplifiedChinese, "原文", "输入要翻译的文字"),
        (Language::English, "Source text", "Enter text to translate"),
    ] {
        cx.update(|cx| {
            cx.global::<Appearance>()
                .with_language(language)
                .install(cx)
        });
        cx.run_until_parked();
        f.frame(cx, |window, cx| {
            f.view.update(cx, |view, cx| {
                assert!(view.input == input);
                assert_eq!(view.status, Status::Idle);
                assert!(view.request(stale).is_none());
                view.partial(stale, "discard".into(), window, cx);
                assert!(view.result.read(cx).value().is_empty());
                assert!(!view.complete(stale, None, done(), window, cx));
                assert!(view.result.read(cx).value().is_empty());
                view.submit(window, cx);
                assert_eq!(view.status, Status::Idle);
            });
            assert!(input.focus_handle(cx).is_focused(window));
            assert_eq!(input.read(cx).selected_range(), caret);
            assert_eq!(input.read(cx).value().as_ref(), "Seed-shezhi");
            let field = window.find_by_label(label);
            assert_eq!(field.label(), Some(label));
            assert_eq!(field.placeholder(), Some(hint));
            let mut ime = TestInput::new(
                ElementInputHandler::new(field.bounds(), input.clone()),
                window,
            );
            assert_eq!(ime.marked_text_range(cx), Some(5..11));
        });
    }
    let starts = || {
        f.actions
            .borrow()
            .iter()
            .filter(|e| matches!(e, Event::Start(_)))
            .count()
    };
    assert_eq!(starts(), 1);
    f.frame(cx, |window, cx| {
        let bounds = window.find_by_label("Source text").bounds();
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, input.clone()), window);
        ime.commit_text("设置", cx);
        assert!(ime.marked_text_range(cx).is_none());
    });
    cx.run_until_parked();
    assert_eq!(starts(), 1);
    f.frame(cx, |window, cx| window.press("ctrl-enter", cx));
    assert_eq!(starts(), 2);
    f.frame(cx, |window, cx| {
        f.view.update(cx, |view, cx| {
            let Status::Working(current) = view.status else {
                panic!("missing explicit request")
            };
            assert_ne!(stale, current);
            assert_eq!(view.request(current).unwrap().text, "Seed-设置");
            assert!(view.complete(current, None, done(), window, cx));
            view.partial(stale, "discard".into(), window, cx);
            assert!(!view.complete(stale, None, done(), window, cx));
            assert_eq!(view.content(Side::Output, cx).unwrap().as_ref(), "finished");
        });
    });
    assert!(!f.actions.borrow().contains(&Event::Close));
}

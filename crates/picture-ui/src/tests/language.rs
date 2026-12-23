use super::*;
use gpui_kit::{ElementInputHandler, test::TestInput};

#[gpui_kit::test]
fn active_picture_and_pin_text_keep_the_same_field_selection_and_draft(cx: &mut TestAppContext) {
    init(cx);
    for as_pin in [false, true] {
        let f = Fixture::open(990., as_pin, cx);
        f.modify(cx, |editor, w, cx| {
            if as_pin {
                editor.set_editing(true, w, cx);
            } else {
                editor.toggle_tools(cx);
            }
            editor.set_tool(Tool::Text, cx);
        });
        f.modify(cx, |editor, _, cx| {
            editor.canvas.update(cx, |canvas, cx| {
                assert!(canvas.begin((-20., 40.), 1., cx));
                assert!(canvas.finish((-20., 40.), false, cx));
            });
        });
        let field = cx.update(|cx| f.owner.read(cx).edit_input.as_ref().unwrap().field.clone());
        f.frame(cx, |w, cx| {
            w.input("Text 文", cx);
            w.press("left", cx);
            let bounds = w.find("input-state").bounds();
            let mut ime = TestInput::new(ElementInputHandler::new(bounds, field.clone()), w);
            ime.compose_text(None, "shu", Some(3..3), cx);
            assert_eq!(ime.marked_text_range(cx), Some(5..8));
        });
        let (range, draft) = cx.update(|cx| {
            let input = field.read(cx);
            (input.selected_range(), input.value())
        });
        for (language, expected) in [
            (Language::SimplifiedChinese, "编辑文字"),
            (Language::English, "Edit text"),
        ] {
            cx.update(|cx| {
                cx.global::<Appearance>()
                    .with_language(language)
                    .install(cx)
            });
            cx.run_until_parked();
            f.frame(cx, |w, cx| {
                let editor = f.owner.read(cx);
                assert!(editor.edit_input.as_ref().unwrap().field == field);
                assert_eq!(field.read(cx).selected_range(), range);
                assert!(field.focus_handle(cx).is_focused(w));
                assert_eq!(field.read(cx).value(), draft);
                let input = w.find("input-state");
                assert_eq!(input.placeholder(), Some(expected));
                assert_eq!(input.label(), Some(expected));
                assert!(editor.canvas.read(cx).snapshot().objects.is_empty());
                let mut ime =
                    TestInput::new(ElementInputHandler::new(input.bounds(), field.clone()), w);
                assert_eq!(ime.marked_text_range(cx), Some(5..8));
            });
        }
        f.frame(cx, |w, cx| {
            let bounds = w.find("input-state").bounds();
            let mut ime = TestInput::new(ElementInputHandler::new(bounds, field.clone()), w);
            ime.commit_text("书", cx);
            assert!(ime.marked_text_range(cx).is_none());
            assert_eq!(field.read(cx).value().as_ref(), "Text 书文");
        });
        let weak = field.downgrade();
        drop(field);
        f.click("picture-text-cancel", cx);
        f.frame(cx, |_, cx| assert!(f.owner.read(cx).edit_input.is_none()));
        f.frame(cx, |w, _| w.remove_window());
        assert!(weak.upgrade().is_none());
    }
}

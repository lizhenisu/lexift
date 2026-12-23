use super::{Appearance, CustomPreferences, CustomPresets, FieldChoice, Language, Parameters};
use gpui_kit::{AppContext, Focusable, TestAppContext, base::Root, px, size, test::TestWindowExt};
use lexift_capture::presets::CustomEdit;

#[gpui_kit::test]
fn language_refresh_keeps_distinct_rows_focus_and_incomplete_coordinates(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default()
            .with_language(Language::English)
            .install(cx);
    });
    let mut list = CustomPresets::default();
    let data = CustomPreferences {
        size: (1920, 1080),
        fixed_size: true,
        delay_ms: 3000,
        ..Default::default()
    };
    list.apply(&CustomEdit::Save {
        id: None,
        title: "Desk 桌面".into(),
        description: String::new(),
        parameters: data,
    })
    .unwrap();
    let mut view = None;
    let handle = cx.open_window(size(px(600.), px(510.)), |w, cx| {
        let page = cx.new(|cx| Parameters::new(data, None, true, list, Some([1920, 1080]), w, cx));
        view = Some(page.clone());
        w.activate_window();
        Root::new(page, w, cx)
    });
    cx.run_until_parked();
    let view = view.unwrap();
    for (value, language, caption, delay) in [
        (
            FieldChoice::Latest(1920, 1080),
            Language::SimplifiedChinese,
            "上次选区 · 1920 × 1080",
            "3 秒",
        ),
        (
            FieldChoice::Builtin(1920, 1080),
            Language::English,
            "1920 × 1080",
            "3 s",
        ),
        (
            FieldChoice::Saved(1),
            Language::SimplifiedChinese,
            "Desk 桌面",
            "3 秒",
        ),
        (FieldChoice::Current, Language::English, "Custom", "3 s"),
        (
            FieldChoice::Current,
            Language::SimplifiedChinese,
            "自定义",
            "3 秒",
        ),
    ] {
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |form, cx| {
                if value != FieldChoice::Current {
                    form.choices
                        .update(cx, |s, cx| s.set_selected_value(&value, w, cx));
                    form.choose(value, w, cx);
                }
                form.fields[2].update(cx, |field, cx| {
                    field.focus(w, cx);
                    if value == FieldChoice::Current {
                        field.select_all(w, cx);
                    }
                });
            });
            if value == FieldChoice::Current {
                w.render_frame(cx);
                w.input("-", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        let (fields, choices, delays, draft) = cx.update(|cx| {
            let v = view.read(cx);
            (
                v.fields.clone(),
                v.choices.clone(),
                v.delays.clone(),
                v.draft.fields.clone(),
            )
        });
        cx.update(|cx| Appearance::default().with_language(language).install(cx));
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.fields == fields && v.choices == choices && v.delays == delays);
            assert!(v.fields[2].focus_handle(cx).is_focused(w));
            assert_eq!(v.draft.fields, draft);
            assert_eq!(v.choices.read(cx).selected_value(), Some(&value));
            assert_eq!(
                v.delays.read(cx).selected_value(),
                Some(&FieldChoice::Delay(3000))
            );
            assert_eq!(w.find("capture-form-presets").value(), Some(caption));
            assert_eq!(w.find("capture-delay").value(), Some(delay));
            if value == FieldChoice::Current {
                assert_eq!(v.fields[2].read(cx).value().as_ref(), "-");
                assert!(v.draft.submit().is_none());
            }
        })
        .unwrap();
    }
    let weak = view.downgrade();
    drop(view);
    cx.update_window(handle.into(), |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(weak.upgrade().is_none());
}

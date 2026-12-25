use super::{Language, Page, Settings, ShortcutStatus, SystemState};
use crate::shortcuts::ShortcutError;
use gpui_kit::{
    AnyWindowHandle, AppContext, Role, TestAppContext, base::Root, px, size, test::TestWindowExt,
};
use lexift_commands::Hotkey;
use lexift_ui::Appearance;

fn setup(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
    });
}

fn open(page: Page, cx: &mut TestAppContext) -> AnyWindowHandle {
    setup(cx);
    cx.open_window(size(px(888.), px(604.)), |window, cx| {
        let view = cx.new(|cx| Settings::new(page, window, cx));
        Root::new(view, window, cx)
    })
    .into()
}

const LANGUAGES: [Language; 2] = [Language::English, Language::SimplifiedChinese];

#[gpui_kit::test]
fn language_choices_keep_their_names_and_hit_areas_after_switching(cx: &mut TestAppContext) {
    use lexift_ui::{Accent, Mode};

    let window = open(Page::General, cx);
    let mut pair = None;
    for mode in [Mode::Light, Mode::Dark] {
        for accent in Accent::ALL {
            for lang in LANGUAGES {
                cx.update(|cx| {
                    Appearance::default()
                        .with_language(lang)
                        .with_mode(mode)
                        .with_accent(accent)
                        .install(cx);
                });
                cx.update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    let [left, right] = Language::ALL.map(|choice| {
                        let button = window.find(choice.tag());
                        assert!(button.visible());
                        assert_eq!(button.label(), Some(choice.label(super::Msg::LanguageName)));
                        assert_eq!(button.checked(), Some(choice == lang));
                        button.bounds()
                    });
                    assert_eq!(left.size, right.size);
                    assert!(left.size.height >= px(40.));
                    assert!(left.right() < right.left());
                    assert_eq!(left.top(), right.top());
                    assert_eq!(*pair.get_or_insert([left, right]), [left, right]);
                })
                .unwrap();
            }
        }
    }
}

#[gpui_kit::test]
fn startup_description_tracks_read_failures_and_recovery(cx: &mut TestAppContext) {
    let window = open(Page::General, cx);
    for lang in LANGUAGES {
        for startup in [None, Some(false), Some(true)] {
            cx.update(|cx| {
                Appearance::default().with_language(lang).install(cx);
                cx.set_global(SystemState {
                    startup,
                    ..SystemState::default()
                });
            });
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                let message = window.find("startup-description");
                assert!(message.visible());
                assert_eq!(message.role(), Some(Role::Status));
                let expected = if startup.is_some() {
                    lang.text(
                        "在后台运行，通过快捷键或托盘打开面板。",
                        "Runs in the background, ready from the shortcut or tray.",
                    )
                } else {
                    lang.text(
                        "无法读取 Windows 启动项，请检查权限后重试。",
                        "Can’t read the Windows startup entry. Check permissions and retry.",
                    )
                };
                assert_eq!(message.label(), Some(expected));
                assert_eq!(
                    window.try_find("startup-retry").is_some(),
                    startup.is_none()
                );
            })
            .unwrap();
        }
    }
}

#[gpui_kit::test]
fn privacy_descriptions_explain_retention_and_scope_in_both_languages(cx: &mut TestAppContext) {
    let window = open(Page::Privacy, cx);
    for lang in LANGUAGES {
        cx.update(|cx| Appearance::default().with_language(lang).install(cx));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            for (id, phrase) in [
                (
                    "history-description",
                    lang.text("搜索词、文本和图片", "Search queries, text and images"),
                ),
                (
                    "reset-description",
                    lang.text("保留最近使用记录", "Recent commands are kept"),
                ),
            ] {
                let message = window.find(id);
                assert!(message.visible());
                assert_eq!(message.role(), Some(Role::Group));
                let text = message.label().expect("description must be exposed");
                assert!(text.contains(phrase));
                assert_eq!(text.contains("100"), id == "history-description");
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn guide_instructions_track_entry_availability_and_keep_shortcuts_operable(
    cx: &mut TestAppContext,
) {
    let window = open(Page::Guide, cx);
    let key: Hotkey = "Ctrl+Alt+Shift+F24".parse().unwrap();
    for lang in LANGUAGES {
        for (enabled, tray, message) in [
            (
                false,
                false,
                lang.text(
                    "请先在快捷键页恢复入口。",
                    "Restore access on the Shortcuts page.",
                ),
            ),
            (
                false,
                true,
                lang.text(
                    "单击托盘图标。当前快捷键不可用。",
                    "Click the tray icon. The shortcut is unavailable.",
                ),
            ),
            (
                true,
                false,
                lang.text(
                    "按下当前快捷键即可打开。",
                    "Press the current shortcut to open it.",
                ),
            ),
            (
                true,
                true,
                lang.text(
                    "按下快捷键或单击托盘图标。",
                    "Press the shortcut or click the tray icon.",
                ),
            ),
        ] {
            cx.update(|cx| {
                Appearance::default().with_language(lang).install(cx);
                cx.set_global(ShortcutStatus::new(
                    key,
                    enabled.then_some(key),
                    (!enabled).then_some(ShortcutError::Conflict),
                    (!tray).then_some(ShortcutError::Tray),
                ));
            });
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                let status = window.find("guide-access");
                assert_eq!(status.role(), Some(Role::Status));
                assert_eq!(status.label(), Some(message));
                assert_eq!(window.try_find("guide-tray").is_some(), tray);
                assert_eq!(window.try_find("guide-key").is_some(), enabled);
                if enabled {
                    assert_eq!(window.find("guide-key").label(), Some("Ctrl+Alt+Shift+F24"));
                }
                if tray {
                    let tip = window.find("guide-tray");
                    assert_eq!(tip.role(), Some(Role::Group));
                    assert!(
                        tip.label()
                            .unwrap()
                            .contains(lang.text("右键单击", "Right-click"))
                    );
                }
                for (id, phrase) in [
                    ("guide-type", lang.text("拼音", "pinyin")),
                    ("guide-select", lang.text("向上或向下", "Up or Down")),
                    ("guide-run", "Enter"),
                    ("guide-escape", "Esc"),
                ] {
                    let row = window.find(id);
                    assert!(row.visible(), "{id}");
                    assert_eq!(row.role(), Some(Role::Group));
                    assert!(row.label().unwrap().contains(phrase), "{id}");
                }
            })
            .unwrap();
        }
    }
    cx.update_window(window, |_, window, cx| {
        window.click("guide-shortcuts", cx);
        assert!(window.find("shortcut-record").visible());
        assert!(window.try_find("guide-access").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn ocr_help_follows_the_sidebar_even_with_a_single_column_of_topics(cx: &mut TestAppContext) {
    setup(cx);
    for lang in LANGUAGES {
        cx.update(|cx| Appearance::default().with_language(lang).install(cx));
        // The sidebar expands before the content can show two cards per row.
        for (width, narrow) in [(672., true), (800., false), (928., false)] {
            let handle = cx.open_window(size(px(width), px(780.)), |w, cx| {
                let view = cx.new(|cx| Settings::new(Page::Guide, w, cx));
                Root::new(view, w, cx)
            });
            cx.update_window(handle.into(), |_, w, cx| {
                w.render_frame(cx);
                let page = if narrow {
                    "OCR"
                } else {
                    lang.text("文字识别", "Text recognition")
                };
                let label = w.find("guide-ocr");
                assert_eq!(label.role(), Some(Role::Group));
                assert_eq!(label.label(), Some(lang.ocr_instructions(page).as_str()));
                assert!(label.label().unwrap().contains(page));
            })
            .unwrap();
        }
    }
}

#[gpui_kit::test]
fn guide_keyboard_reaches_the_last_topic_and_releases_the_hidden_button(cx: &mut TestAppContext) {
    use super::FeatureStatus;
    use lexift_commands::Feature;

    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(
            key,
            Some(key),
            Some(ShortcutError::Conflict),
            Some(ShortcutError::Tray),
        ));
        let mut features = FeatureStatus::default();
        let action = Feature::Translation;
        features.set(
            action,
            ShortcutStatus::new(action.hotkey(), None, Some(ShortcutError::Conflict), None),
        );
        cx.set_global(features);
    });
    let mut mounted = None;
    let handle = cx.open_window(size(px(672.), px(492.)), |window, cx| {
        let view = cx.new(|cx| Settings::new(Page::Guide, window, cx));
        mounted = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = mounted.unwrap();
    for lang in LANGUAGES {
        cx.update(|cx| Appearance::default().with_language(lang).install(cx));
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            // A previous host error without a failed candidate in this
            // window must not survive as a spurious review warning.
            assert_eq!(
                w.find("guide-access").label(),
                Some(lang.text(
                    "按下当前快捷键即可打开。",
                    "Press the current shortcut to open it."
                ))
            );
            assert_eq!(w.find("guide-key").label(), Some("Alt+Space"));
            assert!(w.try_find("guide-tray").is_none());
            let scroll = view.update(cx, |settings, _| settings.reading.before_layout(w).clone());
            let button = view.read(cx).guide_manage.clone();
            button.focus(w, cx);
            w.render_frame(cx);
            assert!(button.is_focused(w));
            assert!(scroll.max_offset().y > px(0.));
            w.press("ctrl-pagedown", cx);
            assert_eq!(scroll.offset().y, px(0.));
            let mut saw_translation = false;
            for _ in 0..8 {
                let previous = scroll.offset().y;
                w.press("pagedown", cx);
                w.render_frame(cx);
                assert!(scroll.offset().y < previous);
                assert!(view.read(cx).focus.is_focused(w));
                if let Some(text) = w.try_find("guide-translation")
                    && text.visible()
                {
                    let label = text.label().unwrap();
                    assert!(label.contains(lang.text("打开翻译窗口", "Open translator")));
                    assert!(label.contains("Ctrl+K"));
                    assert!(label.contains("Ctrl+Enter"));
                    saw_translation = true;
                }
                if scroll.offset().y == -scroll.max_offset().y {
                    break;
                }
            }
            assert!(saw_translation);
            assert_eq!(scroll.offset().y, -scroll.max_offset().y);
            let last = w.find("guide-images");
            assert!(last.visible());
            assert!(last.label().unwrap().contains("Ctrl+K"));
            assert!(!last.label().unwrap().contains(lang.text("托盘", "tray")));
            w.press("enter", cx);
            assert_eq!(view.read(cx).page, Page::Guide);
            for _ in 0..8 {
                w.press("pageup", cx);
            }
            w.render_frame(cx);
            assert_eq!(scroll.offset().y, px(0.));
            assert!(w.find("guide-shortcuts").visible());
        })
        .unwrap();
    }
}

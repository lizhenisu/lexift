use super::shortcuts::ShortcutStatus;
use super::{Page, Settings, SettingsEvent, init};
use gpui_kit::{
    AppContext, TestAppContext, WindowAppearance,
    base::Root,
    component::{ActiveTheme, ThemeMode},
    point, px, size,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use lexift_commands::Hotkey;
use lexift_ui::{Accent, Appearance, Language, Mode};
use std::{cell::Cell, rc::Rc};

#[gpui_kit::test]
fn exit_review_is_bound_to_the_same_save_and_releases_on_veto(cx: &mut TestAppContext) {
    use lexift_service_settings::SaveState;
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
    });
    let handle = cx.open_window(size(px(820.), px(550.)), |window, cx| {
        let editor = cx.new(|cx| Settings::new(Page::General, window, cx));
        editor.update(cx, |view, cx| {
            assert!(!view.lock_reviewed_exit(SaveState::Committed(7), cx));
            assert!(!view.exiting());
            assert!(view.lock_reviewed_exit(SaveState::Idle, cx));
            assert!(!view.allow_close(window, cx));
            assert!(view.lock_exit(false, cx));
            assert!(!view.exiting());
        });
        Root::new(editor, window, cx)
    });
    cx.update_window(handle.into(), |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn captions_and_swatches_are_whole_click_targets_in_narrow_windows(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
    });
    let opened = Rc::new(Cell::new(0));
    let events = opened.clone();
    let window = cx.open_window(size(px(648.), px(456.)), |window, cx| {
        let view = cx.new(|cx| Settings::new(Page::Appearance, window, cx));
        gpui_kit::App::subscribe(cx, &view, move |_, event, cx| match event {
            SettingsEvent::OpenPanel => events.set(events.get() + 1),
            SettingsEvent::Appearance(pref) => pref.install(cx),
            SettingsEvent::Panel(_) | SettingsEvent::Operation(_) => {
                panic!("unexpected preference event")
            }
            SettingsEvent::Shortcut(_)
            | SettingsEvent::SelectionToolbar(_)
            | SettingsEvent::FeatureShortcut(..)
            | SettingsEvent::History(_)
            | SettingsEvent::Capture
            | SettingsEvent::Ocr(_) => {
                panic!("appearance changes must not submit shortcuts")
            }
        })
        .detach();
        Root::new(view, window, cx)
    });
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        let rect = window.find(Mode::Dark.id()).bounds();
        let label = point(rect.size.width / 2., rect.size.height - px(16.));
        window.click_at(Mode::Dark.id(), label, cx);
    })
    .unwrap();
    // Subscription effects run when GPUI returns from the window update.
    cx.update(|cx| assert!(cx.theme().is_dark()));
    for language in [Language::English, Language::SimplifiedChinese] {
        cx.update(|cx| {
            cx.global::<Appearance>()
                .with_language(language)
                .install(cx);
        });
        for accent in Accent::ALL {
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                let row = window.find(Accent::Lavender.id()).bounds();
                let swatch = window.find(accent.id());
                assert_eq!(swatch.label(), Some(accent.label(language)));
                assert_eq!(swatch.bounds().top(), row.top());
                assert!(swatch.bounds().right() < px(648.));
                assert!(
                    swatch.bounds().bottom() < px(456.),
                    "{:?} in {:?}",
                    swatch.bounds(),
                    window.viewport_size()
                );
                window.click(accent.id(), cx);
            })
            .unwrap();
            cx.update(|cx| assert_eq!(cx.theme().primary, accent.color(true)));
        }
    }
    cx.update_window(window.into(), |_, window, cx| {
        window.press("ctrl-k", cx);
        window.click("open-panel", cx);
    })
    .unwrap();
    assert_eq!(opened.get(), 2);
}

#[gpui_kit::test]
fn system_events_update_only_the_automatic_choice(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        let pref = Appearance::default().with_accent(Accent::Teal);
        pref.install(cx);
        for (system, expected) in [
            (WindowAppearance::Dark, ThemeMode::Dark),
            (WindowAppearance::Light, ThemeMode::Light),
        ] {
            Appearance::sync_system(system, cx);
            assert_eq!(cx.theme().mode, expected);
            assert_eq!(cx.theme().primary, Accent::Teal.color(expected.is_dark()));
            assert_eq!(*cx.global::<Appearance>(), pref);
        }
        pref.with_mode(Mode::Light).install(cx);
        Appearance::sync_system(WindowAppearance::Dark, cx);
        assert_eq!(cx.theme().mode, ThemeMode::Light);
    });
}

#[gpui_kit::test]
fn leaving_shortcuts_cancels_capture_and_restores_the_window_binding(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
    });
    let opened = Rc::new(Cell::new(0));
    let calls = opened.clone();
    let window = cx.open_window(size(px(648.), px(456.)), |window, cx| {
        let view = cx.new(|cx| Settings::new(Page::Shortcuts, window, cx));
        gpui_kit::App::subscribe(cx, &view, move |_, e: &SettingsEvent, _| {
            assert!(matches!(e, SettingsEvent::OpenPanel));
            calls.set(calls.get() + 1);
        })
        .detach();
        Root::new(view, window, cx)
    });
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("shortcut-record", cx);
        assert!(window.find("shortcut-listening").visible());
        let destination = window.find_by_label("General").bounds().center();
        window.pointer_down(destination, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(destination, gpui_kit::MouseButton::Left, cx);
        assert!(window.try_find("shortcut-listening").is_none());
        window.press("ctrl-k", cx);
        let destination = window.find_by_label("Shortcuts").bounds().center();
        window.pointer_down(destination, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(destination, gpui_kit::MouseButton::Left, cx);
        assert!(window.find("shortcut-record").visible());
        assert!(window.try_find("shortcut-listening").is_none());
    })
    .unwrap();
    assert_eq!(opened.get(), 1);
}

#[gpui_kit::test]
fn changing_settings_pages_retires_a_queued_history_confirmation(cx: &mut TestAppContext) {
    use lexift_history_ui::{ClipboardStatus, Failure, PreferenceEvent};
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
        cx.set_global(ClipboardStatus {
            error: Some(Failure::Corrupt),
            ..Default::default()
        });
    });
    let token = Rc::new(Cell::new(None));
    let received = token.clone();
    let mut settings = None;
    let handle = cx.open_window(size(px(856.), px(620.)), |window, cx| {
        let view = cx.new(|cx| Settings::new(Page::History, window, cx));
        gpui_kit::App::subscribe(cx, &view, move |_, e: &SettingsEvent, _| {
            if let SettingsEvent::History(PreferenceEvent::Clear { page, .. }) = e {
                received.set(Some(*page));
            }
        })
        .detach();
        settings = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = settings.unwrap();
    for id in ["history-clear", "clipboard-clear-confirm"] {
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let token = token.get().unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        assert!(view.read(cx).owns_history_confirmation(token, cx));
        for page in [Page::General, Page::History] {
            view.update(cx, |v, cx| v.show(page, w, cx));
            assert!(!view.read(cx).owns_history_confirmation(token, cx));
        }
        w.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn reset_requires_explicit_focus_on_the_destructive_action(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
    });
    let asked = Rc::new(Cell::new(0));
    let calls = asked.clone();
    let window = cx.open_window(size(px(856.), px(620.)), |window, cx| {
        let view = cx.new(|cx| Settings::new(Page::Privacy, window, cx));
        gpui_kit::App::subscribe(cx, &view, move |_, e: &SettingsEvent, _| {
            assert!(matches!(
                e,
                SettingsEvent::Operation(super::Operation::Reset)
            ));
            calls.set(calls.get() + 1);
        })
        .detach();
        Root::new(view, window, cx)
    });
    let frame = |cx: &mut TestAppContext, action: fn(&mut gpui_kit::Window, &mut gpui_kit::App)| {
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            action(window, cx)
        })
        .unwrap();
        cx.run_until_parked();
    };
    frame(cx, |w, cx| w.click("preferences-reset", cx));
    frame(cx, |w, cx| w.press("enter", cx));
    assert_eq!(asked.get(), 0);
    frame(cx, |w, cx| w.click("preferences-reset", cx));
    frame(cx, |w, cx| w.press("escape", cx));
    assert_eq!(asked.get(), 0);
    frame(cx, |w, cx| w.click("preferences-reset", cx));
    for _ in 0..3 {
        frame(cx, |w, cx| {
            if w.find("dialog-ok").focused() != Some(true) {
                w.press("tab", cx);
            }
        });
    }
    frame(cx, |w, cx| {
        assert_eq!(w.find("dialog-ok").focused(), Some(true));
        w.press("enter", cx);
    });
    assert_eq!(asked.get(), 1);
}

#[gpui_kit::test]
fn all_default_keys_are_visible_on_both_settings_layouts(cx: &mut TestAppContext) {
    use super::shortcuts::FeatureStatus;
    use lexift_commands::Feature;
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
        let mut features = FeatureStatus::default();
        for feature in [Feature::RecordPause, Feature::RecordStop] {
            features.set(
                feature,
                ShortcutStatus::new(feature.hotkey(), None, None, None),
            );
        }
        cx.set_global(features);
    });
    for (width, height) in [(672., 492.), (914., 642.)] {
        let window = cx.open_window(size(px(width), px(height)), |window, cx| {
            let view = cx.new(|cx| Settings::new(Page::Shortcuts, window, cx));
            Root::new(view, window, cx)
        });
        for language in [Language::English, Language::SimplifiedChinese] {
            cx.update(|cx| {
                cx.global::<Appearance>()
                    .with_language(language)
                    .install(cx)
            });
            cx.run_until_parked();
            cx.update_window(window.into(), |_, w, cx| {
                w.render_frame(cx);
                let mut bottom = px(0.);
                for id in [
                    "shortcut-current",
                    "translate-shortcut-current",
                    "ocr-shortcut-current",
                    "annotate-shortcut-current",
                    "capture-shortcut-current",
                    "custom-shortcut-current",
                    "pause-shortcut-current",
                    "stop-shortcut-current",
                    "stop-shortcut-record",
                ] {
                    let rect = w.find(id).bounds();
                    if id != "stop-shortcut-record" {
                        assert!(rect.top() >= bottom, "{id} {rect:?}");
                        bottom = rect.bottom();
                    }
                    assert!(rect.bottom() <= w.viewport_size().height, "{id} {rect:?}");
                }
            })
            .unwrap();
        }
        cx.update_window(window.into(), |_, w, _| w.remove_window())
            .unwrap();
    }
}

#[gpui_kit::test]
fn deep_links_release_the_hidden_editor_but_reselecting_the_page_keeps_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
    });
    let mut mounted = None;
    let handle = cx.open_window(size(px(820.), px(550.)), |window, cx| {
        let editor = cx.new(|cx| Settings::new(Page::General, window, cx));
        mounted = Some(editor.clone());
        Root::new(editor, window, cx)
    });
    let editor = mounted.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        editor.update(cx, |view, cx| {
            let pending_field = cx.focus_handle();
            pending_field.focus(window, cx);
            view.show(Page::General, window, cx);
            assert!(pending_field.is_focused(window));
            view.show(Page::Guide, window, cx);
            assert!(view.focus.is_focused(window));
            assert!(!pending_field.is_focused(window));
        });
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn sidebar_keeps_the_keyboard_for_consecutive_page_changes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        init(cx);
        Appearance::default().install(cx);
        let key = Hotkey::default();
        cx.set_global(ShortcutStatus::new(key, Some(key), None, None));
    });
    let mut mounted = None;
    let handle = cx.open_window(size(px(672.), px(492.)), |window, cx| {
        let editor = cx.new(|cx| Settings::new(Page::Appearance, window, cx));
        mounted = Some(editor.clone());
        Root::new(editor, window, cx)
    });
    let editor = mounted.unwrap();
    for (keys, expected) in [
        (&["tab", "home", "enter"][..], Page::General),
        (&["end", "space"], Page::About),
        (&["up", "enter"], Page::Guide),
        (&["down", "enter"], Page::About),
        (&["tab", "shift-tab", "home", "space"], Page::General),
    ] {
        for key in keys {
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.press(key, cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update(|cx| assert_eq!(editor.read(cx).page, expected, "{keys:?}"));
    }
    cx.update_window(handle.into(), |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

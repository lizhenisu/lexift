use super::*;
use gpui_kit::test::TestQueryExt as _;
use lexift_commands::{Command, Intent, Source};

const COMMANDS: [CommandId; 4] = [OPEN_SETTINGS, TOGGLE_THEME, OPEN_GUIDE, QUIT];

#[gpui_kit::test]
async fn recent_activity_marks_single_rows_without_reordering_the_catalog(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, _| {
        for id in COMMANDS {
            assert!(window.try_find(format!("recent-{}", id.as_str())).is_none());
        }
    });
    session.set_recents(
        cx,
        vec![QUIT, TOGGLE_THEME, QUIT, CommandId::new("retired")],
    );
    assert_eq!(session.height(cx), 332.);
    session.frame(cx, |window, cx| {
        let rows = window.find_all_by_role(Role::ListBoxOption);
        assert_eq!(rows.len(), COMMANDS.len());
        for (row, id) in rows.iter().zip(COMMANDS) {
            assert_eq!(row.bounds(), window.find(id.as_str()).bounds());
        }
        assert_eq!(rows[0].selected(), Some(true));
        assert_eq!(rows[0].description(), None);
        assert_eq!(rows[1].description(), Some("Recently used"));
        assert_eq!(rows[2].label(), Some("Open user guide…"));
        assert!(window.try_find("recent-app.settings").is_none());
        assert!(window.try_find("recent-retired").is_none());
        assert!(window.find("recent-app.quit").visible());
        assert_eq!(
            window.find("recent-app.toggle-theme").value(),
            Some("Recent")
        );
        window.press("down", cx);
        window.press("enter", cx);
        window.press("down", cx);
        window.press("enter", cx);
    });
    assert_eq!(
        *session.events.borrow(),
        [PanelEvent::Run(TOGGLE_THEME), PanelEvent::Run(OPEN_GUIDE)]
    );
}

#[gpui_kit::test]
async fn delayed_recents_and_clear_do_not_override_a_filtered_choice(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        window.input("open", cx);
        window.press("down", cx);
    });
    let height = session.height(cx);
    assert_eq!(height, 228.);
    for recents in [vec![OPEN_SETTINGS, QUIT], vec![OPEN_GUIDE], vec![]] {
        let settings = recents.contains(&OPEN_SETTINGS);
        let guide = recents.contains(&OPEN_GUIDE);
        session.set_recents(cx, recents);
        session.frame(cx, |window, _| {
            let input = window.find("panel-search");
            assert_eq!(input.value(), Some("open"));
            assert_eq!(input.focused(), Some(true));
            assert_eq!(window.find(OPEN_GUIDE.as_str()).selected(), Some(true));
            assert_eq!(window.try_find("recent-app.settings").is_some(), settings);
            assert_eq!(window.try_find("recent-app.guide").is_some(), guide);
            assert!(window.try_find("recent-app.quit").is_none());
        });
        assert_eq!(session.height(cx), height);
        assert!(session.events.borrow().is_empty());
    }
    session.frame(cx, |window, cx| window.press("enter", cx));
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(OPEN_GUIDE)]);
}

#[gpui_kit::test]
async fn marker_click_uses_the_row_and_keeps_focus_on_search(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.set_recents(cx, vec![OPEN_GUIDE]);
    session.frame(cx, |window, cx| {
        let marker = window.find("recent-app.guide").bounds();
        window.click("recent-app.guide", cx);
        assert_eq!(window.find(OPEN_GUIDE.as_str()).selected(), Some(true));
        assert_eq!(window.find("panel-search").focused(), Some(true));
        assert_eq!(window.find("recent-app.guide").bounds(), marker);
        window.input("syzn", cx);
        window.press("enter", cx);
    });
    assert_eq!(
        *session.events.borrow(),
        [PanelEvent::Run(OPEN_GUIDE), PanelEvent::Run(OPEN_GUIDE)]
    );
}

#[gpui_kit::test]
async fn a_history_update_during_composition_preserves_the_marked_range(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        let field = session.panel.read(cx).input.clone();
        let bounds = window.find("panel-search").bounds();
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, field), window);
        ime.compose_text(None, "zhinan", Some(6..6), cx);
    });
    session.set_recents(cx, vec![QUIT]);
    session.frame(cx, |window, cx| {
        let search = window.find("panel-search");
        assert_eq!(search.focused(), Some(true));
        assert_eq!(window.find(OPEN_SETTINGS.as_str()).selected(), Some(true));
        assert!(window.find("recent-app.quit").visible());
        window.press("enter", cx);
        let field = session.panel.read(cx).input.clone();
        let mut ime = TestInput::new(ElementInputHandler::new(search.bounds(), field), window);
        assert_eq!(ime.marked_text_range(cx), Some(0..6));
        ime.commit_text("指南", cx);
    });
    assert!(session.events.borrow().is_empty());
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(OPEN_GUIDE.as_str()).selected(), Some(true));
        assert!(window.try_find("recent-app.quit").is_none());
        window.press("enter", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(OPEN_GUIDE)]);
}

#[gpui_kit::test]
async fn markers_share_one_trailing_edge_in_both_locales_on_narrow_windows(
    cx: &mut TestAppContext,
) {
    let session = Fixture::open(cx).await;
    session.set_recents(cx, COMMANDS.to_vec());
    cx.simulate_window_resize(session.window, size(px(392.), px(332.)));
    for (language, label, description, guide) in [
        (
            Language::English,
            "Recent",
            "Recently used",
            "Open user guide…",
        ),
        (
            Language::SimplifiedChinese,
            "最近",
            "最近使用",
            "打开使用指南…",
        ),
    ] {
        for scale in [1., 1.25] {
            cx.simulate_window_scale_factor_change(session.window, scale);
            for mode in [Mode::Light, Mode::Dark] {
                cx.update(|cx| {
                    Appearance::default()
                        .with_language(language)
                        .with_mode(mode)
                        .install(cx)
                });
                session.frame(cx, |window, cx| {
                    assert_eq!(window.find(OPEN_GUIDE.as_str()).label(), Some(guide));
                    let edge = window.find("recent-app.settings").bounds().right();
                    for id in COMMANDS {
                        let row = window.find(id.as_str());
                        let text = window.within(id.as_str()).find("command-label");
                        let marker = window.find(format!("recent-{}", id.as_str()));
                        assert_eq!(row.description(), Some(description));
                        assert_eq!(marker.role(), Some(Role::Label));
                        assert_eq!(marker.value(), Some(label));
                        assert!(marker.visible());
                        assert_eq!(marker.bounds().right(), edge);
                        assert!(text.bounds().right() < marker.bounds().left());
                        assert!(edge < row.bounds().right());
                        assert!(marker.bounds().bottom() <= row.bounds().bottom());
                        assert!(marker.bounds().top() >= row.bounds().top());
                    }
                    window.press("down", cx);
                    assert_eq!(window.find("panel-search").focused(), Some(true));
                });
            }
        }
    }
}

#[gpui_kit::test]
fn initial_height_counts_only_available_commands(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().install(cx);
        let mut catalog = Catalog::default();
        assert_eq!(Panel::initial_height(&catalog, cx), 196.);
        catalog
            .register(
                Command::new(
                    CommandId::new("test.selection"),
                    "查看",
                    "Inspect",
                    "eye",
                    Intent::KeepPanel,
                )
                .when(|source| matches!(source, Source::Selection(_))),
            )
            .unwrap();
        assert_eq!(Panel::initial_height(&catalog, cx), 196.);
        catalog
            .register(Catalog::builtins().get(OPEN_GUIDE).unwrap().clone())
            .unwrap();
        assert_eq!(Panel::initial_height(&catalog, cx), 176.);
        for name in [
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
        ] {
            catalog
                .register(Command::new(
                    CommandId::new(name),
                    "查看",
                    "Inspect",
                    "eye",
                    Intent::KeepPanel,
                ))
                .unwrap();
        }
        assert_eq!(Panel::initial_height(&catalog, cx), 800.);
        assert_eq!(Panel::initial_height_in(&catalog, 799., cx), 748.);
        assert_eq!(Panel::initial_height_in(&catalog, 700., cx), 696.);
        assert_eq!(Panel::initial_height_in(&catalog, 160., cx), 160.);
    });
}

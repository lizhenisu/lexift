use super::{Panel, PanelEvent};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AssetSource, Bounds, ElementInputHandler, Entity, Role,
    Subscription, TestAppContext, Window, WindowBounds, WindowOptions, px, size,
    test::{TestEventExt, TestInput, TestWindowExt},
};
use lexift_commands::{Catalog, CommandId, OPEN_GUIDE, OPEN_SETTINGS, QUIT, TOGGLE_THEME};
use lexift_ui::{Accent, Appearance, Language, LexiftAssets, Mode};
use std::{cell::RefCell, rc::Rc, sync::Arc};

mod recents;
mod sources;

struct Fixture {
    window: AnyWindowHandle,
    panel: Entity<Panel>,
    events: Rc<RefCell<Vec<PanelEvent>>>,
    _subscription: Subscription,
}

impl Fixture {
    async fn open(cx: &mut TestAppContext) -> Self {
        let (window, panel) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                Appearance::default().install(cx);
                let mut catalog = Catalog::builtins();
                super::register(&mut catalog).unwrap();
                let catalog = Arc::new(catalog);
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Default::default(),
                            size(px(568.), px(Panel::initial_height(&catalog, cx))),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    move |window, cx| cx.new(|cx| Panel::new(catalog, window, cx)),
                )
            })
            .await
            .expect("open panel");
        let events = Rc::new(RefCell::new(Vec::new()));
        let output = events.clone();
        let subscription = cx
            .update(|cx| cx.subscribe(&panel, move |_, event, _| output.borrow_mut().push(*event)));
        Self {
            window,
            panel,
            events,
            _subscription: subscription,
        }
    }

    fn frame(&self, cx: &mut TestAppContext, inspect: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            inspect(window, cx);
        })
        .unwrap();
    }

    fn height(&self, cx: &mut TestAppContext) -> f32 {
        cx.update(|cx| self.panel.read(cx).preferred_height())
    }

    fn set_recents(&self, cx: &mut TestAppContext, ids: Vec<CommandId>) {
        self.panel.update(cx, |this, cx| this.set_recents(ids, cx));
    }
}

#[gpui_kit::test]
async fn keyboard_and_pointer_share_one_command_path(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        let search = window.find("panel-search");
        assert_eq!(search.focused(), Some(true));
        assert_eq!(search.label(), Some("Search commands"));
        let selected = window.find(OPEN_SETTINGS.as_str());
        assert_eq!(selected.role(), Some(Role::ListBoxOption));
        assert_eq!(selected.selected(), Some(true));
        window.press("down", cx);
        assert_eq!(window.find(TOGGLE_THEME.as_str()).selected(), Some(true));
        window.hover(QUIT.as_str(), cx);
        window.press("enter", cx);
        window.click(OPEN_SETTINGS.as_str(), cx);
        assert_eq!(window.find("panel-search").focused(), Some(true));
        window.press("up", cx);
        assert_eq!(window.find(QUIT.as_str()).selected(), Some(true));
        window.press("enter", cx);
    });
    assert_eq!(
        *session.events.borrow(),
        [
            PanelEvent::Run(TOGGLE_THEME),
            PanelEvent::Run(OPEN_SETTINGS),
            PanelEvent::Run(QUIT)
        ]
    );
}

#[gpui_kit::test]
async fn no_match_is_inert_and_escape_dismisses_only_an_empty_query(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    assert_eq!(session.height(cx), 332.);
    session.frame(cx, |window, cx| window.input("not-a-command", cx));
    assert_eq!(session.height(cx), 196.);
    session.frame(cx, |window, cx| {
        assert!(window.find("panel-empty").visible());
        assert!(window.try_find(OPEN_SETTINGS.as_str()).is_none());
        window.press("down", cx);
        window.press("enter", cx);
        window.press("escape", cx);
    });
    assert!(session.events.borrow().is_empty());
    assert_eq!(session.height(cx), 332.);
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(OPEN_SETTINGS.as_str()).selected(), Some(true));
        window.press("escape", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Dismiss]);
}

#[gpui_kit::test]
async fn fast_submit_uses_the_new_query_once_until_key_release(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        window.input("theme", cx);
        window.key_down("enter", false, cx);
        window.key_down("enter", true, cx);
        window.key_up("enter", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(TOGGLE_THEME)]);
    session.frame(cx, |window, cx| {
        window.press("enter", cx);
        window.key_down("escape", false, cx);
        window.key_down("escape", true, cx);
        window.key_up("escape", cx);
    });
    assert_eq!(
        *session.events.borrow(),
        [PanelEvent::Run(TOGGLE_THEME), PanelEvent::Run(TOGGLE_THEME)]
    );
    assert_eq!(session.height(cx), 332.);
}

#[gpui_kit::test]
async fn empty_query_confirms_default_and_filtered_click_uses_the_visible_id(
    cx: &mut TestAppContext,
) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        window.press("enter", cx);
        window.input("zt", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(OPEN_SETTINGS)]);
    session.frame(cx, |window, cx| {
        assert!(window.try_find(OPEN_SETTINGS.as_str()).is_none());
        window.click(TOGGLE_THEME.as_str(), cx);
        assert_eq!(window.find("panel-search").focused(), Some(true));
    });
    assert_eq!(
        *session.events.borrow(),
        [
            PanelEvent::Run(OPEN_SETTINGS),
            PanelEvent::Run(TOGGLE_THEME)
        ]
    );
}

#[gpui_kit::test]
async fn a_previous_frame_click_and_rapid_enter_cannot_run_an_unavailable_item(
    cx: &mut TestAppContext,
) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        let old_position = window.find(QUIT.as_str()).bounds().center();
        window.input("not-a-command", cx);
        window.pointer_down(old_position, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(old_position, gpui_kit::MouseButton::Left, cx);
        window.press("enter", cx);
    });
    assert!(session.events.borrow().is_empty());
    session.frame(cx, |window, _| {
        assert!(window.find("panel-empty").visible())
    });
}

#[gpui_kit::test]
async fn delayed_change_notification_does_not_reset_a_new_keyboard_selection(
    cx: &mut TestAppContext,
) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        window.input("t", cx);
        window.press("down", cx);
    });
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(QUIT.as_str()).selected(), Some(true));
        window.press("enter", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(QUIT)]);
}

#[gpui_kit::test]
async fn closing_the_panel_releases_the_query_and_appearance_observer(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    let input = cx.update(|cx| session.panel.read(cx).input.downgrade());
    let panel = session.panel.downgrade();
    session.frame(cx, |window, cx| {
        window.input("settings", cx);
        window.remove_window();
    });
    drop(session);
    cx.run_until_parked();
    cx.update(|cx| Appearance::default().with_mode(Mode::Dark).install(cx));
    assert!(panel.upgrade().is_none());
    assert!(input.upgrade().is_none());
}

#[gpui_kit::test]
async fn filter_across_locales_keeps_the_search_field_anchored(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    let mut origin = None;
    session.frame(cx, |window, cx| {
        origin = Some(window.find("panel-search").bounds().origin);
        window.input("shezhi", cx);
    });
    let height = session.height(cx);
    assert_eq!(height, 176.);
    cx.simulate_window_resize(session.window, size(px(392.), px(height)));
    let origin = origin.expect("measured search field");
    session.frame(cx, |window, _| {
        assert_eq!(window.find("panel-search").bounds().origin, origin);
    });
    cx.simulate_window_scale_factor_change(session.window, 1.25);
    cx.update(|cx| {
        Appearance::default()
            .with_language(Language::SimplifiedChinese)
            .install(cx)
    });
    session.frame(cx, |window, cx| {
        let search = window.find("panel-search");
        let scale = window.scale_factor();
        assert_eq!(scale, 1.25);
        for (initial, current) in [
            (origin.x, search.bounds().left()),
            (origin.y, search.bounds().top()),
        ] {
            assert_eq!((initial.as_f32() * scale).round(), current.as_f32() * scale);
        }
        assert_eq!(search.focused(), Some(true));
        assert_eq!(search.label(), Some("搜索命令"));
        assert_eq!(search.value(), Some("shezhi"));
        let row = window.find(OPEN_SETTINGS.as_str());
        assert_eq!(row.label(), Some("打开设置…"));
        assert!(row.visible());
        assert!(window.try_find(QUIT.as_str()).is_none());
        window.press("enter", cx);
        window.click("clean", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(OPEN_SETTINGS)]);
    assert_eq!(session.height(cx), 332.);
}

#[gpui_kit::test]
async fn marked_input_does_not_select_or_run_a_command(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        let field = session.panel.read(cx).input.clone();
        let bounds = window.find("panel-search").bounds();
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, field.clone()), window);
        ime.compose_text(None, "zhuti", Some(5..5), cx);
        assert!(ime.marked_text_range(cx).is_some());
        window.press("down", cx);
        window.press("enter", cx);
        assert_eq!(window.find(OPEN_SETTINGS.as_str()).selected(), Some(true));
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, field), window);
        ime.commit_text("主题", cx);
        assert!(ime.marked_text_range(cx).is_none());
    });
    assert!(session.events.borrow().is_empty());
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(TOGGLE_THEME.as_str()).selected(), Some(true));
        window.press("enter", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(TOGGLE_THEME)]);
}

#[gpui_kit::test]
async fn selection_and_control_geometry_survive_theme_changes(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| window.press("down", cx));
    for mode in [Mode::Light, Mode::Dark] {
        for accent in Accent::ALL {
            cx.update(|cx| {
                Appearance::default()
                    .with_mode(mode)
                    .with_accent(accent)
                    .install(cx)
            });
            session.frame(cx, |window, _| {
                let search = window.find("panel-search");
                let chosen = window.find(TOGGLE_THEME.as_str());
                let top = window.find(OPEN_SETTINGS.as_str()).bounds();
                let middle = chosen.bounds();
                let guide = window.find(OPEN_GUIDE.as_str()).bounds();
                let bottom = window.find(QUIT.as_str()).bounds();
                assert_eq!(search.focused(), Some(true));
                assert_eq!(chosen.selected(), Some(true));
                assert_eq!(search.bounds().left(), top.left());
                assert_eq!(top.size, middle.size);
                assert_eq!(middle.size, guide.size);
                assert_eq!(middle.size, bottom.size);
                assert_eq!(top.size.height, px(48.));
                let gap = middle.top() - top.bottom();
                assert_eq!(gap, guide.top() - middle.bottom());
                assert_eq!(gap, bottom.top() - guide.bottom());
                assert!(bottom.bottom() <= px(280.));
            });
        }
    }
}

#[test]
fn catalog_icons_are_shipped_with_the_application() {
    for command in Catalog::builtins().entries() {
        let path = format!("icons/{}.svg", command.icon());
        assert!(LexiftAssets.load(&path).unwrap().is_some(), "{path}");
    }
}

#[gpui_kit::test]
async fn field_and_commands_share_a_text_column_at_both_scales(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    for scale in [1., 1.25] {
        cx.simulate_window_scale_factor_change(session.window, scale);
        session.frame(cx, |window, _| {
            let field = window.find("input-state").bounds();
            for id in [OPEN_SETTINGS, TOGGLE_THEME, OPEN_GUIDE, QUIT] {
                let label = window.within(id.as_str()).find("command-label");
                assert_eq!(field.left(), label.bounds().left());
            }
        });
    }
}

#[gpui_kit::test]
async fn clicking_the_hints_does_not_disable_search_or_escape(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        let footer = gpui_kit::point(px(270.), px(310.));
        window.pointer_down(footer, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(footer, gpui_kit::MouseButton::Left, cx);
        assert_eq!(window.find("panel-search").focused(), Some(true));
        window.press("tab", cx);
        assert_eq!(window.find("panel-search").focused(), Some(true));
        window.press("escape", cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Dismiss]);
}

#[gpui_kit::test]
async fn two_releases_in_one_gesture_submit_once_but_a_new_click_still_runs(
    cx: &mut TestAppContext,
) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |w, cx| w.double_click(TOGGLE_THEME.as_str(), cx));
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(TOGGLE_THEME)]);
    session.frame(cx, |w, cx| {
        assert_eq!(w.find("panel-search").focused(), Some(true));
        w.click(TOGGLE_THEME.as_str(), cx);
    });
    assert_eq!(*session.events.borrow(), [PanelEvent::Run(TOGGLE_THEME); 2]);
}

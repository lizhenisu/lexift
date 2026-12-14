use super::*;
use gpui_kit::{
    AnyWindowHandle, AppContext, ElementInputHandler, TestAppContext,
    base::Root,
    px, size,
    test::{TestInput, TestWindowExt},
};
use lexift_ui::{Accent, Mode};
use std::{cell::RefCell, rc::Rc};

const SWITCH: &str = "panel-show-recent";
const FIELD: &str = "panel-recent-limit";

struct Host {
    editor: Entity<PanelPreferences>,
    visible: bool,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w_full()
            .gap_4()
            .when(self.visible, |page| page.child(self.editor.clone()))
            .child(
                Button::new("other-page")
                    .label("Other page")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.visible = !this.visible;
                        cx.notify();
                    })),
            )
    }
}

struct Fixture {
    window: AnyWindowHandle,
    editor: Entity<PanelPreferences>,
    events: Rc<RefCell<Vec<PanelEvent>>>,
}

impl Fixture {
    fn open(cx: &mut TestAppContext, status: PanelStatus) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init(cx);
            Appearance::default().install(cx);
            cx.set_global(status);
        });
        let events = Rc::new(RefCell::new(Vec::new()));
        let output = events.clone();
        let mut component = None;
        let window = cx.open_window(size(px(440.), px(360.)), |window, cx| {
            let editor = cx.new(|cx| PanelPreferences::new(window, cx));
            component = Some(editor.clone());
            App::subscribe(cx, &editor, move |_, event, _| {
                output.borrow_mut().push(*event)
            })
            .detach();
            let host = cx.new(|_| Host {
                editor,
                visible: true,
            });
            // GPUI only dispatches blur on transitions from an active window.
            // Test windows start inactive even when a node has keyboard focus.
            window.activate_window();
            Root::new(host, window, cx)
        });
        cx.run_until_parked();
        Self {
            window: window.into(),
            editor: component.unwrap(),
            events,
        }
    }

    fn frame(&self, cx: &mut TestAppContext, assert: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            assert(window, cx);
        })
        .unwrap();
    }

    fn type_count(&self, text: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| {
            window.click(FIELD, cx);
            window.press("ctrl-a", cx);
            if text.is_empty() {
                window.press("backspace", cx);
            } else {
                window.input(text, cx);
            }
        });
    }

    fn draft(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.editor.read(cx).has_draft())
    }
}

#[test]
fn accept_only_whole_counts_in_range() {
    for text in ["", " ", "0", "-1", "21", "1.2", "+3", "２１", "25a", "256"] {
        assert_eq!(parse_limit(text), None, "{text}");
    }
    for (text, value) in [("１", 1), (" 05 ", 5), ("20", 20), ("１9", 19)] {
        assert_eq!(parse_limit(text), Some(value));
    }
}

#[gpui_kit::test]
fn typed_count_saves_once_on_enter_and_only_after_editing(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.type_count("", cx);
    ui.frame(cx, |window, cx| {
        assert!(window.try_find("panel-limit-error").is_none());
        window.input("１", cx);
    });
    assert!(ui.draft(cx));
    assert!(ui.events.borrow().is_empty());
    ui.frame(cx, |window, cx| {
        window.input("２", cx);
        window.press("enter", cx);
        window.press("enter", cx);
    });
    let edit = PanelEvent::RecentLimit(12);
    assert_eq!(*ui.events.borrow(), [edit]);
    cx.set_global(PanelStatus::default().with_busy(Some(edit)));
    ui.frame(cx, |window, cx| {
        window.press("enter", cx);
        window.press("tab", cx);
    });
    assert_eq!(*ui.events.borrow(), [edit]);
    cx.set_global(PanelStatus::new(true, 12));
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(FIELD).value(), Some("12"));
    });
    assert!(!ui.draft(cx));
}

#[gpui_kit::test]
fn invalid_text_and_escape_never_change_the_saved_count(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::new(true, 7));
    for text in ["", "0", "21", "3.5", "x"] {
        ui.type_count(text, cx);
        ui.frame(cx, |window, cx| {
            assert!(window.try_find("panel-limit-error").is_none());
            window.press("enter", cx);
        });
        assert!(ui.draft(cx));
        ui.frame(cx, |window, cx| {
            assert!(window.find("panel-limit-error").visible());
            assert!(window.try_find("panel-retry").is_none());
            window.press("escape", cx);
        });
        ui.frame(cx, |window, _| {
            assert_eq!(window.find(FIELD).value(), Some("7"));
            assert!(window.try_find("panel-limit-error").is_none());
        });
        assert!(!ui.draft(cx));
    }
    ui.type_count("007", cx);
    ui.frame(cx, |window, cx| window.press("enter", cx));
    assert!(!ui.draft(cx));
    assert!(ui.events.borrow().is_empty());
}

#[gpui_kit::test]
fn tab_commits_and_an_explicit_retry_preserves_the_failed_text(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.type_count("０９", cx);
    ui.frame(cx, |window, cx| {
        assert!(window.is_window_active());
        assert_eq!(window.find(FIELD).focused(), Some(true));
        window.press("tab", cx);
    });
    ui.frame(cx, |window, _| {
        assert_eq!(window.find("other-page").focused(), Some(true));
    });
    let edit = PanelEvent::RecentLimit(9);
    assert_eq!(*ui.events.borrow(), [edit]);
    cx.set_global(PanelStatus::default().with_error(Some(edit)));
    assert!(ui.draft(cx));
    ui.frame(cx, |window, cx| {
        assert_eq!(window.find(FIELD).value(), Some("０９"));
        assert!(window.find("panel-limit-error").visible());
        window.click(FIELD, cx);
        window.press("tab", cx);
    });
    assert_eq!(*ui.events.borrow(), [edit]);
    ui.frame(cx, |window, cx| window.click("panel-retry", cx));
    assert_eq!(*ui.events.borrow(), [edit, edit]);
    cx.set_global(PanelStatus::new(true, 9));
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(FIELD).value(), Some("9"));
        assert_eq!(window.find(FIELD).focused(), Some(true));
        assert!(window.try_find("panel-limit-error").is_none());
        assert!(window.try_find("panel-retry").is_none());
    });
    assert!(!ui.draft(cx));
}

#[gpui_kit::test]
fn keyboard_toggle_retries_a_failed_write_and_hides_the_inactive_field(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.frame(cx, |window, cx| {
        window.press("tab", cx);
        let switch = window.find(SWITCH);
        assert_eq!(switch.role(), Some(Role::Switch));
        assert_eq!(switch.checked(), Some(true));
        assert_eq!(switch.focused(), Some(true));
        window.press("space", cx);
    });
    let edit = PanelEvent::ShowRecent(false);
    assert_eq!(*ui.events.borrow(), [edit]);
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(SWITCH).checked(), Some(false));
        assert!(window.try_find(FIELD).is_none());
    });
    cx.set_global(PanelStatus::default().with_error(Some(edit)));
    ui.frame(cx, |window, cx| {
        assert_eq!(window.find(SWITCH).checked(), Some(true));
        assert!(window.find("panel-show-error").visible());
        window.click("panel-retry", cx);
    });
    assert_eq!(*ui.events.borrow(), [edit, edit]);
    cx.set_global(PanelStatus::new(false, 5));
    ui.frame(cx, |window, cx| {
        assert!(window.try_find(FIELD).is_none());
        assert!(window.try_find("panel-show-error").is_none());
        window.click("panel-show-label", cx);
    });
    assert_eq!(
        *ui.events.borrow(),
        [edit, edit, PanelEvent::ShowRecent(true)]
    );
}

#[gpui_kit::test]
fn activating_retry_returns_keyboard_focus_to_the_switch(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.frame(cx, |window, cx| {
        window.press("tab", cx);
        window.press("space", cx);
    });
    let edit = PanelEvent::ShowRecent(false);
    cx.set_global(PanelStatus::default().with_error(Some(edit)));
    ui.frame(cx, |window, cx| {
        window.press("tab", cx);
        assert_eq!(window.find("panel-retry").focused(), Some(true));
        window.press("enter", cx);
    });
    cx.set_global(PanelStatus::default().with_busy(Some(edit)));
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(SWITCH).focused(), Some(true));
        assert!(window.try_find("panel-retry").is_none());
    });
    cx.set_global(PanelStatus::new(false, 5));
    ui.frame(cx, |window, cx| {
        assert_eq!(window.find(SWITCH).focused(), Some(true));
        window.press("space", cx);
    });
    assert_eq!(
        *ui.events.borrow(),
        [edit, edit, PanelEvent::ShowRecent(true)]
    );
}

#[gpui_kit::test]
fn page_changes_preserve_invalid_draft_and_reset_discards_it(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::new(true, 8));
    ui.type_count("99", cx);
    ui.frame(cx, |window, cx| {
        window.press("enter", cx);
        window.click("other-page", cx);
    });
    assert!(ui.draft(cx));
    cx.update(|cx| {
        Appearance::default()
            .with_language(Language::SimplifiedChinese)
            .with_mode(Mode::Dark)
            .install(cx);
    });
    ui.frame(cx, |window, cx| {
        assert!(window.try_find(FIELD).is_none());
        window.click("other-page", cx);
    });
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(FIELD).value(), Some("99"));
        assert_eq!(window.find(FIELD).label(), Some("显示条数"));
        assert_eq!(
            window.find("panel-limit-error").label(),
            Some("请输入 1 到 20 之间的整数。")
        );
    });
    cx.set_global(PanelStatus::default());
    ui.frame(cx, |window, cx| {
        ui.editor.update(cx, |this, cx| this.discard(window, cx));
    });
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(FIELD).value(), Some("5"));
        assert!(window.try_find("panel-limit-error").is_none());
    });
    assert!(!ui.draft(cx));
    assert!(ui.events.borrow().is_empty());
}

#[gpui_kit::test]
fn rapid_blur_and_toggle_complete_independently(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.type_count("17", cx);
    ui.frame(cx, |window, cx| window.click(SWITCH, cx));
    let change = PanelEvent::RecentLimit(17);
    let hide = PanelEvent::ShowRecent(false);
    assert_eq!(*ui.events.borrow(), [change, hide]);
    cx.set_global(PanelStatus::default().with_busy(Some(change)));
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(SWITCH).checked(), Some(false));
        assert!(window.try_find(FIELD).is_none());
    });
    cx.set_global(PanelStatus::new(true, 17).with_busy(Some(hide)));
    cx.set_global(PanelStatus::new(true, 17).with_error(Some(hide)));
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(FIELD).value(), Some("17"));
        assert!(window.find("panel-show-error").visible());
    });
    assert!(!ui.draft(cx));
    assert_eq!(*ui.events.borrow(), [change, hide]);
}

#[gpui_kit::test]
fn invalid_fast_submission_keeps_the_error_and_a_hidden_draft_can_be_restored(
    cx: &mut TestAppContext,
) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.frame(cx, |window, cx| {
        window.click(FIELD, cx);
        window.press("ctrl-a", cx);
        window.input("99", cx);
        window.press("enter", cx);
    });
    ui.frame(cx, |window, cx| {
        assert!(window.find("panel-limit-error").visible());
        window.click(SWITCH, cx);
    });
    cx.set_global(PanelStatus::new(false, 5));
    assert!(ui.draft(cx));
    ui.frame(cx, |window, cx| window.click(SWITCH, cx));
    cx.set_global(PanelStatus::new(true, 5));
    ui.frame(cx, |window, cx| {
        assert_eq!(window.find(FIELD).value(), Some("99"));
        assert!(window.find("panel-limit-error").visible());
        window.click(FIELD, cx);
        window.press("escape", cx);
    });
    assert_eq!(
        *ui.events.borrow(),
        [PanelEvent::ShowRecent(false), PanelEvent::ShowRecent(true)]
    );
    assert!(!ui.draft(cx));
}

#[gpui_kit::test]
fn blur_on_page_change_submits_a_valid_draft_once(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.type_count("16", cx);
    ui.frame(cx, |window, cx| window.click("other-page", cx));
    ui.frame(cx, |window, _| assert!(window.try_find(FIELD).is_none()));
    assert_eq!(*ui.events.borrow(), [PanelEvent::RecentLimit(16)]);
    cx.set_global(PanelStatus::new(true, 16));
    ui.frame(cx, |window, cx| window.click("other-page", cx));
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(FIELD).value(), Some("16"))
    });
}

#[gpui_kit::test]
fn narrow_layout_keeps_bilingual_controls_and_retry_visible(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.type_count("11", cx);
    ui.frame(cx, |window, cx| window.press("enter", cx));
    cx.set_global(PanelStatus::default().with_error(Some(PanelEvent::RecentLimit(11))));
    for (language, scale) in [
        (Language::English, 1.),
        (Language::SimplifiedChinese, 1.25),
        (Language::English, 1.25),
        (Language::SimplifiedChinese, 1.),
    ] {
        cx.simulate_window_scale_factor_change(ui.window, scale);
        for mode in [Mode::Light, Mode::Dark] {
            for accent in Accent::ALL {
                cx.update(|cx| {
                    Appearance::default()
                        .with_mode(mode)
                        .with_language(language)
                        .with_accent(accent)
                        .install(cx)
                });
                ui.frame(cx, |window, _| {
                    assert_eq!(
                        window.find(SWITCH).label(),
                        Some(language.text("显示最近使用的命令", "Show recently used commands"))
                    );
                    assert_eq!(window.find(FIELD).value(), Some("11"));
                    let toggle = window.find(SWITCH).bounds();
                    let number = window.find(FIELD).bounds();
                    assert!(toggle.left() > window.find("panel-show-label").bounds().right());
                    assert!(number.top() > toggle.bottom());
                    for id in [SWITCH, FIELD, "panel-limit-error", "panel-retry"] {
                        let item = window.find(id);
                        let rect = item.bounds();
                        assert!(
                            item.visible() && rect.left() >= px(0.) && rect.right() <= px(440.)
                        );
                        assert!(rect.bottom() <= px(360.));
                    }
                });
            }
        }
    }
}

#[gpui_kit::test]
fn composing_digits_are_not_saved_until_committed(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.type_count("", cx);
    ui.frame(cx, |window, cx| {
        let field = ui.editor.read(cx).field.clone();
        let bounds = window.find(FIELD).bounds();
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, field.clone()), window);
        ime.compose_text(None, "16", Some(2..2), cx);
        assert!(ime.marked_text_range(cx).is_some());
        window.press("enter", cx);
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, field), window);
        ime.commit_text("１６", cx);
        assert!(ime.marked_text_range(cx).is_none());
    });
    assert!(ui.events.borrow().is_empty());
    ui.frame(cx, |window, cx| window.press("enter", cx));
    assert_eq!(*ui.events.borrow(), [PanelEvent::RecentLimit(16)]);
}

#[gpui_kit::test]
fn opening_a_discard_dialog_does_not_commit_the_draft(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    ui.type_count("15", cx);
    ui.frame(cx, |window, cx| {
        window.open_alert_dialog(cx, |dialog, _, _| {
            dialog.confirm().title("Discard unsaved changes?")
        });
    });
    ui.frame(cx, |window, cx| {
        assert!(window.has_active_dialog(cx));
        assert_eq!(window.find(FIELD).focused(), Some(false));
    });
    assert!(ui.draft(cx));
    assert!(ui.events.borrow().is_empty());
    ui.frame(cx, |window, cx| window.close_dialog(cx));
    ui.frame(cx, |window, _| {
        assert_eq!(window.find(FIELD).value(), Some("15"))
    });
    assert!(ui.events.borrow().is_empty());
}

#[gpui_kit::test]
fn releasing_the_window_drops_the_editor_and_its_input(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, PanelStatus::default());
    let editor = ui.editor.downgrade();
    let field = cx.update(|cx| ui.editor.read(cx).field.downgrade());
    ui.type_count("21", cx);
    let mut platform = gpui_kit::VisualTestContext::from_window(ui.window, cx);
    ui.frame(cx, |window, _| window.remove_window());
    drop(ui);
    cx.run_until_parked();
    assert!(editor.upgrade().is_none());
    // The headless platform holds its own TestWindow and platform IME
    // handler until explicitly told that the closed window lost activation.
    platform.deactivate_window();
    drop(platform);
    cx.run_until_parked();
    cx.set_global(PanelStatus::new(false, 20));
    assert!(field.upgrade().is_none());
}

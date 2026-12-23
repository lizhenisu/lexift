use super::{
    Appearance, CaptureChange, CaptureSettings, CaptureStatus, CornerRadius, EntryMode, Language,
    Mode, Prefix,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, ElementInputHandler, Entity, MouseButton, TestAppContext,
    Window,
    base::Root,
    point, px, size,
    test::{TestEventExt, TestInput, TestQueryExt, TestWindowExt},
};
use std::{cell::RefCell, rc::Rc};

mod reading;

const INPUT: &str = "capture-prefix";
const EXAMPLE: &str = "capture-prefix-example";
const SAVE: &str = "capture-prefix-save";
const DEFAULT: &str = "capture-prefix-default";

struct Fixture {
    handle: AnyWindowHandle,
    view: Entity<CaptureSettings>,
    events: Rc<RefCell<Vec<CaptureChange>>>,
}

impl Fixture {
    fn open(cx: &mut TestAppContext) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx);
            cx.set_global(CaptureStatus::default());
        });
        let mut view = None;
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = events.clone();
        let handle = cx.open_window(size(px(456.), px(400.)), |window, cx| {
            let page = cx.new(|cx| CaptureSettings::new(window, cx));
            view = Some(page.clone());
            App::subscribe(cx, &page, move |_, event, _| {
                seen.borrow_mut().push(event.clone())
            })
            .detach();
            window.activate_window();
            Root::new(page, window, cx)
        });
        cx.run_until_parked();
        Self {
            handle: handle.into(),
            view: view.unwrap(),
            events,
        }
    }

    fn frame(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.handle, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.click(id.to_owned(), cx));
    }

    fn tab(&self, label: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| {
            let at = window.find_by_label(label).bounds().center();
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
    }

    fn press(&self, key: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.press(key, cx));
    }

    fn input(&self, value: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| {
            window.click(INPUT, cx);
            window.press("ctrl-a", cx);
            if value.is_empty() {
                window.press("backspace", cx);
            } else {
                window.input(value, cx);
            }
        });
    }

    fn status(&self, cx: &mut TestAppContext, update: impl FnOnce(&mut CaptureStatus)) {
        cx.update(|cx| {
            let mut status = cx.global::<CaptureStatus>().clone();
            update(&mut status);
            cx.set_global(status);
        });
        cx.run_until_parked();
    }

    fn dirty(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.view.read(cx).has_draft(cx))
    }

    #[track_caller]
    fn expect(&self, events: &[CaptureChange]) {
        let radii: Vec<_> = self
            .events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                CaptureChange::PolygonRadius(r) => Some(r.get()),
                _ => None,
            })
            .collect();
        assert!(
            self.events.borrow().as_slice() == events,
            "received {} requests, radii {radii:?}",
            self.events.borrow().len()
        );
        self.events.borrow_mut().clear();
    }
}

#[test]
fn auto_save_first_selects_a_directory() {
    let mut status = CaptureStatus::default();
    let first = CaptureChange::ChooseDirectory {
        enable_auto_save: true,
    };
    assert!(!status.accepts(&CaptureChange::AutoSave(true)));
    assert!(status.accepts(&first));
    status.busy = Some(first.clone());
    assert!(!status.accepts(&first));
    assert!(!status.accepts(&CaptureChange::PinCopy(true)));
    status.busy = None;
    status.saved.directory = Some("folder".into());
    assert!(!status.accepts(&first));
    assert!(status.accepts(&CaptureChange::AutoSave(true)));
}

#[gpui_kit::test]
fn explicit_prefix_submission_preserves_failed_input_then_normalizes_once(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find(EXAMPLE).label(),
            Some("Example  Lexift-20261122-143052.png")
        );
        assert_eq!(window.find(DEFAULT).disabled(), Some(true));
        assert_eq!(window.find(SAVE).disabled(), Some(true));
    });
    f.input("  文件 2.0  ", cx);
    f.press("tab", cx);
    f.expect(&[]);
    assert!(f.dirty(cx));
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find(EXAMPLE).label(),
            Some("Example  文件 2.0-20261122-143052.png")
        )
    });
    let prefix = Prefix::parse("文件 2.0").unwrap();
    let event = CaptureChange::Prefix(prefix.clone());
    f.click(INPUT, cx);
    f.press("enter", cx);
    f.expect(std::slice::from_ref(&event));
    f.status(cx, |s| s.busy = Some(event.clone()));
    f.press("enter", cx);
    f.frame(cx, |window, _| {
        for id in [DEFAULT, SAVE, "capture-directory", "capture-auto-save"] {
            assert_eq!(window.find(id).disabled(), Some(true));
        }
    });
    f.status(cx, |s| {
        s.busy = None;
        s.error = Some(event.clone())
    });
    f.frame(cx, |window, _| {
        assert!(window.find("capture-error").visible());
        assert_eq!(window.find(INPUT).value(), Some("  文件 2.0  "));
    });
    f.click(SAVE, cx);
    f.expect(&[event]);
    f.status(cx, |s| {
        s.error = None;
        s.saved.prefix = prefix
    });
    assert!(!f.dirty(cx));
    f.frame(cx, |window, _| {
        assert_eq!(window.find(INPUT).value(), Some("文件 2.0"))
    });
    f.click(DEFAULT, cx);
    assert!(f.dirty(cx));
    f.expect(&[]);
    f.click(SAVE, cx);
    f.expect(&[CaptureChange::Prefix(Prefix::default())]);
}

#[gpui_kit::test]
fn invalid_names_are_not_emitted_and_escape_or_discard_restores_saved_value(
    cx: &mut TestAppContext,
) {
    let f = Fixture::open(cx);
    for text in [
        "",
        "  ",
        "a.",
        "path\\part",
        "../item",
        "COM1.device",
        &"图".repeat(33),
    ] {
        f.input(text, cx);
        f.frame(cx, |window, _| {
            assert_eq!(window.find(SAVE).disabled(), Some(true));
            assert_eq!(
                window.find(EXAMPLE).label(),
                Some("Enter 1 to 32 characters valid in a Windows file name.")
            );
        });
        f.press("enter", cx);
        assert!(f.dirty(cx));
        f.press("escape", cx);
        assert!(!f.dirty(cx));
    }
    f.input("   Lexift   ", cx);
    f.press("enter", cx);
    assert!(!f.dirty(cx));
    f.input(&"图".repeat(32), cx);
    f.frame(cx, |window, cx| {
        assert!(!window.find(SAVE).disabled().unwrap_or(false));
        f.view.update(cx, |s, cx| s.discard(window, cx));
    });
    f.expect(&[]);
    assert!(!f.dirty(cx));
}

#[gpui_kit::test]
fn composing_a_prefix_does_not_submit_the_candidate(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    f.input("", cx);
    f.frame(cx, |window, cx| {
        let input = f.view.read(cx).input.clone();
        let bounds = window.find(INPUT).bounds();
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, input.clone()), window);
        ime.compose_text(None, "wen", Some(3..3), cx);
        assert!(ime.marked_text_range(cx).is_some());
        window.press("enter", cx);
        let mut ime = TestInput::new(ElementInputHandler::new(bounds, input), window);
        ime.commit_text("文", cx);
        assert!(ime.marked_text_range(cx).is_none());
    });
    f.expect(&[]);
    f.press("enter", cx);
    f.expect(&[CaptureChange::Prefix(Prefix::parse("文").unwrap())]);
}

#[gpui_kit::test]
fn cancellation_does_not_enable_auto_save_and_retry_is_explicit(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    let first = CaptureChange::ChooseDirectory {
        enable_auto_save: true,
    };
    f.click("capture-auto-save", cx);
    f.expect(std::slice::from_ref(&first));
    f.status(cx, |s| s.busy = Some(first));
    f.status(cx, |s| s.busy = None);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("capture-auto-save").checked(), Some(false));
        assert!(window.try_find("capture-error").is_none());
    });
    let folder = CaptureChange::ChooseDirectory {
        enable_auto_save: false,
    };
    f.click("capture-directory", cx);
    f.status(cx, |s| s.error = Some(folder.clone()));
    f.click("capture-retry", cx);
    f.expect(&[folder.clone(), folder]);
    f.status(cx, |s| {
        s.error = None;
        s.saved.directory = Some("folder".into())
    });
    f.click("capture-auto-save", cx);
    f.click("capture-pin-copy", cx);
    f.expect(&[CaptureChange::AutoSave(true), CaptureChange::PinCopy(true)]);
}

#[gpui_kit::test]
fn changing_language_page_and_other_values_keeps_the_prefix(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    f.input("报告", cx);
    f.tab("Selection", cx);
    f.status(cx, |s| s.saved.ask_mode = false);
    f.frame(cx, |window, cx| {
        assert_eq!(window.find("capture-ask-mode").checked(), Some(false));
        f.view.update(cx, |view, cx| view.left_page(window, cx));
    });
    cx.update(|cx| {
        Appearance::default()
            .with_mode(lexift_ui::Mode::Dark)
            .with_language(Language::SimplifiedChinese)
            .install(cx)
    });
    cx.run_until_parked();
    f.tab("复制与保存", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find(INPUT).value(), Some("报告"));
        assert_eq!(window.find(INPUT).label(), Some("文件名前缀"));
        for id in [
            DEFAULT,
            SAVE,
            INPUT,
            "capture-directory",
            "capture-pin-copy",
            "capture-auto-save",
        ] {
            let item = window.find(id);
            assert!(item.visible() && item.bounds().right() <= px(456.));
        }
    });
    f.status(cx, |s| s.saved.prefix = Prefix::parse("其他").unwrap());
    assert!(f.dirty(cx));
    f.click(INPUT, cx);
    f.press("escape", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find(INPUT).value(), Some("其他"))
    });
    f.expect(&[]);
}

#[gpui_kit::test]
fn both_pickers_and_all_confirmations_emit_their_domain_values(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    f.tab("Selection", cx);
    f.click("capture-mode", cx);
    f.press("down", cx);
    f.press("enter", cx);
    f.click("capture-ask-mode", cx);
    f.click("capture-confirm-pin", cx);
    f.expect(&[
        CaptureChange::DefaultMode(Mode::Freehand),
        CaptureChange::AskMode(false),
        CaptureChange::ConfirmSmallPin(false),
    ]);
    f.tab("Scrolling", cx);
    f.click("capture-entry", cx);
    f.press("down", cx);
    f.press("enter", cx);
    f.click("capture-shortcuts", cx);
    f.click("capture-auto-trim", cx);
    f.click("capture-confirm-clear", cx);
    f.expect(&[
        CaptureChange::Entry(EntryMode::Horizontal),
        CaptureChange::Shortcuts(false),
        CaptureChange::AutoTrim(true),
        CaptureChange::ConfirmClearLong(false),
    ]);
}

#[gpui_kit::test]
fn polygon_drag_releases_once_and_failed_keyboard_change_reverts(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    f.tab("Selection", cx);
    f.frame(cx, |window, cx| {
        assert_eq!(window.find("capture-radius-value").label(), Some("5 px"));
        let bounds = window.find("capture-radius").bounds();
        let at = point(bounds.right() - px(10.), bounds.center().y);
        window.drag(bounds.center(), at, cx);
    });
    let maximum = CaptureChange::PolygonRadius(CornerRadius::new(10));
    f.expect(&[maximum]);
    f.status(cx, |s| s.saved.polygon_radius = CornerRadius::new(10));
    f.frame(cx, |window, cx| {
        // A drag does not move keyboard focus to the track. Tab to the
        // slider's actual focusable accessibility node before using arrows.
        for _ in 0..7 {
            if window.find_by_label("Polygon corner radius").focused() == Some(true) {
                break;
            }
            window.press("tab", cx);
        }
        assert_eq!(
            window.find_by_label("Polygon corner radius").focused(),
            Some(true)
        );
    });
    f.press("left", cx);
    let edit = CaptureChange::PolygonRadius(CornerRadius::new(9));
    f.expect(std::slice::from_ref(&edit));
    f.status(cx, |s| s.error = Some(edit.clone()));
    f.frame(cx, |window, _| {
        assert_eq!(window.find("capture-radius-value").label(), Some("10 px"))
    });
    f.click("capture-retry", cx);
    f.expect(&[edit]);
}

#[gpui_kit::test]
fn keyboard_can_reach_each_section_and_full_width_controls_fit(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    f.press("tab", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find_by_label("Copy & save").focused(), Some(true))
    });
    f.press("right", cx);
    f.press("enter", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find_by_label("Selection").focused(), Some(true));
        for id in [
            "capture-mode",
            "capture-radius",
            "capture-confirm-pin",
            "capture-ask-mode",
        ] {
            let item = window.find(id);
            assert!(item.visible() && item.bounds().right() <= px(456.));
        }
    });
    f.press("right", cx);
    f.press("space", cx);
    f.status(cx, |s| s.saved.shortcuts = false);
    f.frame(cx, |window, _| {
        assert_eq!(window.find_by_label("Scrolling").focused(), Some(true));
        for id in [
            "capture-entry",
            "capture-auto-trim",
            "capture-confirm-clear",
            "capture-shortcuts",
        ] {
            let item = window.find(id);
            assert!(item.visible() && item.bounds().right() <= px(456.));
        }
    });
    f.expect(&[]);
}

#[gpui_kit::test]
fn old_prefix_error_cannot_save_an_earlier_draft(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    f.input("One", cx);
    f.click(SAVE, cx);
    let first = CaptureChange::Prefix(Prefix::parse("One").unwrap());
    f.expect(std::slice::from_ref(&first));
    f.status(cx, |s| s.error = Some(first));
    f.input("Two", cx);
    f.frame(cx, |window, _| {
        assert!(window.try_find("capture-error").is_none());
        assert!(window.try_find("capture-retry").is_none());
    });
    f.press("enter", cx);
    f.expect(&[CaptureChange::Prefix(Prefix::parse("Two").unwrap())]);
}

#[gpui_kit::test]
fn retiring_a_page_releases_input_slider_and_both_picker_subscriptions(cx: &mut TestAppContext) {
    let f = Fixture::open(cx);
    let view = f.view.downgrade();
    let (field, slider, mode, entry) = cx.update(|cx| {
        let page = f.view.read(cx);
        (
            page.input.downgrade(),
            page.slider.downgrade(),
            page.mode.state.downgrade(),
            page.entry.state.downgrade(),
        )
    });
    f.tab("Selection", cx);
    f.click("capture-mode", cx);
    f.press("escape", cx);
    f.tab("Copy & save", cx);
    f.input("草稿", cx);
    let mut platform = gpui_kit::VisualTestContext::from_window(f.handle, cx);
    f.frame(cx, |window, _| window.remove_window());
    drop(f);
    cx.run_until_parked();
    assert!(view.upgrade().is_none());
    platform.deactivate_window();
    drop(platform);
    cx.run_until_parked();
    cx.set_global(CaptureStatus::default());
    assert!(field.upgrade().is_none());
    assert!(slider.upgrade().is_none());
    assert!(mode.upgrade().is_none());
    assert!(entry.upgrade().is_none());
}

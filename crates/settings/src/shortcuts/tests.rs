use super::{ShortcutError, ShortcutEvent, ShortcutStatus, Shortcuts};
use crate::OpenPanel;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, TestAppContext, Window,
    base::Root,
    component::button::Button,
    div, px, size,
    test::{TestEventExt, TestWindowExt},
};
use lexift_commands::Hotkey;
use lexift_ui::{Appearance, Language, Mode};
use std::{cell::RefCell, rc::Rc};

// Place the production editor within the same Ctrl+K action scope as Settings.
// Route requests into an observable queue so each test controls completion.
struct Host {
    editor: Entity<Shortcuts>,
    opened: usize,
}
impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .key_context("LexiftSettings")
            .on_action(cx.listener(|this, _: &OpenPanel, _, _| this.opened += 1))
            .child(self.editor.clone())
            .child(
                Button::new("next-setting")
                    .label("Next")
                    .on_click(|_, _, _| {}),
            )
    }
}

struct Fixture {
    window: AnyWindowHandle,
    host: Entity<Host>,
    events: Rc<RefCell<Vec<ShortcutEvent>>>,
}

fn ready(key: Hotkey) -> ShortcutStatus {
    ShortcutStatus::new(key, Some(key), None, None)
}
fn blocked() -> ShortcutStatus {
    ShortcutStatus::new(
        Hotkey::default(),
        None,
        Some(ShortcutError::Conflict),
        Some(ShortcutError::Tray),
    )
}

impl Fixture {
    fn open(cx: &mut TestAppContext, state: ShortcutStatus) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init(cx);
            Appearance::default().install(cx);
            cx.set_global(state);
        });
        let events = Rc::new(RefCell::new(Vec::new()));
        let output = events.clone();
        let mut host = None;
        let window = cx.open_window(size(px(440.), px(390.)), |window, cx| {
            let editor = cx.new(Shortcuts::new);
            App::subscribe(cx, &editor, move |_, event, _| {
                output.borrow_mut().push(*event)
            })
            .detach();
            let view = cx.new(|_| Host { editor, opened: 0 });
            host = Some(view.clone());
            Root::new(view, window, cx)
        });
        Self {
            window: window.into(),
            host: host.unwrap(),
            events,
        }
    }

    fn frame(&self, cx: &mut TestAppContext, step: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            step(window, cx);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn record_locally_and_require_confirmation_without_dispatching_ctrl_k(cx: &mut TestAppContext) {
    let original = Hotkey::default();
    let next = "Ctrl+K".parse().unwrap();
    let ui = Fixture::open(cx, ready(original));
    ui.frame(cx, |window, cx| {
        window.press("tab", cx);
        assert_eq!(window.find("shortcut-record").focused(), Some(true));
        window.press("enter", cx);
        assert!(window.find("shortcut-listening").visible());
        window.press("ctrl-k", cx);
        assert_eq!(window.find("shortcut-current").value(), Some("Alt+Space"));
        assert_eq!(window.find("shortcut-candidate").value(), Some("Ctrl+K"));
        assert_eq!(window.find("shortcut-apply").focused(), Some(true));
    });
    assert!(ui.events.borrow().is_empty());
    cx.update(|cx| assert_eq!(ui.host.read(cx).opened, 0));
    ui.frame(cx, |window, cx| {
        window.press("enter", cx);
        window.click("shortcut-apply", cx);
        assert_eq!(window.find("shortcut-apply").disabled(), Some(true));
    });
    assert_eq!(*ui.events.borrow(), [ShortcutEvent::Apply(next)]);
    cx.set_global(ready(next));
    ui.frame(cx, |window, cx| {
        assert!(window.try_find("shortcut-candidate").is_none());
        assert_eq!(window.find("shortcut-current").value(), Some("Ctrl+K"));
        window.press("ctrl-k", cx);
    });
    cx.update(|cx| assert_eq!(ui.host.read(cx).opened, 1));
}

#[gpui_kit::test]
fn invalid_and_cancelled_input_never_replaces_the_effective_key(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, ready(Hotkey::default()));
    ui.frame(cx, |window, cx| {
        window.click("shortcut-record", cx);
        window.press("k", cx);
        assert!(
            window
                .find("shortcut-listening")
                .label()
                .unwrap()
                .contains("Ctrl")
        );
        window.press("ctrl-f12", cx);
        assert!(
            window
                .find("shortcut-listening")
                .label()
                .unwrap()
                .contains("reserved")
        );
        window.press("escape", cx);
        assert!(window.try_find("shortcut-listening").is_none());
        window.click("shortcut-record", cx);
        window.press("ctrl-alt-m", cx);
        window.press("escape", cx);
        assert!(window.try_find("shortcut-candidate").is_none());
        assert_eq!(window.find("shortcut-current").value(), Some("Alt+Space"));
        window.press("ctrl-k", cx);
    });
    assert!(ui.events.borrow().is_empty());
    cx.update(|cx| assert_eq!(ui.host.read(cx).opened, 1));
}

#[gpui_kit::test]
fn failed_save_retains_the_old_key_and_retryable_draft(cx: &mut TestAppContext) {
    let old = Hotkey::default();
    let next = "Ctrl+Shift+M".parse().unwrap();
    let ui = Fixture::open(cx, ready(old));
    ui.frame(cx, |window, cx| {
        window.click("shortcut-record", cx);
        window.press("ctrl-shift-m", cx);
        window.click("shortcut-apply", cx);
    });
    for error in [ShortcutError::Conflict, ShortcutError::Storage] {
        cx.set_global(ready(old).with_busy(true));
        ui.frame(cx, |window, _| {
            assert_eq!(window.find("shortcut-apply").disabled(), Some(true));
        });
        cx.set_global(ShortcutStatus::new(old, Some(old), Some(error), None));
        ui.frame(cx, |window, cx| {
            assert_eq!(window.find("shortcut-current").value(), Some("Alt+Space"));
            assert_eq!(
                window.find("shortcut-candidate").value(),
                Some("Ctrl+Shift+M")
            );
            assert_eq!(
                window.find("shortcut-error").label(),
                Some(error.message(Language::English))
            );
            window.click("shortcut-apply", cx);
        });
    }
    assert_eq!(*ui.events.borrow(), [ShortcutEvent::Apply(next); 3]);
    cx.set_global(ready(next));
    ui.frame(cx, |window, _| {
        assert_eq!(
            window.find("shortcut-current").value(),
            Some("Ctrl+Shift+M")
        );
        assert!(window.try_find("shortcut-error").is_none());
    });
}

#[gpui_kit::test]
fn recovery_is_visible_in_both_languages_and_follows_each_entry(cx: &mut TestAppContext) {
    let key = Hotkey::default();
    let ui = Fixture::open(cx, blocked());
    cx.simulate_window_scale_factor_change(ui.window, 1.25);
    for language in [Language::English, Language::SimplifiedChinese] {
        cx.update(|cx| {
            Appearance::default()
                .with_language(language)
                .with_mode(Mode::Dark)
                .install(cx)
        });
        ui.frame(cx, |window, _| {
            for id in [
                "shortcut-recovery",
                "shortcut-error",
                "tray-error",
                "shortcut-retry",
                "shortcut-quit",
            ] {
                let item = window.find(id);
                assert!(item.visible());
                assert!(
                    item.bounds().right() <= px(440.) && item.bounds().bottom() <= px(390.),
                    "{id} {:?} in {:?}",
                    item.bounds(),
                    window.viewport_size()
                );
            }
            assert_eq!(
                window.find("shortcut-error").label(),
                Some(ShortcutError::Conflict.message(language))
            );
        });
    }
    ui.frame(cx, |window, cx| window.click("shortcut-retry", cx));
    assert_eq!(*ui.events.borrow(), [ShortcutEvent::Retry]);
    cx.set_global(ShortcutStatus::new(
        key,
        Some(key),
        None,
        Some(ShortcutError::Tray),
    ));
    ui.frame(cx, |window, _| {
        assert!(window.try_find("shortcut-recovery").is_none());
        assert!(window.try_find("shortcut-quit").is_none());
        assert!(window.try_find("shortcut-error").is_none());
        assert!(window.find("tray-error").visible());
    });
    cx.set_global(ShortcutStatus::new(
        key,
        None,
        Some(ShortcutError::Registration),
        None,
    ));
    ui.frame(cx, |window, _| {
        assert!(window.try_find("tray-error").is_none());
        assert!(window.find("shortcut-error").visible());
        assert!(window.find("shortcut-retry").visible());
    });
    cx.set_global(blocked());
    ui.frame(cx, |window, cx| window.click("shortcut-quit", cx));
    assert_eq!(
        *ui.events.borrow(),
        [ShortcutEvent::Retry, ShortcutEvent::Quit]
    );
}

#[gpui_kit::test]
fn recovery_quit_neither_hides_the_draft_nor_locks_the_editor(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, blocked());
    ui.frame(cx, |window, cx| {
        window.click("shortcut-record", cx);
        window.press("alt-f8", cx);
        assert_eq!(window.find("shortcut-candidate").value(), Some("Alt+F8"));
        window.click("shortcut-quit", cx);
        assert!(ui.host.read(cx).editor.read(cx).has_draft());
        assert_ne!(window.find("shortcut-apply").disabled(), Some(true));
        window.click("shortcut-cancel", cx);
        assert!(!ui.host.read(cx).editor.read(cx).has_draft());
    });
    assert_eq!(*ui.events.borrow(), [ShortcutEvent::Quit]);
}

#[gpui_kit::test]
fn holding_ctrl_k_cannot_trigger_the_window_shortcut_while_recording(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, ready(Hotkey::default()));
    ui.frame(cx, |window, cx| {
        window.click("shortcut-record", cx);
        window.key_down("ctrl-k", false, cx);
        window.key_down("ctrl-k", true, cx);
        window.key_up("ctrl-k", cx);
        assert_eq!(window.find("shortcut-candidate").value(), Some("Ctrl+K"));
    });
    cx.update(|cx| assert_eq!(ui.host.read(cx).opened, 0));
    assert!(ui.events.borrow().is_empty());
}

#[gpui_kit::test]
fn long_key_names_do_not_displace_controls_beyond_narrow_windows(cx: &mut TestAppContext) {
    let key = "Ctrl+Alt+Shift+Win+PageDown".parse().unwrap();
    let ui = Fixture::open(cx, ready(key));
    for scale in [1., 1.25] {
        cx.simulate_window_scale_factor_change(ui.window, scale);
        ui.frame(cx, |window, cx| {
            let current = window.find("shortcut-current").bounds();
            let record = window.find("shortcut-record").bounds();
            assert!(
                current.right() < record.left() && record.right() <= px(440.),
                "{current:?} {record:?}"
            );
            window.click("shortcut-record", cx);
            window.press("ctrl-alt-shift-win-backspace", cx);
            let draft = window.find("shortcut-candidate").bounds();
            let cancel = window.find("shortcut-cancel").bounds();
            let apply = window.find("shortcut-apply").bounds();
            assert!(
                draft.right() < cancel.left()
                    && cancel.right() < apply.left()
                    && apply.right() <= px(440.),
                "{draft:?} {cancel:?} {apply:?}"
            );
            window.click("shortcut-cancel", cx);
        });
    }
}

#[gpui_kit::test]
fn closing_a_recording_editor_releases_its_window_and_interceptor(cx: &mut TestAppContext) {
    let ui = Fixture::open(cx, ready(Hotkey::default()));
    let weak = cx.update(|cx| ui.host.read(cx).editor.downgrade());
    ui.frame(cx, |window, cx| {
        window.click("shortcut-record", cx);
        assert!(window.find("shortcut-listening").visible());
        window.remove_window();
    });
    drop(ui);
    cx.run_until_parked();
    // GPUI retires the host and its child on the next effect flush.
    cx.update(|_| {});
    assert!(weak.upgrade().is_none());
}

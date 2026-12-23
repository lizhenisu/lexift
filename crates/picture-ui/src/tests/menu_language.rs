use super::*;
use gpui_kit::Role;

#[gpui_kit::test]
fn language_switch_keeps_submenu_focus_and_names_the_back_destination(cx: &mut TestAppContext) {
    init(cx);
    let fixture = Fixture::open(400., true, cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let handle: AnyWindowHandle = cx
        .open_window(size(px(272.), px(520.)), |w, cx| {
            let menu = cx.new(|cx| PinMenu::new(fixture.owner.clone(), w, cx));
            let log = events.clone();
            w.subscribe(&menu, cx, move |_, event: &PinMenuEvent, _, _| {
                log.borrow_mut().push(*event);
            })
            .detach();
            menu.focus_handle(cx).focus(w, cx);
            w.activate_window();
            Root::new(menu, w, cx)
        })
        .into();
    cx.run_until_parked();
    let focus = cx
        .update_window(handle, |_, w, cx| w.focused(cx).unwrap())
        .unwrap();
    for (language, title, destination, back, click) in [
        (
            Language::SimplifiedChinese,
            "缩放",
            "更多操作",
            "返回 · 更多操作",
            true,
        ),
        (
            Language::English,
            "Zoom",
            "More actions",
            "Back · More actions",
            false,
        ),
    ] {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("picture-menu-zoom", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            cx.global::<Appearance>()
                .with_language(language)
                .install(cx)
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(focus.is_focused(w));
            assert_eq!(w.find("pin-menu").label(), Some(title));
            let item = w.find("pin-menu-back");
            assert_eq!(item.role(), Some(Role::MenuItem));
            assert_eq!(item.label(), Some(back));
            if click {
                w.click("pin-menu-back", cx);
            } else {
                w.press("escape", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(focus.is_focused(w));
            assert!(w.try_find("pin-menu-back").is_none());
            assert_eq!(w.find("pin-menu").label(), Some(destination));
        })
        .unwrap();
    }
    assert!(
        events
            .borrow()
            .iter()
            .all(|event| matches!(event, PinMenuEvent::Size(_)))
    );
    cx.update_window(handle, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
}

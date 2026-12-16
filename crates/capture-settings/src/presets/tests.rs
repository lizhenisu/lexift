use super::*;
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, TestAppContext, Window,
    base::Root,
    px, size,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use lexift_capture::CustomPreferences;
use std::{cell::RefCell, rc::Rc};

struct Fixture {
    handle: AnyWindowHandle,
    view: Entity<Manager>,
    events: Rc<RefCell<Vec<Event>>>,
}
impl Fixture {
    fn new(cx: &mut TestAppContext) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx)
        });
        let mut view = None;
        let events = Rc::new(RefCell::new(Vec::new()));
        let sent = events.clone();
        let handle = cx.open_window(size(px(682.), px(560.)), |w, cx| {
            let data = CustomPreferences {
                size: (1600, 900),
                fixed_size: true,
                locked: true,
                ..Default::default()
            };
            let page = cx.new(|cx| Manager::new(Some(data), CustomPresets::default(), w, cx));
            App::subscribe(cx, &page, move |_, e, _| sent.borrow_mut().push(e.clone())).detach();
            view = Some(page.clone());
            w.activate_window();
            Root::new(page, w, cx)
        });
        cx.run_until_parked();
        let f = Self {
            handle: handle.into(),
            view: view.unwrap(),
            events,
        };
        f.frame(cx, |_, _| {});
        f
    }
    fn frame(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.handle, |_, w, cx| {
            w.render_frame(cx);
            f(w, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| w.click(id.to_owned(), cx))
    }
    fn type_in(&self, id: &str, value: &str, cx: &mut TestAppContext) {
        self.frame(cx, |w, cx| {
            w.click(id.to_owned(), cx);
            w.press("ctrl-a", cx);
            w.input(value, cx)
        })
    }
    fn save(&self, ok: bool, cx: &mut TestAppContext) -> CustomPresets {
        let Some(Event::Save { next, .. }) = self.events.borrow_mut().pop() else {
            panic!("missing save")
        };
        self.frame(cx, |w, cx| {
            self.view.update(cx, |v, cx| v.finish(&next, ok, w, cx));
        });
        next
    }
}
#[gpui_kit::test]
fn add_resize_failure_retry_copy_delete_and_confirmed_reset(cx: &mut TestAppContext) {
    let f = Fixture::new(cx);
    f.type_in("preset-name", "Demo", cx);
    f.type_in("preset-width", "１２８０", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("preset-height").value(), Some("720"))
    });
    f.click("preset-save", cx);
    let first = f.save(false, cx);
    assert_eq!(first.entries[0].parameters.size, (1280, 720));
    f.frame(cx, |w, _| {
        assert!(w.find("preset-error").visible());
        assert_eq!(w.find("preset-name").value(), Some("Demo"));
    });
    f.click("preset-save", cx);
    assert!(f.save(true, cx) == first);
    f.click("preset-duplicate", cx);
    let second = f.save(true, cx);
    assert_eq!(second.entries.len(), 2);
    f.click("preset-delete", cx);
    f.frame(cx, |w, cx| w.press("enter", cx));
    assert!(f.events.borrow().is_empty());
    f.click("preset-delete", cx);
    f.click("preset-accept", cx);
    let remaining = f.save(true, cx);
    assert!(remaining.entries == first.entries);
    f.click("preset-reset", cx);
    f.click("preset-accept", cx);
    let reset = f.save(true, cx);
    assert!(reset.entries.is_empty());
    assert!(reset.last_id >= 2);
}
#[gpui_kit::test]
fn fixed_position_and_unsaved_changes_never_imply_a_commit(cx: &mut TestAppContext) {
    let f = Fixture::new(cx);
    f.type_in("preset-name", "左屏", cx);
    f.frame(cx, |w, cx| {
        let center = w.find_by_label("Fixed position").bounds().center();
        w.pointer_down(center, gpui_kit::MouseButton::Left, cx);
        w.pointer_up(center, gpui_kit::MouseButton::Left, cx)
    });
    f.type_in("preset-x", "－３４０", cx);
    f.type_in("preset-y", "128", cx);
    f.click("preset-finish", cx);
    f.click("preset-reject", cx);
    assert!(f.events.borrow().is_empty());
    f.click("preset-save", cx);
    let next = f.save(true, cx);
    let p = next.entries[0].parameters;
    assert!(p.fixed_size && p.fixed_position);
    assert_eq!((p.position.x, p.position.y), (-340, 128));
    f.type_in("preset-description", "Changed", cx);
    f.click("preset-new", cx);
    f.click("preset-accept", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("preset-description").value(), Some(""))
    });
    f.type_in("preset-name", "左屏", cx);
    f.click("preset-save", cx);
    f.frame(cx, |w, _| assert!(w.find("preset-error").visible()));
    assert!(f.events.borrow().is_empty());
}

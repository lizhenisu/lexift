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
        Self::with_presets(CustomPresets::default(), [682., 560.], cx)
    }
    fn with_presets(
        current: CustomPresets,
        [width, height]: [f32; 2],
        cx: &mut TestAppContext,
    ) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx)
        });
        let mut view = None;
        let events = Rc::new(RefCell::new(Vec::new()));
        let sent = events.clone();
        let handle = cx.open_window(size(px(width), px(height)), |w, cx| {
            let data = CustomPreferences {
                size: (1600, 900),
                fixed_size: true,
                locked: true,
                ..Default::default()
            };
            let add = current.entries.is_empty().then_some(data);
            let page = cx.new(|cx| Manager::new(add, current, w, cx));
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
fn short_list_does_not_scroll_a_single_row_under_the_title(cx: &mut TestAppContext) {
    let f = Fixture::new(cx);
    f.type_in("preset-name", "Small", cx);
    f.click("preset-save", cx);
    f.save(true, cx);
    f.frame(cx, |w, cx| {
        assert_eq!(f.view.read(cx).list_range(), px(0.));
        assert!(
            w.find("preset-row-1").bounds().top() >= w.find("preset-list").bounds().top() + px(4.)
        );
        assert_eq!(w.find("preset-ratio").checked(), Some(true));
    });
    f.click("preset-ratio", cx);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("preset-ratio").checked(), Some(false))
    });
}

#[gpui_kit::test]
fn selecting_a_partly_visible_preset_reveals_the_whole_row(cx: &mut TestAppContext) {
    let mut all = CustomPresets::default();
    for i in 1..=12 {
        all.apply(&CustomEdit::Save {
            id: None,
            title: format!("Preset {i}"),
            description: String::new(),
            parameters: CustomPreferences {
                size: (400, 240),
                fixed_size: true,
                ..Default::default()
            },
        })
        .unwrap();
    }
    let f = Fixture::with_presets(all, [548., 452.], cx);
    f.frame(cx, |w, cx| {
        let row = w.find("preset-row-6").bounds();
        let controls = w.find("preset-reset").bounds();
        assert!(row.top() < controls.top() && row.bottom() > controls.top());
        let mut hit = row.center();
        hit.y = row.top() + px(6.);
        w.pointer_down(hit, gpui_kit::MouseButton::Left, cx);
        w.pointer_up(hit, gpui_kit::MouseButton::Left, cx);
    });
    f.frame(cx, |w, _| {
        let row = w.find("preset-row-6");
        assert_eq!(row.checked(), Some(true));
        assert_eq!(w.find("preset-name").value(), Some("Preset 6"));
        assert!(row.bounds().bottom() + px(4.) <= w.find("preset-reset").bounds().top());
    });
}

#[gpui_kit::test]
fn full_manager_preserves_identity_and_suppresses_stale_write_replies(cx: &mut TestAppContext) {
    let mut all = CustomPresets::default();
    for i in 1..=100 {
        all.apply(&CustomEdit::Save {
            id: None,
            title: format!("Preset {i}"),
            description: "图".repeat(256),
            parameters: CustomPreferences {
                size: (i as u32 + 320, 240),
                fixed_size: true,
                delay_ms: lexift_capture::CustomCapture::DELAYS[i % 8],
                ..Default::default()
            },
        })
        .unwrap();
    }
    let stale = all.clone();
    assert!(
        all.apply(&CustomEdit::Duplicate {
            id: 1,
            title: "Overflow".into()
        })
        .is_err()
    );
    assert_eq!(all, stale);
    let f = Fixture::with_presets(all, [548., 452.], cx);
    f.frame(cx, |w, cx| {
        assert_eq!(w.find("preset-row-1").checked(), Some(true));
        assert_eq!(w.find("preset-row-2").checked(), Some(false));
        for id in ["preset-new", "preset-duplicate", "preset-save"] {
            assert_eq!(w.find(id).disabled(), Some(true));
        }
        assert!(
            w.find("preset-delay").bounds().bottom() + px(8.)
                <= w.find("preset-save").bounds().top()
        );
        w.press("enter", cx);
    });
    assert!(f.events.borrow().is_empty());
    f.type_in("preset-name", "Updated", cx);
    f.click("preset-save", cx);
    let Some(Event::Save { expected, next }) = f.events.borrow_mut().pop() else {
        panic!("expected update")
    };
    assert_eq!(expected, stale);
    assert_eq!(next.entries[0].id, 1);
    assert_eq!(next.entries[0].parameters, stale.entries[0].parameters);
    assert_eq!(next.entries.len(), 100);
    f.frame(cx, |w, cx| {
        f.view.update(cx, |v, cx| {
            v.finish(&stale, true, w, cx);
            v.close(w, cx);
        })
    });
    f.frame(cx, |w, _| {
        assert_eq!(w.find("preset-save").disabled(), Some(true));
        assert_eq!(w.find("preset-finish").disabled(), Some(true));
        assert_eq!(w.find("preset-row-1").disabled(), Some(true));
        assert_eq!(w.find("preset-row-1").checked(), Some(true));
        assert_eq!(w.find("preset-row-2").checked(), Some(false));
    });
    assert!(f.events.borrow().is_empty());
    f.frame(cx, |w, cx| {
        f.view.update(cx, |v, cx| v.finish(&next, true, w, cx))
    });
    f.frame(cx, |w, _| {
        assert_eq!(w.find("preset-name").value(), Some("Updated"));
        assert_ne!(w.find("preset-finish").disabled(), Some(true));
    });
    f.click("preset-delete", cx);
    f.click("preset-accept", cx);
    let after = f.save(true, cx);
    assert_eq!(after.entries.len(), 99);
    assert_eq!(after.entries[0].id, 2);
    f.click("preset-duplicate", cx);
    let copy = f.save(true, cx);
    assert_eq!(copy.entries.last().unwrap().id, 101);
    assert_eq!(copy.entries.len(), 100);
    f.frame(cx, |w, _| {
        assert_eq!(w.find("preset-row-101").checked(), Some(true));
        let row = w.find("preset-row-101").bounds();
        assert!(row.size.height > px(0.));
        assert!(row.bottom() + px(4.) <= w.find("preset-reset").bounds().top());
    });
    f.click("preset-finish", cx);
    assert!(matches!(f.events.borrow().last(), Some(Event::Close)));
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

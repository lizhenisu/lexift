use super::{Document, Event, Notice, Side, Status, Ticket, Translator};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, Focusable, TestAppContext, Window, base::Root, px,
    size, test::TestWindowExt,
};
use lexift_translation::{Config, Error, Provider, SourceLanguage, Translation};
use lexift_ui::Appearance;
use std::{cell::RefCell, rc::Rc};

mod handoff;

struct Fixture {
    view: Entity<Translator>,
    window: AnyWindowHandle,
    actions: Rc<RefCell<Vec<Event>>>,
}
impl Fixture {
    fn open(cx: &mut TestAppContext, text: &str) -> Self {
        let actions = Rc::new(RefCell::new(Vec::new()));
        let log = actions.clone();
        let mut entity = None;
        let window = cx.open_window(size(px(508.), px(376.)), |window, cx| {
            let view = cx.new(|cx| {
                Translator::new(
                    Document::new(&Config::default(), text.to_owned(), None),
                    window,
                    cx,
                )
            });
            view.focus_handle(cx).focus(window, cx);
            App::subscribe(cx, &view, move |_, e: &Event, _| log.borrow_mut().push(*e)).detach();
            entity = Some(view.clone());
            Root::new(view, window, cx)
        });
        Self {
            view: entity.unwrap(),
            window: window.into(),
            actions,
        }
    }
    fn frame(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx)
        })
        .unwrap();
    }
    fn submit(&self, cx: &mut TestAppContext) -> Ticket {
        self.frame(cx, |window, cx| {
            self.view.update(cx, |v, cx| v.submit(window, cx))
        });
        *self
            .actions
            .borrow()
            .iter()
            .rev()
            .find_map(|e| {
                if let Event::Start(t) = e {
                    Some(t)
                } else {
                    None
                }
            })
            .unwrap()
    }
}
fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().install(cx)
    });
}
fn done() -> Result<Translation, Error> {
    Ok(Translation {
        text: "finished".to_owned(),
        detected: Some(SourceLanguage::French),
    })
}

#[gpui_kit::test]
fn matching_text_and_serial_cannot_cross_instances(cx: &mut TestAppContext) {
    init(cx);
    let a = Fixture::open(cx, "repeat");
    let b = Fixture::open(cx, "repeat");
    let old = a.submit(cx);
    let new = b.submit(cx);
    assert_ne!(old, new);
    b.frame(cx, |window, cx| {
        b.view.update(cx, |v, cx| {
            assert!(v.request(old).is_none());
            assert!(v.request(new).is_some());
            v.partial(old, "stale".into(), window, cx);
            assert!(v.result.read(cx).value().is_empty());
            assert!(!v.complete(old, None, done(), window, cx));
            v.partial(new, "first".into(), window, cx);
            assert!(v.content(Side::Output, cx).is_none());
            assert!(v.complete(new, None, done(), window, cx));
            v.partial(new, "late".into(), window, cx);
            assert_eq!(v.content(Side::Output, cx).unwrap().as_ref(), "finished");
            assert_eq!(v.speech_language(Side::Source), Some("fr"));
            assert_eq!(v.speech_language(Side::Output), Some("zh-CN"));
        })
    });
}

#[gpui_kit::test]
fn closing_a_busy_view_releases_its_controller_and_callbacks(cx: &mut TestAppContext) {
    init(cx);
    let a = Fixture::open(cx, "source");
    let view = a.view.downgrade();
    let controller = cx.new(|_| ());
    let weak = controller.downgrade();
    a.view.update(cx, |v, _| v.attach(controller.into_any()));
    a.submit(cx);
    a.frame(cx, |window, _| window.remove_window());
    drop(a);
    cx.run_until_parked();
    assert!(view.upgrade().is_none());
    cx.update(|_| ());
    assert!(weak.upgrade().is_none());
}

#[gpui_kit::test]
fn edits_discard_pending_and_final_output_including_same_length_replacement(
    cx: &mut TestAppContext,
) {
    init(cx);
    let a = Fixture::open(cx, "first");
    let old = a.submit(cx);
    a.frame(cx, |window, cx| {
        a.view.update(cx, |v, cx| {
            v.partial(old, "half".into(), window, cx);
            v.submit(window, cx);
            v.input.update(cx, |s, cx| s.set_value("again", window, cx));
            assert!(!v.complete(old, None, done(), window, cx));
        });
    });
    assert_eq!(
        a.actions
            .borrow()
            .iter()
            .filter(|e| matches!(e, Event::Start(_)))
            .count(),
        1
    );
    let new = a.submit(cx);
    assert_ne!(old, new);
    a.frame(cx, |window, cx| {
        a.view.update(cx, |v, cx| {
            assert!(!v.complete(old, None, done(), window, cx));
            v.partial(new, "part".into(), window, cx);
            assert!(!v.complete(new, None, Err(Error::Incomplete), window, cx));
            assert!(v.content(Side::Output, cx).is_none());
            assert!(v.result.read(cx).value().is_empty());
            assert_eq!(v.status, Status::Failed(Error::Incomplete, Provider::DeepL));
            v.report(Notice::NoVoice, cx);
        });
    });
    let next = a.submit(cx);
    a.frame(cx, |window, cx| {
        a.view.update(cx, |v, cx| {
            assert!(v.complete(next, None, done(), window, cx));
            assert!(v.notice.is_none());
            v.input.update(cx, |s, cx| s.set_value("first", window, cx));
        })
    });
    a.view.update(cx, |v, cx| {
        assert!(v.content(Side::Output, cx).is_none());
        assert!(v.result.read(cx).value().is_empty());
        assert_eq!(v.speech_language(Side::Source), None);
    });
}

#[gpui_kit::test]
fn pinned_window_keeps_attribution_until_the_next_explicit_request(cx: &mut TestAppContext) {
    init(cx);
    let a = Fixture::open(cx, "repeat");
    let first = a.submit(cx);
    let original = Config::default();
    let mut other = original.clone();
    other.provider = Provider::LmStudio;
    a.frame(cx, |window, cx| {
        a.view.update(cx, |v, cx| {
            v.set_pinned(true, cx);
            v.set_service(other.binding(), cx);
            v.partial(first, "half".into(), window, cx);
            assert_eq!(first.service(), original.binding());
            assert_eq!(v.provider(), Provider::DeepL);
            assert!(v.content(Side::Output, cx).is_none());
            assert!(v.complete(first, None, done(), window, cx));
            assert_eq!(v.provider(), Provider::DeepL);
            assert!(v.submit_label().contains("LM Studio"));
            assert!(v.content(Side::Output, cx).is_some());
        });
    });
    let sent = || {
        a.actions
            .borrow()
            .iter()
            .filter(|e| matches!(e, Event::Start(_)))
            .count()
    };
    assert_eq!(sent(), 1);
    a.frame(cx, |window, cx| window.press("ctrl-enter", cx));
    assert_eq!(sent(), 2);
    a.view.update(cx, |v, cx| {
        let Status::Working(ticket) = v.status else {
            panic!("missing explicit request")
        };
        assert_eq!(ticket.service(), other.binding());
        assert_eq!(v.provider(), Provider::LmStudio);
        assert!(v.request(first).is_none());
        assert!(v.content(Side::Output, cx).is_none());
    });
}

#[gpui_kit::test]
fn conflict_refresh_never_resubmits_or_overwrites_the_next_save(cx: &mut TestAppContext) {
    init(cx);
    let a = Fixture::open(cx, "draft");
    let original = Config::default();
    let mut disk = original.clone();
    disk.provider = Provider::Ollama;
    let mut current = disk.clone();
    current.provider = Provider::DeepSeek;
    let first = a.submit(cx);
    a.frame(cx, |window, cx| {
        a.view.update(cx, |v, cx| {
            assert!(!v.complete(
                first,
                Some(disk.binding()),
                Err(Error::Conflict),
                window,
                cx
            ));
            assert_eq!(v.provider(), Provider::Ollama);
            assert_eq!(v.content(Side::Source, cx).unwrap().as_ref(), "draft");
            assert!(v.content(Side::Output, cx).is_none());
        })
    });
    let next = a.submit(cx);
    assert_eq!(next.service(), disk.binding());
    a.frame(cx, |window, cx| {
        a.view.update(cx, |v, cx| {
            v.set_service(current.binding(), cx);
            assert!(!v.complete(
                first,
                Some(disk.binding()),
                Err(Error::Conflict),
                window,
                cx
            ));
            assert_eq!(v.provider(), Provider::Ollama);
            assert!(!v.complete(
                next,
                Some(original.binding()),
                Err(Error::Conflict),
                window,
                cx
            ));
            assert_eq!(v.provider(), Provider::DeepSeek);
            assert_eq!(v.next_service, current.binding());
        })
    });
    assert_eq!(
        a.actions
            .borrow()
            .iter()
            .filter(|e| matches!(e, Event::Start(_)))
            .count(),
        2
    );
}

#[gpui_kit::test]
fn empty_and_escape_do_not_create_a_request(cx: &mut TestAppContext) {
    init(cx);
    let view = Fixture::open(cx, "　 ");
    view.frame(cx, |window, cx| {
        window.press("ctrl-enter", cx);
        window.press("escape", cx);
    });
    assert!(
        !view
            .actions
            .borrow()
            .iter()
            .any(|e| matches!(e, Event::Start(_)))
    );
    assert!(view.actions.borrow().contains(&Event::Close));
}

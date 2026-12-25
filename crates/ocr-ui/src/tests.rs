use super::{
    CopyFeedback, CopyTicket, Event, MIN_HEIGHT, MIN_WIDTH, OcrProgress, OcrResult,
    PROGRESS_HEIGHT, PROGRESS_WIDTH, View,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, ClipboardItem, Entity, Focusable, TestAppContext, Window,
    base::Root, component::input, px, size, test::TestWindowExt,
};
use lexift_ocr::{Error, Pack};
use lexift_ui::{Appearance, Language, Mode};
use std::{cell::RefCell, rc::Rc, time::Duration};

struct Fixture {
    view: Entity<OcrResult>,
    window: AnyWindowHandle,
    log: Rc<RefCell<Vec<Event>>>,
}
fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().install(cx);
    });
}
impl Fixture {
    fn open(cx: &mut TestAppContext, view: View) -> Self {
        let log = Rc::new(RefCell::new(Vec::new()));
        let events = log.clone();
        let mut document = None;
        let window = cx.open_window(
            size(px(MIN_WIDTH as f32), px(MIN_HEIGHT as f32)),
            |window, cx| {
                let view = cx.new(|cx| OcrResult::new(view, window, cx));
                view.focus_handle(cx).focus(window, cx);
                window.activate_window();
                App::subscribe(cx, &view, move |_, event, _| {
                    events.borrow_mut().push(*event)
                })
                .detach();
                document = Some(view.clone());
                Root::new(view, window, cx)
            },
        );
        cx.run_until_parked();
        let this = Self {
            view: document.unwrap(),
            window: window.into(),
            log,
        };
        this.frame(cx, |_, _| {});
        this
    }
    fn frame(&self, cx: &mut TestAppContext, body: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
            body(window, cx);
        })
        .unwrap();
    }
    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.click(id.to_owned(), cx));
        cx.run_until_parked();
    }
    fn key(&self, key: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.press(key, cx));
        cx.run_until_parked();
    }
    fn change(&self, view: View, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| {
            self.view
                .update(cx, |doc, cx| doc.set_view(view, window, cx))
        });
        cx.run_until_parked();
    }
    fn ticket(&self) -> CopyTicket {
        self.log
            .borrow()
            .iter()
            .rev()
            .find_map(|e| match e {
                Event::Copy(t) => Some(*t),
                _ => None,
            })
            .unwrap()
    }
    fn finish(&self, ticket: CopyTicket, outcome: CopyFeedback, cx: &mut TestAppContext) {
        self.view
            .update(cx, |doc, cx| doc.finish_copy(ticket, outcome, cx));
        cx.run_until_parked();
    }

    fn close(&self, cx: &mut TestAppContext) {
        // The simulated platform retains its active window and native input
        // handler until a deactivation event. Model that part of WM_CLOSE too.
        gpui_kit::VisualTestContext::from_window(self.window, cx).deactivate_window();
        self.frame(cx, |window, _| window.remove_window());
    }
}

#[gpui_kit::test]
fn original_and_selected_text_keep_linebreaks_and_cannot_bypass_the_controller(
    cx: &mut TestAppContext,
) {
    init(cx);
    let text = "中é\n한글\nText";
    let f = Fixture::open(cx, View::Ready(text.into()));
    // TestAppContext's platform is memory-only. A direct GPUI Copy action
    // would overwrite this marker instead of handing control to the host.
    cx.write_to_clipboard(ClipboardItem::new_string("unchanged".to_owned()));
    f.key("ctrl-c", cx);
    assert!(f.log.borrow().is_empty());
    for _ in 0..4 {
        f.key("shift-right", cx);
    }
    f.key("ctrl-c", cx);
    let ticket = f.ticket();
    assert_eq!(
        f.view
            .read_with(cx, |doc, _| doc.copy_text(ticket))
            .as_deref(),
        Some("中é\n한")
    );
    f.key("secondary-a", cx);
    f.key("ctrl-c", cx);
    assert_eq!(f.log.borrow().len(), 1);
    f.finish(ticket, CopyFeedback::Copied, cx);
    cx.dispatch_action(f.window, input::Copy);
    cx.run_until_parked();
    let second = f.ticket();
    assert_ne!(ticket, second);
    assert_eq!(
        f.view
            .read_with(cx, |doc, _| doc.copy_text(second))
            .as_deref(),
        Some(text)
    );
    f.finish(second, CopyFeedback::ClipboardChanged, cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("ocr-feedback").label(),
            Some("Clipboard changed. Try again.")
        )
    });
    for key in ["secondary-x", "secondary-v", "delete", "backspace"] {
        f.key(key, cx);
    }
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().as_deref(),
        Some("unchanged")
    );
    f.view.read_with(cx, |doc, cx| {
        assert_eq!(doc.input.read(cx).value().as_ref(), text)
    });
    assert!(!f.log.borrow().contains(&Event::Translate));
}

#[gpui_kit::test]
fn reversed_selection_and_keyboard_copy_all_have_independent_scope(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, View::Ready("前\nOCR".into()));
    f.view.update(cx, |doc, cx| {
        doc.input.update(cx, |field, cx| {
            field.set_selected_range_with_direction(0..5, true, cx);
        })
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        let left = window.find("ocr-copy-all").bounds();
        let middle = window.find("ocr-copy-selection").bounds();
        let right = window.find("ocr-translate").bounds();
        assert!(left.right() <= middle.left() && middle.right() <= right.left());
        assert!(
            right.right() <= px(MIN_WIDTH as f32) && right.bottom() <= px(MIN_HEIGHT as f32),
            "copy {left:?} selected {middle:?} translate {right:?} actual {:?}",
            window.viewport_size()
        );
    });
    f.key("tab", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-copy-all").focused(), Some(true))
    });
    f.key("enter", cx);
    let all = f.ticket();
    f.view.read_with(cx, |doc, _| {
        assert_eq!(doc.copy_text(all).as_deref(), Some("前\nOCR"))
    });
    f.finish(all, CopyFeedback::Copied, cx);
    f.click("ocr-copy-selection", cx);
    let part = f.ticket();
    assert_ne!(part, all);
    f.view.read_with(cx, |doc, _| {
        assert_eq!(doc.copy_text(part).as_deref(), Some("前\nO"))
    });
    f.finish(part, CopyFeedback::Copied, cx);
    cx.executor().advance_clock(Duration::from_millis(1600));
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert!(window.try_find("ocr-feedback").is_none())
    });
    assert!(!f.log.borrow().contains(&Event::Translate));
    f.click("ocr-translate", cx);
    assert_eq!(f.log.borrow().last(), Some(&Event::Translate));
    f.view.read_with(cx, |doc, cx| {
        assert_eq!(doc.translation_text(cx).as_deref(), Some("前\nO"))
    });
    f.key("escape", cx);
    assert_eq!(f.log.borrow().last(), Some(&Event::Close));
}

#[gpui_kit::test]
fn stale_copy_completions_cannot_cross_window_or_result_identity(cx: &mut TestAppContext) {
    init(cx);
    let a = Fixture::open(cx, View::Ready("same".into()));
    let b = Fixture::open(cx, View::Ready("same".into()));
    a.click("ocr-copy-all", cx);
    b.click("ocr-copy-all", cx);
    let old = a.ticket();
    let other = b.ticket();
    assert_ne!(old, other);
    b.finish(old, CopyFeedback::Copied, cx);
    b.view.read_with(cx, |doc, _| {
        assert!(doc.copy_text(old).is_none());
        assert!(doc.copying());
        assert!(doc.feedback.is_none());
    });
    a.change(View::Ready("new".into()), cx);
    a.finish(old, CopyFeedback::Failed, cx);
    a.view.read_with(cx, |doc, cx| {
        assert_eq!(doc.revision(), 1);
        assert!(doc.copy_text(old).is_none());
        assert!(!doc.copying());
        assert!(doc.feedback.is_none());
        assert_eq!(doc.translation_text(cx).as_deref(), Some("new"));
    });
}

#[gpui_kit::test]
fn drag_across_actual_glyphs_selects_the_visible_line_and_preserves_the_full_text(
    cx: &mut TestAppContext,
) {
    init(cx);
    let body = "Morning light\n早上好，你好世界。\n아침 햇살";
    let f = Fixture::open(cx, View::Ready(body.into()));
    f.frame(cx, |window, cx| {
        let field = f.view.read(cx).input.read(cx);
        let start = field
            .range_to_bounds(&(0..0))
            .expect("first glyph")
            .center();
        let end = field
            .range_to_bounds(&(13..13))
            .expect("first line end")
            .center();
        assert!(start.x < end.x);
        window.drag(start, end, cx);
    });
    cx.run_until_parked();
    f.click("ocr-copy-selection", cx);
    f.view.read_with(cx, |doc, _| {
        assert_eq!(doc.copy_text(f.ticket()).as_deref(), Some("Morning light"))
    });
    f.finish(f.ticket(), CopyFeedback::Copied, cx);
    f.click("ocr-copy-all", cx);
    f.view.read_with(cx, |doc, _| {
        assert_eq!(doc.copy_text(f.ticket()).as_deref(), Some(body))
    });
}

#[gpui_kit::test]
fn busy_error_resource_and_retry_states_do_not_send_recognized_text(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, View::Working);
    f.frame(cx, |window, _| {
        assert!(window.find("ocr-pending").visible())
    });
    f.change(View::Ready("   \n".into()), cx);
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("ocr-error").label(),
            Some("No text found. Select an area with clearer text.")
        );
        assert!(window.try_find("ocr-translate").is_none());
    });
    f.click("ocr-retry", cx);
    f.view.update(cx, |doc, cx| doc.set_retryable(false, cx));
    f.change(View::Failed(Error::Required(Pack::Korean)), cx);
    f.frame(cx, |window, _| {
        assert!(window.try_find("ocr-retry").is_none())
    });
    f.click("ocr-configure", cx);
    f.change(View::Working, cx);
    f.click("ocr-cancel", cx);
    assert_eq!(
        *f.log.borrow(),
        vec![Event::Retry, Event::Settings, Event::Close]
    );
}

#[gpui_kit::test]
fn selected_range_stays_painted_for_owned_actions_without_taking_focus_back(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(cx, View::Ready("Morning light\n本地识别".into()));
    f.key("secondary-a", cx);
    f.key("tab", cx);
    f.frame(cx, |window, cx| {
        let input = f.view.read(cx).input.read(cx);
        assert_eq!(window.find("ocr-copy-all").focused(), Some(true));
        assert!(!input.focus_handle(cx).is_focused(window));
        assert!(input.has_selection_focus(window, cx));
    });
    let root = f.view.read_with(cx, |view, _| view.focus.clone());
    f.frame(cx, |window, cx| root.focus(window, cx));
    f.frame(cx, |window, cx| {
        let doc = f.view.read(cx);
        assert!(root.is_focused(window));
        assert!(doc.input.read(cx).has_selection_focus(window, cx));
        assert_eq!(
            doc.translation_text(cx).as_deref(),
            Some("Morning light\n本地识别")
        );
    });
    f.key("ctrl-c", cx);
    f.view.read_with(cx, |doc, _| {
        assert_eq!(
            doc.copy_text(f.ticket()).as_deref(),
            Some("Morning light\n本地识别")
        );
    });
    f.close(cx);
}

#[gpui_kit::test]
fn short_selection_and_copy_feedback_do_not_move_the_document_or_actions(cx: &mut TestAppContext) {
    init(cx);
    for language in Language::ALL {
        cx.update(|cx| Appearance::default().with_language(language).install(cx));
        let body = "Morning light\n本地识别\n아침 햇살";
        let f = Fixture::open(cx, View::Ready(body.into()));
        f.key("secondary-a", cx);
        let measure = |window: &mut Window, cx: &mut App| {
            let input = f.view.read(cx).input.read(cx);
            let top = input.range_to_bounds(&(0..1)).expect("first line");
            let bottom = input
                .range_to_bounds(&(body.len() - 3..body.len()))
                .expect("last character");
            let copy = window.find("ocr-copy-all").bounds();
            let translate = window.find("ocr-translate").bounds();
            assert!(top.bottom() < bottom.top());
            assert!(bottom.bottom() <= copy.top());
            assert!(copy.right() <= translate.left());
            assert!(translate.right() <= window.viewport_size().width);
            assert!(translate.bottom() <= window.viewport_size().height);
            (top, bottom, copy, translate)
        };
        let mut initial = None;
        f.frame(cx, |window, cx| initial = Some(measure(window, cx)));
        let initial = initial.unwrap();
        for feedback in [
            CopyFeedback::ClipboardChanged,
            CopyFeedback::Failed,
            CopyFeedback::Copied,
        ] {
            f.key("ctrl-c", cx);
            f.finish(f.ticket(), feedback, cx);
            f.frame(cx, |window, cx| {
                let bounds = measure(window, cx);
                let status = window.find("ocr-feedback").bounds();
                assert_eq!(bounds, initial);
                assert!(bounds.1.bottom() <= status.top() && status.bottom() <= bounds.2.top());
                assert!(status.right() <= window.viewport_size().width);
            });
        }
        cx.executor().advance_clock(Duration::from_millis(1600));
        cx.run_until_parked();
        f.frame(cx, |window, cx| {
            assert!(window.try_find("ocr-feedback").is_none());
            assert_eq!(measure(window, cx), initial);
        });
        f.close(cx);
    }
}

#[gpui_kit::test]
fn retry_and_resource_actions_fit_wrapped_errors_at_the_minimum_size(cx: &mut TestAppContext) {
    init(cx);
    for language in Language::ALL {
        cx.update(|cx| Appearance::default().with_language(language).install(cx));
        for problem in [
            Error::MissingRuntime,
            Error::UnsafePath,
            Error::Required(Pack::Korean),
            Error::NoText,
        ] {
            let f = Fixture::open(cx, View::Failed(problem));
            f.frame(cx, |window, _| {
                let alert = window.find("ocr-error").bounds();
                let retry = window.find("ocr-retry").bounds();
                assert!(alert.bottom() <= retry.top());
                assert!(alert.left() >= px(0.) && retry.left() >= px(0.));
                assert!(alert.right() <= window.viewport_size().width);
                assert!(retry.right() <= window.viewport_size().width);
                assert!(retry.bottom() <= window.viewport_size().height);
                if let Some(settings) = window.try_find("ocr-configure") {
                    assert!(settings.bounds().right() <= retry.left());
                }
            });
            f.close(cx);
        }
    }
}

#[gpui_kit::test]
fn growth_is_bounded_and_dropping_the_surface_releases_text_and_controller(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(cx, View::Ready("字abc\n".repeat(400)));
    let controller = cx.new(|_| ());
    let weak_controller = controller.downgrade();
    let weak_text = f.view.read_with(cx, |doc, _| doc.input.downgrade());
    f.view
        .update(cx, |doc, _| doc.attach(controller.into_any()));
    f.frame(cx, |_, _| {});
    cx.run_until_parked();
    let measure = f.view.read_with(cx, |doc, cx| {
        (
            doc.input.read(cx).display_map().display_row_count(),
            doc.last_height,
            doc.last_width,
        )
    });
    assert!(
        f.log.borrow().contains(&Event::Resize(720)),
        "measure {measure:?} {:?}",
        f.log.borrow()
    );
    cx.update(|cx| {
        Appearance::default()
            .with_language(Language::SimplifiedChinese)
            .with_mode(Mode::Dark)
            .install(cx)
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-copy-all").label(), Some("复制全文"))
    });
    f.click("ocr-copy-all", cx);
    f.finish(f.ticket(), CopyFeedback::Copied, cx);
    f.close(cx);
    let weak = f.view.downgrade();
    drop(f);
    cx.run_until_parked();
    cx.update(|_| ());
    assert!(weak.upgrade().is_none());
    assert!(weak_controller.upgrade().is_none());
    assert!(weak_text.upgrade().is_none());
}

#[gpui_kit::test]
fn closing_each_active_result_releases_the_textarea_across_document_and_theme_changes(
    cx: &mut TestAppContext,
) {
    init(cx);
    let mut refs = Vec::new();
    for n in 0..16 {
        let f = Fixture::open(
            cx,
            if n & 1 != 0 {
                View::Ready("字abc\n".repeat(400))
            } else {
                View::Ready("sample".to_string())
            },
        );
        cx.update(|cx| {
            if n & 2 != 0 {
                Appearance::default()
                    .with_language(Language::SimplifiedChinese)
                    .with_mode(Mode::Dark)
                    .install(cx)
            } else {
                Appearance::default()
                    .with_language(Language::English)
                    .with_mode(Mode::Light)
                    .install(cx)
            }
        });
        cx.run_until_parked();
        if n & 4 != 0 {
            f.click("ocr-copy-all", cx);
            f.finish(f.ticket(), CopyFeedback::Copied, cx);
        }
        if n & 8 != 0 {
            f.change(View::Working, cx);
        }
        let text = f.view.read_with(cx, |doc, _| doc.input.downgrade());
        f.close(cx);
        drop(f);
        cx.run_until_parked();
        cx.update(|_| ());
        refs.push(text.upgrade().is_some());
    }
    assert_eq!(refs, vec![false; 16]);
}

#[gpui_kit::test]
fn repeated_receipts_keep_the_latest_deadline_and_never_clear_a_later_failure(
    cx: &mut TestAppContext,
) {
    init(cx);
    let f = Fixture::open(cx, View::Ready("synthetic".into()));
    f.click("ocr-copy-all", cx);
    f.finish(f.ticket(), CopyFeedback::Copied, cx);
    cx.executor().advance_clock(Duration::from_millis(900));
    f.click("ocr-copy-all", cx);
    f.finish(f.ticket(), CopyFeedback::Copied, cx);
    cx.executor().advance_clock(Duration::from_millis(800));
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-feedback").label(), Some("Copied"))
    });
    f.click("ocr-copy-all", cx);
    f.finish(f.ticket(), CopyFeedback::Failed, cx);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert_eq!(
            window.find("ocr-feedback").label(),
            Some("Couldn’t copy. Try again.")
        )
    });
}

#[gpui_kit::test]
fn whitespace_only_selection_does_not_send_the_whole_document(cx: &mut TestAppContext) {
    init(cx);
    let f = Fixture::open(cx, View::Ready("abc  def".into()));
    f.view.update(cx, |view, cx| {
        view.input
            .update(cx, |input, cx| input.set_selected_range(3..5, cx))
    });
    cx.run_until_parked();
    f.frame(cx, |window, _| {
        assert_eq!(window.find("ocr-translate").disabled(), Some(true))
    });
    f.click("ocr-translate", cx);
    assert!(!f.log.borrow().contains(&Event::Translate));
    f.view
        .read_with(cx, |view, cx| assert!(view.translation_text(cx).is_none()));
    f.click("ocr-copy-selection", cx);
    f.view.read_with(cx, |view, _| {
        assert_eq!(view.copy_text(f.ticket()).as_deref(), Some("  "))
    });
}

#[gpui_kit::test]
fn compact_indicator_can_cancel_without_claiming_the_result(cx: &mut TestAppContext) {
    init(cx);
    let log = Rc::new(RefCell::new(Vec::new()));
    let events = log.clone();
    let handle = cx.open_window(
        size(px(PROGRESS_WIDTH as f32), px(PROGRESS_HEIGHT as f32)),
        |window, cx| {
            let view = cx.new(OcrProgress::new);
            App::subscribe(cx, &view, move |_, event, _| {
                events.borrow_mut().push(*event)
            })
            .detach();
            Root::new(view, window, cx)
        },
    );
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.find("ocr-pending").bounds().right()
                <= window.find("ocr-cancel").bounds().left()
        );
        window.click("ocr-cancel", cx);
    })
    .unwrap();
    assert_eq!(*log.borrow(), vec![Event::Close]);
}

use super::{
    ClipboardEvent, ClipboardHistory, ClipboardStatus, Failure, HistoryPreferences, ImageEvent,
    ImageHistory, ImageStatus, PreferenceEvent, Request,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Entity, EventEmitter, MouseButton, Render,
    TestAppContext, Window,
    base::Root,
    px, size,
    test::{TestEventExt, TestWindowExt},
};
use lexift_capture::{Image, Rect};
use lexift_history::{
    clipboard::{History, Preferences},
    images::{self, Kind, Prepared},
};
use lexift_picture::{Document, Origin};
use lexift_ui::{Appearance, Language, Mode};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

struct Fixture<V: 'static, E> {
    handle: AnyWindowHandle,
    view: Entity<V>,
    events: Rc<RefCell<Vec<E>>>,
}
impl<V: Render + EventEmitter<E> + 'static, E: Clone + 'static> Fixture<V, E> {
    fn open(
        cx: &mut TestAppContext,
        size_dip: (f32, f32),
        new: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self {
        let mut view = None;
        let events = Rc::new(RefCell::new(Vec::new()));
        let sent = events.clone();
        let handle = cx.open_window(size(px(size_dip.0), px(size_dip.1)), |window, cx| {
            let page = cx.new(|cx| new(window, cx));
            App::subscribe(cx, &page, move |_, event, _| {
                sent.borrow_mut().push(event.clone())
            })
            .detach();
            view = Some(page.clone());
            window.activate_window();
            Root::new(page, window, cx)
        });
        cx.run_until_parked();
        let result = Self {
            handle: handle.into(),
            view: view.unwrap(),
            events,
        };
        result.frame(cx, |_, _| {});
        result
    }
    fn frame(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.handle, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    fn click(&self, id: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.click(id.to_owned(), cx));
    }
    fn press(&self, key: &str, cx: &mut TestAppContext) {
        self.frame(cx, |window, cx| window.press(key, cx));
    }
    fn advance(&self, ms: u64, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
        self.frame(cx, |_, _| {});
    }
    fn close(self, cx: &mut TestAppContext) {
        let weak = self.view.downgrade();
        let mut os = gpui_kit::VisualTestContext::from_window(self.handle, cx);
        self.frame(cx, |window, _| window.remove_window());
        drop(self);
        os.deactivate_window();
        drop(os);
        cx.run_until_parked();
        assert!(weak.upgrade().is_none());
    }
}
fn setup(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().install(cx);
        cx.set_global(ClipboardStatus::default());
        cx.set_global(ImageStatus::default());
    });
}
fn records(cx: &mut TestAppContext) -> History {
    setup(cx);
    let mut history = History::default();
    history.record("A".repeat(400), 50).unwrap();
    history
        .record("早上好\r\n line two \r\n three \r\n four".into(), 50)
        .unwrap();
    publish(cx, &history);
    history
}
fn publish(cx: &mut TestAppContext, history: &History) {
    cx.set_global(ClipboardStatus {
        snapshot: history.snapshot(),
        preferences: Preferences {
            enabled: true,
            limit: 50,
        },
        recording: true,
        ..Default::default()
    });
    cx.run_until_parked();
}
type Text = Fixture<ClipboardHistory, ClipboardEvent>;
type Settings = Fixture<HistoryPreferences, PreferenceEvent>;
type Images = Fixture<ImageHistory, ImageEvent>;
impl Text {
    fn transfer(&self, verb: &str, id: u64, cx: &mut TestAppContext) -> Request {
        self.click(&format!("clipboard-{verb}-{id}"), cx);
        let Some(ClipboardEvent::Transfer(request)) = self.events.borrow_mut().pop() else {
            panic!("transfer request missing")
        };
        assert_eq!(request.id().value(), id);
        assert_eq!(request.paste(), verb == "paste");
        request
    }
    fn finish(&self, request: Request, result: Result<(), Failure>, cx: &mut TestAppContext) {
        cx.update(|cx| {
            self.view
                .update(cx, |this, cx| this.complete(request, result, cx))
        });
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn no_consent_on_open_and_smallest_window_keeps_the_primary_action_reachable(
    cx: &mut TestAppContext,
) {
    setup(cx);
    let f = Text::open(cx, (340., 300.), ClipboardHistory::new);
    assert!(f.events.borrow().is_empty());
    f.frame(cx, |window, _| {
        for id in [
            "clipboard-title",
            "clipboard-enable",
            "clipboard-pin",
            "clipboard-close",
            "clipboard-settings",
        ] {
            let row = window.find(id);
            if id == "clipboard-enable" {
                assert!(
                    row.bounds().bottom() <= px(250.),
                    "primary bounds {:?}",
                    row.bounds()
                );
            }
            assert!(
                row.visible()
                    && row.bounds().right() <= px(340.)
                    && row.bounds().bottom() <= px(300.)
            );
        }
    });
    f.click("clipboard-enable", cx);
    assert!(matches!(
        f.events.borrow().as_slice(),
        [ClipboardEvent::Enable]
    ));
    f.close(cx);
}

#[gpui_kit::test]
fn row_receipts_and_delete_confirmation_are_bound_to_entry_identity(cx: &mut TestAppContext) {
    let mut history = records(cx);
    let f = Text::open(cx, (420., 420.), ClipboardHistory::new);
    let request = f.transfer("copy", 2, cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("clipboard-copy-2").label(), Some("Copying"));
        assert_eq!(window.find("clipboard-delete-1").disabled(), Some(true));
    });
    history.record("third".into(), 50).unwrap();
    publish(cx, &history);
    f.finish(request.clone(), Ok(()), cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("clipboard-copy-2").label(), Some("Copied"));
        assert_eq!(window.find("clipboard-copy-1").label(), Some("Copy"));
    });
    f.advance(1600, cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("clipboard-copy-2").label(), Some("Copy"))
    });
    f.click("clipboard-delete-2", cx);
    assert!(f.events.borrow().is_empty());
    f.click("clipboard-delete-1", cx);
    assert!(f.events.borrow().is_empty());
    f.click("clipboard-delete-1", cx);
    assert!(matches!(f.events.borrow().as_slice(),[ClipboardEvent::Delete(id)] if id.value()==1));
    f.finish(request, Err(Failure::Paste), cx);
    f.frame(cx, |window, _| {
        assert!(window.try_find("clipboard-error").is_none())
    });
    f.close(cx);
}

#[gpui_kit::test]
fn repeated_receipts_extend_without_clearing_a_newer_prompt(cx: &mut TestAppContext) {
    records(cx);
    let f = Text::open(cx, (420., 420.), ClipboardHistory::new);
    f.click("clipboard-delete-1", cx);
    for _ in 0..4 {
        let request = f.transfer("copy", 2, cx);
        f.finish(request, Ok(()), cx);
        f.advance(900, cx);
        f.frame(cx, |window, _| {
            assert_eq!(window.find("clipboard-copy-2").label(), Some("Copied"))
        });
    }
    f.advance(620, cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("clipboard-copy-2").label(), Some("Copy"))
    });
    f.click("clipboard-delete-1", cx);
    f.advance(950, cx);
    f.click("clipboard-delete-1", cx);
    assert!(matches!(f.events.borrow().as_slice(),[ClipboardEvent::Delete(id)] if id.value()==1));
    f.close(cx);
}

#[gpui_kit::test]
fn persistent_errors_leave_the_retry_target_visible_in_the_minimum_window(cx: &mut TestAppContext) {
    let history = records(cx);
    let f = Text::open(cx, (340., 300.), ClipboardHistory::new);
    for lang in [Language::English, Language::SimplifiedChinese] {
        cx.update(|cx| Appearance::default().with_language(lang).install(cx));
        for (failure, control) in [
            (Failure::DeleteFailed, "clipboard-delete-2"),
            (Failure::EnableRecording, "clipboard-enable"),
        ] {
            cx.set_global(ClipboardStatus {
                snapshot: if failure == Failure::DeleteFailed {
                    history.snapshot()
                } else {
                    Default::default()
                },
                error: Some(failure),
                ..Default::default()
            });
            f.frame(cx, |window, _| {
                let action = window.find(control);
                let warning = window.find("clipboard-error");
                assert!(action.visible() && warning.visible());
                if failure == Failure::DeleteFailed {
                    assert!(warning.bounds().size.height <= px(28.));
                    if lang == Language::English {
                        assert_eq!(
                            warning.label(),
                            Some("Couldn’t delete this entry. Confirm again to retry.")
                        );
                    }
                }
                assert!(action.bounds().bottom() <= warning.bounds().top());
                assert!(
                    warning.bounds().bottom() <= window.find("clipboard-settings").bounds().top()
                );
            });
        }
    }
    f.close(cx);
}

#[gpui_kit::test]
fn failure_banner_consumes_a_row_press_and_retry_ignores_the_old_receipt(cx: &mut TestAppContext) {
    records(cx);
    let f = Text::open(cx, (340., 300.), ClipboardHistory::new);
    let failed = f.transfer("copy", 2, cx);
    f.finish(failed.clone(), Err(Failure::Clipboard), cx);
    f.frame(cx, |window, cx| {
        let center = window.find("clipboard-error").bounds().center();
        let row = window.find("clipboard-paste-1").bounds();
        assert!(center.y > row.top() && center.y < row.bottom());
        assert!(center.x > row.left() && center.x < row.right());
        window.pointer_down(center, MouseButton::Left, cx);
        window.pointer_up(center, MouseButton::Left, cx);
    });
    assert!(f.events.borrow().is_empty());
    let retry = f.transfer("copy", 2, cx);
    f.finish(failed, Ok(()), cx);
    f.frame(cx, |window, _| {
        assert!(window.try_find("clipboard-error").is_none());
        assert_eq!(window.find("clipboard-copy-2").label(), Some("Copying"));
        assert_eq!(window.find("clipboard-paste-1").disabled(), Some(true));
    });
    f.finish(retry, Ok(()), cx);
    f.advance(1200, cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("clipboard-copy-2").label(), Some("Copied"));
    });
    f.advance(350, cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("clipboard-copy-2").label(), Some("Copy"));
    });
    assert!(f.events.borrow().is_empty());
    f.close(cx);
}

#[gpui_kit::test]
fn pinning_controls_paste_dismissal_and_error_timer_does_not_escape_the_window(
    cx: &mut TestAppContext,
) {
    records(cx);
    let f = Text::open(cx, (340., 300.), ClipboardHistory::new);
    let attempt = f.transfer("paste", 2, cx);
    f.finish(attempt, Err(Failure::UnsupportedTarget), cx);
    f.frame(cx, |window, _| {
        assert!(window.find("clipboard-error").visible())
    });
    f.advance(4800, cx);
    f.frame(cx, |window, _| {
        assert!(window.find("clipboard-dismiss").visible())
    });
    f.advance(300, cx);
    f.frame(cx, |window, _| {
        assert!(window.try_find("clipboard-error").is_none());
        assert_eq!(window.find("clipboard-pin").checked(), Some(false));
    });
    f.click("clipboard-pin", cx);
    f.frame(cx, |window, _| {
        assert_eq!(window.find("clipboard-pin").checked(), Some(true))
    });
    let run = f.transfer("paste", 2, cx);
    f.finish(run, Ok(()), cx);
    assert!(matches!(
        f.events.borrow().as_slice(),
        [ClipboardEvent::Pin(true)]
    ));
    f.click("clipboard-pin", cx);
    let run = f.transfer("paste", 2, cx);
    f.finish(run, Ok(()), cx);
    assert!(matches!(
        f.events.borrow().last(),
        Some(ClipboardEvent::Close)
    ));
    f.close(cx);
}

#[gpui_kit::test]
fn reorder_during_pointer_press_and_removal_during_transfer_are_safe(cx: &mut TestAppContext) {
    let mut history = records(cx);
    let f = Text::open(cx, (420., 420.), ClipboardHistory::new);
    let mut at = None;
    f.frame(cx, |window, cx| {
        let point = window.find("clipboard-paste-2").bounds().center();
        window.pointer_down(point, MouseButton::Left, cx);
        at = Some(point);
    });
    history.record("inserted".into(), 50).unwrap();
    publish(cx, &history);
    f.frame(cx, |window, cx| {
        window.pointer_up(at.unwrap(), MouseButton::Left, cx)
    });
    assert!(f.events.borrow().is_empty());
    let request = f.transfer("paste", 3, cx);
    history.delete(request.id());
    publish(cx, &history);
    assert!(request.cancel().load(Ordering::Acquire));
    f.finish(request, Ok(()), cx);
    assert!(f.events.borrow().is_empty());
    let pending = f.transfer("copy", 2, cx);
    f.close(cx);
    assert!(pending.cancel().load(Ordering::Acquire));
}

#[gpui_kit::test]
fn limits_accept_full_width_input_but_never_save_a_partial_count(cx: &mut TestAppContext) {
    records(cx);
    let f = Settings::open(cx, (456., 400.), HistoryPreferences::new);
    for invalid in ["0", "9", "201", "10.5", "-10", "８"] {
        f.frame(cx, |window, cx| {
            window.click("history-limit", cx);
            window.press("ctrl-a", cx);
            window.input(invalid, cx);
            window.press("enter", cx);
        });
        f.frame(cx, |window, _| {
            assert!(window.find("history-limit-error").visible())
        });
        f.press("escape", cx);
        assert!(f.events.borrow().is_empty());
    }
    f.frame(cx, |window, cx| {
        window.click("history-limit", cx);
        window.press("ctrl-a", cx);
        window.input("２００", cx);
    });
    assert!(f.events.borrow().is_empty());
    f.press("enter", cx);
    let prefs = Preferences {
        enabled: true,
        limit: 200,
    };
    assert_eq!(*f.events.borrow(), [PreferenceEvent::Save(prefs)]);
    cx.set_global(ClipboardStatus {
        preferences: prefs,
        ..Default::default()
    });
    f.frame(cx, |window, _| {
        assert_eq!(window.find("history-limit").value(), Some("200"))
    });
    f.click("history-record", cx);
    assert_eq!(
        f.events.borrow().last(),
        Some(&PreferenceEvent::Save(Preferences {
            enabled: false,
            ..prefs
        }))
    );
    f.close(cx);
}

#[gpui_kit::test]
fn preference_failures_retry_the_original_control_not_the_archive_writer(cx: &mut TestAppContext) {
    setup(cx);
    let f = Settings::open(cx, (500., 480.), HistoryPreferences::new);
    let problem = |cx: &mut TestAppContext, enabled, error| {
        cx.set_global(ClipboardStatus {
            preferences: Preferences { enabled, limit: 50 },
            error: Some(error),
            ..Default::default()
        });
    };
    for (enabled, error, verb) in [
        (false, Failure::EnableRecording, "start"),
        (true, Failure::PauseRecording, "pause"),
    ] {
        problem(cx, enabled, error);
        f.frame(cx, |window, _| {
            let alert = window.find("history-preferences-error");
            assert!(alert.label().unwrap().contains(verb));
            assert!(window.try_find("history-retry").is_none());
            assert_eq!(window.find("history-record").checked(), Some(enabled));
        });
        f.click("history-record", cx);
        assert_eq!(
            f.events.borrow_mut().pop(),
            Some(PreferenceEvent::Save(Preferences {
                enabled: !enabled,
                limit: 50,
            }))
        );
    }
    f.frame(cx, |window, cx| {
        window.click("history-limit", cx);
        window.press("ctrl-a", cx);
        window.input("91", cx);
    });
    problem(cx, true, Failure::RetentionLimit);
    f.frame(cx, |window, _| {
        assert!(window.try_find("history-retry").is_none());
        assert_eq!(window.find("history-limit").value(), Some("91"));
    });
    f.click("history-apply", cx);
    assert_eq!(
        f.events.borrow_mut().pop(),
        Some(PreferenceEvent::Save(Preferences {
            enabled: true,
            limit: 91,
        }))
    );
    problem(cx, true, Failure::Storage);
    f.click("history-retry", cx);
    assert_eq!(*f.events.borrow(), [PreferenceEvent::Retry]);
    let token = lexift_history::EventOrder::mark();
    problem(cx, true, Failure::ReadFailed(token));
    f.click("history-retry", cx);
    assert_eq!(
        f.events.borrow().last(),
        Some(&PreferenceEvent::RetryRead(token))
    );
    f.close(cx);
}

#[gpui_kit::test]
fn a_retry_press_cannot_switch_to_a_newer_clipboard_or_a_failed_removal(cx: &mut TestAppContext) {
    setup(cx);
    let f = Settings::open(cx, (500., 480.), HistoryPreferences::new);
    let failure = |cx: &mut TestAppContext, error| {
        cx.set_global(ClipboardStatus {
            error: Some(error),
            recording: true,
            ..Default::default()
        });
    };
    failure(cx, Failure::ReadFailed(lexift_history::EventOrder::mark()));
    let mut held = None;
    f.frame(cx, |window, cx| {
        let point = window.find("history-retry").bounds().center();
        window.pointer_down(point, MouseButton::Left, cx);
        held = Some(point);
    });
    let later = lexift_history::EventOrder::mark();
    failure(cx, Failure::ReadFailed(later));
    f.frame(cx, |window, cx| {
        window.pointer_up(held.unwrap(), MouseButton::Left, cx)
    });
    assert!(f.events.borrow().is_empty());
    f.click("history-retry", cx);
    assert_eq!(
        f.events.borrow_mut().pop(),
        Some(PreferenceEvent::RetryRead(later))
    );
    for error in [Failure::DeleteFailed, Failure::ClearFailed] {
        failure(cx, error);
        f.frame(cx, |window, _| {
            assert!(window.try_find("history-retry").is_none());
        });
    }
    f.click("history-clear", cx);
    f.press("escape", cx);
    assert!(f.events.borrow().is_empty());
    f.click("history-clear", cx);
    f.click("clipboard-clear-confirm", cx);
    assert!(matches!(
        f.events.borrow().as_slice(),
        [PreferenceEvent::Clear { .. }]
    ));
    f.close(cx);
}

#[gpui_kit::test]
fn clear_needs_explicit_confirmation_and_the_same_snapshot_and_page(cx: &mut TestAppContext) {
    let mut history = records(cx);
    let f = Settings::open(cx, (500., 480.), HistoryPreferences::new);
    f.click("history-clear", cx);
    f.press("enter", cx);
    assert!(f.events.borrow().is_empty());
    f.click("history-clear", cx);
    f.frame(cx, |window, cx| {
        f.view.update(cx, |page, cx| page.left_page(window, cx))
    });
    f.click("clipboard-clear-confirm", cx);
    assert!(f.events.borrow().is_empty());
    f.click("history-clear", cx);
    history.record("new".into(), 50).unwrap();
    publish(cx, &history);
    f.click("clipboard-clear-confirm", cx);
    assert!(f.events.borrow().is_empty());
    f.click("history-clear", cx);
    f.click("clipboard-clear-confirm", cx);
    let Some(PreferenceEvent::Clear { page, review }) = f.events.borrow_mut().pop() else {
        panic!("missing reviewed history clear")
    };
    assert!(f.events.borrow().is_empty());
    assert_eq!(review.revision, history.revision());
    f.frame(cx, |w, cx| {
        assert!(f.view.read(cx).owns_confirmation(page));
        f.view.update(cx, |v, cx| v.left_page(w, cx));
        assert!(!f.view.read(cx).owns_confirmation(page));
    });
    f.close(cx);
}

#[gpui_kit::test]
fn uncommitted_history_exit_requires_an_explicit_choice(cx: &mut TestAppContext) {
    records(cx);
    let f = Settings::open(cx, (540., 440.), HistoryPreferences::new);
    let accepted = Rc::new(std::cell::Cell::new(0_usize));
    let ask = |cx: &mut TestAppContext| {
        let copy = accepted.clone();
        f.frame(cx, |window, cx| {
            super::confirm_history_exit(window, cx, move |_, _| copy.set(copy.get() + 1));
        });
        f.advance(300, cx);
        f.frame(cx, |window, _| {
            assert!(window.find("history-exit-confirm").visible());
            assert!(window.find("history-exit-cancel").visible());
        });
    };
    for key in ["enter", "escape"] {
        ask(cx);
        f.press(key, cx);
        f.advance(300, cx);
        f.frame(cx, |window, _| {
            assert!(window.try_find("history-exit-confirm").is_none());
        });
        assert_eq!(accepted.get(), 0);
    }
    ask(cx);
    f.click("history-exit-cancel", cx);
    f.advance(300, cx);
    assert_eq!(accepted.get(), 0);
    cx.update(|cx| {
        Appearance::default()
            .with_language(Language::SimplifiedChinese)
            .with_mode(Mode::Dark)
            .install(cx)
    });
    ask(cx);
    f.click("history-exit-confirm", cx);
    f.advance(300, cx);
    assert_eq!(accepted.get(), 1);
    assert!(f.events.borrow().is_empty());
    f.close(cx);
}

fn item() -> Prepared {
    let raw = Image::new(Rect::new(0, 0, 3, 2), [210, 88, 17, 128].repeat(6)).unwrap();
    let doc = Document::from_image(raw.clone(), Origin::File).unwrap();
    Prepared::new(
        Kind::Imported,
        doc.snapshot(),
        Arc::new(raw),
        false,
        &AtomicBool::new(false),
    )
    .unwrap()
}
fn pictures(cx: &mut TestAppContext) -> images::History {
    setup(cx);
    let mut h = images::History::new();
    for _ in 0..3 {
        let origin = h.origin().unwrap();
        let ticket = h.begin(origin).unwrap();
        h.complete(ticket, item());
    }
    cx.set_global(ImageStatus {
        snapshot: h.snapshot(),
        ..Default::default()
    });
    h
}

#[gpui_kit::test]
fn short_list_never_scrolls_its_padding_or_the_overlay(cx: &mut TestAppContext) {
    let _history = pictures(cx);
    let f = Images::open(cx, (800., 600.), ImageHistory::new);
    f.frame(cx, |_, cx| {
        assert_eq!(f.view.read(cx).list_range(), px(0.));
    });
    f.close(cx);
}

#[gpui_kit::test]
fn tall_history_previews_fit_above_the_toolbar_without_cropping(cx: &mut TestAppContext) {
    setup(cx);
    let mut history = images::History::new();
    for (width, height) in [(450, 501), (250, 730), (571, 380)] {
        let pixels = [90, 100, 110, if height == 730 { 128 } else { 255 }];
        let image = Image::new(
            Rect::new(0, 0, width, height),
            pixels.repeat((width * height) as usize),
        )
        .unwrap();
        let doc = Document::from_image(image.clone(), Origin::LongCapture).unwrap();
        let prepared = Prepared::new(
            Kind::LongImage,
            doc.snapshot(),
            Arc::new(image),
            false,
            &AtomicBool::new(false),
        )
        .unwrap();
        let origin = history.origin().unwrap();
        let ticket = history.begin(origin).unwrap();
        history.complete(ticket, prepared);
        cx.set_global(ImageStatus {
            snapshot: history.snapshot(),
            ..Default::default()
        });
        for dimensions in [(800., 600.), (448., 332.)] {
            let f = Images::open(cx, dimensions, ImageHistory::new);
            f.frame(cx, |window, cx| {
                let frame = window.find("images-preview").bounds();
                let image = f.view.read(cx).painted_preview().unwrap();
                let controls = window.find("images-save").bounds();
                assert!(image.left() >= frame.left() + px(14.));
                assert!(image.top() >= frame.top() + px(14.));
                assert!(image.right() <= frame.right() - px(14.));
                assert!(image.bottom() <= frame.bottom() - px(14.));
                assert!(image.bottom() < controls.top());
                let center = image.center() - frame.center();
                assert!(center.x.abs() <= px(1.) && center.y.abs() <= px(1.));
                let ratio = f32::from(image.size.width) / f32::from(image.size.height);
                assert!((ratio - width as f32 / height as f32).abs() < 0.01);
                assert!(
                    image.size.width + px(34.) >= frame.size.width
                        || image.size.height + px(34.) >= frame.size.height
                );
            });
            f.close(cx);
        }
    }
}

#[gpui_kit::test]
fn saving_history_uses_the_selected_version_and_failed_updates_stay_actionable(
    cx: &mut TestAppContext,
) {
    let history = pictures(cx);
    let selected = history.entries()[0].ticket();
    let f = Images::open(cx, (448., 332.), ImageHistory::new);
    f.click("images-save", cx);
    assert_eq!(*f.events.borrow(), [ImageEvent::Save(selected)]);
    cx.set_global(ImageStatus {
        snapshot: history.snapshot(),
        busy: true,
        ..Default::default()
    });
    f.frame(cx, |window, _| {
        for action in ["images-save", "images-copy", "images-pin", "images-delete"] {
            assert_eq!(window.find(action).disabled(), Some(true));
        }
    });
    f.click("images-save", cx);
    assert_eq!(f.events.borrow().len(), 1);
    for failure in [Failure::ImageHistoryFull, Failure::ImageHistoryUpdate] {
        cx.set_global(ImageStatus {
            snapshot: history.snapshot(),
            error: Some(failure),
            ..Default::default()
        });
        f.frame(cx, |window, _| {
            let error = window.find("images-error");
            let save = window.find("images-save");
            assert!(error.label().unwrap().starts_with("Image saved."));
            assert!(error.bounds().bottom() <= save.bounds().top());
            assert_eq!(save.label(), Some("Save image…"));
            assert_ne!(save.disabled(), Some(true));
        });
    }
    f.click("images-save", cx);
    assert_eq!(f.events.borrow().last(), Some(&ImageEvent::Save(selected)));
    assert_eq!(f.events.borrow().len(), 2);
    f.close(cx);
}

#[gpui_kit::test]
fn shared_history_allocations_keep_only_one_ui_copy_per_preview(cx: &mut TestAppContext) {
    setup(cx);
    let mut history = images::History::new();
    let assets = [item(), item(), item()];
    for index in 0..23 {
        let origin = history.origin().unwrap();
        let ticket = history.begin(origin).unwrap();
        history.complete(ticket, assets[index % assets.len()].clone());
    }
    assert_eq!(history.entries().len(), 20);
    let cost = history.retained_bytes();
    cx.set_global(ImageStatus {
        snapshot: history.snapshot(),
        ..Default::default()
    });
    let f = Images::open(cx, (448., 332.), ImageHistory::new);
    let initial = cx.update(|cx| f.view.read(cx).cached_textures());
    // Three unique thumbnail allocations and one selected preview.
    assert_eq!(initial.len(), 4);
    let current = history.entries()[0].ticket();
    let next = history.begin(current.origin()).unwrap();
    history.complete(next, assets[1].clone());
    assert_eq!(history.retained_bytes(), cost);
    cx.set_global(ImageStatus {
        snapshot: history.snapshot(),
        ..Default::default()
    });
    f.frame(cx, |_, _| {});
    let refreshed = cx.update(|cx| f.view.read(cx).cached_textures());
    assert_eq!(refreshed.len(), 4);
    assert!(initial.iter().zip(&refreshed).all(|(a, b)| a.ptr_eq(b)));
    f.press("down", cx);
    f.frame(cx, |_, _| {});
    let changed = cx.update(|cx| f.view.read(cx).cached_textures());
    assert_eq!(changed.len(), 4);
    assert!(!changed[3].ptr_eq(&initial[3]));
    history.clear();
    cx.set_global(ImageStatus::default());
    f.frame(cx, |_, _| {});
    assert!(cx.update(|cx| f.view.read(cx).cached_textures().is_empty()));
    f.close(cx);
    assert!(
        initial
            .iter()
            .chain(&changed)
            .all(|image| image.upgrade().is_none())
    );
}

#[gpui_kit::test]
fn newly_inserted_images_keep_the_selected_origin_in_view(cx: &mut TestAppContext) {
    let mut history = pictures(cx);
    let selected = history.entries()[0].ticket();
    let f = Images::open(cx, (448., 332.), ImageHistory::new);
    for _ in 0..8 {
        let origin = history.origin().unwrap();
        let ticket = history.begin(origin).unwrap();
        history.complete(ticket, item());
        cx.set_global(ImageStatus {
            snapshot: history.snapshot(),
            ..Default::default()
        });
        f.frame(cx, |_, _| {});
    }
    f.frame(cx, |window, _| {
        let row = window.find("images-row-3").bounds();
        assert!(row.top() >= window.find("images-title").bounds().bottom());
        let action = window.find("images-copy").bounds();
        assert!(
            row.bottom() <= action.top(),
            "row {row:?}, action {action:?}"
        );
    });
    f.press("enter", cx);
    assert_eq!(*f.events.borrow(), [ImageEvent::Edit(selected)]);
    f.close(cx);
}

#[gpui_kit::test]
fn image_selection_tracks_origin_and_keyboard_actions_require_current_version(
    cx: &mut TestAppContext,
) {
    let mut h = pictures(cx);
    let f = Images::open(cx, (800., 600.), ImageHistory::new);
    f.press("down", cx);
    let selected = h.entries()[1].ticket();
    f.press("enter", cx);
    assert_eq!(*f.events.borrow(), [ImageEvent::Edit(selected)]);
    let replacement = h.begin(selected.origin()).unwrap();
    h.complete(replacement, item());
    cx.set_global(ImageStatus {
        snapshot: h.snapshot(),
        ..Default::default()
    });
    f.click("images-copy", cx);
    assert_eq!(
        f.events.borrow().last(),
        Some(&ImageEvent::Copy(replacement))
    );
    f.press("escape", cx);
    assert_eq!(f.events.borrow().last(), Some(&ImageEvent::Close));
    f.close(cx);
}

fn tab_to_image_action(f: &Images, id: &str, cx: &mut TestAppContext) {
    for _ in 0..12 {
        let mut focused = false;
        f.frame(cx, |window, cx| {
            focused = window.find(id.to_owned()).focused() == Some(true);
            if !focused {
                window.press("tab", cx);
            }
        });
        if focused {
            return;
        }
    }
    panic!("image action not reachable by Tab: {id}");
}

#[gpui_kit::test]
fn image_copy_by_mouse_returns_enter_to_the_current_selection(cx: &mut TestAppContext) {
    let mut h = pictures(cx);
    // A fast worker may publish before an intermediate busy frame is drawn.
    for (previous, show_busy) in [
        ("images-delete", false),
        ("images-delete", true),
        ("images-copy", true),
    ] {
        let f = Images::open(cx, (800., 600.), ImageHistory::new);
        let copied = h.entries()[0].ticket();
        tab_to_image_action(&f, previous, cx);
        f.click("images-copy", cx);
        assert_eq!(*f.events.borrow(), [ImageEvent::Copy(copied)]);
        if show_busy {
            cx.set_global(ImageStatus {
                snapshot: h.snapshot(),
                busy: true,
                ..Default::default()
            });
            f.press("enter", cx);
            assert_eq!(*f.events.borrow(), [ImageEvent::Copy(copied)]);
        }
        let published = h.begin(copied.origin()).unwrap();
        h.complete(published, item());
        cx.set_global(ImageStatus {
            snapshot: h.snapshot(),
            ..Default::default()
        });
        f.press("enter", cx);
        assert_eq!(
            *f.events.borrow(),
            [ImageEvent::Copy(copied), ImageEvent::Edit(published)],
            "last keyboard focus was {previous}"
        );
        f.close(cx);
    }
}

#[gpui_kit::test]
fn image_keyboard_navigation_can_still_activate_the_focused_action(cx: &mut TestAppContext) {
    let h = pictures(cx);
    let f = Images::open(cx, (448., 332.), ImageHistory::new);
    tab_to_image_action(&f, "images-copy", cx);
    f.press("enter", cx);
    assert_eq!(
        *f.events.borrow(),
        [ImageEvent::Copy(h.entries()[0].ticket())]
    );
    f.close(cx);
}

#[gpui_kit::test]
fn enter_after_mouse_copy_before_any_callback_cannot_delete(cx: &mut TestAppContext) {
    let h = pictures(cx);
    let f = Images::open(cx, (800., 600.), ImageHistory::new);
    let ticket = h.entries()[0].ticket();
    tab_to_image_action(&f, "images-delete", cx);
    f.click("images-copy", cx);
    f.press("enter", cx);
    assert_eq!(
        *f.events.borrow(),
        [ImageEvent::Copy(ticket), ImageEvent::Edit(ticket)]
    );
    f.close(cx);
}

#[gpui_kit::test]
fn failed_mouse_copy_cannot_leave_enter_bound_to_delete(cx: &mut TestAppContext) {
    let h = pictures(cx);
    let f = Images::open(cx, (448., 332.), ImageHistory::new);
    let ticket = h.entries()[0].ticket();
    tab_to_image_action(&f, "images-delete", cx);
    f.click("images-copy", cx);
    cx.set_global(ImageStatus {
        snapshot: h.snapshot(),
        busy: true,
        ..Default::default()
    });
    f.press("enter", cx);
    assert_eq!(*f.events.borrow(), [ImageEvent::Copy(ticket)]);
    cx.set_global(ImageStatus {
        snapshot: h.snapshot(),
        error: Some(Failure::Changed),
        ..Default::default()
    });
    f.press("enter", cx);
    assert_eq!(
        *f.events.borrow(),
        [ImageEvent::Copy(ticket), ImageEvent::Edit(ticket)]
    );
    f.close(cx);
}

#[gpui_kit::test]
fn same_origin_replacement_while_button_is_held_never_acts_on_the_new_row(cx: &mut TestAppContext) {
    let mut h = pictures(cx);
    let f = Images::open(cx, (800., 600.), ImageHistory::new);
    for action in [
        "images-save",
        "images-edit",
        "images-pin",
        "images-copy",
        "images-delete",
    ] {
        let mut at = None;
        f.frame(cx, |window, cx| {
            let point = window.find(action).bounds().center();
            window.pointer_down(point, MouseButton::Left, cx);
            at = Some(point);
        });
        let ticket = h.begin(h.entries()[0].ticket().origin()).unwrap();
        h.complete(ticket, item());
        cx.set_global(ImageStatus {
            snapshot: h.snapshot(),
            ..Default::default()
        });
        f.frame(cx, |window, cx| {
            window.pointer_up(at.unwrap(), MouseButton::Left, cx)
        });
        assert!(f.events.borrow().is_empty());
    }
    f.click("images-delete", cx);
    assert_eq!(
        *f.events.borrow(),
        [ImageEvent::Delete(h.entries()[0].ticket())]
    );
    f.close(cx);
}

#[gpui_kit::test]
fn editing_allows_browsing_and_removal_in_a_narrow_dark_window(cx: &mut TestAppContext) {
    let mut h = pictures(cx);
    cx.update(|cx| {
        Appearance::default()
            .with_mode(Mode::Dark)
            .with_language(Language::SimplifiedChinese)
            .install(cx)
    });
    cx.set_global(ImageStatus {
        snapshot: h.snapshot(),
        editing: true,
        ..Default::default()
    });
    let f = Images::open(cx, (448., 332.), ImageHistory::new);
    f.frame(cx, |window, _| {
        for id in ["images-edit", "images-save", "images-copy", "images-pin"] {
            let control = window.find(id);
            assert!(control.visible() && control.bounds().right() <= px(448.));
            assert_eq!(control.disabled(), Some(true));
        }
        assert_eq!(window.find("images-edit").label(), Some("编辑"));
    });
    f.click("images-row-2", cx);
    f.click("images-delete", cx);
    assert_eq!(
        *f.events.borrow(),
        [ImageEvent::Delete(h.entries()[1].ticket())]
    );
    f.click("images-clear", cx);
    f.press("escape", cx);
    assert_eq!(f.events.borrow().len(), 1);
    f.click("images-clear", cx);
    f.click("images-clear-confirm", cx);
    let Some(ImageEvent::Clear(review)) = f.events.borrow_mut().pop() else {
        panic!("missing reviewed image clear")
    };
    assert!(h.clear_confirmed(review));
    f.close(cx);
}

#[gpui_kit::test]
fn consent_and_pause_are_readable_before_any_history_action(cx: &mut TestAppContext) {
    setup(cx);
    for language in Language::ALL {
        cx.update(|cx| Appearance::default().with_language(language).install(cx));
        cx.set_global(ClipboardStatus::default());
        let expected = language.text(
            "启用后在本机加密保存当前和之后复制的文字。可在设置中暂停记录。",
            "Save current and future clipboard text encrypted on this device. Pause recording in Settings.",
        );
        for size in [(340., 300.), (420., 420.)] {
            let text = Text::open(cx, size, ClipboardHistory::new);
            text.frame(cx, |window, _| {
                let detail = window.find("history-detail");
                assert!(detail.visible());
                assert_eq!(detail.label(), Some(expected));
                assert!(detail.bounds().bottom() <= window.find("clipboard-enable").bounds().top());
            });
            assert!(text.events.borrow().is_empty());
            text.close(cx);
        }
        let settings = Settings::open(cx, (456., 400.), HistoryPreferences::new);
        settings.frame(cx, |window, _| {
            let detail = window.find("history-detail");
            assert_eq!(detail.label(), Some(expected));
            assert!(detail.visible());
            if language == Language::SimplifiedChinese {
                assert!(detail.bounds().size.height <= px(24.));
            }
        });
        cx.set_global(ClipboardStatus {
            preferences: Preferences {
                enabled: true,
                limit: 50,
            },
            ..Default::default()
        });
        settings.frame(cx, |window, cx| {
            let detail = window.find("history-detail");
            assert_eq!(detail.label(), Some(super::Label::PauseNote.get(cx)));
        });
        assert!(settings.events.borrow().is_empty());
        settings.close(cx);
    }
}

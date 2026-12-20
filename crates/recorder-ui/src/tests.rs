use super::{AudioMode, Event, Phase, Presentation, Section, Toolbar, ToolbarEvent, time};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Focusable, TestAppContext, base::Root, px, size,
    test::TestWindowExt,
};
use lexift_ui::Appearance;
use std::{cell::RefCell, rc::Rc};

mod options;

fn presentation(phase: Phase) -> Presentation {
    Presentation {
        width: 1920,
        height: 1080,
        phase,
        audio: AudioMode::Mixed,
        video: Default::default(),
        elapsed: 0,
        drawing: false,
        audio_ready: true,
        pause: None,
        finish: None,
        preview_failed: false,
    }
}

#[gpui_kit::test]
fn confirmed_configuration_owns_pending_gate_and_menus(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        super::init(cx);
        Appearance::default().install(cx);
    });
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut view = None;
    let log = output.clone();
    let window: AnyWindowHandle = cx
        .open_window(size(px(620.), px(60.)), |w, cx| {
            let toolbar = cx.new(|cx| Toolbar::new(presentation(Phase::Ready), cx));
            toolbar.focus_handle(cx).focus(w, cx);
            App::subscribe(cx, &toolbar, move |_, event: &ToolbarEvent, _| {
                log.borrow_mut().push(event.clone())
            })
            .detach();
            view = Some(toolbar.clone());
            Root::new(toolbar, w, cx)
        })
        .into();
    let toolbar = view.unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        toolbar.update(cx, |t, cx| t.section(Some(Section::Audio), w, cx));
        w.render_frame(cx);
        toolbar.update(cx, |t, cx| {
            assert!(t.is_choosing());
            t.commit(cx);
            t.select(Event::ConfigureAudio(AudioMode::System), w, cx);
            assert_eq!(t.presentation.audio, AudioMode::Mixed);
            t.commit(cx);
            t.set_presentation(presentation(Phase::Ready), cx);
            t.section(Some(Section::Delay), w, cx);
        });
        w.render_frame(cx);
        toolbar.update(cx, |t, cx| {
            t.select(Event::StartAfter(5), w, cx);
            t.commit(cx);
            t.set_presentation(presentation(Phase::Recording), cx);
            t.toggle(cx);
            t.toggle(cx);
            t.set_presentation(presentation(Phase::Paused), cx);
            t.commit(cx)
        });
        w.render_frame(cx);
        w.remove_window();
    })
    .unwrap();
    assert_eq!(
        &*output.borrow(),
        &[
            ToolbarEvent::ControlsOpen(true),
            ToolbarEvent::ControlsOpen(false),
            ToolbarEvent::Request(Event::ConfigureAudio(AudioMode::System)),
            ToolbarEvent::ControlsOpen(true),
            ToolbarEvent::ControlsOpen(false),
            ToolbarEvent::Request(Event::StartAfter(5)),
            ToolbarEvent::Request(Event::Pause),
            ToolbarEvent::Request(Event::Finish),
        ]
    );
    let weak = toolbar.downgrade();
    drop(toolbar);
    cx.run_until_parked();
    assert!(weak.upgrade().is_none());
}
#[test]
fn elapsed_clock_does_not_wrap_at_one_hour() {
    assert_eq!(time(0), "00:00");
    assert_eq!(time(3599), "59:59");
    assert_eq!(time(3601), "1:00:01");
}

#[gpui_kit::test]
fn choices_are_reachable_with_real_button_dispatch_in_both_languages(cx: &mut TestAppContext) {
    use lexift_ui::{Accent, Language, Mode};
    cx.update(|cx| {
        gpui_kit::init(cx);
        super::init(cx);
        Appearance::default().install(cx);
    });
    for (language, theme) in [
        (Language::English, Mode::Dark),
        (Language::SimplifiedChinese, Mode::Light),
    ] {
        let events = Rc::new(RefCell::new(Vec::new()));
        let log = events.clone();
        let mut owner = None;
        let window: AnyWindowHandle = cx
            .open_window(size(px(620.), px(60.)), |w, cx| {
                let view = cx.new(|cx| Toolbar::new(presentation(Phase::Ready), cx));
                view.focus_handle(cx).focus(w, cx);
                App::subscribe(cx, &view, move |_, event: &ToolbarEvent, _| {
                    log.borrow_mut().push(event.clone())
                })
                .detach();
                owner = Some(view.clone());
                Root::new(view, w, cx)
            })
            .into();
        let owner = owner.unwrap();
        for accent in Accent::ALL {
            cx.update(|cx| {
                Appearance::default()
                    .with_language(language)
                    .with_mode(theme)
                    .with_accent(accent)
                    .install(cx)
            });
            cx.run_until_parked();
            for (page, choice) in [
                ("record-audio", "record-system"),
                ("record-video", "record-60"),
                ("record-timer", "delay-10"),
            ] {
                for target in [page, choice] {
                    cx.update_window(window, |_, w, cx| {
                        w.render_frame(cx);
                        let b = w.find(target).bounds();
                        assert!(
                            b.origin.x >= px(0.)
                                && b.origin.x + b.size.width <= px(620.)
                                && b.origin.y >= px(0.)
                                && b.origin.y + b.size.height <= px(60.),
                            "clipped {target}"
                        );
                        w.click(target, cx);
                    })
                    .unwrap();
                    cx.run_until_parked();
                }
                let last = events.borrow_mut().pop();
                assert!(
                    matches!(last, Some(ToolbarEvent::Request(_))),
                    "no action from {choice}: {last:?}"
                );
                owner.update(cx, |bar, cx| {
                    bar.set_presentation(presentation(Phase::Ready), cx)
                });
            }
        }
        cx.update_window(window, |_, w, _| w.remove_window())
            .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn shortcut_feedback_keeps_the_clock_visible_and_the_controls_live(cx: &mut TestAppContext) {
    use lexift_ui::{Language, Mode};
    use std::time::Duration;

    cx.update(|cx| {
        gpui_kit::init(cx);
        super::init(cx);
    });
    for (language, theme, label) in [
        (Language::English, Mode::Dark, "Pause shortcut unavailable"),
        (Language::SimplifiedChinese, Mode::Light, "完成快捷键不可用"),
    ] {
        cx.update(|cx| {
            Appearance::default()
                .with_language(language)
                .with_mode(theme)
                .install(cx);
        });
        for phase in [Phase::Recording, Phase::Paused] {
            let messages = Rc::new(RefCell::new(Vec::new()));
            let log = messages.clone();
            let window: AnyWindowHandle = cx
                .open_window(size(px(620.), px(60.)), |w, cx| {
                    let view = cx.new(|cx| {
                        let mut view = Toolbar::new(
                            presentation(phase).with_time(Duration::from_secs(3661)),
                            cx,
                        );
                        view.report(label.into(), cx);
                        view
                    });
                    view.focus_handle(cx).focus(w, cx);
                    App::subscribe(cx, &view, move |_, event: &ToolbarEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                    .detach();
                    Root::new(view, w, cx)
                })
                .into();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let timer = w.find("record-time");
                assert!(timer.label().is_some_and(|t| t.contains("1:01:01")));
                assert_eq!(
                    w.find("record-drag").label(),
                    Some(language.text("移动录制控制条", "Move recording controls"))
                );
                let alert = w.find("record-feedback");
                assert_eq!(alert.label(), Some(label));
                let mut edge = px(0.);
                for id in [
                    "record-drag",
                    "record-time",
                    "record-feedback",
                    "record-drawing",
                    "record-pause",
                    "record-finish",
                    "record-cancel",
                ] {
                    let node = w.find(id);
                    let b = node.bounds();
                    assert!(
                        node.visible()
                            && b.left() >= edge
                            && b.right() <= px(620.)
                            && b.top() >= px(0.)
                            && b.bottom() <= px(60.),
                        "overlap or clipping: {id}"
                    );
                    edge = b.right();
                }
                w.click("record-pause", cx);
            })
            .unwrap();
            cx.run_until_parked();
            let toggle = if phase == Phase::Recording {
                Event::Pause
            } else {
                Event::Resume
            };
            assert_eq!(&*messages.borrow(), &[ToolbarEvent::Request(toggle)]);
            cx.update_window(window, |_, w, _| w.remove_window())
                .unwrap();
            cx.run_until_parked();
        }
    }
}

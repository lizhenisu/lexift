use super::{
    Channel, Feedback, Item, Msg, NotificationType, Root, clear, dismiss_preview, install, layer,
    preview, show,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, MouseButton, Render, Role, Styled, TestAppContext, TestSupportExt, Window, div,
    px, size,
};
use gpui_kit::{
    component::WindowExt,
    test::{TestEventExt, TestWindowExt},
};
use lexift_ui::Language::{English, SimplifiedChinese};
use lexift_ui::{Appearance, Mode};
use std::time::Duration;

struct Host(FocusHandle);
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("host")
            .test_support()
            .size_full()
            .track_focus(&self.0)
    }
}

fn open(cx: &mut TestAppContext, width: f32) -> (AnyWindowHandle, FocusHandle) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        install(cx);
        Appearance::default().with_language(English).install(cx);
    });
    let focus = cx.update(|cx| cx.focus_handle().tab_stop(true));
    let window = cx.open_window(size(px(width), px(560.)), |w, cx| {
        let view = cx.new(|_| Host(focus.clone()));
        w.activate_window();
        focus.focus(w, cx);
        Root::new(view, w, cx)
    });
    cx.run_until_parked();
    (window.into(), focus)
}

fn mounted(w: &Window, cx: &App) -> Vec<Entity<Item>> {
    layer(w, cx)
        .read(cx)
        .stack
        .as_ref()
        .map_or_else(Vec::new, |stack| {
            stack
                .items
                .iter()
                .map(|(_, note, _)| note.clone())
                .collect()
        })
}

fn advance(cx: &mut TestAppContext, seconds: u64) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn app_feedback_tracks_language_without_replacing_the_toast_or_resetting_its_lifetime(
    cx: &mut TestAppContext,
) {
    let (window, focus) = open(cx, 820.);
    for (kind, message, role) in [
        (NotificationType::Success, Msg::HistoryCleared, Role::Status),
        (NotificationType::Error, Msg::QueueFull, Role::Alert),
        (
            NotificationType::Error,
            Msg::TranslationExitTimedOut,
            Role::Alert,
        ),
        (
            NotificationType::Error,
            Msg::TranslationExitSaveFailed,
            Role::Alert,
        ),
    ] {
        let id = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                show(kind, message, w, cx);
                let notes = mounted(w, cx);
                assert_eq!(notes.len(), 1);
                notes[0].entity_id()
            })
            .unwrap();
        for (seconds, language) in [(1, English), (1, SimplifiedChinese), (2, English)] {
            advance(cx, seconds);
            cx.update(|cx| {
                cx.global::<Appearance>()
                    .with_language(language)
                    .install(cx)
            });
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let notes = mounted(w, cx);
                assert_eq!(notes.len(), 1);
                assert_eq!(notes[0].entity_id(), id);
                let item = w.find("app-feedback");
                assert_eq!(item.role(), Some(role));
                assert_eq!(item.label(), Some(language.label(message)));
                let close = w.find("app-feedback-close");
                assert_eq!(
                    close.label(),
                    Some(language.text("关闭通知", "Dismiss notification"))
                );
                assert_eq!(close.role(), Some(Role::Button));
                assert!(close.visible() && focus.is_focused(w));
                assert!(
                    w.notifications(cx).is_empty(),
                    "no duplicate Kit close button"
                );
            })
            .unwrap();
        }
        // Five seconds plus GPUI Kit's entrance and exit animations, measured
        // from the original push. The last language switch was at four seconds.
        advance(cx, 2);
        advance(cx, 1);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(mounted(w, cx).is_empty());
            assert!(layer(w, cx).read(cx).clock.is_none());
            assert!(w.try_find("app-feedback").is_none());
            assert!(w.try_find("app-feedback-close").is_none());
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn panel_notices_occupy_one_row_and_leave_the_command_target_available(cx: &mut TestAppContext) {
    use lexift_commands::{Catalog, TOGGLE_THEME};
    use lexift_panel::Panel;
    use std::sync::Arc;

    cx.update(|cx| {
        gpui_kit::init(cx);
        install(cx);
        Appearance::default().with_language(English).install(cx);
    });
    let window = cx.open_window(size(px(568.), px(224.)), |w, cx| {
        let view = cx.new(|cx| Panel::new(Arc::new(Catalog::builtins()), w, cx));
        w.activate_window();
        Root::new(view, w, cx)
    });
    cx.run_until_parked();
    let window: AnyWindowHandle = window.into();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.input("toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let (panel, row) = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let panel = Root::read(w, cx)
                .view()
                .clone()
                .downcast::<Panel>()
                .ok()
                .unwrap();
            assert_eq!(panel.read(cx).preferred_height(), 176.);
            let row = w.find(TOGGLE_THEME.as_str()).bounds();
            panel.update(cx, |_, cx| {
                show(NotificationType::Error, Msg::SettingsSaveFailed, w, cx)
            });
            (panel, row)
        })
        .unwrap();
    for (language, message) in [
        (English, Msg::SettingsSaveFailed),
        (SimplifiedChinese, Msg::HistorySaveFailed),
    ] {
        advance(cx, 1);
        cx.update_window(window, |_, w, cx| {
            cx.global::<Appearance>()
                .with_language(language)
                .install(cx);
            show(NotificationType::Error, message, w, cx);
        })
        .unwrap();
        advance(cx, 1);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(panel.read(cx).preferred_height(), 224.);
            assert_eq!(w.find("panel-search").focused(), Some(true));
            assert_eq!(w.find(TOGGLE_THEME.as_str()).bounds(), row);
            let text = w.find("app-feedback");
            let close = w.find("app-feedback-close");
            assert_eq!(text.label(), Some(language.label(message)));
            assert!(text.visible() && close.visible());
            assert!(text.bounds().top() >= row.bottom());
            assert!(text.bounds().right() <= close.bounds().left());
            assert!(close.bounds().top() >= row.bottom());
            assert_eq!(mounted(w, cx).len(), 1);
        })
        .unwrap();
    }
    cx.update_window(window, |_, w, cx| w.click("app-feedback-close", cx))
        .unwrap();
    advance(cx, 1);
    let owner = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(panel.read(cx).preferred_height(), 176.);
            assert_eq!(w.find("panel-search").focused(), Some(true));
            assert!(w.try_find("app-feedback").is_none());
            show(NotificationType::Error, Msg::QueueFull, w, cx);
            layer(w, cx).downgrade()
        })
        .unwrap();
    advance(cx, 1);
    let weak = panel.downgrade();
    drop(panel);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("app-feedback").visible());
        w.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
    assert!(weak.upgrade().is_none() && owner.upgrade().is_none());
}

#[gpui_kit::test]
fn preview_wait_retraction_returns_keyboard_focus_and_releases_the_paused_stack(
    cx: &mut TestAppContext,
) {
    let (window, focus) = open(cx, 720.);
    let id = cx
        .update_window(window, |_, w, cx| {
            preview(Feedback::new("等待预览", "Waiting for preview"), w, cx)
        })
        .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(focus.is_focused(w));
        w.press("tab", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("record-preview-feedback-close").focused(),
            Some(true)
        );
    })
    .unwrap();
    advance(cx, 8);
    let item = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(layer(w, cx).read(cx).clock.is_none());
            let item = mounted(w, cx)[0].downgrade();
            dismiss_preview(id, w, cx);
            assert!(focus.is_focused(w));
            assert!(layer(w, cx).read(cx).clock.is_some());
            item
        })
        .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(focus.is_focused(w));
        assert!(w.try_find("record-preview-feedback").is_none());
        assert!(w.try_find("record-preview-feedback-close").is_none());
        assert!(layer(w, cx).read(cx).stack.is_none());
        assert!(layer(w, cx).read(cx).clock.is_none());
        dismiss_preview(id, w, cx);
        assert!(layer(w, cx).read(cx).clock.is_none());
        w.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
    assert!(item.upgrade().is_none());
}

#[gpui_kit::test]
fn obsolete_preview_wait_cannot_clear_a_later_error_or_other_channel(cx: &mut TestAppContext) {
    let (window, focus) = open(cx, 920.);
    cx.update_window(window, |_, w, cx| {
        show(NotificationType::Error, Msg::QueueFull, w, cx);
        let old = preview(Feedback::new("等待预览", "Waiting for preview"), w, cx);
        let current = preview(Feedback::new("录制已中断", "Recording interrupted"), w, cx);
        assert_ne!(old, current);
        dismiss_preview(old, w, cx);
    })
    .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(focus.is_focused(w));
        assert_eq!(mounted(w, cx).len(), 2);
        assert_eq!(
            w.find("record-preview-feedback").label(),
            Some("Recording interrupted")
        );
        assert_eq!(
            w.find("app-feedback").label(),
            Some(English.label(Msg::QueueFull))
        );
    })
    .unwrap();
    advance(cx, 6);
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(mounted(w, cx).is_empty());
        assert!(focus.is_focused(w));
        w.remove_window();
    })
    .unwrap();
}

#[gpui_kit::test]
fn notification_focus_pauses_timeout_and_keyboard_dismissal_returns_to_the_owner(
    cx: &mut TestAppContext,
) {
    let (window, focus) = open(cx, 360.);
    cx.update_window(window, |_, w, cx| {
        show(
            NotificationType::Error,
            Msg::TranslationExitSaveFailed,
            w,
            cx,
        );
    })
    .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(focus.is_focused(w));
        w.press("tab", cx);
        w.render_frame(cx);
        assert_eq!(w.find("app-feedback-close").focused(), Some(true));
    })
    .unwrap();
    advance(cx, 8);
    cx.update(|cx| {
        cx.global::<Appearance>()
            .with_language(SimplifiedChinese)
            .with_mode(Mode::Dark)
            .install(cx);
    });
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        let item = w.find("app-feedback-close");
        assert_eq!(item.label(), Some("关闭通知"));
        assert_eq!(item.focused(), Some(true));
        assert!(item.bounds().right() <= w.viewport_size().width);
        assert!(item.bounds().top() >= px(44.));
        assert!(layer(w, cx).read(cx).clock.is_none());
        w.press("enter", cx);
    })
    .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(focus.is_focused(w));
        assert!(mounted(w, cx).is_empty());
        w.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn recording_and_app_notices_are_bounded_and_stale_clicks_cannot_dismiss_replacements(
    cx: &mut TestAppContext,
) {
    let (window, focus) = open(cx, 660.);
    cx.simulate_window_scale_factor_change(window, 1.25);
    cx.update_window(window, |_, w, cx| {
        show(NotificationType::Error, Msg::QueueFull, w, cx);
        let old = mounted(w, cx)[0].entity_id();
        for _ in 0..20 {
            preview(Feedback::new("录制已中断", "Recording interrupted"), w, cx);
            show(NotificationType::Success, Msg::HistoryCleared, w, cx);
        }
        layer(w, cx).update(cx, |owner, cx| {
            owner.dismiss(Channel::App, Some(old), w, cx)
        });
    })
    .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(mounted(w, cx).len(), 2);
        assert_eq!(
            w.find("app-feedback").label(),
            Some(English.label(Msg::HistoryCleared))
        );
        assert_eq!(
            w.find("record-preview-feedback-close").label(),
            Some("Dismiss recording notification")
        );
        clear(w, cx);
    })
    .unwrap();
    advance(cx, 1);
    cx.update(|cx| {
        cx.global::<Appearance>()
            .with_language(SimplifiedChinese)
            .install(cx)
    });
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("app-feedback").is_none());
        assert_eq!(mounted(w, cx).len(), 1);
        let preview = w.find("record-preview-feedback");
        let button = w.find("record-preview-feedback-close");
        assert_eq!(preview.role(), Some(Role::Alert));
        assert_eq!(preview.label(), Some("录制已中断"));
        assert_eq!(button.label(), Some("关闭录制提示"));
        assert!(button.visible() && preview.bounds().right() <= button.bounds().left());
        w.click("record-preview-feedback-close", cx);
    })
    .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(mounted(w, cx).is_empty());
        assert!(focus.is_focused(w));
        w.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn notification_hover_pauses_auto_hide_and_teardown_releases_active_work(cx: &mut TestAppContext) {
    let (window, _) = open(cx, 640.);
    cx.update_window(window, |_, w, cx| {
        show(NotificationType::Error, Msg::ActionFailed, w, cx);
    })
    .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.hover("app-feedback", cx);
        w.render_frame(cx);
    })
    .unwrap();
    advance(cx, 8);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(layer(w, cx).read(cx).clock.is_none());
        let at = w.find("app-feedback").bounds().center();
        w.pointer_down(at, MouseButton::Middle, cx);
        w.pointer_up(at, MouseButton::Middle, cx);
    })
    .unwrap();
    advance(cx, 1);
    let (owner, item) = cx
        .update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(mounted(w, cx).is_empty());
            show(NotificationType::Error, Msg::ActionFailed, w, cx);
            w.render_frame(cx);
            let owner = layer(w, cx);
            assert!(owner.read(cx).clock.is_some());
            let item = mounted(w, cx)[0].downgrade();
            w.remove_window();
            (owner.downgrade(), item)
        })
        .unwrap();
    cx.run_until_parked();
    assert!(owner.upgrade().is_none() && item.upgrade().is_none());
    advance(cx, 8);
}

#[gpui_kit::test]
fn leaving_a_notification_resumes_only_the_unspent_portion_of_its_timeout(cx: &mut TestAppContext) {
    let (window, _) = open(cx, 640.);
    cx.update_window(window, |_, w, cx| {
        show(NotificationType::Success, Msg::DefaultsRestored, w, cx);
    })
    .unwrap();
    advance(cx, 1);
    advance(cx, 2);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.hover("app-feedback", cx);
        w.render_frame(cx);
    })
    .unwrap();
    advance(cx, 8);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(layer(w, cx).read(cx).clock.is_none());
        assert_eq!(mounted(w, cx).len(), 1);
        w.hover("host", cx);
        w.render_frame(cx);
    })
    .unwrap();
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(layer(w, cx).read(cx).clock.is_some());
        assert!(w.find("app-feedback-close").visible());
    })
    .unwrap();
    // Two seconds elapsed before hover. After three more active seconds
    // the toast should be leaving, and after a fourth it must be gone.
    advance(cx, 2);
    advance(cx, 1);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(mounted(w, cx).is_empty());
        assert!(layer(w, cx).read(cx).clock.is_none());
        w.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn narrow_quit_notice_leaves_space_for_the_heading_and_first_control(cx: &mut TestAppContext) {
    quit_notice_bounds(cx, 672.);
}

#[gpui_kit::test]
fn wide_quit_notice_preserves_the_same_text_measure(cx: &mut TestAppContext) {
    quit_notice_bounds(cx, 916.);
}

fn quit_notice_bounds(cx: &mut TestAppContext, width: f32) {
    let (window, _) = open(cx, width);
    cx.update(|cx| cx.set_reduce_motion(true));
    for language in [English, SimplifiedChinese] {
        for message in [Msg::TranslationExitSaveFailed, Msg::TranslationExitTimedOut] {
            cx.update_window(window, |_, w, cx| {
                cx.global::<Appearance>()
                    .with_language(language)
                    .install(cx);
                show(NotificationType::Error, message, w, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let label = w.find("app-feedback");
                let close = w.find("app-feedback-close");
                assert_eq!(label.label(), Some(language.label(message)));
                assert!(label.bounds().left() >= px(344.));
                assert!(label.bounds().size.width <= px(254.));
                assert!(
                    label.bounds().size.height <= px(40.),
                    "{language:?} {message:?} {:?}",
                    label.bounds()
                );
                assert!(close.bounds().left() >= label.bounds().right() - px(1.));
                assert!(close.bounds().right() <= px(width));
                clear(w, cx);
            })
            .unwrap();
            advance(cx, 1);
        }
    }
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
}

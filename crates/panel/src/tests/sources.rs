use super::*;
use crate::{ACQUIRE, PREVIEW, PanelRequest, Preview, SourceInfo};
use lexift_commands::{Source, Target};
mod tools;

const SELECT: SourceInfo = SourceInfo::Selection {
    revision: 17,
    characters: 12,
};
const CLIP: SourceInfo = SourceInfo::ClipboardText {
    version: 23,
    characters: 18,
};
const NEXT: SourceInfo = SourceInfo::ClipboardText {
    version: 24,
    characters: 14,
};
const SELECT_ROW: &str = "selection-context.preview";
const CLIP_ROW: &str = "clipboard-context.preview";

#[gpui_kit::test]
async fn another_window_cannot_accept_a_matching_first_request(cx: &mut TestAppContext) {
    let first = Fixture::open(cx).await;
    first.deliver(cx, &[CLIP]);
    first.frame(cx, |window, cx| window.press("tab", cx));
    let request = first.request();
    first.frame(cx, |window, _| window.remove_window());
    drop(first);
    cx.run_until_parked();
    let second = Fixture::open(cx).await;
    second.deliver(cx, &[CLIP]);
    second.frame(cx, |window, cx| window.press("tab", cx));
    let replacement = second.request();
    assert_eq!(request.target, replacement.target);
    assert_ne!(request, replacement);
    assert!(!second.respond(cx, request));
    assert!(second.respond(cx, replacement));
}

#[gpui_kit::test]
async fn controller_and_subscription_retire_with_their_panel(cx: &mut TestAppContext) {
    let opened = Fixture::open(cx).await;
    let retired = opened.panel.downgrade();
    let owner = cx.new(|_| ());
    let weak = owner.downgrade();
    opened
        .panel
        .update(cx, |panel, cx| panel.attach_session(owner.into_any(), cx));
    assert!(weak.upgrade().is_some());
    opened.frame(cx, |window, _| window.remove_window());
    drop(opened);
    cx.run_until_parked();
    assert!(retired.upgrade().is_none(), "the panel is still retained");
    cx.update(|_| ());
    assert!(weak.upgrade().is_none());
}

impl Fixture {
    fn deliver(&self, cx: &mut TestAppContext, items: &[SourceInfo]) {
        self.panel
            .update(cx, |panel, cx| panel.set_sources(items.to_vec(), cx));
        let height = self.height(cx);
        cx.simulate_window_resize(self.window, size(px(568.), px(height)));
    }

    fn request(&self) -> PanelRequest {
        let PanelEvent::Context(req) = *self.events.borrow().last().unwrap() else {
            panic!("expected source command")
        };
        req
    }

    fn respond(&self, cx: &mut TestAppContext, request: PanelRequest) -> bool {
        self.panel.update(cx, |panel, cx| {
            panel.finish_preview(
                request,
                Preview::Text {
                    text: "fixture".into(),
                    clipped: false,
                },
                cx,
            )
        })
    }
}

#[gpui_kit::test]
async fn only_uninteracted_sessions_can_switch_to_late_selection(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.deliver(cx, &[CLIP]);
    session.frame(cx, |window, _| {
        assert_eq!(window.find(CLIP_ROW).selected(), Some(true));
        assert!(window.try_find("panel-preview").is_none());
    });
    session.deliver(cx, &[CLIP, SELECT]);
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(SELECT_ROW).selected(), Some(true));
        assert_eq!(
            window.find(SELECT_ROW).label(),
            Some("Preview content · Selection")
        );
        assert_eq!(
            window.find(CLIP_ROW).label(),
            Some("Preview content · Clipboard")
        );
        assert_eq!(window.find("panel-search").focused(), Some(true));
        window.press("down", cx);
        window.press("tab", cx);
    });
    let request = session.request();
    assert_eq!(request.target, Target::new(PREVIEW, CLIP.source()));
    assert!(session.respond(cx, request));
    session.deliver(cx, &[CLIP]);
    session.deliver(cx, &[SELECT, CLIP]);
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(CLIP_ROW).selected(), Some(true));
        assert!(
            window
                .find("panel-preview")
                .label()
                .unwrap()
                .contains("fixture")
        );
        assert_eq!(window.find("panel-search").focused(), Some(true));
        window.press("escape", cx);
        assert!(window.try_find("panel-preview").is_none());
    });
    assert!(!session.respond(cx, request));
}

#[gpui_kit::test]
async fn stale_completion_and_stale_click_do_not_target_the_replacement(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.deliver(cx, &[CLIP]);
    session.frame(cx, |window, cx| window.press("enter", cx));
    let original = session.request();
    session.deliver(cx, &[NEXT, SELECT]);
    assert!(!session.respond(cx, original));
    session
        .panel
        .update(cx, |view, cx| view.run(Some(original.target), cx));
    session.frame(cx, |window, cx| {
        assert_ne!(window.find(CLIP_ROW).selected(), Some(true));
        assert_ne!(window.find(SELECT_ROW).selected(), Some(true));
        assert!(window.find("panel-feedback").visible());
        window.press("enter", cx);
    });
    assert_eq!(session.events.borrow().len(), 1);
    session.frame(cx, |window, cx| {
        window.press("down", cx);
        window.press("enter", cx);
    });
    assert_eq!(session.request().target.source, SELECT.source());
    assert_ne!(session.request(), original);
}

#[gpui_kit::test]
async fn query_and_ime_do_not_let_late_results_steal_target_or_preview(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.frame(cx, |window, cx| {
        let bounds = window.find("panel-search").bounds();
        let mut input = TestInput::new(
            ElementInputHandler::new(bounds, session.panel.read(cx).input.clone()),
            window,
        );
        input.compose_text(None, "yulan", Some(5..5), cx);
    });
    session.deliver(cx, &[CLIP]);
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(OPEN_SETTINGS.as_str()).selected(), Some(true));
        window.press("enter", cx);
        let bounds = window.find("panel-search").bounds();
        let mut input = TestInput::new(
            ElementInputHandler::new(bounds, session.panel.read(cx).input.clone()),
            window,
        );
        assert_eq!(input.marked_text_range(cx), Some(0..5));
        input.commit_text("预览", cx);
    });
    assert!(session.events.borrow().is_empty());
    session.deliver(cx, &[CLIP, SELECT]);
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(CLIP_ROW).selected(), Some(true));
        window.press("tab", cx);
        window.press("escape", cx);
        assert_eq!(window.find("panel-search").value(), Some("预览"));
        window.press("escape", cx);
        assert_eq!(window.find("panel-search").value(), Some(""));
        window.press("escape", cx);
    });
    assert_eq!(session.events.borrow().len(), 2);
    assert_eq!(session.events.borrow().last(), Some(&PanelEvent::Dismiss));
}

#[gpui_kit::test]
async fn acquisition_requires_explicit_selection_and_cannot_be_repeated(cx: &mut TestAppContext) {
    let session = Fixture::open(cx).await;
    session.deliver(cx, &[SourceInfo::Request(88)]);
    session.frame(cx, |window, cx| {
        assert_eq!(window.find(OPEN_SETTINGS.as_str()).selected(), Some(true));
        window.click(ACQUIRE.as_str(), cx);
        window.press("enter", cx);
    });
    assert_eq!(session.events.borrow().len(), 1);
    assert_eq!(
        session.request().target,
        Target::new(ACQUIRE, Source::SelectionRequest(88))
    );
}

#[gpui_kit::test]
async fn preview_collapses_and_invalidates_prior_responses_on_the_same_object(
    cx: &mut TestAppContext,
) {
    let session = Fixture::open(cx).await;
    session.deliver(cx, &[CLIP]);
    session.frame(cx, |window, cx| window.press("tab", cx));
    let old = session.request();
    session.frame(cx, |window, cx| {
        window.press("tab", cx);
        window.press("tab", cx);
    });
    let latest = session.request();
    assert_ne!(old, latest);
    assert!(!session.respond(cx, old));
    assert!(session.respond(cx, latest));
    session.frame(cx, |window, cx| window.input("fixture", cx));
    session.frame(cx, |window, _| {
        assert!(window.find("panel-empty").visible());
        assert!(window.try_find("panel-preview").is_none());
    });
}

#[gpui_kit::test]
async fn clipped_list_keeps_search_and_selection_visible_after_keyboard_steps(
    cx: &mut TestAppContext,
) {
    let session = Fixture::open(cx).await;
    session
        .panel
        .update(cx, |panel, _| panel.set_max_height(328.));
    session.deliver(cx, &[SELECT, CLIP]);
    // Two complete groups occupy 292 DIPs; a third heading on its own
    // would fit in 328, but must be scrolled together with the third row.
    assert_eq!(session.height(cx), 292.);
    session.frame(cx, |window, cx| {
        for _ in 0..5 {
            window.press("down", cx);
        }
        window.render_frame(cx);
        let selected = window.find(QUIT.as_str());
        assert_eq!(selected.selected(), Some(true));
        assert!(
            selected.bounds().bottom() <= px(252.),
            "{:?}",
            selected.bounds()
        );
        assert_eq!(window.find("panel-search").focused(), Some(true));
    });
}

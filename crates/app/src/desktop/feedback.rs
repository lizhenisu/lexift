//! One window-local stack, with at most one application notice and one
//! recording notice. Kit's styled Notification has an English-only built-in
//! close button; its Base stack lets the application own the accessible names.
#[cfg(test)]
#[path = "feedback_tests.rs"]
mod feedback_tests;
mod view;

use gpui_kit::{
    App, AppContext, Context, Entity, EntityId, FocusHandle, Task, WeakEntity, WeakFocusHandle,
    Window,
    base::{
        Root, RootPlugin, ToastManager, ToastMotion, ToastOptions, ToastStackState,
        ToastTransitionStatus,
    },
    component::notification::NotificationType,
};
use lexift_panel::Panel;
use lexift_recorder_ui::Feedback;
use lexift_ui::Msg;
use std::time::Duration;

#[derive(Copy, Clone, Eq, PartialEq)]
enum Channel {
    App,
    Preview,
}

enum Message {
    App(NotificationType, Msg),
    Preview(Feedback),
}

impl Message {
    fn channel(&self) -> Channel {
        match self {
            Self::App(..) => Channel::App,
            Self::Preview(_) => Channel::Preview,
        }
    }
}

struct Item {
    message: Message,
    close: FocusHandle,
}

struct Stack {
    items: ToastManager<Channel, Entity<Item>>,
    layout: ToastStackState,
    scope: FocusHandle,
    previous: Option<WeakFocusHandle>,
    panel: Option<WeakEntity<Panel>>,
}

impl Stack {
    fn remember_focus(&mut self, w: &Window, cx: &App) {
        if !self.scope.contains_focused(w, cx)
            && let Some(focus) = w.focused(cx)
        {
            self.previous = Some(focus.downgrade());
        }
    }

    fn release_focus(&self, channel: Channel, w: &mut Window, cx: &mut App) {
        if let Some(item) = self.items.get(&channel)
            && item.read(cx).close.is_focused(w)
            && let Some(previous) = self.previous.as_ref().and_then(WeakFocusHandle::upgrade)
        {
            previous.focus(w, cx);
        }
    }
}

#[derive(Default)]
struct Layer {
    // Idle windows have no focus handles, timers or stack resources.
    stack: Option<Box<Stack>>,
    clock: Option<Task<()>>,
}

// Only the panel mounts the same stack in its layout. Both links are weak,
// so a pending animation cannot keep a window or its search session alive.
struct InlineNotice {
    owner: WeakEntity<Layer>,
    _changes: gpui_kit::Subscription,
}

impl RootPlugin for Layer {
    fn has_open_layers(&self, _: &App) -> bool {
        self.stack
            .as_ref()
            .is_some_and(|stack| stack.panel.is_none())
    }
}

pub(super) fn install(cx: &mut App) {
    Root::register_plugin::<Layer>(cx, |_, _| Layer::default());
}

fn layer(w: &Window, cx: &App) -> Entity<Layer> {
    Root::read(w, cx)
        .plugin::<Layer>()
        .expect("feedback installed before desktop windows")
}

pub(super) fn show(kind: NotificationType, message: Msg, w: &mut Window, cx: &mut App) {
    layer(w, cx).update(cx, |layer, cx| {
        layer.push(Message::App(kind, message), w, cx);
    });
}

pub(super) fn preview(message: Feedback, w: &mut Window, cx: &mut App) -> EntityId {
    layer(w, cx).update(cx, |layer, cx| layer.push(Message::Preview(message), w, cx))
}

/// A decoder can finish after the user dismissed its warning or another
/// recording error took its place. Only dismiss the exact item it supersedes.
pub(super) fn dismiss_preview(expected: EntityId, w: &mut Window, cx: &mut App) {
    layer(w, cx).update(cx, |layer, cx| {
        layer.dismiss(Channel::Preview, Some(expected), w, cx)
    });
}

pub(super) fn clear(w: &mut Window, cx: &mut App) {
    layer(w, cx).update(cx, |layer, cx| layer.dismiss(Channel::App, None, w, cx));
}

impl Layer {
    fn push(&mut self, message: Message, w: &mut Window, cx: &mut Context<Self>) -> EntityId {
        let channel = message.channel();
        let stack = self.stack.get_or_insert_with(|| {
            let panel = Root::read(w, cx).view().clone().downcast::<Panel>().ok();
            if let Some(panel) = panel.as_ref().map(Entity::downgrade) {
                // A dispatch failure can be reported from a panel callback.
                // Finish that update before touching the panel's layout.
                cx.defer_in(w, move |layer, _, cx| {
                    if layer.stack.is_none() {
                        return;
                    }
                    let owner = cx.entity();
                    let notice = cx.new(|cx| InlineNotice {
                        owner: owner.downgrade(),
                        _changes: cx.observe(&owner, |_, _, cx| cx.notify()),
                    });
                    let _ = panel.update(cx, |view, cx| {
                        view.set_notification(Some(notice.into()), cx)
                    });
                });
            }
            Box::new(Stack {
                items: ToastManager::new(ToastMotion::sonner()),
                layout: ToastStackState::default(),
                scope: cx.focus_handle(),
                previous: None,
                panel: panel.as_ref().map(Entity::downgrade),
            })
        });
        stack.remember_focus(w, cx);
        stack.release_focus(channel, w, cx);
        let item = cx.new(|cx| Item {
            message,
            close: cx.focus_handle().tab_stop(true),
        });
        let id = item.entity_id();
        stack.items.push(
            channel,
            item,
            ToastOptions {
                timeout: Some(Duration::from_secs(5)),
            },
            cx.background_executor().now(),
        );
        self.start(cx);
        cx.notify();
        id
    }

    fn dismiss(
        &mut self,
        channel: Channel,
        expected: Option<EntityId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(stack) = self.stack.as_mut() else {
            return;
        };
        if let Some(expected) = expected
            && stack
                .items
                .get(&channel)
                .is_none_or(|item| item.entity_id() != expected)
        {
            return;
        }
        if stack
            .items
            .dismiss(&channel, cx.background_executor().now())
        {
            stack.release_focus(channel, w, cx);
            self.start(cx);
            cx.notify();
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.clock.is_some() {
            return;
        }
        // ToastManager measures time between samples. Do not count time spent
        // reading or tabbing through a paused stack against the next sample.
        if let Some(stack) = &mut self.stack {
            stack.items.advance(cx.background_executor().now(), true);
        }
        self.clock = Some(cx.spawn(async move |owner, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if !owner
                    .update(cx, |layer, cx| layer.tick(cx))
                    .unwrap_or(false)
                {
                    return;
                }
            }
        }));
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(stack) = self.stack.as_mut() else {
            return false;
        };
        let paused = stack.layout.is_expanded();
        let changes = stack.items.advance(cx.background_executor().now(), paused);
        if changes.changed {
            cx.notify();
        }
        let running = stack
            .items
            .iter()
            .any(|(_, _, phase)| !paused || phase != ToastTransitionStatus::Present);
        if stack.items.is_empty() {
            if let Some(panel) = stack.panel.take() {
                let _ = panel.update(cx, |view, cx| view.set_notification(None, cx));
            }
            self.stack = None;
        }
        if !running && let Some(finishing) = self.clock.take() {
            // This is the last update of the current task. Do not cancel it
            // from inside its own future. Closing a live window cancels it.
            finishing.detach();
        }
        running
    }
}

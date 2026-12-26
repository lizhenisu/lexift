use super::{Channel, InlineNotice, Item, Layer, Message, Panel};
use gpui_kit::{
    assets::IconName,
    base::{ToastMotion, ToastStack, ToastTransitionStatus},
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        animation::cubic_bezier,
        button::{Button, ButtonVariants},
        h_flex,
        notification::NotificationType,
    },
    prelude::FluentBuilder as _,
    *,
};
use lexift_ui::Appearance;

impl Layer {
    fn card(
        item: &Entity<Item>,
        phase: ToastTransitionStatus,
        compact: bool,
        inline: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = item.entity_id();
        let item = item.read(cx);
        let language = cx.global::<Appearance>().language();
        let channel = item.message.channel();
        let (name, dismiss, hint) = match channel {
            Channel::App => (
                "app-feedback",
                "app-feedback-close",
                language.text("关闭通知", "Dismiss notification"),
            ),
            Channel::Preview => (
                "record-preview-feedback",
                "record-preview-feedback-close",
                language.text("关闭录制提示", "Dismiss recording notification"),
            ),
        };
        let (kind, text) = match &item.message {
            Message::App(kind, message) => (*kind, SharedString::from(language.label(*message))),
            Message::Preview(message) => (NotificationType::Error, message.text(language)),
        };
        let theme = cx.theme();
        let (symbol, tint, role) = match kind {
            NotificationType::Error => (IconName::CircleX, theme.danger, Role::Alert),
            NotificationType::Warning => (IconName::TriangleAlert, theme.warning, Role::Alert),
            NotificationType::Success => (IconName::CircleCheck, theme.success, Role::Status),
            NotificationType::Info => (IconName::Info, theme.info, Role::Status),
        };
        let closing = phase == ToastTransitionStatus::Ending;
        let body = h_flex()
            .id(("notice", key))
            .occlude()
            .relative()
            .w_full()
            .text_color(theme.popover_foreground)
            .when_else(
                inline,
                |row| {
                    row.h(rems(Panel::NOTIFICATION_HEIGHT))
                        .pl_5()
                        .pr_4()
                        .bg(tint.opacity(0.07))
                },
                |card| {
                    card.border_1()
                        .border_color(theme.border)
                        .bg(theme.popover)
                        .rounded(theme.radius_lg)
                        .shadow_md()
                        .py(px(if compact { 8. } else { 12. }))
                        .pl_4()
                        .pr_2()
                },
            )
            .gap_2()
            .child(
                Icon::default()
                    .path(symbol.path())
                    .size_4()
                    .text_color(tint),
            )
            .child(
                div()
                    .id(name)
                    .test_support()
                    .accessibility_id(name)
                    .role(role)
                    .aria_label(text.clone())
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .line_height(px(20.))
                    .child(text),
            )
            .child(
                Button::new(dismiss)
                    .track_focus(&item.close)
                    .accessibility_id(dismiss)
                    .accessibility_label(hint)
                    .tooltip(hint)
                    .icon(Icon::default().path(IconName::X.path()).size_4())
                    .ghost()
                    .small()
                    .disabled(closing)
                    .on_click(cx.listener(move |layer, _, w, cx| {
                        cx.stop_propagation();
                        layer.dismiss(channel, Some(key), w, cx);
                    })),
            )
            .on_aux_click(cx.listener(move |layer, event: &ClickEvent, w, cx| {
                if event.is_middle_click() {
                    cx.stop_propagation();
                    layer.dismiss(channel, Some(key), w, cx);
                }
            }));
        if cx.reduce_motion() {
            return body.into_any_element();
        }
        let motion = ToastMotion::sonner();
        let duration = if closing {
            motion.exit_duration
        } else {
            motion.duration
        };
        // Keep even the first animated frame below the caption. The animation
        // belongs to the item, so translating its contents never restarts it.
        body.with_animation(
            (if closing { "leave" } else { "enter" }, key),
            Animation::new(duration).with_easing(cubic_bezier(0.25, 0.1, 0.25, 1.)),
            move |element, progress| {
                let opacity = if closing { 1. - progress } else { progress };
                element
                    .opacity(opacity)
                    .when(!inline, |card| card.top(px(-8.) * (1. - opacity)))
            },
        )
        .into_any_element()
    }
}

impl Render for InlineNotice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.owner
            .update(cx, |layer, cx| layer.render_stack(window, cx))
            .unwrap_or_else(|_| Empty.into_any_element())
    }
}

impl Render for Layer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self
            .stack
            .as_ref()
            .is_some_and(|stack| stack.panel.is_some())
        {
            return Empty.into_any_element();
        }
        self.render_stack(window, cx)
    }
}

impl Layer {
    fn render_stack(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(stack) = self.stack.as_mut() else {
            return Empty.into_any_element();
        };
        stack.remember_focus(window, cx);
        if self.clock.is_none() {
            // ToastStack refreshes on hover/focus changes. Read its final
            // expansion state after this frame instead of polling while paused.
            cx.defer_in(window, |layer, _, cx| {
                if layer
                    .stack
                    .as_ref()
                    .is_some_and(|s| !s.layout.is_expanded())
                {
                    layer.start(cx);
                }
            });
        }
        let inline = stack.panel.is_some();
        let bounds = window.fully_visible_bounds();
        let theme = &cx.theme().notification;
        let margin = &theme.margins;
        // In narrow settings windows leave the heading readable and keep
        // two-line messages above the first row of interactive controls.
        let compact = bounds.size.width < px(744.);
        // Hold the line measure steady when moving between displays. A
        // wider card leaves the last word of both English alerts on its own.
        let preferred = theme.width.min(px(336.));
        let width = (bounds.size.width - margin.left - margin.right)
            .max(px(0.))
            .min(preferred);
        let mut group = ToastStack::new("desktop-notifications", stack.layout.clone())
            .focus_handle(stack.scope.clone())
            .placement(Anchor::TopRight)
            .when_else(
                inline,
                |group| group.w_full(),
                |group| {
                    group
                        .absolute()
                        .top(bounds.top() + margin.top)
                        .right(window.viewport_size().width - bounds.right() + margin.right)
                        .w(width)
                        .max_h(bounds.size.height)
                },
            );
        for (_, item, phase) in stack.items.visible(theme.max_items) {
            group = group.item(
                ("notice-row", item.entity_id()),
                Self::card(item, phase, compact, inline, cx),
            );
        }
        if inline {
            return group.into_any_element();
        }
        // Kit defers a dialog above normal content. These messages must stay
        // readable while an exit confirmation or settings operation is active.
        deferred(div().absolute().inset_0().child(group))
            .with_priority(12)
            .into_any_element()
    }
}

use super::{
    Panel,
    context::previewable,
    presentation::{row_id, source_label},
};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, KeyUpEvent, MouseButton, ParentElement as _,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Sizable as _, h_flex,
        input::{Enter, Escape, Input, MoveDown, MoveUp},
        kbd::Kbd,
        list::ListItem,
        live_region::LiveRegion,
        scroll::ScrollableElement as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    rems,
};
use lexift_commands::{Command, Target};
use lexift_ui::Msg;

const ROW: f32 = 3.;
const GAP: f32 = 0.25;
const EMPTY: f32 = 4.25;

pub(super) fn height_in_rems(count: usize) -> f32 {
    // Independent search field and insets (4.5), list bottom inset (0.75),
    // keyboard hints including the window's hairlines (2.75).
    8. + if count == 0 {
        EMPTY
    } else {
        count as f32 * ROW + count.saturating_sub(1) as f32 * GAP
    }
}

impl Panel {
    fn navigate(&mut self, step: isize, cx: &mut Context<Self>) {
        if !self.input.read(cx).is_composing() {
            cx.stop_propagation();
            if self.context.busy() {
                return;
            }
            self.sync_query(cx);
            self.context.interact();
            self.context.feedback = None;
            self.context.retire_preview(cx);
            self.results.step(step);
            self.reveal_selection();
            cx.notify();
        }
    }

    fn accessible_name(&self, target: Target, command: &Command) -> SharedString {
        let title = self.language.text(command.zh(), command.en());
        if previewable(target.source) {
            format!("{title} · {}", source_label(target.source, self.language)).into()
        } else {
            title.into()
        }
    }

    fn row(&self, target: Target, command: &Command, cx: &mut Context<Self>) -> ListItem {
        let id = command.id();
        let label = self.language.text(command.zh(), command.en());
        let selected = self.results.selected() == Some(target);
        let key = row_id(target);
        let short_source = !self.applied_query.trim().is_empty() && previewable(target.source);
        let recent = self.recents.contains(&id);
        let theme = cx.theme();
        let icon_color = if selected {
            theme.primary
        } else {
            theme.muted_foreground
        };
        ListItem::new(key.clone())
            .accessibility_id(key.clone())
            .role(Role::ListBoxOption)
            .accessibility_label(self.accessible_name(target, command))
            .when(recent, |item| {
                item.aria_description(self.language.label(Msg::PanelRecentDescription))
            })
            .aria_selected(selected)
            .selected(selected)
            .h(rems(ROW))
            .flex_none()
            .rounded(theme.radius_lg)
            // Reserve the same frame as the input so press feedback cannot
            // shift the icon or the text column at fractional DPI.
            .border_1()
            .border_color(theme.border.opacity(0.))
            .active(|style| style.bg(theme.selection).border_color(theme.ring))
            .child(
                h_flex()
                    .gap_2()
                    .w_full()
                    .child(
                        Icon::default()
                            .path(format!("icons/{}.svg", command.icon()))
                            .size_5()
                            .text_color(icon_color),
                    )
                    .child(
                        div()
                            .id("command-label")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(label),
                    )
                    .when(short_source, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(icon_color)
                                .child(source_label(target.source, self.language)),
                        )
                    })
                    .when(recent && !short_source, |row| {
                        let marker: SharedString = format!("recent-{key}").into();
                        let text = self.language.label(Msg::PanelRecent);
                        row.child(
                            div()
                                .id(marker.clone())
                                .test_support()
                                .role(Role::Label)
                                .accessibility_id(marker)
                                // The Windows adapter reads a Label's name from its value.
                                .aria_value(text)
                                .flex_none()
                                .text_xs()
                                .text_color(if selected {
                                    theme.accent_foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .child(text),
                        )
                    })
                    // Selection moves only the return glyph, never the metadata.
                    .child(div().size_4().flex_none().when(selected, |slot| {
                        slot.child(
                            Icon::new(IconName::CornerDownLeft)
                                .size_4()
                                .text_color(icon_color),
                        )
                    })),
            )
            // A pointer activation must leave the input ready for more typing.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                    // The first release already runs the command. In particular,
                    // a second release must not immediately undo a theme change.
                    if event.click_count() == 1 {
                        this.run(Some(target), cx)
                    }
                }),
            )
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.results.items().is_empty();
        let mut rows = Vec::new();
        for (index, &target) in self.results.items().iter().enumerate() {
            if self.has_header(index) {
                rows.push(self.header(target.source, cx));
            }
            if let Some(command) = self.catalog.get(target.id) {
                rows.push(self.row(target, command, cx).into_any_element());
            }
        }
        v_flex()
            .id("panel-results")
            .role(Role::ListBox)
            .aria_label(self.language.label(Msg::PanelCommands))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_4()
            .pb_3()
            .gap(rems(GAP))
            .children(rows)
            .when(empty, |list| {
                let message = self.language.label(Msg::PanelNoResultsHint);
                list.child(
                    h_flex()
                        .id("panel-empty")
                        .test_support()
                        .role(Role::Status)
                        .aria_label(message)
                        .h(rems(EMPTY))
                        .justify_center()
                        .gap_2()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(Icon::new(IconName::SearchX).size_4())
                        .child(message),
                )
            })
            .vertical_scrollbar(&self.scroll)
    }

    fn announcement(&self) -> LiveRegion {
        let label = self
            .results
            .selected()
            .and_then(|target| {
                self.catalog
                    .get(target.id)
                    .map(|command| self.accessible_name(target, command))
            })
            .unwrap_or_else(|| self.language.label(Msg::PanelNoResults).into());
        // Keep keyboard focus on the editable field while announcing navigation.
        LiveRegion::new("panel-selection", label)
            .absolute()
            .size_0()
            .overflow_hidden()
    }

    fn hints(&self, cx: &Context<Self>) -> impl IntoElement {
        let language = self.language;
        let theme = cx.theme();
        let escape = if self.context.expanded.is_some() {
            language.label(Msg::CollapsePreview)
        } else if self.input.read(cx).value().is_empty() {
            language.label(Msg::PanelClose)
        } else {
            language.label(Msg::PanelClearSearch)
        };
        h_flex()
            .flex_none()
            .h(rems(2.625))
            .px_5()
            .gap_4()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .when(self.results.items().len() > 1, |hints| {
                hints.child(
                    h_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .bg(theme.muted)
                                .rounded(theme.radius_tokens().sm)
                                .px_1()
                                .py_0p5()
                                .child(Icon::new(IconName::ArrowUp).size_3())
                                .child(Icon::new(IconName::ArrowDown).size_3()),
                        )
                        .child(language.label(Msg::PanelSelect)),
                )
            })
            .when(self.results.selected().is_some(), |hints| {
                hints.child(
                    h_flex()
                        .gap_2()
                        .child(Kbd::label("Enter"))
                        .child(language.label(Msg::PanelRun)),
                )
            })
            .when(
                self.context.expanded.is_none()
                    && self
                        .results
                        .selected()
                        .is_some_and(|t| previewable(t.source)),
                |hints| {
                    hints.child(
                        h_flex()
                            .gap_2()
                            .child(Kbd::label("Tab"))
                            .child(language.label(Msg::PreviewAction)),
                    )
                },
            )
            .child(div().flex_1())
            .child(h_flex().gap_2().child(Kbd::label("Esc")).child(escape))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = Input::new(&self.input)
            .id("panel-search")
            .accessibility_id("panel-search")
            .aria_label(self.language.label(Msg::PanelSearch))
            .large()
            .px_3()
            .gap_2()
            .cleanable(true)
            .prefix(
                Icon::new(IconName::Search)
                    .size_5()
                    .text_color(cx.theme().muted_foreground),
            );

        v_flex()
            .size_full()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            // Reuse the focused Input's action bindings. No global key handlers
            // or per-window registrations persist after the panel closes.
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.navigate(-1, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.navigate(1, cx)))
            .capture_action(cx.listener(|this, action: &Enter, _, cx| {
                if !action.secondary && !action.shift && !this.input.read(cx).is_composing() {
                    cx.stop_propagation();
                    if !this.enter_held {
                        this.enter_held = true;
                        this.sync_query(cx);
                        if let Some(target) =
                            this.results.selected().filter(|t| t.id == super::ACQUIRE)
                        {
                            // The native handoff requires the initiating key
                            // to be released and rejects any later input.
                            this.context.acquire_on_release = Some(target);
                        } else {
                            this.run(None, cx);
                        }
                    }
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if !this.input.read(cx).is_composing() {
                    cx.stop_propagation();
                    if !this.escape_held {
                        this.escape_held = true;
                        this.cancel(window, cx);
                    }
                }
            }))
            .capture_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "enter" => {
                        this.enter_held = false;
                        if let Some(target) = this.context.acquire_on_release.take()
                            && this.results.selected() == Some(target)
                        {
                            this.run(Some(target), cx);
                        }
                    }
                    "escape" => this.escape_held = false,
                    "tab" => this.context.tab_held = false,
                    _ => {}
                }
            }))
            .child(div().flex_none().p_4().pb_3().child(field))
            .child(self.list(cx))
            .children(self.preview_view(window, cx))
            .children(self.feedback_view(cx))
            .when_some(self.notification.clone(), |column, notice| {
                column.child(
                    div()
                        .flex_none()
                        .h(rems(Self::NOTIFICATION_HEIGHT))
                        .overflow_hidden()
                        .child(notice),
                )
            })
            .child(self.hints(cx))
            .child(self.announcement())
    }
}

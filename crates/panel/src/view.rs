use super::Panel;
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
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    rems,
};
use lexift_commands::Command;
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
            self.sync_query(cx);
            self.results.step(step);
            cx.notify();
        }
    }

    fn row(&self, command: &Command, cx: &mut Context<Self>) -> ListItem {
        let id = command.id();
        let label = self.language.text(command.zh(), command.en());
        let selected = self.results.selected() == Some(id);
        let recent = self.recents.contains(&id);
        let theme = cx.theme();
        let icon_color = if selected {
            theme.primary
        } else {
            theme.muted_foreground
        };
        ListItem::new(id.as_str())
            .accessibility_id(id.as_str())
            .role(Role::ListBoxOption)
            .accessibility_label(label)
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
                    .when(recent, |row| {
                        let marker: SharedString = format!("recent-{}", id.as_str()).into();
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
            .on_click(cx.listener(move |this, _, _, cx| this.run(Some(id), cx)))
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.results.ids().is_empty();
        v_flex()
            .id("panel-results")
            .role(Role::ListBox)
            .aria_label(self.language.label(Msg::PanelCommands))
            .flex_none()
            .px_4()
            .pb_3()
            .gap(rems(GAP))
            .children(
                self.results
                    .ids()
                    .iter()
                    .filter_map(|id| self.catalog.get(*id).map(|command| self.row(command, cx))),
            )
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
    }

    fn announcement(&self) -> LiveRegion {
        let label = self
            .results
            .selected()
            .and_then(|id| self.catalog.get(id))
            .map(|command| self.language.text(command.zh(), command.en()))
            .unwrap_or_else(|| self.language.label(Msg::PanelNoResults));
        // Keep keyboard focus on the editable field while announcing navigation.
        LiveRegion::new("panel-selection", label)
            .absolute()
            .size_0()
            .overflow_hidden()
    }

    fn hints(&self, cx: &Context<Self>) -> impl IntoElement {
        let language = self.language;
        let theme = cx.theme();
        let escape = if self.input.read(cx).value().is_empty() {
            language.label(Msg::PanelClose)
        } else {
            language.label(Msg::PanelClearSearch)
        };
        h_flex()
            .flex_1()
            .min_h_0()
            .px_5()
            .gap_4()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .when(self.results.ids().len() > 1, |hints| {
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
            .child(div().flex_1())
            .child(h_flex().gap_2().child(Kbd::label("Esc")).child(escape))
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                        this.run(None, cx);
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
            .capture_key_up(cx.listener(|this, event: &KeyUpEvent, _, _| {
                match event.keystroke.key.as_str() {
                    "enter" => this.enter_held = false,
                    "escape" => this.escape_held = false,
                    _ => {}
                }
            }))
            .child(div().flex_none().p_4().pb_3().child(field))
            .child(self.list(cx))
            .child(self.hints(cx))
            .child(self.announcement())
    }
}

use super::{
    Page, Settings, SettingsEvent, icon,
    operations::{Confirmation, Operation, Resource, SystemState},
    shortcuts::{FeatureStatus, ShortcutStatus},
};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        h_flex,
        kbd::Kbd,
        switch::Switch,
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use lexift_ui::{Language, Msg};

#[cfg(test)]
mod tests;

fn heading(name: &'static str) -> impl IntoElement {
    div().font_weight(FontWeight::SEMIBOLD).child(name)
}

fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .whitespace_normal()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

// A bare text child only paints. Name the existing element so UI Automation
// can read the same message, without an additional layout or keyboard stop.
fn description(id: &'static str, role: Role, text: &'static str, cx: &App) -> impl IntoElement {
    caption(text, cx)
        .id(id)
        .test_support()
        .accessibility_id(id)
        .role(role)
        .aria_label(text)
}

fn separator(cx: &App) -> impl IntoElement {
    div().h_px().w_full().bg(cx.theme().border)
}

impl Settings {
    pub(super) fn selection_toolbar(
        &self,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = *cx.global::<FeatureStatus>();
        let name = lang.label(Msg::SelectionToolbar);
        let message = if state.failed {
            Msg::SelectionToolbarFailed
        } else {
            Msg::SelectionToolbarHelp
        };
        v_flex().gap_5().pt_2().child(separator(cx)).child(
            h_flex()
                .items_start()
                .gap_5()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(heading(name))
                        .child(description(
                            "selection-description",
                            Role::Status,
                            lang.label(message),
                            cx,
                        )),
                )
                .child(
                    Switch::new("selection-toolbar")
                        .mt_1()
                        .accessibility_label(name)
                        .checked(state.pending.unwrap_or(state.toolbar))
                        .disabled(state.pending.is_some())
                        .on_click(cx.listener(|_, enabled, _, cx| {
                            cx.emit(SettingsEvent::SelectionToolbar(*enabled))
                        })),
                ),
        )
    }

    pub(super) fn startup(&self, lang: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let state = *cx.global::<SystemState>();
        let name = lang.label(Msg::StartupLabel);
        let message = match state.startup {
            Some(_) => lang.label(Msg::StartupDescription),
            None => lang.label(Msg::StartupUnavailable),
        };
        v_flex().gap_5().pt_2().child(separator(cx)).child(
            h_flex()
                .items_start()
                .gap_5()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(heading(name))
                        .child(description(
                            "startup-description",
                            Role::Status,
                            message,
                            cx,
                        )),
                )
                .child(
                    Switch::new("startup")
                        .mt_1()
                        .accessibility_label(name)
                        .checked(match state.pending {
                            Some(Operation::Startup(requested)) => requested,
                            _ => state.startup.unwrap_or_default(),
                        })
                        .disabled(state.pending.is_some() || state.startup.is_none())
                        .on_click(cx.listener(|_, enabled, _, cx| {
                            cx.emit(SettingsEvent::Operation(Operation::Startup(*enabled)))
                        })),
                )
                .when(state.startup.is_none(), |row| {
                    row.child(
                        Button::new("startup-retry")
                            .accessibility_id("startup-retry")
                            .label(lang.label(Msg::Retry))
                            .outline()
                            .disabled(state.pending.is_some())
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(SettingsEvent::Operation(Operation::RefreshStartup))
                            })),
                    )
                }),
        )
    }

    pub(super) fn privacy(&self, lang: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let state = *cx.global::<SystemState>();
        let action = |id, label, symbol, confirm, disabled| {
            Button::new(id)
                .accessibility_id(id)
                .outline()
                .disabled(disabled)
                .icon(icon(symbol).size_4())
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| this.confirm(confirm, window, cx)))
        };
        let busy = state.pending.is_some();
        let count: SharedString = lang.recent_count(state.history_count).into();
        let history = lang.label(Msg::HistoryDescription);
        let reset = lang.label(Msg::ResetDescription);
        v_flex()
            .w_full()
            .gap_5()
            .child(
                v_flex()
                    .gap_2()
                    .child(heading(lang.label(Msg::RecentCommands)))
                    .child(description("history-description", Role::Group, history, cx))
                    .child(
                        h_flex()
                            .mt_1()
                            .gap_3()
                            .child(
                                div().flex_1().min_w_0().child(
                                    div()
                                        .id("history-count")
                                        .role(Role::Status)
                                        .accessibility_id("history-count")
                                        .aria_label(count.clone())
                                        .child(caption(count, cx)),
                                ),
                            )
                            .child(action(
                                "history-clear",
                                lang.label(Msg::ClearHistory),
                                IconName::Trash,
                                Confirmation::ClearRecent,
                                busy || state.history_count == Some(0),
                            )),
                    ),
            )
            .child(separator(cx))
            .child(
                v_flex()
                    .gap_3()
                    .items_start()
                    .child(heading(lang.label(Msg::ResetPreferences)))
                    .child(description("reset-description", Role::Group, reset, cx))
                    .child(action(
                        "preferences-reset",
                        lang.label(Msg::ResetPreferencesAction),
                        IconName::RotateCcw,
                        Confirmation::Reset,
                        busy,
                    )),
            )
    }

    pub(super) fn guide(&self, lang: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let status = *cx.global::<ShortcutStatus>();
        let theme = cx.theme();
        let keyboard = status.active();
        let message = match (keyboard.is_some(), status.tray_error().is_none()) {
            (true, true) => lang.label(Msg::GuideBothEntries),
            (true, false) => lang.label(Msg::GuideShortcutOnly),
            (false, true) => lang.label(Msg::GuideTrayOnly),
            (false, false) => lang.label(Msg::GuideNoEntries),
        };
        let search = lang.label(Msg::GuideSearch);
        let rows = [
            ("guide-type", search, search, None),
            (
                "guide-select",
                lang.label(Msg::GuideSelect),
                lang.label(Msg::GuideSelectDescription),
                Some(("Up", "Down")),
            ),
            (
                "guide-run",
                lang.label(Msg::GuideRun),
                lang.label(Msg::GuideRunDescription),
                Some(("Enter", "")),
            ),
            (
                "guide-escape",
                lang.label(Msg::GuideEscape),
                lang.label(Msg::GuideEscapeDescription),
                Some(("Esc", "")),
            ),
        ];
        v_flex()
            .w_full()
            .gap_5()
            .child(
                v_flex()
                    .rounded(theme.radius_lg)
                    .bg(theme.sidebar)
                    .p_4()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .flex_wrap()
                            .child(icon(IconName::PanelTop).size_5().text_color(theme.primary))
                            .child(heading(lang.label(Msg::GuideOpenPanel)))
                            .when_some(keyboard, |row, key| {
                                row.child(
                                    div()
                                        .id("guide-key")
                                        .test_support()
                                        .role(Role::Status)
                                        .accessibility_id("guide-key")
                                        .aria_label(key.to_string())
                                        .child(Kbd::label(key.to_string())),
                                )
                            }),
                    )
                    .child(description("guide-access", Role::Status, message, cx))
                    .when(status.tray_error().is_none(), |view| {
                        view.child(description(
                            "guide-tray",
                            Role::Group,
                            lang.label(Msg::GuideTrayMenu),
                            cx,
                        ))
                    })
                    .child(
                        h_flex().child(
                            Button::new("guide-shortcuts")
                                .outline()
                                .accessibility_id("guide-shortcuts")
                                .label(lang.label(Msg::GuideManageShortcuts))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show(Page::Shortcuts, window, cx)
                                })),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(heading(lang.label(Msg::GuideCommands)))
                    .children(rows.map(|(id, name, spoken, keys)| {
                        h_flex()
                            .id(id)
                            .test_support()
                            .accessibility_id(id)
                            .role(Role::Group)
                            .aria_label(spoken)
                            .w_full()
                            .min_h_6()
                            .gap_3()
                            .text_sm()
                            .child(div().flex_1().min_w_0().child(name))
                            .when_some(keys, |row, (first, second)| {
                                row.child(Kbd::label(first))
                                    .when(!second.is_empty(), |row| row.child(Kbd::label(second)))
                            })
                    })),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .child(heading(lang.label(Msg::TranslateSelection)))
                            .when_some(
                                cx.global::<FeatureStatus>()
                                    .get(lexift_commands::Feature::Translation)
                                    .active(),
                                |row, key| row.child(Kbd::label(key.to_string())),
                            ),
                    )
                    .child(description(
                        "guide-translation",
                        Role::Group,
                        lang.label(Msg::GuideTranslation),
                        cx,
                    )),
            )
    }

    pub(super) fn about(&self, lang: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let state = *cx.global::<SystemState>();
        let theme = cx.theme();
        let version = env!("CARGO_PKG_VERSION");
        let links = [
            ("about-project", Resource::Project, IconName::ExternalLink),
            (
                "about-feedback",
                Resource::Feedback,
                IconName::MessageSquare,
            ),
            ("about-license", Resource::License, IconName::FileText),
        ];
        v_flex()
            .gap_5()
            .w_full()
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .size_16()
                            .rounded_2xl()
                            .justify_center()
                            .bg(theme.primary)
                            .child(
                                icon(IconName::Layers)
                                    .size_9()
                                    .text_color(theme.primary_foreground),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Lexift Next"),
                            )
                            .child(
                                div()
                                    .id("product-version")
                                    .role(Role::Status)
                                    .accessibility_id("product-version")
                                    .aria_label(version)
                                    .child(caption(version, cx)),
                            ),
                    ),
            )
            .child(separator(cx))
            .child(
                v_flex()
                    .gap_1()
                    .w_full()
                    .children(links.map(|(id, resource, symbol)| {
                        let label = resource.label(lang);
                        Button::new(id)
                            .w_full()
                            .h_11()
                            .ghost()
                            .accessibility_id(id)
                            .accessibility_label(label)
                            .disabled(state.pending.is_some())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(SettingsEvent::Operation(Operation::Open(resource)))
                            }))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_3()
                                    .child(icon(symbol).size_4().text_color(theme.muted_foreground))
                                    .child(div().flex_1().child(label))
                                    .child(
                                        div().text_sm().text_color(theme.muted_foreground).child(
                                            match resource {
                                                Resource::License => "GPL-3.0-only",
                                                _ => "GitHub",
                                            },
                                        ),
                                    ),
                            )
                    })),
            )
    }
}

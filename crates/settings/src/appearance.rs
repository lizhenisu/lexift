use super::{Settings, SettingsEvent, icon};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, FocusableExt,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use lexift_ui::{Accent, Appearance, Mode, Palette};

impl Settings {
    pub(super) fn appearance(
        &self,
        pref: Appearance,
        layout: super::PageLayout,
        focused_window: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let language = pref.language();
        let narrow = layout.compact;
        let (widths, gap) = layout.columns::<3>(if narrow { rems(0.75) } else { rems(1.) });
        let (dots, swatch_gap) = layout.columns::<6>(rems(0.25));
        let theme = cx.theme();
        let dark = theme.is_dark();
        let choices = Mode::ALL.into_iter().zip(widths).map(|(mode, width)| {
            let active = mode == pref.mode();
            let label = mode.label(language);
            let title = match mode {
                Mode::Light => IconName::Sun,
                Mode::Dark => IconName::Moon,
                Mode::System => IconName::Monitor,
            };
            let preview = div()
                .w_full()
                .flex_shrink_0()
                .h(if narrow { rems(6.5) } else { rems(8.) })
                .rounded(theme.radius_lg)
                .border_2()
                .border_color(if active { theme.primary } else { theme.border })
                .child(thumbnail(mode, pref.accent(), theme.radius, narrow));
            let caption = h_flex()
                .gap_2()
                .text_sm()
                .text_color(if active {
                    theme.accent_foreground
                } else {
                    theme.foreground
                })
                .when(active, |row| row.font_weight(FontWeight::SEMIBOLD))
                .child(icon(title).size_4())
                .child(label);
            div().flex_none().w(width).child(
                Button::new(mode.id())
                    .ghost()
                    .focus_ring(focused_window)
                    .w_full()
                    .h(if narrow { rems(8.75) } else { rems(10.25) })
                    .p_0()
                    .rounded(theme.radius_lg)
                    .toggled(active)
                    .accessibility_id(mode.id())
                    .accessibility_label(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let next = cx.global::<Appearance>().with_mode(mode);
                        cx.emit(SettingsEvent::Appearance(next));
                    }))
                    .child(
                        v_flex()
                            .size_full()
                            .gap_2()
                            .items_center()
                            .child(preview)
                            .child(caption),
                    ),
            )
        });
        let swatches = Accent::ALL.into_iter().zip(dots).map(|(accent, width)| {
            let active = accent == pref.accent();
            let label = accent.label(language);
            let hue = accent.color(dark);
            let ring = div()
                .size_11()
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.radius_full())
                .border_2()
                .border_color(if active { hue } else { theme.transparent })
                .child(
                    div()
                        .size_8()
                        .rounded(theme.radius_full())
                        .bg(hue)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(active, |dot| {
                            dot.child(
                                icon(IconName::Check)
                                    .size_5()
                                    .text_color(theme.primary_foreground),
                            )
                        }),
                );
            div().flex_none().w(width).child(
                Button::new(accent.id())
                    .ghost()
                    .focus_ring(focused_window)
                    .w_full()
                    .h(if narrow { rems(5.) } else { rems(5.75) })
                    .p_0()
                    .toggled(active)
                    .accessibility_id(accent.id())
                    .accessibility_label(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let next = cx.global::<Appearance>().with_accent(accent);
                        cx.emit(SettingsEvent::Appearance(next));
                    }))
                    .child(
                        v_flex().gap_2().items_center().child(ring).child(
                            div()
                                .text_sm()
                                .when(narrow, |label| label.text_xs())
                                .when(active, |label| {
                                    label
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.accent_foreground)
                                })
                                .child(label),
                        ),
                    ),
            )
        });
        v_flex()
            .w_full()
            .gap(if narrow { rems(1.) } else { rems(1.5) })
            .child(
                v_flex()
                    .gap(if narrow { rems(0.75) } else { rems(1.) })
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(language.text("主题", "Theme")),
                    )
                    .child(h_flex().gap(gap).w_full().children(choices)),
            )
            .child(div().w_full().h(px(1.)).bg(theme.border))
            .child(
                v_flex()
                    .gap(if narrow { rems(0.5) } else { rems(0.75) })
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(language.text("强调色", "Accent color")),
                    )
                    .child(h_flex().gap(swatch_gap).w_full().children(swatches)),
            )
    }
}

// Each miniature depicts the actual panel's search and results. Clipped halves
// share proportional positions, keeping the System preview aligned at all widths.
fn thumbnail(mode: Mode, accent: Accent, radius: Pixels, narrow: bool) -> impl IntoElement {
    let split = mode == Mode::System;
    let left = Palette::new(accent, mode == Mode::Dark);
    let right = Palette::new(accent, true);
    let half = move |p: Palette, second: bool| {
        let outer = p.surface.blend(p.primary.opacity(0.11));
        div()
            .relative()
            .h_full()
            .overflow_hidden()
            .w(relative(if split { 0.5 } else { 1. }))
            .when(!second, |el| el.rounded_l(radius))
            .when(second || !split, |el| el.rounded_r(radius))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(if second { -1. } else { 0. }))
                    .w(relative(if split { 2. } else { 1. }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        v_flex()
                            .w(relative(0.80))
                            .h(relative(0.74))
                            .rounded(radius)
                            .bg(p.background)
                            .justify_center()
                            .px_2()
                            .gap_1()
                            .shadow_sm()
                            .child(
                                h_flex()
                                    .border_1()
                                    .border_color(p.border)
                                    .rounded(radius / 2.)
                                    .h(if narrow { rems(1.125) } else { rems(1.375) })
                                    .px_1()
                                    .gap_1()
                                    .child(
                                        icon(IconName::Search)
                                            .size_3()
                                            .text_color(p.muted_foreground),
                                    )
                                    .child(
                                        div()
                                            .w(relative(0.52))
                                            .h_1()
                                            .rounded(radius / 2.)
                                            .bg(p.muted_foreground.opacity(0.40)),
                                    ),
                            )
                            .children([true, false].map(|active| {
                                let ink = if active {
                                    p.primary
                                } else {
                                    p.muted_foreground.opacity(0.5)
                                };
                                h_flex()
                                    .px_1()
                                    .gap_1()
                                    .h(if narrow { rems(1.) } else { rems(1.25) })
                                    .rounded(radius / 2.)
                                    .when(active, |row| row.bg(p.selected))
                                    .child(div().size_2().rounded(radius / 4.).bg(ink))
                                    .child(
                                        div()
                                            .w(relative(if active { 0.58 } else { 0.43 }))
                                            .h_1()
                                            .rounded(radius / 2.)
                                            .bg(ink.opacity(0.75)),
                                    )
                            })),
                    ),
            )
            .bg(outer)
    };
    h_flex()
        .size_full()
        .p_1()
        .child(half(left, false))
        .when(split, |row| row.child(half(right, true)))
}

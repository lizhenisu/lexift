//! A passive first-run tip. It never takes keyboard focus or offers controls.
use crate::{Appearance, Msg};
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon, h_flex, kbd::Kbd, v_flex},
    *,
};

/// A single non-interactive completion message. The payload is a localized
/// status key, so neither clipboard contents nor file names can be displayed.
pub struct Receipt(pub Msg);

impl Receipt {
    /// The host uses the same classification for size and dismissal time.
    /// Only confirmed successes may use a checkmark.
    pub const fn is_warning(&self) -> bool {
        !matches!(
            self.0,
            Msg::CopySucceeded
                | Msg::ImageCopySucceeded
                | Msg::PinThroughEnabled
                | Msg::TrimSucceeded
                | Msg::SaveSucceeded
                | Msg::HistoryCleared
                | Msg::DefaultsRestored
        )
    }
}

impl Render for Receipt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = cx.global::<Appearance>().language().label(self.0);
        let theme = cx.theme();
        let (icon, color) = if matches!(self.0, Msg::PinThroughEnabled) {
            (IconName::MousePointer2, theme.primary)
        } else if self.is_warning() {
            (IconName::TriangleAlert, theme.warning)
        } else {
            (IconName::CircleCheck, theme.primary)
        };
        div().size_full().p_2().child(
            h_flex()
                .id("tip-status")
                .accessibility_id("tip-status")
                .role(Role::Status)
                .aria_label(title)
                .size_full()
                .rounded(theme.radius_lg)
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .shadow_md()
                .gap_3()
                .px_4()
                .text_sm()
                .text_color(theme.popover_foreground)
                .child(Icon::default().path(icon.path()).size_5().text_color(color))
                .child(div().min_w_0().flex_1().whitespace_normal().child(title)),
        )
    }
}

pub struct Tip {
    key: Option<String>,
    tray: bool,
    conflict: bool,
}

impl Tip {
    pub fn new(key: Option<String>, tray: bool, conflict: bool) -> Self {
        Self {
            key,
            tray,
            conflict,
        }
    }
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let title = if self.key.is_some() {
            lang.label(Msg::TipReady)
        } else if self.conflict {
            lang.label(Msg::TipShortcutConflict)
        } else {
            lang.label(Msg::TipShortcutUnavailable)
        };
        let icon = if self.key.is_some() {
            IconName::Layers
        } else {
            IconName::TriangleAlert
        };
        let theme = cx.theme();
        let mut copy = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(title),
            );
        if let Some(key) = &self.key {
            copy = copy.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(Kbd::label(key.clone()))
                    .child(lang.label(Msg::TipOpenPanel)),
            );
            if self.tray {
                copy = copy.child(lang.label(Msg::TipTraySettings));
            }
        } else {
            copy = copy.child(lang.label(Msg::TipChangeShortcut));
        }
        div().size_full().p_2().child(
            h_flex()
                .size_full()
                .px_5()
                .gap_4()
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .rounded_xl()
                .shadow_md()
                .id("tip-status")
                .role(Role::Status)
                .accessibility_id("tip-status")
                .aria_label(title)
                .child(
                    h_flex()
                        .size_10()
                        .justify_center()
                        .rounded_lg()
                        .bg(theme.primary.opacity(0.12))
                        .child(
                            Icon::default()
                                .path(icon.path())
                                .size_5()
                                .text_color(theme.primary),
                        ),
                )
                .child(copy),
        )
    }
}

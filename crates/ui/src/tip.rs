//! A passive first-run tip. It never takes keyboard focus or offers controls.
use crate::Appearance;
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon, h_flex, kbd::Kbd, v_flex},
    *,
};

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
            lang.text("Lexift Next 已就绪", "Lexift Next is ready")
        } else if self.conflict {
            lang.text("面板快捷键已被占用", "Panel shortcut already in use")
        } else {
            lang.text("面板快捷键暂不可用", "Panel shortcut unavailable")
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
                    .child(lang.text("打开快捷面板", "Open the command panel")),
            );
            if self.tray {
                copy = copy.child(lang.text(
                    "右键单击托盘图标可打开设置。",
                    "Right-click the tray icon for settings.",
                ));
            }
        } else {
            copy = copy.child(lang.text(
                "右键单击 Lexift Next 托盘图标，打开设置更改快捷键。",
                "Right-click the Lexift Next tray icon and open settings to change the shortcut.",
            ));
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

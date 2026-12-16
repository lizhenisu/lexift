//! Passive time indicator. The controller holds a single timer task for its lifetime.
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
    },
    *,
};
use lexift_ui::Appearance;

pub struct Countdown {
    tenths: u32,
}
pub struct Stop;
impl EventEmitter<Stop> for Countdown {}
impl Countdown {
    pub fn new(ms: u32) -> Self {
        Self {
            tenths: ms.div_ceil(100),
        }
    }
    pub fn tick(&mut self, tenths: u32, cx: &mut Context<Self>) {
        if self.tenths != tenths {
            self.tenths = tenths;
            cx.notify()
        }
    }
}
impl Render for Countdown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let label = lang.text("取消倒计时", "Cancel countdown");
        let time = if self.tenths < 10 {
            format!("0.{} s", self.tenths)
        } else {
            format!("{} s", self.tenths.div_ceil(10))
        };
        h_flex()
            .w_full()
            .h_full()
            .px_3()
            .gap_2()
            .rounded_lg()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .text_color(cx.theme().foreground)
            .child(
                Icon::default()
                    .path(IconName::Timer.path())
                    .size_4()
                    .text_color(cx.theme().primary),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .flex_1()
                    .id("capture-clock")
                    .role(Role::Status)
                    .accessibility_id("capture-clock")
                    .aria_label(time.clone())
                    .child(time),
            )
            .child(
                Button::new("capture-stop-delay")
                    .accessibility_id("capture-stop-delay")
                    .accessibility_label(label)
                    .tooltip(label)
                    .small()
                    .ghost()
                    .icon(Icon::default().path(IconName::X.path()).size_4())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Stop))),
            )
    }
}

use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionAction {
    Translate,
    Copy,
    History,
}

pub struct SelectionBar {
    opacity: u8,
    busy: bool,
    operation: Option<Task<()>>,
}

impl Default for SelectionBar {
    fn default() -> Self {
        Self {
            opacity: 255,
            busy: false,
            operation: None,
        }
    }
}
impl EventEmitter<SelectionAction> for SelectionBar {}
impl SelectionBar {
    pub fn attach(&mut self, operation: Task<()>) {
        self.operation = Some(operation);
    }
    pub fn set_opacity(&mut self, opacity: u8, cx: &mut Context<Self>) {
        if self.opacity != opacity {
            self.opacity = opacity;
            cx.notify();
        }
    }
    pub fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }
}
impl Render for SelectionBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        h_flex()
            .id("selection-bar")
            .size_full()
            .p_1()
            .gap_1()
            .justify_center()
            .opacity(f32::from(self.opacity) / 255.)
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .children(
                [
                    (
                        "selection-translate",
                        SelectionAction::Translate,
                        IconName::Languages,
                        Label::Title,
                    ),
                    (
                        "selection-copy",
                        SelectionAction::Copy,
                        IconName::Copy,
                        Label::CopySource,
                    ),
                    (
                        "selection-history",
                        SelectionAction::History,
                        IconName::ClipboardList,
                        Label::History,
                    ),
                ]
                .map(|(id, action, symbol, label)| {
                    let name = label.get(lang);
                    Button::new(id)
                        .small()
                        .ghost()
                        .size_8()
                        .icon(Icon::default().path(symbol.path()).size_4())
                        .accessibility_id(id)
                        .accessibility_label(name)
                        .tooltip(name)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.busy {
                                cx.emit(action)
                            }
                        }))
                }),
            )
    }
}

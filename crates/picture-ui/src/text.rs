//! A read-only text pin. Every copy, including the input's own edit menu,
//! is intercepted before the toolkit can write to the system clipboard.
use super::*;
use gpui_kit::{
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    assets::IconName as I,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Selectable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Copy as CopyAction, Escape, SelectAll, Textarea, TextareaState},
        v_flex,
    },
    div, px,
};
use lexift_picture::PinnedText;

#[derive(Clone, Copy)]
pub enum TextCommand {
    Close,
    Top(bool),
    Copy(u64),
    Drag,
}
pub struct TextPin {
    text: PinnedText,
    field: Entity<TextareaState>,
    pinned: bool,
    serial: u64,
    pending: Option<(u64, Arc<str>)>,
    copied: Option<bool>,
    _theme: Subscription,
}
impl EventEmitter<TextCommand> for TextPin {}
impl Focusable for TextPin {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}
impl TextPin {
    /// A bounded first line shown only while the user opens Manage pins.
    pub fn summary(&self) -> String {
        self.text
            .display()
            .trim()
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(56)
            .collect()
    }
    pub fn new(text: PinnedText, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(true)
                .default_value(text.display().to_owned())
        });
        let theme = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        Self {
            text,
            field,
            pinned: true,
            serial: 0,
            pending: None,
            copied: None,
            _theme: theme,
        }
    }
    pub fn set_pinned(&mut self, pinned: bool, cx: &mut Context<Self>) {
        self.pinned = pinned;
        cx.notify();
    }
    pub fn pending(&self, id: u64) -> Option<Arc<str>> {
        self.pending
            .as_ref()
            .filter(|p| p.0 == id)
            .map(|p| p.1.clone())
    }
    pub fn finish(&mut self, id: u64, success: bool, cx: &mut Context<Self>) {
        if self.pending.as_ref().is_some_and(|p| p.0 == id) {
            self.pending = None;
            self.copied = Some(success);
            cx.notify();
        }
    }
    fn copy(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let range = self.field.read(cx).selected_range();
        let candidate = if all || range.is_empty() {
            Some(self.text.original())
        } else {
            self.text.selection(range)
        };
        let Some(value) = candidate else {
            self.copied = Some(false);
            cx.notify();
            return;
        };
        self.serial = self.serial.wrapping_add(1);
        self.copied = None;
        self.pending = Some((self.serial, value));
        cx.emit(TextCommand::Copy(self.serial));
        cx.notify();
    }
}
fn action(id: &'static str, name: &'static str, symbol: I) -> Button {
    Button::new(id)
        .ghost()
        .size(px(30.))
        .icon(Icon::default().path(symbol.path()).size_4())
        .accessibility_id(id)
        .accessibility_label(name)
        .tooltip(name)
}
impl Render for TextPin {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let title = lang.text("文字贴图", "Text pin");
        let copy = lang.text("复制全文", "Copy all");
        let select = lang.text("全选", "Select all");
        let copy_selection = lang.text("复制", "Copy");
        let close = lang.text("关闭", "Close");
        let pin = if self.pinned {
            lang.text("取消置顶", "Unpin from top")
        } else {
            lang.text("置顶", "Always on top")
        };
        let status = match self.copied {
            Some(false) => lang.text("未能复制，请重试", "Copy failed. Try again."),
            Some(true) => lang.text("已复制", "Copied"),
            None if self.pending.is_some() => lang.text("正在复制…", "Copying…"),
            None => title,
        };
        let height = (w.viewport_size().height - px(63.)).max(px(56.));
        v_flex()
            .id("picture-text-pin")
            .test_support()
            .accessibility_id("picture-text-pin")
            .role(Role::Group)
            .aria_label(title)
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .border_1()
            .border_color(cx.theme().border)
            .rounded_lg()
            .overflow_hidden()
            .capture_action(cx.listener(|this, _: &CopyAction, _, cx| {
                cx.stop_propagation();
                this.copy(false, cx)
            }))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(TextCommand::Close)
            }))
            .child(
                h_flex()
                    .w_full()
                    .h(px(43.))
                    .px_2()
                    .gap_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .pl_1()
                            .cursor_grab()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _, _, cx| cx.emit(TextCommand::Drag)),
                            )
                            .child(
                                Icon::default()
                                    .path(I::FileText.path())
                                    .size_4()
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .id("picture-text-status")
                                    .test_support()
                                    .accessibility_id("picture-text-status")
                                    .role(Role::Status)
                                    .aria_label(status)
                                    .text_sm()
                                    .truncate()
                                    .text_color(if self.copied == Some(false) {
                                        cx.theme().danger
                                    } else {
                                        cx.theme().muted_foreground
                                    })
                                    .child(status),
                            ),
                    )
                    .child(
                        action("picture-text-copy", copy, I::Copy)
                            .disabled(self.pending.is_some())
                            .on_click(cx.listener(|this, _, _, cx| this.copy(true, cx))),
                    )
                    .child(
                        action(
                            "picture-text-top",
                            pin,
                            if self.pinned { I::PinOff } else { I::Pin },
                        )
                        .selected(self.pinned)
                        .on_click(
                            cx.listener(|this, _, _, cx| cx.emit(TextCommand::Top(!this.pinned))),
                        ),
                    )
                    .child(
                        action("picture-text-close", close, I::X)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(TextCommand::Close))),
                    ),
            )
            .child(
                div().w_full().p_2().child(
                    Textarea::new(&self.field)
                        .readonly(true)
                        .bordered(false)
                        .appearance(false)
                        .w_full()
                        .h(height)
                        .context_menu(move |menu, _, _| {
                            menu.menu(copy_selection, Box::new(CopyAction))
                                .separator()
                                .menu(select, Box::new(SelectAll))
                        })
                        .accessibility_id("picture-text-value")
                        .aria_label(title),
                ),
            )
    }
}

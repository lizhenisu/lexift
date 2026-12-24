use super::*;

pub(super) fn icon(name: IconName) -> Icon {
    Icon::default().path(name.path()).size_4()
}
pub(super) fn button(id: impl Into<SharedString>, label: Label, cx: &App) -> Button {
    let id = id.into();
    let label = label.get(cx);
    Button::new(id.clone())
        .accessibility_id(id)
        .accessibility_label(label)
        .label(label)
}
pub(super) fn glyph(id: impl Into<SharedString>, label: Label, name: IconName, cx: &App) -> Button {
    let id = id.into();
    let label = label.get(cx);
    Button::new(id.clone())
        .accessibility_id(id)
        .accessibility_label(label)
        .small()
        .ghost()
        .size_8()
        .icon(icon(name))
        .tooltip(label)
}
pub(super) fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w_0()
        .text_sm()
        .whitespace_normal()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
// Expose the same visible explanation to UIA without a second tab stop.
pub(super) fn description(label: Label, compact: bool, cx: &App) -> impl IntoElement {
    let text = label.get(cx);
    let line = caption(text, cx);
    let line = if compact { line.text_xs() } else { line };
    line.id("history-detail")
        .test_support()
        .accessibility_id("history-detail")
        .role(Role::Group)
        .aria_label(text)
}

pub(super) fn alert(id: &'static str, label: Label, cx: &App) -> AnyElement {
    let text = label.get(cx);
    let accessible = match label {
        Label::CompactDeleteFailed => Label::DeleteFailed.get(cx),
        _ => text,
    };
    h_flex()
        .id(id)
        .role(Role::Alert)
        .test_support()
        .accessibility_id(id)
        .aria_label(accessible)
        .min_w_0()
        .flex_1()
        .text_color(cx.theme().danger)
        .text_sm()
        .gap_2()
        .child(icon(IconName::TriangleAlert))
        .child(div().flex_1().min_w_0().whitespace_normal().child(text))
        .into_any_element()
}
pub(super) fn empty(mark: IconName, title: Label, detail: Label, cx: &App) -> Div {
    v_flex()
        .items_center()
        .gap_2()
        .w_full()
        .min_w_0()
        .px_4()
        .text_center()
        .child(
            h_flex()
                .items_center()
                .justify_center()
                .size_10()
                .rounded_full()
                .bg(cx.theme().accent)
                .text_color(cx.theme().primary)
                .child(icon(mark).size_5()),
        )
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title.get(cx)))
        .child(description(detail, false, cx))
}
pub(super) fn window_shell(focus: &FocusHandle, cx: &App) -> Div {
    v_flex()
        .track_focus(focus)
        .size_full()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius_lg)
}
pub(super) fn prompt(clipboard: bool, cx: &App) -> Confirmation {
    let (title, warning, ok, close) = if clipboard {
        (
            Label::ClearTextQuestion,
            Label::ClearTextWarning,
            "clipboard-clear-confirm",
            "clipboard-clear-cancel",
        )
    } else {
        (
            Label::ClearImagesQuestion,
            Label::ClearImagesWarning,
            "images-clear-confirm",
            "images-clear-cancel",
        )
    };
    Confirmation {
        title: title.get(cx).into(),
        description: Some(warning.get(cx).into()),
        cancel: Label::Cancel.get(cx).into(),
        accept: Label::Clear.get(cx).into(),
        cancel_id: close,
        accept_id: ok,
        destructive: true,
    }
}

//! Kit dispatches Enter to the whole dialog. A destructive action must
//! receive an explicit click or have keyboard focus when that happens.
use gpui_kit::{
    component::{
        WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogFooter,
    },
    *,
};
use std::rc::Rc;

pub struct Confirmation {
    pub title: SharedString,
    pub description: Option<SharedString>,
    pub cancel: SharedString,
    pub accept: SharedString,
    pub cancel_id: &'static str,
    pub accept_id: &'static str,
    pub destructive: bool,
}

impl Confirmation {
    pub fn open(
        window: &mut Window,
        cx: &mut App,
        labels: impl Fn(&App) -> Self + 'static,
        accepted: impl Fn(&mut Window, &mut App) + 'static,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let focus = cx.focus_handle();
        let accepted = Rc::new(accepted);
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let labels = labels(cx);
            let on_enter = accepted.clone();
            let on_click = accepted.clone();
            let focus = focus.clone();
            let button = |id: &'static str, label: SharedString| {
                Button::new(id)
                    .accessibility_id(id)
                    .accessibility_label(label.clone())
                    .label(label)
            };
            let dismiss = button(labels.cancel_id, labels.cancel)
                .outline()
                .on_click(|_, window, cx| window.close_dialog(cx));
            let approve = button(labels.accept_id, labels.accept);
            let approve = if labels.destructive {
                approve.danger()
            } else {
                approve.primary()
            };
            let footer = DialogFooter::new()
                .justify_center()
                .gap_2()
                .child(dismiss)
                .child(approve.track_focus(&focus).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    on_click(window, cx);
                }));
            let dialog = dialog
                .confirm()
                .centered()
                .width(px(422.))
                .title(labels.title)
                .footer(footer)
                .on_ok(move |_, window, cx| {
                    if focus.is_focused(window) {
                        on_enter(window, cx)
                    }
                    true
                });
            if let Some(body) = labels.description {
                dialog.description(body)
            } else {
                dialog
            }
        });
    }
}

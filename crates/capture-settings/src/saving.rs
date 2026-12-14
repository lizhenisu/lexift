use super::*;
use std::path::Path;
use view::{button, note};

const EXAMPLE_TIME: &str = "20261122-143052";

fn directory_name(path: &Path) -> String {
    let rendered = path.to_string_lossy();
    if rendered.chars().count() <= 36 {
        return rendered.into_owned();
    }
    let ellipsis = if rendered.contains('\\') {
        "…\\"
    } else {
        "…/"
    };
    let last = path
        .file_name()
        .map(|s| s.to_string_lossy())
        .unwrap_or(rendered);
    let tail: String = last.chars().rev().take(32).collect();
    format!("{ellipsis}{}", tail.chars().rev().collect::<String>())
}

impl CaptureSettings {
    fn directory(&self, status: &CaptureStatus, cx: &mut Context<Self>) -> Div {
        let path = status.saved.directory.as_deref();
        let label = text(cx, Label::Directory);
        let mut details = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label));
        if let Some(path) = path {
            let full: SharedString = path.to_string_lossy().into_owned().into();
            details = details.child(
                note(directory_name(path), cx)
                    .id("capture-directory-name")
                    .role(Role::Group)
                    .accessibility_id("capture-directory-name")
                    .aria_label(full.clone())
                    .truncate()
                    .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx)),
            );
        } else {
            details = details.child(note(text(cx, Label::NoDirectory), cx));
        }
        let caption = text(
            cx,
            if path.is_some() {
                Label::Change
            } else {
                Label::Choose
            },
        );
        h_flex().w_full().min_w_0().gap_3().child(details).child(
            button("capture-directory", caption)
                .accessibility_label(format!("{label} · {caption}"))
                .icon(IconName::FolderOpen)
                .disabled(status.busy.is_some())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change(
                        CaptureChange::ChooseDirectory {
                            enable_auto_save: false,
                        },
                        cx,
                    )
                })),
        )
    }

    fn submit_prefix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = cx.try_global::<CaptureStatus>() else {
            return;
        };
        let input = self.input.read(cx);
        if status.busy.is_some() || input.is_composing() || !self.has_draft(cx) {
            return;
        }
        if let Some(prefix) = Prefix::parse(&input.value()) {
            if prefix == status.saved.prefix {
                self.restore(prefix, window, cx);
            } else {
                self.change(CaptureChange::Prefix(prefix), cx);
            }
        }
    }

    fn prefix_field(&self, status: &CaptureStatus, cx: &mut Context<Self>) -> Div {
        let label = text(cx, Label::Prefix);
        let input = self.input.read(cx);
        let value = input.value();
        let prefix = Prefix::parse(&value);
        let editing = input.is_composing();
        let busy = status.busy.is_some();
        let restore = button("capture-prefix-default", text(cx, Label::Restore))
            .small()
            .ghost()
            .icon(IconName::RotateCcw)
            .disabled(busy || editing || value.as_ref() == Prefix::default().as_str())
            .on_click(
                cx.listener(|this, _, window, cx| this.restore(Prefix::default(), window, cx)),
            );
        let heading = h_flex()
            .w_full()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
            .child(restore);
        let field = div()
            .min_w_0()
            .flex_1()
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if !this.input.read(cx).is_composing() && this.has_draft(cx) {
                    cx.stop_propagation();
                    if cx
                        .try_global::<CaptureStatus>()
                        .is_some_and(|s| s.busy.is_none())
                    {
                        this.restore(this.confirmed.clone(), window, cx);
                    }
                }
            }))
            .capture_action(cx.listener(|this, action: &Enter, window, cx| {
                if !action.secondary && !action.shift && !this.input.read(cx).is_composing() {
                    cx.stop_propagation();
                    this.submit_prefix(window, cx);
                }
            }))
            .child(
                Input::new(&self.input)
                    .id("capture-prefix")
                    .accessibility_id("capture-prefix")
                    .aria_label(label)
                    .readonly(busy),
            );
        let submit = button("capture-prefix-save", text(cx, Label::Save))
            .primary()
            .disabled(busy || editing || prefix.is_none() || !self.has_draft(cx))
            .on_click(cx.listener(|this, _, window, cx| this.submit_prefix(window, cx)));
        let mut group = v_flex().w_full().min_w_0().gap_2().child(heading).child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(field)
                .child(submit),
        );
        if !editing {
            let example: SharedString = match &prefix {
                Some(v) => {
                    format!("{}  {}", text(cx, Label::Example), v.filename(EXAMPLE_TIME)).into()
                }
                None => text(cx, Label::Invalid).into(),
            };
            let mut message = note(example.clone(), cx)
                .id("capture-prefix-example")
                .test_support()
                .role(Role::Status)
                .accessibility_id("capture-prefix-example")
                .aria_label(example);
            if prefix.is_none() {
                message = message.text_color(cx.theme().danger);
            }
            group = group.child(message);
        }
        group
    }

    pub(super) fn saving(&self, status: &CaptureStatus, cx: &mut Context<Self>) -> Div {
        let saved = &status.saved;
        let busy = status.busy.is_some();
        let switches = v_flex()
            .w_full()
            .min_w_0()
            .gap_4()
            .child(self.toggle(
                "capture-pin-copy",
                Label::PinCopy,
                saved.pin_copy,
                CaptureChange::PinCopy(!saved.pin_copy),
                busy,
                cx,
            ))
            .child(self.toggle(
                "capture-auto-save",
                Label::AutoSave,
                saved.auto_save,
                if !saved.auto_save && saved.directory.is_none() {
                    CaptureChange::ChooseDirectory {
                        enable_auto_save: true,
                    }
                } else {
                    CaptureChange::AutoSave(!saved.auto_save)
                },
                busy,
                cx,
            ));
        v_flex().w_full().min_w_0().gap_5().child(switches).child(
            v_flex()
                .w_full()
                .min_w_0()
                .gap_4()
                .pt_4()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(self.directory(status, cx))
                .child(self.prefix_field(status, cx)),
        )
    }
}

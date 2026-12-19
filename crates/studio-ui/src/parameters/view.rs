use super::*;

fn ico(name: IconName) -> Icon {
    Icon::default().path(name.path()).size_4()
}
fn small(id: &'static str, icon: IconName, label: &'static str) -> Button {
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(label)
        .tooltip(label)
        .ghost()
        .icon(ico(icon))
}
fn label(name: &'static str) -> Div {
    div().text_sm().font_weight(FontWeight::MEDIUM).child(name)
}

impl Parameters {
    fn field(&self, i: usize, lang: Language, cx: &App) -> Div {
        let (id, text, mark) = match i {
            0 => (
                "capture-width",
                lang.text("宽度", "Width"),
                lang.text("宽", "W"),
            ),
            1 => (
                "capture-height",
                lang.text("高度", "Height"),
                lang.text("高", "H"),
            ),
            2 => ("capture-x", lang.text("横坐标", "X position"), "X"),
            _ => ("capture-y", lang.text("纵坐标", "Y position"), "Y"),
        };
        let invalid = self.draft.invalid(i);
        div().flex_1().min_w_0().child(
            Input::new(&self.fields[i])
                .id(id)
                .accessibility_id(id)
                .aria_label(text)
                .prefix(
                    div()
                        .text_sm()
                        .text_color(if invalid {
                            cx.theme().danger
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(mark),
                )
                .disabled(self.busy),
        )
    }
    fn fixed(&self, position: bool, lang: Language, cx: &Context<Self>) -> Div {
        let (id, text, value) = if position {
            (
                "capture-fixed-position",
                lang.text("固定位置", "Fixed position"),
                self.draft.fixed_position,
            )
        } else {
            (
                "capture-fixed-size",
                lang.text("固定大小", "Fixed size"),
                self.draft.fixed_size,
            )
        };
        h_flex()
            .justify_between()
            .w_full()
            .child(label(text))
            .child(
                Switch::new(id)
                    .accessibility_label(text)
                    .checked(value)
                    .disabled(self.busy)
                    .on_change(cx.listener(move |this, checked, _, cx| {
                        if position {
                            this.draft.fixed_position = *checked
                        } else {
                            this.draft.fixed_size = *checked
                        }
                        this.error = false;
                        cx.notify();
                    })),
            )
    }
}
impl Render for Parameters {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let locked = self.draft.ratio.is_some();
        let valid = self.draft.submit().is_some() && !self.composing(cx);
        let can_add = valid && (self.draft.fixed_position || self.draft.fixed_size);
        let title = if self.new_capture {
            lang.text("自定义截图", "Custom screenshot")
        } else {
            lang.text("调整选区", "Adjust selection")
        };
        let accept = if self.new_capture {
            lang.text("开始截图", "Start capture")
        } else {
            lang.text("应用", "Apply")
        };
        let preset = lang.text("截图预设", "Capture presets");
        let lock = if locked {
            lang.text("解锁比例", "Unlock aspect ratio")
        } else {
            lang.text("锁定比例", "Lock aspect ratio")
        };
        let delay = lang.text("延迟截图", "Capture delay");
        let error = if self.error {
            Some(lang.text(
                "未能应用，请检查设置后重试",
                "Could not apply changes. Check your settings.",
            ))
        } else if !valid && !self.composing(cx) {
            Some(lang.text("请输入有效的像素整数", "Enter valid whole pixels."))
        } else {
            None
        };
        let bar = h_flex()
            .w_full()
            .px_5()
            .h_12()
            .flex_none()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .id("capture-form-title")
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .cursor_move()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, _, cx| {
                            if !v.busy {
                                cx.emit(FormEvent::Drag)
                            }
                        }),
                    )
                    .child(ico(IconName::SquareDashed).text_color(cx.theme().primary))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title)),
            )
            .child(
                small(
                    "capture-parameters-close",
                    IconName::X,
                    lang.text("关闭", "Close"),
                )
                .small()
                .disabled(self.busy)
                .on_click(cx.listener(|v, _, _, cx| v.cancel(cx))),
            );
        let list = h_flex()
            .w_full()
            .gap_1p5()
            .child(
                div().min_w_0().flex_1().child(
                    Select::new(&self.choices)
                        .id("capture-form-presets")
                        .accessibility_label(preset)
                        .placeholder(preset)
                        .w_full()
                        .menu_max_h(px(184.))
                        .disabled(self.busy),
                ),
            )
            .child(
                small(
                    "capture-form-add",
                    IconName::BookmarkPlus,
                    lang.text("添加到预设", "Add preset"),
                )
                .disabled(!can_add || self.busy)
                .on_click(cx.listener(|v, _, _, cx| v.manage(true, cx))),
            )
            .child(
                small(
                    "capture-form-manage",
                    IconName::SlidersHorizontal,
                    lang.text("管理预设", "Manage presets"),
                )
                .disabled(self.busy)
                .on_click(cx.listener(|v, _, _, cx| v.manage(false, cx))),
            );
        let sizes = h_flex()
            .w_full()
            .gap_1p5()
            .child(self.field(0, lang, cx))
            .child(
                small(
                    "capture-form-lock",
                    if locked {
                        IconName::Link2
                    } else {
                        IconName::Link2Off
                    },
                    lock,
                )
                .selected(locked)
                .toggled(locked)
                .disabled(self.busy || (!locked && self.draft.size().is_none()))
                .on_click(cx.listener(|v, _, _, cx| {
                    v.draft.lock();
                    cx.notify()
                })),
            )
            .child(self.field(1, lang, cx))
            .child(
                small(
                    "capture-form-swap",
                    IconName::ArrowLeftRight,
                    lang.text("交换宽高", "Swap width and height"),
                )
                .disabled(self.busy)
                .on_click(cx.listener(|v, _, w, cx| {
                    v.draft.swap();
                    v.sync_field(0, w, cx);
                    v.sync_field(1, w, cx);
                    cx.notify()
                })),
            );
        let position = h_flex()
            .w_full()
            .gap_2()
            .child(self.field(2, lang, cx))
            .child(self.field(3, lang, cx));
        let body = v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .p_5()
            .gap_4()
            .child(list)
            .child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(self.fixed(false, lang, cx))
                    .child(sizes),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(self.fixed(true, lang, cx))
                    .child(position),
            )
            .when(self.new_capture, |body| {
                body.child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .child(label(delay))
                        .child(
                            div().w(px(150.)).child(
                                Select::new(&self.delays)
                                    .id("capture-delay")
                                    .accessibility_label(delay)
                                    .w_full()
                                    .disabled(self.busy)
                                    .menu_max_h(px(168.)),
                            ),
                        ),
                )
            });
        let footer = h_flex()
            .w_full()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .gap_2()
            .flex_none()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .id("capture-form-error")
                    .when_some(error, |d, msg| {
                        d.role(Role::Alert)
                            .accessibility_id("capture-form-error")
                            .aria_label(msg)
                            .child(msg)
                    }),
            )
            .child(
                Button::new("capture-form-cancel")
                    .ghost()
                    .accessibility_id("capture-form-cancel")
                    .label(lang.text("取消", "Cancel"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|v, _, _, cx| v.cancel(cx))),
            )
            .child(
                Button::new("capture-form-apply")
                    .primary()
                    .accessibility_id("capture-form-apply")
                    .label(accept)
                    .loading(self.busy)
                    .disabled(!valid || self.busy)
                    .on_click(cx.listener(|v, _, _, cx| v.submit(cx))),
            );
        v_flex()
            .size_full()
            .overflow_hidden()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .border_1()
            .border_color(cx.theme().border)
            .rounded_lg()
            .id("capture-parameters")
            .role(Role::Group)
            .accessibility_id("capture-parameters")
            .aria_label(title)
            .on_key_down(cx.listener(|v, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && !v.composing(cx) {
                    v.cancel(cx);
                    cx.stop_propagation();
                }
            }))
            .child(bar)
            .child(body)
            .child(footer)
    }
}

use super::*;

impl OcrSettings {
    pub(super) fn change(&mut self, change: OcrChange, cx: &mut Context<Self>) {
        if let Some(status) = cx.try_global::<OcrStatus>()
            && status.accepts(change, self.resources, self.is_busy())
        {
            cx.emit(OcrEvent::Change(change));
            cx.notify();
        }
    }

    pub(super) fn preferences(&self, status: &OcrStatus, cx: &mut Context<Self>) -> Div {
        let saving = status.busy.is_some();
        let enabled = text(cx, Label::Enabled);
        let toggle = Switch::new("ocr-enabled")
            .accessibility_label(enabled)
            .checked(status.enabled)
            .disabled(saving)
            .on_change(cx.listener(|this, yes, _, cx| this.change(OcrChange::Enabled(*yes), cx)));
        let header = h_flex()
            .w_full()
            .gap_4()
            .justify_between()
            .child(div().font_weight(FontWeight::MEDIUM).child(enabled))
            .child(toggle);
        let language = h_flex()
            .w_full()
            .min_w_0()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .child(text(cx, Label::Language)),
            )
            .child(div().w_56().child(self.picker.render(saving, cx)));
        let mut group = v_flex()
            .gap_4()
            .w_full()
            .min_w_0()
            .child(
                v_flex()
                    .gap_1()
                    .w_full()
                    .child(header)
                    .child(note(text(cx, Label::Privacy), cx)),
            )
            .child(language);
        if let Some(change) = status.error
            && !saving
        {
            let locked = !status.accepts(change, self.resources, self.is_busy());
            group = group.child(
                h_flex()
                    .gap_2()
                    .w_full()
                    .child(feedback(
                        "ocr-save-error",
                        text(cx, Label::SaveFailed),
                        true,
                        cx,
                    ))
                    .child(
                        button("ocr-save-retry", text(cx, Label::Retry))
                            .disabled(locked)
                            .on_click(cx.listener(move |this, _, _, cx| this.change(change, cx))),
                    ),
            );
        }
        group
    }

    pub(super) fn korean_switch(&self, status: &OcrStatus, cx: &mut Context<Self>) -> Div {
        let label = text(cx, Label::KoreanAuto);
        let enabled = status.accepts(
            OcrChange::KoreanAuto(!status.korean_auto),
            self.resources,
            self.is_busy(),
        );
        v_flex()
            .gap_1()
            .w_full()
            .min_w_0()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(div().flex_1().min_w_0().text_sm().child(label))
                    .child(
                        Switch::new("ocr-korean-auto")
                            .accessibility_label(label)
                            .checked(status.korean_auto)
                            .disabled(!enabled)
                            .on_change(cx.listener(|this, yes, _, cx| {
                                this.change(OcrChange::KoreanAuto(*yes), cx)
                            })),
                    ),
            )
            .child(note(text(cx, Label::KoreanHint), cx))
    }
}

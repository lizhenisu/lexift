use super::*;

impl Toolbar {
    pub(super) fn desktop_command(&self, action: DesktopAction, cx: &mut Context<Self>) -> Button {
        use DesktopAction::*;
        let (id, symbol, label) = match action {
            Capture => ("anno-capture", IconId::SquareDashed, Label::Capture),
            Delay(3) => ("anno-delay-3", IconId::Timer, Label::DelayThree),
            Delay(5) => ("anno-delay-5", IconId::Timer, Label::DelayFive),
            Delay(_) => ("anno-delay-10", IconId::Timer, Label::DelayTen),
            Custom => (
                "anno-custom",
                IconId::SlidersHorizontal,
                Label::CustomCapture,
            ),
            Regions => ("anno-regions", IconId::Bookmark, Label::SavedRegions),
            Multiple => ("anno-multiple", IconId::Grid2x2, Label::MultipleRegions),
            ImageHistory => ("anno-history", IconId::Images, Label::ImageHistory),
            Drag | RequestFocus => unreachable!("not a capture command"),
        };
        let text = label.get(cx);
        let wide = self.content_width() >= 900.;
        let button = match action {
            Delay(seconds) => item(id, format!("{seconds} s"))
                .tooltip(text)
                .accessibility_label(text)
                .when(wide, |b| b.icon(icon(symbol))),
            Capture => control(id, symbol, text),
            _ if wide => item(id, text).icon(icon(symbol)),
            _ => control(id, symbol, text),
        };
        button.on_click(cx.listener(move |this, _, _, cx| {
            if !this.desktop_actions || this.collapsed || (action != Capture && !this.more) {
                return;
            }
            this.more = false;
            this.resize(cx);
            cx.emit(action);
        }))
    }

    pub(super) fn capture_options(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let mut bar = v_flex().w_full();
        let choices = [
            DesktopAction::Delay(3),
            DesktopAction::Delay(5),
            DesktopAction::Delay(10),
            DesktopAction::Custom,
            DesktopAction::Regions,
            DesktopAction::Multiple,
            DesktopAction::ImageHistory,
        ];
        for (i, row) in choices
            .chunks(if self.content_width() < 420. { 4 } else { 7 })
            .enumerate()
        {
            bar = bar.child(
                KitBar::new(("anno-capture-options-row", i))
                    .p_0()
                    .gap_1()
                    .h(px(TEXT_HEIGHT))
                    .children(row.iter().map(|&action| self.desktop_command(action, cx))),
            );
        }
        bar
    }

    pub(super) fn capture_button(&self, cx: &mut Context<Self>) -> Button {
        control(
            "anno-capture-options",
            IconId::ChevronDown,
            Label::CaptureOptions.get(cx),
        )
        .aria_expanded(self.more)
        .selected(self.more)
        .when(self.more, |b| {
            b.bg(cx.theme().accent).text_color(cx.theme().primary)
        })
        .on_click(cx.listener(|this, _, w, cx| {
            if this.field.is_some() && !this.commit_input(w, cx) {
                return;
            }
            this.finish_field(true, cx);
            this.more = !this.more;
            this.resize(cx);
        }))
    }
}

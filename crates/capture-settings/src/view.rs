use super::*;

pub(super) fn button(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(label)
        .label(label)
}
pub(super) fn note(value: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w_0()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(value.into())
}

fn feedback(label: Label, cx: &App) -> impl IntoElement {
    let message = text(cx, label);
    h_flex()
        .id("capture-error")
        .role(Role::Status)
        .test_support()
        .accessibility_id("capture-error")
        .aria_label(message)
        .flex_1()
        .min_w_0()
        .gap_2()
        .text_sm()
        .text_color(cx.theme().danger)
        .child(Icon::new(IconName::TriangleAlert).small())
        .child(div().min_w_0().flex_1().child(message))
}

impl CaptureSettings {
    pub(super) fn toggle(
        &self,
        id: &'static str,
        label: Label,
        checked: bool,
        change: CaptureChange,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = text(cx, label);
        h_flex()
            .gap_4()
            .w_full()
            .min_w_0()
            .child(div().text_sm().min_w_0().flex_1().child(label))
            .child(
                Switch::new(id)
                    .checked(checked)
                    .accessibility_label(label)
                    .disabled(busy)
                    .on_change(cx.listener(move |this, next, _, cx| {
                        if *next != checked {
                            this.change(change.clone(), cx);
                        }
                    })),
            )
    }

    fn selection(&self, status: &CaptureStatus, cx: &mut Context<Self>) -> Div {
        let saved = &status.saved;
        let busy = status.busy.is_some();
        let value = format!("{} px", self.slider.read(cx).value().start().round() as u8);
        let label = text(cx, Label::Radius);
        let radius = v_flex()
            .gap_2()
            .pt_4()
            .w_full()
            .min_w_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_3()
                    .w_full()
                    .child(div().text_sm().flex_1().child(label))
                    .child(
                        note(value.clone(), cx)
                            .id("capture-radius-value")
                            .test_support()
                            .role(Role::Status)
                            .accessibility_id("capture-radius-value")
                            .aria_label(value),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px_1()
                    .id("capture-radius")
                    .test_support()
                    .role(Role::Group)
                    .accessibility_id("capture-radius")
                    .child(
                        Slider::new(&self.slider)
                            .accessibility_label(label)
                            .disabled(busy),
                    ),
            );
        v_flex()
            .w_full()
            .min_w_0()
            .gap_5()
            .child(
                self.mode
                    .render("capture-mode", Label::DefaultMode, busy, cx),
            )
            .child(self.toggle(
                "capture-ask-mode",
                Label::AskMode,
                saved.ask_mode,
                CaptureChange::AskMode(!saved.ask_mode),
                busy,
                cx,
            ))
            .child(self.toggle(
                "capture-confirm-pin",
                Label::ConfirmSmallPin,
                saved.confirm_small_pin,
                CaptureChange::ConfirmSmallPin(!saved.confirm_small_pin),
                busy,
                cx,
            ))
            .child(radius)
    }

    fn scrolling(&self, status: &CaptureStatus, cx: &mut Context<Self>) -> Div {
        let saved = &status.saved;
        let busy = status.busy.is_some();
        let mut shortcuts = v_flex().w_full().min_w_0().gap_1().child(self.toggle(
            "capture-shortcuts",
            Label::Shortcuts,
            saved.shortcuts,
            CaptureChange::Shortcuts(!saved.shortcuts),
            busy,
            cx,
        ));
        if !saved.shortcuts {
            shortcuts = shortcuts.child(note(text(cx, Label::ShortcutsOff), cx));
        }
        v_flex()
            .w_full()
            .min_w_0()
            .gap_5()
            .child(self.entry.render("capture-entry", Label::Entry, busy, cx))
            .child(self.toggle(
                "capture-auto-trim",
                Label::AutoTrim,
                saved.auto_trim,
                CaptureChange::AutoTrim(!saved.auto_trim),
                busy,
                cx,
            ))
            .child(shortcuts)
            .child(self.toggle(
                "capture-confirm-clear",
                Label::ConfirmClearLong,
                saved.confirm_clear_long,
                CaptureChange::ConfirmClearLong(!saved.confirm_clear_long),
                busy,
                cx,
            ))
    }

    fn sections(&self, cx: &mut Context<Self>) -> TabBar {
        let tab = |key| {
            let label = text(cx, key);
            Tab::new().label(label).aria_label(label)
        };
        TabBar::new("capture-sections")
            .underline()
            .selected_index(self.section as usize)
            .child(tab(Label::Saving))
            .child(tab(Label::Selection))
            .child(tab(Label::Scrolling))
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                let next = match *index {
                    0 => Section::Saving,
                    1 => Section::Selection,
                    2 => Section::Scrolling,
                    _ => return,
                };
                if this.section != next {
                    this.section = next;
                    this.left_page(window, cx);
                }
            }))
    }

    fn failure(&self, status: &CaptureStatus, cx: &mut Context<Self>) -> Option<Div> {
        let change = status.error.as_ref()?;
        if !status.accepts(change) {
            return None;
        }
        let section = match change {
            CaptureChange::PinCopy(_)
            | CaptureChange::AutoSave(_)
            | CaptureChange::ChooseDirectory { .. }
            | CaptureChange::Prefix(_) => Section::Saving,
            CaptureChange::DefaultMode(_)
            | CaptureChange::AskMode(_)
            | CaptureChange::PolygonRadius(_)
            | CaptureChange::ConfirmSmallPin(_) => Section::Selection,
            CaptureChange::Entry(_)
            | CaptureChange::AutoTrim(_)
            | CaptureChange::Shortcuts(_)
            | CaptureChange::ConfirmClearLong(_) => Section::Scrolling,
        };
        if section != self.section {
            return None;
        }
        let mut row = h_flex().gap_2().min_w_0().w_full();
        if let CaptureChange::Prefix(value) = change {
            // The inline save button always submits the current draft.
            if Prefix::parse(&self.input.read(cx).value()).as_ref() != Some(value) {
                return None;
            }
            return Some(row.child(feedback(Label::Failed, cx)));
        }
        let change = change.clone();
        let label = if matches!(change, CaptureChange::ChooseDirectory { .. }) {
            Label::ChooseFailed
        } else {
            Label::Failed
        };
        row = row.child(feedback(label, cx)).child(
            button("capture-retry", text(cx, Label::Retry))
                .small()
                .on_click(cx.listener(move |this, _, _, cx| this.change(change.clone(), cx))),
        );
        Some(row)
    }
}
impl Render for CaptureSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = v_flex().size_full().min_w_0().min_h_0().gap_4();
        let Some(status) = cx.try_global::<CaptureStatus>().cloned() else {
            return body.child(h_flex().w_full().child(feedback(Label::Unavailable, cx)));
        };
        body = body.child(self.sections(cx));
        if let Some(error) = self.failure(&status, cx) {
            body = body.child(error);
        }
        let page = match self.section {
            Section::Saving => self.saving(&status, cx),
            Section::Selection => self.selection(&status, cx),
            Section::Scrolling => self.scrolling(&status, cx),
        };
        let scroll = self.scroll.before_layout(window);
        let viewport = v_flex()
            .id("capture-viewport")
            .role(Role::Group)
            .accessibility_id("capture-viewport")
            .aria_label(text(cx, Label::Page))
            .w_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .track_scroll(scroll)
            .overflow_y_scroll()
            .vertical_scrollbar(scroll)
            .child(page.flex_shrink_0().pl_1().pr_3().py_1());
        body.child(viewport)
    }
}

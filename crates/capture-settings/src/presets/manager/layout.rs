use super::*;
use crate::view::{button, note};

fn icon(name: IconName) -> Icon {
    Icon::default().path(name.path()).size_4()
}
fn glyph(id: &'static str, label: L, name: IconName, cx: &App) -> Button {
    let label = label.get(cx);
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(label)
        .icon(icon(name))
        .ghost()
        .small()
        .size_8()
        .tooltip(label)
}
impl Manager {
    fn title(&self, short: bool, cx: &mut Context<Self>) -> Div {
        let title = L::Title.get(cx);
        h_flex()
            .h(px(if short { 50. } else { 58. }))
            .w_full()
            .flex_none()
            .px_4()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .id("preset-title")
                    .test_support()
                    .accessibility_id("preset-title")
                    .role(Role::Heading)
                    .aria_label(title)
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .child(icon(IconName::Bookmark).text_color(cx.theme().primary))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.emit(Event::Drag)),
                    ),
            )
            .child(
                button("preset-new", L::New.get(cx))
                    .small()
                    .outline()
                    .icon(icon(IconName::Plus))
                    .accessibility_label(L::Add.get(cx))
                    .disabled(
                        self.pending.is_some()
                            || self.confirmed.0.entries.len() >= CustomPresets::LIMIT,
                    )
                    .on_click(cx.listener(|this, _, w, cx| this.navigate(Navigate::New, w, cx))),
            )
            .child(
                glyph("preset-close", L::Done, IconName::X, cx)
                    .disabled(self.pending.is_some())
                    .on_click(cx.listener(|this, _, w, cx| this.close(w, cx))),
            )
    }
    fn list(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let busy = self.pending.is_some();
        let mut list = v_flex()
            .id("preset-list")
            .test_support()
            .accessibility_id("preset-list")
            .aria_label(L::Title.get(cx))
            .role(Role::Group)
            .size_full()
            .min_h_0()
            .p_2()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.list);
        if self.confirmed.0.entries.is_empty() {
            list = list.child(
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(L::Empty.get(cx)),
                    )
                    .child(note(L::EmptyHint.get(cx), cx).text_xs()),
            );
        }
        for row in &self.confirmed.0.entries {
            let id = row.id;
            let p = row.parameters;
            let summary = match (p.fixed_size, p.fixed_position) {
                (true, _) => format!("{} × {} px", p.size.0, p.size.1),
                _ => format!("X {} · Y {}", p.position.x, p.position.y),
            };
            let key: SharedString = format!("preset-row-{id}").into();
            let full: SharedString = format!("{} · {summary}", row.title).into();
            let selected = Some(id) == self.draft.id;
            let details = v_flex()
                .min_w_0()
                .w_full()
                .gap_1()
                .items_start()
                .child(
                    div()
                        .truncate()
                        .w_full()
                        .font_weight(FontWeight::MEDIUM)
                        .child(row.title.clone()),
                )
                .child(note(summary, cx).text_xs().w_full().truncate());
            list = list.child(
                Button::new(key.clone())
                    .accessibility_id(key)
                    .accessibility_label(full.clone())
                    .toggled(selected)
                    .ghost()
                    .w_full()
                    .h(px(58.))
                    .flex_none()
                    .disabled(busy)
                    .bg(if selected {
                        cx.theme().accent
                    } else {
                        cx.theme().background
                    })
                    .child(details)
                    .tooltip(full)
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.navigate(Navigate::Pick(id), w, cx)),
                    ),
            );
        }
        v_flex()
            .h_full()
            .w(px(if compact { 172. } else { 206. }))
            .flex_none()
            .border_r_1()
            .border_color(cx.theme().border)
            // The overlay fills the viewport. As a tracked child it would
            // add the list's padding to the scroll range even for one row.
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .vertical_scrollbar(&self.list),
            )
            .child(
                h_flex().p_3().w_full().child(
                    button("preset-reset", L::Reset.get(cx))
                        .w_full()
                        .ghost()
                        .small()
                        .icon(icon(IconName::RotateCcw))
                        .disabled(busy || self.confirmed.0.entries.is_empty())
                        .on_click(
                            cx.listener(|this, _, w, cx| this.navigate(Navigate::Reset, w, cx)),
                        ),
                ),
            )
    }
    fn field(&self, index: usize, enabled: bool, cx: &App) -> Div {
        let (id, label) = [
            ("preset-name", L::Name),
            ("preset-description", L::Description),
            ("preset-width", L::Width),
            ("preset-height", L::Height),
            ("preset-x", L::X),
            ("preset-y", L::Y),
        ][index];
        let mut input = Input::new(&self.fields[index])
            .id(id)
            .accessibility_id(id)
            .aria_label(label.get(cx))
            .disabled(!enabled || self.pending.is_some());
        if index >= 2 {
            let name = match index {
                4 => "X",
                5 => "Y",
                _ => label.get(cx),
            };
            input = input.prefix(note(name, cx).text_xs());
        }
        let mut result = v_flex().min_w_0().flex_1().gap_1();
        if index < 2 {
            result = result.child(label.get(cx))
        }
        result.child(input)
    }
    fn toggle(&self, size: bool, cx: &mut Context<Self>) -> Div {
        let (id, label, checked) = if size {
            ("preset-fixed-size", L::Size, self.draft.size)
        } else {
            ("preset-fixed-position", L::Position, self.draft.position)
        };
        let label = label.get(cx);
        h_flex()
            .w_full()
            .gap_2()
            .child(div().flex_1().child(label))
            .child(
                Switch::new(id)
                    .checked(checked)
                    .accessibility_label(label)
                    .disabled(self.pending.is_some())
                    .on_change(cx.listener(move |this, new, _, cx| {
                        if size {
                            this.draft.size = *new
                        } else {
                            this.draft.position = *new
                        }
                        this.error = None;
                        cx.notify();
                    })),
            )
    }
    fn form(&self, short: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.pending.is_some();
        let (mark, label) = if self.draft.link.is_some() {
            (IconName::Link2, L::Unlock)
        } else {
            (IconName::Link2Off, L::Lock)
        };
        let size = self.draft.size;
        let position = self.draft.position;
        v_flex()
            .id("preset-fields")
            .min_h_0()
            .flex_1()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.form)
            .vertical_scrollbar(&self.form)
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .flex_none()
                    .gap(px(if short { 8. } else { 12. }))
                    .px_5()
                    .py(px(if short { 10. } else { 16. }))
                    .child(h_flex().w_full().child(self.field(0, true, cx)))
                    .child(h_flex().w_full().child(self.field(1, true, cx)))
                    .child(
                        v_flex().gap_2().pt_1().child(self.toggle(true, cx)).child(
                            h_flex()
                                .w_full()
                                .gap_1p5()
                                .child(self.field(2, size, cx))
                                .child(
                                    glyph("preset-ratio", label, mark, cx)
                                        .toggled(self.draft.link.is_some())
                                        .disabled(
                                            busy || !size
                                                || (self.draft.link.is_none()
                                                    && self.draft.size().is_none()),
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.draft.link();
                                            this.error = None;
                                            cx.notify()
                                        })),
                                )
                                .child(self.field(3, size, cx)),
                        ),
                    )
                    .child(
                        v_flex().gap_2().child(self.toggle(false, cx)).child(
                            h_flex()
                                .w_full()
                                .gap_3()
                                .child(self.field(4, position, cx))
                                .child(self.field(5, position, cx)),
                        ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(div().flex_1().child(L::Delay.get(cx)))
                            .child(
                                div().w(px(153.)).child(
                                    Select::new(&self.delay)
                                        .accessibility_label(L::Delay.get(cx))
                                        .id("preset-delay")
                                        .w_full()
                                        .menu_max_h(px(175.))
                                        .disabled(busy),
                                ),
                            ),
                    ),
            )
    }
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.pending.is_some();
        let mut bar = h_flex().w_full().gap_2().px_4().pb_3();
        if let Some(id) = self.draft.id {
            bar = bar
                .child(
                    glyph("preset-duplicate", L::Duplicate, IconName::Copy, cx)
                        .disabled(
                            busy || self.initial != self.draft
                                || self.confirmed.0.entries.len() >= CustomPresets::LIMIT,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                )
                .child(
                    glyph("preset-delete", L::Remove, IconName::Trash, cx)
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.navigate(Navigate::Delete(id), w, cx)
                        })),
                );
        }
        let mut footer = v_flex()
            .w_full()
            .flex_none()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_3();
        if let Some(error) = self.error {
            let message = error.get(cx);
            footer = footer.child(
                div()
                    .id("preset-error")
                    .role(Role::Status)
                    .accessibility_id("preset-error")
                    .aria_label(message)
                    .test_support()
                    .px_4()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(message),
            );
        }
        footer.child(
            bar.child(div().flex_1())
                .child(
                    button("preset-finish", L::Done.get(cx))
                        .ghost()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, w, cx| this.close(w, cx))),
                )
                .child(
                    button(
                        "preset-save",
                        if busy { L::Saving } else { L::Save }.get(cx),
                    )
                    .primary()
                    .disabled(busy || self.initial == self.draft && self.draft.id.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.commit(cx))),
                ),
        )
    }
}
impl Render for Manager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(622.);
        let short = window.viewport_size().height < px(506.);
        v_flex()
            .id("preset-manager")
            .test_support()
            .role(Role::Dialog)
            .accessibility_id("preset-manager")
            .aria_label(L::Title.get(cx))
            .size_full()
            .overflow_hidden()
            .text_sm()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape"
                    && !w.has_active_dialog(cx)
                    && !this
                        .fields
                        .iter()
                        .any(|field| field.read(cx).is_composing())
                {
                    this.close(w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.title(short, cx))
            .child(
                h_flex()
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .child(self.list(compact, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.form(short, cx))
                            .child(self.footer(cx)),
                    ),
            )
    }
}

use super::*;
use gpui_kit::component::Disableable;
use lexift_capture::batch::Status;
impl Viewport {
    pub(super) fn multiple_controls(
        &self,
        space: Space,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let board = self.board.read(cx);
        let Some(state) = board.multiple.as_ref() else {
            return Vec::new();
        };
        let set = &state.data;
        let mut items = Vec::with_capacity(set.areas.len() + 3);
        let dragging = board.selection.dragging();
        let current = board.selection.bounds();
        for (i, area) in set.areas.iter().enumerate() {
            let active = set.selected == Some(area.id);
            let r = if active {
                current.unwrap_or(area.bounds)
            } else {
                area.bounds
            };
            if !space.bounds.contains(Physical {
                x: r.left,
                y: r.top,
            }) {
                continue;
            }
            let rect = space.area(r);
            let color = match area.status {
                Status::Failed => cx.theme().danger,
                Status::Saved => cx.theme().success,
                _ if active => cx.theme().primary,
                _ => cx.theme().popover,
            };
            let id = SharedString::from(format!("capture-area-{}", i + 1));
            let description = format!("{} · {} × {}", i + 1, r.width(), r.height());
            let x = if rect.size.width < px(34.) {
                (rect.left() - px(30.)).max(px(2.))
            } else {
                rect.left() + px(5.)
            };
            let y = if rect.size.height < px(34.) {
                (rect.top() - px(30.)).max(px(2.))
            } else {
                rect.top() + px(5.)
            };
            items.push(
                h_flex()
                    .absolute()
                    .left(x)
                    .top(y)
                    .id(id.clone())
                    .accessibility_id(id)
                    .role(Role::Status)
                    .aria_label(description)
                    .h_6()
                    .min_w_6()
                    .px_1()
                    .justify_center()
                    .rounded_md()
                    .shadow_sm()
                    .bg(color)
                    .text_color(match area.status {
                        Status::Failed => cx.theme().danger_foreground,
                        Status::Saved => cx.theme().success_foreground,
                        _ if active => cx.theme().primary_foreground,
                        _ => cx.theme().popover_foreground,
                    })
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(area.status == Status::Saved, |v| {
                        v.child(icon(IconName::Check))
                    })
                    .when(area.status == Status::Failed, |v| {
                        v.child(icon(IconName::TriangleAlert))
                    })
                    .child((i + 1).to_string())
                    .into_any_element(),
            );
        }
        if board.host != self.index {
            return items;
        }
        if let Some(r) = current {
            let slot = size_label_slot(space.area(space.bounds).size, space.area(r), None);
            items.push(self.size_label(space, r, slot, cx))
        }
        if dragging {
            return items;
        }
        let ready = !board.batch_locked();
        let count = set.areas.len();
        let saved = set
            .areas
            .iter()
            .filter(|a| a.status == Status::Saved)
            .count();
        let count_text = if set.running || set.sealed {
            format!("{saved} / {count} {}", lang.text("已保存", "saved"))
        } else if count == 0 {
            lang.text("拖动框选多个区域", "Drag to add regions").into()
        } else if count == 1 {
            lang.text("1 个区域", "1 region").into()
        } else {
            format!("{count} {}", lang.text("个区域", "regions"))
        };
        let save = if set.sealed {
            lang.text("重试未保存项", "Retry remaining")
        } else {
            lang.text("保存全部 PNG", "Save all PNGs")
        };
        let stop = if state.stopping {
            lang.text("正在停止…", "Stopping…")
        } else {
            lang.text("停止", "Stop")
        };
        let remove = lang.text("删除选中区域", "Remove selected region");
        let cursor = lang.text("包含鼠标指针", "Include pointer");
        let close = lang.text("退出多区域截图", "Close multiple capture");
        let controls = h_flex()
            .gap_2()
            .min_w(px(244.))
            .p_2()
            .child(
                div()
                    .id("capture-area-count")
                    .accessibility_id("capture-area-count")
                    .role(Role::Status)
                    .aria_label(count_text.clone())
                    .text_sm()
                    .px_2()
                    .child(count_text),
            )
            .child(div().flex_1())
            .when(ready, |row| {
                row.child(
                    Button::new("capture-area-pointer")
                        .accessibility_id("capture-area-pointer")
                        .accessibility_label(cursor)
                        .tooltip(cursor)
                        .ghost()
                        .small()
                        .icon(icon(IconName::MousePointer2))
                        .disabled(board.cursor.is_none())
                        .selected(board.cursor_visible)
                        .toggled(board.cursor_visible)
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.focus.focus(w, cx);
                            this.board.update(cx, |b, cx| b.toggle_cursor(cx))
                        })),
                )
                .child(
                    Button::new("capture-area-remove")
                        .accessibility_id("capture-area-remove")
                        .accessibility_label(remove)
                        .tooltip(remove)
                        .ghost()
                        .small()
                        .icon(icon(IconName::Trash))
                        .disabled(set.selected.is_none())
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.focus.focus(w, cx);
                            this.board.update(cx, |b, cx| b.batch_remove(cx))
                        })),
                )
            })
            .when(set.running, |row| {
                row.child(
                    Button::new("capture-area-stop")
                        .accessibility_id("capture-area-stop")
                        .label(stop)
                        .outline()
                        .small()
                        .disabled(state.stopping)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.board.update(cx, |b, cx| b.batch_back(cx))
                        })),
                )
            })
            .when(!set.running, |row| {
                row.child(
                    Button::new("capture-area-export")
                        .accessibility_id("capture-area-export")
                        .label(save)
                        .primary()
                        .small()
                        .icon(icon(IconName::SaveAll))
                        .disabled(count == 0)
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.focus.focus(w, cx);
                            this.board
                                .update(cx, |_, cx| cx.emit(Event::Requested(Action::SaveBatch)));
                        })),
                )
                .child(
                    Button::new("capture-area-close")
                        .accessibility_id("capture-area-close")
                        .accessibility_label(close)
                        .tooltip(close)
                        .ghost()
                        .small()
                        .icon(icon(IconName::X))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.board.update(cx, |b, cx| b.batch_back(cx))
                        })),
                )
            });
        let viewport = space.area(space.bounds).size;
        let top = current.is_some_and(|r| space.area(r).top() < px(92.));
        items.push(
            h_flex()
                .absolute()
                .w_full()
                .justify_center()
                .top(if top {
                    (viewport.height - px(80.)).max(px(0.))
                } else {
                    px(20.)
                })
                .child(
                    card(cx)
                        .occlude()
                        .child(controls)
                        .when_some(board.notice, |v, n| {
                            v.child(
                                div()
                                    .px_4()
                                    .pb_3()
                                    .text_sm()
                                    .text_color(cx.theme().danger)
                                    .child(n),
                            )
                        }),
                )
                .into_any_element(),
        );
        items
    }
}

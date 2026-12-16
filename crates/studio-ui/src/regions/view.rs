use super::*;

fn icon(name: IconName) -> Icon {
    Icon::default().path(name.path()).size_4()
}
fn action(id: &'static str, title: &'static str) -> Button {
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(title)
        .label(title)
}
fn glyph(id: &'static str, title: &'static str, symbol: IconName) -> Button {
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(title)
        .tooltip(title)
        .icon(icon(symbol))
        .ghost()
        .small()
        .size_8()
}
fn info(r: Rect) -> String {
    format!(
        "{} × {} px    ·    X {}    Y {}",
        r.width(),
        r.height(),
        r.left,
        r.top
    )
}

fn area_details(title: &'static str, bounds: Rect, current: bool, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(if current { theme.accent } else { theme.muted })
        .child(icon(IconName::SquareDashed).text_color(if current {
            theme.primary
        } else {
            theme.muted_foreground
        }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if current {
                            theme.primary
                        } else {
                            theme.muted_foreground
                        })
                        .child(title),
                )
                .child(div().text_sm().child(info(bounds))),
        )
}

impl Library {
    fn list(&self, lang: Language, cx: &mut Context<Self>) -> AnyElement {
        let attached = self.region.is_some();
        let mut list = v_flex()
            .id("region-list")
            .accessibility_id("region-list")
            .role(Role::Group)
            .aria_label(lang.text("区域预设", "Saved regions"))
            .flex_1()
            .min_h_0()
            .w_full()
            .p_2()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .vertical_scrollbar(&self.scroll);
        if self.original.entries.is_empty() {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size_12()
                        .rounded_lg()
                        .bg(cx.theme().accent)
                        .child(
                            icon(IconName::Bookmark)
                                .size_6()
                                .text_color(cx.theme().primary),
                        ),
                )
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(lang.text("暂无区域预设", "No saved regions")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(lang.text(
                            "框选一个常用区域，方便下次截图。",
                            "Select an area to capture again later.",
                        )),
                )
                .into_any_element();
        }
        for item in &self.original.entries {
            let id = item.id;
            let current = Some(id) == self.selected;
            let valid = self.original.resolve(id, &self.layout).is_some();
            let meta = if !valid && !attached {
                lang.text("屏幕布局已更改", "Displays have changed")
                    .to_string()
            } else {
                info(item.region.bounds)
            };
            let label = format!("{} · {meta}", item.name);
            let key = SharedString::from(format!("region-item-{id}"));
            list = list.child(
                Button::new(key.clone())
                    .accessibility_id(key)
                    .accessibility_label(label.clone())
                    .w_full()
                    .h(px(56.))
                    .flex_none()
                    .ghost()
                    .bg(if current {
                        cx.theme().accent
                    } else {
                        cx.theme().popover
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(icon(IconName::SquareDashed).text_color(if current {
                                cx.theme().primary
                            } else {
                                cx.theme().muted_foreground
                            }))
                            .child(
                                v_flex()
                                    .items_start()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(item.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .truncate()
                                            .child(meta),
                                    ),
                            )
                            .when(current, |row| {
                                row.child(icon(IconName::Check).text_color(cx.theme().primary))
                            }),
                    )
                    .tooltip(label)
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        if this.pending.is_none()
                            && this.page == Page::Browse
                            && this.chosen(id).is_some()
                        {
                            this.selected = Some(id);
                            this.focus.focus(w, cx);
                            if e.click_count() == 2 {
                                this.run(id, w, cx)
                            }
                            cx.notify()
                        }
                    })),
            );
        }
        list.into_any_element()
    }
    fn editor(&self, lang: Language, cx: &App) -> Div {
        let busy = self.pending.is_some();
        let mut body = v_flex().flex_1().min_h_0().justify_center().gap_3().px_5();
        match self.page {
            Page::Name(id) => {
                if let Some(item) = id.and_then(|id| self.chosen(id)) {
                    body = body.child(area_details(
                        lang.text("已保存区域", "Saved area"),
                        item.region.bounds,
                        false,
                        cx,
                    ));
                } else if let Some(region) = &self.region {
                    body = body.child(area_details(
                        lang.text("当前选区", "Selection"),
                        region.bounds,
                        true,
                        cx,
                    ));
                }
                let label = lang.text("区域名称", "Region name");
                let invalid = self
                    .edit(cx)
                    .is_some_and(|edit| self.original.changed(&edit).is_err());
                let value = self.name.read(cx).value();
                body =
                    body.child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
                        .child(
                            Input::new(&self.name)
                                .id("region-name")
                                .accessibility_id("region-name")
                                .aria_label(label)
                                .disabled(busy),
                        )
                        .when(!value.is_empty() && invalid, |card| {
                            card.child(div().text_sm().text_color(cx.theme().danger).child(
                                lang.text(
                                    "请输入未使用的名称，最多 64 个字符。",
                                    "Use a unique name of up to 64 characters.",
                                ),
                            ))
                        });
            }
            Page::Delete(id) | Page::Replace(id) => {
                if let Some(item) = self.chosen(id) {
                    body = body
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(item.name.clone()),
                        )
                        .child(area_details(
                            lang.text("已保存区域", "Saved area"),
                            item.region.bounds,
                            false,
                            cx,
                        ));
                    if let (Page::Replace(_), Some(region)) = (self.page, &self.region) {
                        body = body.child(area_details(
                            lang.text("新选区", "New selection"),
                            region.bounds,
                            true,
                            cx,
                        ));
                    } else if matches!(self.page, Page::Delete(_)) {
                        body = body.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(lang.text(
                                    "仅删除此区域预设，已保存的截图会保留。",
                                    "Saved screenshots will be kept.",
                                )),
                        );
                    }
                }
            }
            Page::Browse => {}
        }
        body
    }
    fn footer(&self, lang: Language, cx: &mut Context<Self>) -> Div {
        let mut row = h_flex()
            .flex_none()
            .h(px(64.))
            .w_full()
            .border_t_1()
            .border_color(cx.theme().border)
            .px_4()
            .gap_2();
        let busy = self.pending.is_some();
        let attached = self.region.is_some();
        if self.page == Page::Browse {
            if attached {
                row = row.child(
                    action("region-new", lang.text("另存为新区域", "Save as new"))
                        .ghost()
                        .disabled(self.original.entries.len() >= CustomPresets::LIMIT)
                        .on_click(
                            cx.listener(|this, _, w, cx| this.navigate(Page::Name(None), w, cx)),
                        ),
                );
            } else if !self.original.entries.is_empty() {
                row = row.child(
                    glyph(
                        "region-add",
                        lang.text("新建区域", "New region"),
                        IconName::Plus,
                    )
                    .disabled(self.original.entries.len() >= CustomPresets::LIMIT)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Pick(None)))),
                );
            }
            if let Some(id) = self.selected {
                let valid = self.original.resolve(id, &self.layout).is_some();
                if !attached {
                    row = row
                        .child(
                            glyph(
                                "region-rename",
                                lang.text("重命名", "Rename"),
                                IconName::Pencil,
                            )
                            .on_click(cx.listener(
                                move |this, _, w, cx| this.navigate(Page::Name(Some(id)), w, cx),
                            )),
                        )
                        .child(
                            glyph(
                                "region-remove",
                                lang.text("删除", "Delete"),
                                IconName::Trash,
                            )
                            .on_click(cx.listener(
                                move |this, _, w, cx| this.navigate(Page::Delete(id), w, cx),
                            )),
                        );
                    if valid {
                        row = row.child(
                            glyph(
                                "region-reselect",
                                lang.text("重新框选", "Reselect area"),
                                IconName::MoveDiagonal,
                            )
                            .on_click(
                                cx.listener(move |_, _, _, cx| cx.emit(Event::Pick(Some(id)))),
                            ),
                        );
                    }
                }
                let text = if attached {
                    lang.text("更新范围…", "Replace area…")
                } else if valid {
                    lang.text("截图", "Capture")
                } else {
                    lang.text("重新框选", "Reselect area")
                };
                row = row.child(div().flex_1()).child(
                    action("region-use", text)
                        .primary()
                        .on_click(cx.listener(move |this, _, w, cx| this.run(id, w, cx))),
                );
            } else {
                row = row.child(div().flex_1()).child(
                    action("region-add", lang.text("框选新区域", "Select new area"))
                        .primary()
                        .icon(icon(IconName::Plus))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Pick(None)))),
                );
            }
            return row;
        }
        if matches!(self.page, Page::Name(None)) && !self.original.entries.is_empty() {
            row = row.child(
                action(
                    "region-existing",
                    lang.text("更新已有区域", "Replace existing"),
                )
                .ghost()
                .disabled(busy)
                .on_click(cx.listener(|this, _, w, cx| this.navigate(Page::Browse, w, cx))),
            );
        }
        let remove = matches!(self.page, Page::Delete(_));
        let label = if remove {
            lang.text("删除", "Delete")
        } else if matches!(self.page, Page::Replace(_)) {
            lang.text("更新", "Replace")
        } else {
            lang.text("保存", "Save")
        };
        let valid = self
            .edit(cx)
            .is_some_and(|e| self.original.changed(&e).is_ok());
        row.child(div().flex_1())
            .child(
                action("region-cancel", lang.text("取消", "Cancel"))
                    .ghost()
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, w, cx| this.cancel(w, cx))),
            )
            .child(
                action("region-commit", label)
                    .when_else(remove, |b| b.danger(), |b| b.primary())
                    .loading(busy)
                    .disabled(busy || !valid || self.name.read(cx).is_composing())
                    .on_click(cx.listener(|this, _, _, cx| this.commit(cx))),
            )
    }
}

impl Render for Library {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let title = match self.page {
            Page::Name(Some(_)) => lang.text("重命名区域", "Rename region"),
            Page::Name(None) => lang.text("保存区域", "Save region"),
            Page::Replace(_) => lang.text("更新区域范围", "Replace saved area"),
            Page::Delete(_) => lang.text("删除区域预设？", "Delete saved region?"),
            Page::Browse => lang.text("区域预设", "Saved regions"),
        };
        v_flex()
            .id("region-library")
            .accessibility_id("region-library")
            .role(Role::Group)
            .aria_label(title)
            .track_focus(&self.focus)
            .size_full()
            .rounded_lg()
            .overflow_hidden()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .border_1()
            .border_color(cx.theme().border)
            .on_key_down(cx.listener(Self::key))
            .child(
                h_flex()
                    .w_full()
                    .h(px(52.))
                    .flex_none()
                    .px_4()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_1()
                            .h_full()
                            .child(icon(IconName::Bookmark).text_color(cx.theme().primary))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _, _, cx| cx.emit(Event::Drag)),
                            ),
                    )
                    .child(
                        glyph("region-close", lang.text("关闭", "Close"), IconName::X)
                            .disabled(self.pending.is_some())
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Cancel))),
                    ),
            )
            .child(if self.page == Page::Browse {
                self.list(lang, cx)
            } else {
                self.editor(lang, cx).into_any_element()
            })
            .when(self.failed, |card| {
                card.child(
                    div()
                        .text_sm()
                        .px_5()
                        .pb_2()
                        .text_color(cx.theme().danger)
                        .child(lang.text(
                            "未能保存，请重新打开区域预设。",
                            "Could not save. Reopen saved regions.",
                        )),
                )
            })
            .child(self.footer(lang, cx))
    }
}

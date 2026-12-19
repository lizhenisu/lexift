use super::*;
use gpui_kit::prelude::FluentBuilder;

fn icon(value: I) -> Icon {
    Icon::default().path(value.path()).size_4()
}
fn button(id: &'static str, title: &'static str) -> Button {
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(title)
        .label(title)
}
fn glyph(id: &'static str, title: &'static str, value: I) -> Button {
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(title)
        .icon(icon(value))
        .tooltip(title)
        .ghost()
        .small()
        .size_8()
}
fn label(title: &'static str) -> Div {
    div().text_sm().font_weight(FontWeight::MEDIUM).child(title)
}
fn quiet(title: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(title.into())
}
impl SavePreview {
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let title = L::SaveImage.get(cx);
        let dims: SharedString = match self.dimensions.size() {
            Some([w, h]) => format!("{w} × {h} px"),
            None => {
                let [w, h] = self.dimensions.original();
                format!("{} · {w} × {h} px", Text::Original.get(cx))
            }
        }
        .into();
        h_flex()
            .w_full()
            .flex_none()
            .h(px(54.))
            .px_4()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .id("picture-save-drag")
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .child(icon(I::FileImage).text_color(cx.theme().primary))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.emit(SaveEvent::Drag)),
                    ),
            )
            .child(
                quiet(dims.clone(), cx)
                    .id("picture-save-dimensions")
                    .role(Role::Status)
                    .test_support()
                    .accessibility_id("picture-save-dimensions")
                    .aria_label(dims),
            )
            .child(
                glyph("picture-save-close-window", L::Close.get(cx), I::X)
                    .on_click(cx.listener(|this, _, w, cx| this.request_close(w, cx))),
            )
    }

    fn art(&self, area: Size<Pixels>, tools: f32, cx: &App) -> impl IntoElement {
        let [w, h] = self
            .dimensions
            .size()
            .unwrap_or_else(|| self.dimensions.original());
        let available_w = (f32::from(area.width) - tools - 46.).max(1.);
        let available_h = (f32::from(area.height) - 204.).max(1.);
        let scale = (available_w / w as f32).min(available_h / h as f32);
        let width = (w as f32 * scale).floor().max(1.);
        let height = (h as f32 * scale).floor().max(1.);
        let bg = if self.format == ImageFormat::Jpeg {
            rgb(0xffffff).into()
        } else {
            cx.theme().background
        };
        let detail = if self.options.png_only {
            Text::OnlyPng.get(cx)
        } else if self.format == ImageFormat::Jpeg {
            L::Flattened.get(cx)
        } else {
            L::Transparent.get(cx)
        };
        v_flex()
            .id("picture-save-art")
            .test_support()
            .role(Role::Group)
            .accessibility_id("picture-save-art")
            .aria_label(Text::Preview.get(cx))
            .aria_description(detail)
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .p_4()
            .gap_3()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(cx.theme().muted)
            .child(
                v_flex()
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .relative()
                            .w(px(width))
                            .h(px(height))
                            .flex_none()
                            .bg(bg)
                            .shadow_sm()
                            .when(
                                self.thumbnail.has_transparency && self.format == ImageFormat::Png,
                                |box_| box_.child(lexift_ui::transparency_grid(None, cx)),
                            )
                            .child(
                                img(self.thumbnail.bitmap.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            ),
                    ),
            )
            .child(quiet(detail, cx).w_full().text_center())
    }
    fn folder(&self, cx: &mut Context<Self>) -> Div {
        let editing = self.edit.is_some();
        let current = match &self.edit {
            Some(tag) => tag.path.as_ref(),
            None => self.options.directory.as_ref(),
        };
        let base = if self.options.isolated {
            current.map(|_| Text::Output.get(cx))
        } else {
            current.map(|dir| {
                Path::new(dir)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or(dir)
            })
        };
        let label: SharedString = base.unwrap_or(Text::Folder.get(cx)).to_owned().into();
        let full: SharedString = if self.options.isolated {
            label.clone()
        } else {
            current
                .cloned()
                .map(Into::into)
                .unwrap_or_else(|| label.clone())
        };
        let disabled = self.waiting.is_some() || self.options.replace;
        let mut row = h_flex().w_full().gap_1p5().min_w_0().child(
            Button::new("picture-save-folder")
                .accessibility_id("picture-save-folder")
                .accessibility_label(format!("{} · {full}", Text::Directory.get(cx)))
                .tooltip(full)
                .outline()
                .flex_1()
                .min_w_0()
                .disabled(disabled)
                .child(
                    h_flex()
                        .gap_2()
                        .min_w_0()
                        .w_full()
                        .child(icon(I::FolderOpen))
                        .child(div().text_left().flex_1().min_w_0().truncate().child(label)),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.request(Waiting::Browse, SaveEvent::Browse, cx)
                })),
        );
        if !editing && self.options.tags.is_some() {
            row = row.child(
                glyph(
                    "picture-save-tag-add",
                    Text::AddTag.get(cx),
                    I::BookmarkPlus,
                )
                .disabled(disabled)
                .on_click(cx.listener(|this, _, w, cx| this.open_tag(false, w, cx))),
            );
        }
        row
    }
    fn tag_editor(&self, cx: &mut Context<Self>) -> Div {
        let label_text = if self.edit.as_ref().is_some_and(|e| e.previous.is_some()) {
            Text::EditTag
        } else {
            Text::AddTag
        };
        let mut pane = v_flex()
            .w_full()
            .gap_4()
            .p_5()
            .flex_none()
            .child(
                h_flex()
                    .gap_2()
                    .child(icon(I::Bookmark).text_color(cx.theme().primary))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label_text.get(cx)),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(label(Text::Location.get(cx)))
                    .child(self.folder(cx)),
            )
            .child(
                v_flex().gap_1().child(label(Text::Tag.get(cx))).child(
                    Input::new(&self.tag_name)
                        .id("picture-save-tag-name")
                        .accessibility_id("picture-save-tag-name")
                        .aria_label(Text::Tag.get(cx))
                        .disabled(self.waiting.is_some()),
                ),
            );
        if self.edit.as_ref().is_some_and(|e| e.previous.is_some()) {
            pane = pane.child(
                h_flex().child(
                    button("picture-save-tag-delete", Text::Delete.get(cx))
                        .small()
                        .ghost()
                        .icon(icon(I::Trash))
                        .disabled(self.waiting.is_some())
                        .text_color(cx.theme().danger)
                        .on_click(cx.listener(|this, _, w, cx| this.remove_tag(w, cx))),
                ),
            );
        }
        pane
    }
    fn replacement(&self, cx: &App) -> Div {
        let name = self.name.read(cx).value();
        let directory = if self.options.isolated {
            Text::Output.get(cx)
        } else {
            self.options.directory.as_deref().unwrap_or_default()
        };
        let [w, h] = self
            .dimensions
            .size()
            .unwrap_or_else(|| self.dimensions.original());
        let format = if self.format == ImageFormat::Png {
            "PNG"
        } else {
            "JPEG"
        };
        v_flex()
            .p_5()
            .w_full()
            .gap_5()
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(quiet(L::FileName.get(cx), cx))
                    .child(
                        div()
                            .w_full()
                            .font_weight(FontWeight::SEMIBOLD)
                            .id("picture-save-locked")
                            .role(Role::Status)
                            .accessibility_id("picture-save-locked")
                            .aria_label(name.clone())
                            .test_support()
                            .child(name),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(quiet(Text::Location.get(cx), cx))
                    .child(div().w_full().child(directory.to_owned())),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(quiet(Text::Size.get(cx), cx))
                    .child(format!("{format} · {w} × {h} px")),
            )
    }
    fn save_fields(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let enabled = self.editable();
        let mut location = v_flex()
            .w_full()
            .gap_1p5()
            .child(label(Text::Location.get(cx)))
            .child(self.folder(cx));
        if self
            .options
            .tags
            .as_ref()
            .is_some_and(|t| !t.entries.is_empty())
        {
            let text = Text::Tags.get(cx);
            location = location.child(
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .child(
                        div().flex_1().min_w_0().child(
                            Select::new(&self.favourites)
                                .id("picture-save-tags")
                                .accessibility_label(text)
                                .placeholder(text)
                                .w_full()
                                .menu_max_h(px(172.))
                                .disabled(!enabled),
                        ),
                    )
                    .child(
                        glyph("picture-save-tag-edit", Text::EditTag.get(cx), I::Pencil)
                            .disabled(!enabled || self.active_tag().is_none())
                            .on_click(cx.listener(|this, _, w, cx| this.open_tag(true, w, cx))),
                    ),
            );
        }
        let format = h_flex()
            .w_full()
            .gap_1()
            .child(div().flex_1().child(label(L::Format.get(cx))))
            .children(
                [
                    ("picture-save-png", "PNG", ImageFormat::Png),
                    ("picture-save-jpeg", "JPEG", ImageFormat::Jpeg),
                ]
                .into_iter()
                .filter(|(_, _, f)| *f == ImageFormat::Png || !self.options.png_only)
                .map(|(id, caption, fmt)| {
                    button(id, caption)
                        .small()
                        .selected(fmt == self.format)
                        .toggled(fmt == self.format)
                        .disabled(!enabled)
                        .on_click(cx.listener(move |this, _, w, cx| this.choose(fmt, w, cx)))
                }),
            );
        v_flex()
            .w_full()
            .gap(px(if compact { 8. } else { 12. }))
            .px_4()
            .py(px(if compact { 10. } else { 16. }))
            .flex_none()
            .child(
                v_flex()
                    .w_full()
                    .gap_1p5()
                    .child(label(L::FileName.get(cx)))
                    .child(
                        Textarea::new(&self.name)
                            .accessibility_id("picture-save-name")
                            .aria_label(L::FileName.get(cx))
                            .disabled(!enabled && self.waiting != Some(Waiting::Paste)),
                    ),
            )
            .child(location)
            .child(format)
            .child(self.dimensions_form(cx))
    }
    fn dimensions_form(&self, cx: &mut Context<Self>) -> Div {
        let disabled = !self.editable();
        let invalid = self.dimensions.size().is_none();
        let linked = self.dimensions.locked();
        let title = h_flex()
            .w_full()
            .gap_1()
            .child(div().flex_1().child(label(Text::Size.get(cx))))
            .children(
                [
                    ("picture-save-pixels", "px", false, Text::UsePixels),
                    ("picture-save-percent", "%", true, Text::Percent),
                ]
                .map(|(id, unit, percent, aria)| {
                    button(id, unit)
                        .small()
                        .selected(percent == self.dimensions.percent())
                        .toggled(percent == self.dimensions.percent())
                        .accessibility_label(aria.get(cx))
                        .disabled(disabled || invalid)
                        .on_click(cx.listener(move |this, _, w, cx| this.unit(percent, w, cx)))
                }),
            )
            .child(
                glyph("picture-save-original", Text::Restore.get(cx), I::RotateCcw)
                    .disabled(disabled)
                    .on_click(
                        cx.listener(|this, _, w, cx| this.choose_size(Pick::Original, w, cx)),
                    ),
            );
        let field = |id: &'static str, i: usize, label: L| {
            div().flex_1().min_w_0().child(
                Input::new(&self.sides[i])
                    .id(id)
                    .accessibility_id(id)
                    .aria_label(label.get(cx))
                    .prefix(quiet(label.get(cx), cx))
                    .disabled(disabled),
            )
        };
        let (width, height) = (
            field("picture-save-width", 0, L::ImageWidth),
            field("picture-save-height", 1, L::ImageHeight),
        );
        let link = glyph(
            "picture-save-ratio",
            if linked { Text::Unlock } else { Text::Lock }.get(cx),
            if linked { I::Link2 } else { I::Link2Off },
        )
        .toggled(linked)
        .disabled(disabled || !linked && invalid)
        .on_click(cx.listener(|this, _, _, cx| {
            this.dimensions.toggle_lock();
            cx.notify()
        }));
        let blocked = disabled || self.options.presets.is_none();
        v_flex()
            .w_full()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(title)
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(width)
                    .child(link)
                    .child(height),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div().flex_1().min_w_0().child(
                            Select::new(&self.sizes)
                                .id("picture-save-sizes")
                                .accessibility_label(Text::Presets.get(cx))
                                .placeholder(Text::Custom.get(cx))
                                .w_full()
                                .menu_max_h(px(198.))
                                .disabled(disabled),
                        ),
                    )
                    .child(
                        glyph("picture-save-add-preset", Text::AddPreset.get(cx), I::Plus)
                            .disabled(blocked || invalid)
                            .on_click(cx.listener(|this, _, _, cx| this.manage(true, cx))),
                    )
                    .child(
                        glyph(
                            "picture-save-manage",
                            Text::Manage.get(cx),
                            I::SlidersHorizontal,
                        )
                        .disabled(blocked)
                        .on_click(cx.listener(|this, _, _, cx| this.manage(false, cx))),
                    ),
            )
    }
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let done = if self.options.replace {
            L::Replace
        } else {
            L::Save
        }
        .get(cx);
        let cancel = if (self.options.replace || self.edit.is_some()) && self.waiting.is_none() {
            L::Back
        } else {
            L::Cancel
        }
        .get(cx);
        let invalid = self.edit.is_none() && self.filename(cx).is_none();
        let invalid_size = self.edit.is_none() && self.dimensions.size().is_none();
        let (detail, danger) = match self.waiting {
            Some(Waiting::Publish) => (L::Saving.get(cx), false),
            Some(_) => (Text::Busy.get(cx), false),
            None if self.options.replace => (L::Exists.get(cx), false),
            None if invalid => (L::NameError.get(cx), true),
            None if invalid_size => (Text::InvalidSize.get(cx), true),
            None if self.notice.is_some() => {
                (self.notice.map(|n| n.get(cx)).unwrap_or_default(), true)
            }
            None if self.options.tags.is_none() || self.options.presets.is_none() => {
                (Text::Offline.get(cx), true)
            }
            _ => ("", false),
        };
        h_flex()
            .w_full()
            .flex_none()
            .min_h(px(64.))
            .gap_2()
            .px_4()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("picture-save-status")
                    .role(Role::Status)
                    .accessibility_id("picture-save-status")
                    .aria_label(detail)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(if danger {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(detail),
            )
            .child(
                button("picture-save-cancel", cancel)
                    .track_focus(&self.back)
                    .ghost()
                    .disabled(matches!(
                        self.waiting,
                        Some(Waiting::Tags | Waiting::Browse | Waiting::Presets)
                    ))
                    .on_click(cx.listener(|this, _, w, cx| this.back(w, cx))),
            )
            .child(
                button("picture-save-submit", done)
                    .primary()
                    .disabled(
                        invalid
                            || invalid_size
                            || self.waiting.is_some()
                            || self.edit.as_ref().is_some_and(|e| e.path.is_none()),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            )
    }
}
impl Render for SavePreview {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = L::SaveImage.get(cx);
        let area = w.viewport_size();
        let tools = if area.width < px(666.) { 324. } else { 362. };
        let pane = if self.options.replace {
            self.replacement(cx)
        } else if self.edit.is_some() {
            self.tag_editor(cx)
        } else {
            self.save_fields(area.height < px(485.), cx)
        };
        v_flex()
            .id("picture-save-preview")
            .test_support()
            .role(Role::Dialog)
            .accessibility_id("picture-save-preview")
            .aria_label(title)
            .size_full()
            .overflow_hidden()
            .border_1()
            .rounded(cx.theme().radius_lg)
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .capture_action(cx.listener(|this, _: &Paste, w, cx| this.paste(w, cx)))
            .capture_key_down(cx.listener(Self::key))
            .on_key_down(cx.listener(Self::escape))
            .child(self.header(cx))
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(self.art(area, tools, cx))
                    .child(
                        v_flex()
                            .id("picture-save-options")
                            .h_full()
                            .w(px(tools))
                            .flex_none()
                            .min_h_0()
                            .border_l_1()
                            .border_color(cx.theme().border)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .vertical_scrollbar(&self.scroll)
                            .child(pane),
                    ),
            )
            .child(self.footer(cx))
    }
}

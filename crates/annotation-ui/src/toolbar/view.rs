use super::{
    fields::{FontStep, Form, hex},
    *,
};
use crate::labels::tool_meta;
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _,
    assets::IconName as IconId,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::DropdownMenu as _,
        slider::Slider,
        spinner::Spinner,
        toolbar::Toolbar as KitBar,
        v_flex,
    },
    div, point,
    prelude::FluentBuilder as _,
    rgb,
};
use std::time::Duration;
mod capture;
const SWATCHES: [[u8; 3]; 8] = [
    [217, 71, 43],
    [245, 140, 43],
    [255, 221, 39],
    [29, 158, 113],
    [37, 111, 227],
    [136, 84, 221],
    [32, 30, 43],
    [255, 255, 255],
];
const TIMES: [&str; 11] = [
    "$yyyy/MM/dd$",
    "$yyyy-MM-dd$",
    "$yyyy.MM.dd$",
    "$MM/dd$",
    "$EEEE$",
    "$HH:mm$",
    "$HH:mm:ss$",
    "$hh:mm a$",
    "$HH:mm:ss.SSS$",
    "$yyyy/MM/dd HH:mm$",
    "$yyyy-MM-dd HH:mm:ss$",
];
fn icon(symbol: IconId) -> Icon {
    Icon::default().path(symbol.path()).size_4()
}
fn control(id: impl Into<SharedString>, symbol: IconId, label: &'static str) -> Button {
    let id = id.into();
    Button::new(id.clone())
        .small()
        .ghost()
        .size(px(32.))
        .icon(icon(symbol))
        .tooltip(label)
        .tooltip_show_delay(Duration::from_millis(850))
        .accessibility_id(id)
        .accessibility_label(label)
}
fn item(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Button {
    let id = id.into();
    let text = text.into();
    Button::new(id.clone())
        .small()
        .ghost()
        .label(text.clone())
        .accessibility_label(text)
        .accessibility_id(id)
}
fn swatch(c: [u8; 3], cx: &App) -> impl IntoElement {
    div()
        .size(px(16.))
        .rounded_full()
        .border_1()
        .border_color(cx.theme().border)
        .bg(rgb(u32::from_be_bytes([0, c[0], c[1], c[2]])))
}
fn variant_icon(tool: Tool) -> IconId {
    match tool {
        Tool::Rectangle
        | Tool::HighlightRectangle
        | Tool::SpotlightRectangle
        | Tool::MosaicArea
        | Tool::StickerArea
        | Tool::EraserRectangle => IconId::Square,
        Tool::Ellipse | Tool::SpotlightEllipse => IconId::Circle,
        Tool::MosaicBrush | Tool::StickerBrush | Tool::EraserBrush => IconId::Brush,
        _ => tool_meta(tool).2,
    }
}
impl Toolbar {
    fn action_button(&self, action: Action, expanded: bool, cx: &mut Context<Self>) -> Button {
        let (name, symbol, label) = match action {
            Action::OpenImage => ("open-image", IconId::Image, Label::OpenImage),
            Action::ClipboardPin => ("clipboard-pin", IconId::Clipboard, Label::ClipboardPin),
            Action::Ocr => ("ocr", IconId::ScanText, Label::Ocr),
            Action::LongCapture => ("long", IconId::ScreenShare, Label::LongCapture),
            Action::Record => ("record", IconId::Video, Label::Record),
            Action::OutputOptions => ("output-options", IconId::Settings2, Label::OutputOptions),
            Action::Save => ("save", IconId::Save, Label::Save),
            Action::Copy => ("copy", IconId::Copy, Label::Copy),
            Action::Close => ("close", IconId::X, Label::Close),
            Action::Pin => ("pin", IconId::Pin, Label::Pin),
            Action::Back => ("back", IconId::ArrowLeft, Label::Back),
        };
        let id = format!("anno-{name}");
        let text = label.get(cx);
        let button = if expanded && self.content_width() >= 530. {
            item(id, text).icon(icon(symbol))
        } else {
            control(id, symbol, text)
        };
        let draft_action = self.desktop_actions && matches!(action, Action::Save | Action::Close);
        button
            .disabled(!draft_action && self.canvas.read(cx).text_editing())
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.actions.contains(&action)
                    || (!draft_action && this.canvas.read(cx).text_editing())
                {
                    return;
                }
                this.more = false;
                this.finish_field(true, cx);
                this.resize(cx);
                cx.emit(ToolbarEvent::Action(action));
            }))
    }
    fn controls(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut elements = Vec::new();
        let move_label = Label::Move.get(cx);
        let grip = div()
            .id("anno-move")
            .test_support()
            .accessibility_id("anno-move")
            .role(Role::Group)
            .aria_label(move_label)
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_move()
            .text_color(cx.theme().muted_foreground)
            .hover(|s| s.bg(cx.theme().muted))
            .child(icon(IconId::GripVertical))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    if this.desktop_actions {
                        cx.emit(DesktopAction::Drag);
                        cx.stop_propagation();
                        return;
                    }
                    this.moving = Some(Move {
                        start: event.position,
                        sent: point(px(0.), px(0.)),
                    });
                    cx.stop_propagation();
                }),
            );
        elements.push(grip.into_any_element());
        let (label, symbol) = if self.collapsed {
            (Label::Expand, IconId::ChevronRight)
        } else {
            (Label::Collapse, IconId::ChevronLeft)
        };
        elements.push(
            control("anno-collapse", symbol, label.get(cx))
                .aria_expanded(!self.collapsed)
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.desktop_actions && !this.collapsed {
                        cx.emit(DesktopAction::RequestFocus);
                    }
                    this.set_collapsed(!this.collapsed, cx);
                }))
                .into_any_element(),
        );
        if self.collapsed {
            return elements;
        }
        let canvas = self.canvas.read(cx);
        let active = canvas.tool();
        let selected = canvas.editor.selected().is_some();
        let session = canvas.editor.session();
        let can_undo = session.can_undo() || canvas.editor.has_draft();
        let can_redo = session.can_redo() && !canvas.editor.has_draft();
        let has_content = canvas.has_content();
        let editing = canvas.text_editing();
        for tool in self.main_tools() {
            let (id, label, symbol) = tool_meta(tool);
            let mut button = control(format!("anno-{id}"), symbol, label.get(cx))
                .selected(active == tool)
                .toggled(active == tool)
                .when(active == tool && !editing, |b| {
                    b.bg(cx.theme().accent).text_color(cx.theme().primary)
                })
                .disabled(editing);
            if self.host == Host::Screenshot
                && let Some(key) = "1234567890-="
                    .chars()
                    .find(|&k| Tool::shortcut(k) == Some(tool))
            {
                button = button.tooltip(format!("{}    Shift+{key}", label.get(cx)));
            }
            elements.push(
                button
                    .on_click(cx.listener(move |this, _, _, cx| this.activate(tool, true, cx)))
                    .into_any_element(),
            );
        }
        for (id, symbol, label, enabled, key) in [
            ("undo", IconId::Undo2, Label::Undo, can_undo, Key::Undo),
            ("redo", IconId::Redo2, Label::Redo, can_redo, Key::Redo),
            (
                "delete",
                IconId::Trash,
                Label::Delete,
                selected,
                Key::Delete,
            ),
        ] {
            elements.push(
                control(format!("anno-{id}"), symbol, label.get(cx))
                    .disabled(!enabled || editing)
                    .on_click(cx.listener(move |this, _, _, cx| this.invoke_key(key, cx)))
                    .into_any_element(),
            );
        }
        elements.push(
            control("anno-clear", IconId::CircleX, Label::Clear.get(cx))
                .disabled(!has_content || editing)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.finish_field(true, cx);
                    this.canvas.update(cx, |canvas, cx| canvas.clear(cx));
                }))
                .into_any_element(),
        );
        if self.desktop_actions {
            elements.push(
                self.desktop_command(DesktopAction::Capture, cx)
                    .into_any_element(),
            );
            elements.push(self.capture_button(cx).into_any_element());
        }
        let mut inserted = false;
        for &action in self.actions() {
            if self.has_more() && action.secondary() {
                if !inserted {
                    inserted = true;
                    if let Some(build) = self.overflow.clone() {
                        let button =
                            control("anno-output-more", IconId::Ellipsis, Label::More.get(cx))
                                .disabled(editing);
                        elements.push(
                            button
                                .dropdown_menu(move |menu, w, cx| build(menu, w, cx))
                                .into_any_element(),
                        );
                        continue;
                    }
                    elements.push(
                        control("anno-output-more", IconId::Ellipsis, Label::More.get(cx))
                            .aria_expanded(self.more)
                            .selected(self.more)
                            .disabled(editing)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.finish_field(true, cx);
                                this.more = !this.more;
                                this.resize(cx);
                            }))
                            .into_any_element(),
                    );
                }
            } else {
                elements.push(self.action_button(action, false, cx).into_any_element());
            }
        }
        elements
    }
    fn page_button(&self, field: bool, next: bool, active: bool, cx: &mut Context<Self>) -> Button {
        let (id, symbol, caption) = if next {
            ("next", IconId::ChevronRight, Label::Next)
        } else {
            ("previous", IconId::ChevronLeft, Label::Previous)
        };
        control(
            format!("anno-{}-{id}", if field { "field" } else { "prop" }),
            symbol,
            caption.get(cx),
        )
        .disabled(!active)
        .on_click(cx.listener(move |this, _, window, cx| {
            if field && this.field.as_ref().is_some_and(|f| f.form == Form::Font) {
                this.move_font(FontStep::Page(next), window, cx);
                return;
            }
            let page = if field {
                let Some(field) = this.field.as_mut() else {
                    return;
                };
                &mut field.page
            } else {
                &mut this.property_page
            };
            *page = if next {
                page.saturating_add(1)
            } else {
                page.saturating_sub(1)
            };
            if !field {
                this.finish_field(true, cx);
            }
            this.resize(cx);
        }))
    }
    fn font_picker(
        &self,
        state: FontState,
        width: f32,
        editing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = width <= 32.;
        let label = Label::Font.get(cx);
        let slot = h_flex()
            .flex_none()
            .justify_center()
            .w(px(width))
            .h(px(TEXT_HEIGHT));
        let action = match state {
            FontState::Ready => {
                let selected = self
                    .field
                    .as_ref()
                    .is_some_and(|f| f.property == Property::Font);
                let button = if compact {
                    control("anno-prop-font", IconId::Type, label)
                } else {
                    item("anno-prop-font", label).icon(icon(IconId::Type))
                };
                button
                    .tooltip(format!(
                        "{label} · {}",
                        self.values.settings.text.font_family
                    ))
                    .disabled(editing)
                    .aria_expanded(selected)
                    .selected(selected)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.edit(Property::Font, window, cx)),
                    )
            }
            FontState::Failed => {
                let retry = Label::Retry.get(cx);
                let button = if compact {
                    control("anno-font-retry", IconId::RotateCcw, retry)
                } else {
                    item("anno-font-retry", retry).icon(icon(IconId::RotateCcw))
                };
                button
                    .tooltip(Label::FontError.get(cx))
                    .accessibility_label(format!("{} · {}", Label::FontError.get(cx), retry))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.canvas
                            .update(cx, |canvas, cx| canvas.prepare_fonts(cx));
                    }))
            }
            FontState::Loading | FontState::Idle => {
                return slot
                    .id("anno-font-loading")
                    .accessibility_id("anno-font-loading")
                    .role(Role::Status)
                    .aria_label(Label::LoadingFonts.get(cx))
                    .text_sm()
                    .gap_1()
                    .text_color(cx.theme().muted_foreground)
                    .child(Spinner::new().small())
                    .when(!compact, |slot| slot.child(label))
                    .into_any_element();
            }
        };
        slot.child(action).into_any_element()
    }
    fn property_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = self.canvas.read(cx);
        let font = state.font_state();
        let waiting = font != FontState::Ready;
        let editing = state.editor.has_draft();
        let mut fields = crate::properties::properties(
            self.target.tool,
            &self.values.settings,
            self.target.selected.is_some(),
        );
        let variants = self.variants();
        // Reserve one fixed slot on every page. The async font scan must
        // never move a control between pointer-down and pointer-up.
        let picker = fields.contains(&Property::Font);
        fields.retain(|field| *field != Property::Font);
        let font_width = if self.content_width() < 472. {
            32.
        } else {
            84.
        };
        let status_width = if picker { font_width + 4. } else { 0. };
        let remaining = self.content_width() - PAD - variants.len() as f32 * ROW - status_width;
        let mut count = (remaining / 128.) as usize;
        let paged = fields.len() > count;
        if paged {
            count = (((remaining - 74.) / 128.) as usize).max(1)
        }
        let page = self
            .property_page
            .min(fields.len().div_ceil(count.max(1)).saturating_sub(1));
        let first = page * count;
        let mut row = KitBar::new("anno-properties")
            .p_0()
            .gap(px(4.))
            .h(px(TEXT_HEIGHT));
        if picker {
            row = row.content(self.font_picker(font, font_width, editing, cx));
        }
        for &mode in variants {
            let (id, label, _) = tool_meta(mode);
            row = row.content(
                control(
                    format!("anno-variant-{id}"),
                    variant_icon(mode),
                    label.get(cx),
                )
                .disabled(editing)
                .selected(mode == self.target.tool)
                .toggled(mode == self.target.tool)
                .when(mode == self.target.tool && !editing, |b| {
                    b.bg(cx.theme().accent).text_color(cx.theme().primary)
                })
                .on_click(cx.listener(move |this, _, _, cx| this.activate(mode, false, cx))),
            );
        }
        if paged {
            row = row.content(self.page_button(false, false, page > 0, cx));
        }
        for p in fields.iter().copied().skip(first).take(count) {
            let label = p
                .label(self.target.tool, self.target.selected.is_some())
                .get(cx);
            let selected = self.field.as_ref().is_some_and(|field| field.property == p);
            let toggled = p.toggle(&self.values.settings);
            let mut button = item(format!("anno-prop-{p:?}").to_lowercase(), label)
                .selected(toggled.unwrap_or(selected))
                .when(toggled.unwrap_or(selected) && !editing, |b| {
                    b.bg(cx.theme().accent).text_color(cx.theme().primary)
                })
                .when_some(toggled, |b, on| b.toggled(on))
                .when(toggled.is_none(), |b| b.aria_expanded(selected))
                .tooltip(label)
                .disabled(editing || waiting && matches!(p, Property::Template | Property::Caption))
                .max_w(px((remaining - if paged { 78. } else { 0. }).min(126.)));
            let glyph = match p {
                Property::Bold => Some(IconId::Bold),
                Property::Italic => Some(IconId::Italic),
                Property::Link => Some(IconId::Link2),
                Property::Fill => Some(IconId::PaintBucket),
                Property::Radius => Some(IconId::Radius),
                Property::Effect => Some(IconId::Blend),
                _ => None,
            };
            if let Some(glyph) = glyph {
                button = button.icon(icon(glyph));
            }
            if let Some((_, _, v)) = p.number(&self.values) {
                let suffix = match p {
                    Property::Zoom | Property::Strength | Property::BackgroundOpacity => "%",
                    _ => "",
                };
                button = button.label(format!("{label}  {v}{suffix}"));
            } else if let Some(rgb) = p.get_color(&self.values.settings) {
                button = button.child(swatch(rgb, cx));
            }
            row = row.content(
                button.on_click(cx.listener(move |this, _, window, cx| this.edit(p, window, cx))),
            );
        }
        if paged {
            row = row.content(self.page_button(false, true, first + count < fields.len(), cx));
        }
        h_flex()
            .id("anno-prop-group")
            .role(Role::Group)
            .aria_label(Label::Properties.get(cx))
            .h(px(TEXT_HEIGHT))
            .w_full()
            .overflow_hidden()
            .child(row)
            .into_any_element()
    }

    fn field_view(&self, field: &Field, cx: &mut Context<Self>) -> AnyElement {
        let p = field.property;
        let label = p
            .label(self.target.tool, self.target.selected.is_some())
            .get(cx);
        let width = self.content_width();
        let compact = width < 540.;
        let input = |width: f32, label: &'static str| field.input.element(width, label);
        let mut body = v_flex()
            .gap_1()
            .h(px(field.height(width)))
            .w_full()
            .justify_center();
        let confirm = control("anno-apply", IconId::Check, Label::Apply.get(cx))
            .on_click(cx.listener(|this, _, window, cx| this.accept_field(window, cx)));
        let cancel = control("anno-cancel", IconId::X, Label::Cancel.get(cx)).on_click(
            cx.listener(|this, _, window, cx| {
                if this.cancel(cx) {
                    this.focus.focus(window, cx);
                }
            }),
        );
        match field.form {
            Form::Numeric => {
                let mut row = h_flex().gap_1().w_full().on_scroll(cx.listener(
                    move |this, event: &gpui_kit::ScrollEvent, window, cx| {
                        let y = event.delta.pixel_delta(window.line_height()).y;
                        if y == px(0.) {
                            return;
                        }
                        this.step_number(p, if y > px(0.) { 1 } else { -1 }, window, cx);
                        cx.stop_propagation();
                    },
                ));
                for increase in [false, true] {
                    let (id, symbol, button_label) = if increase {
                        ("plus", IconId::Plus, Label::Increase)
                    } else {
                        ("minus", IconId::Minus, Label::Decrease)
                    };
                    let step = control(format!("anno-{id}"), symbol, button_label.get(cx))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.step_number(p, if increase { 1 } else { -1 }, window, cx);
                        }));
                    row = row.child(step);
                    if !increase {
                        if let Some(slider) = &field.slider {
                            row = row.child(div().min_w(px(40.)).flex_1().child(
                                Slider::new(slider).horizontal().accessibility_label(label),
                            ));
                        }
                        row = row.child(input(
                            if p == Property::Number { 98. } else { 62. },
                            p.label(self.target.tool, self.target.selected.is_some())
                                .get(cx),
                        ));
                    }
                }
                body = body.child(row.child(confirm).child(cancel));
            }
            Form::Color => {
                let mut colors = h_flex().gap_1();
                for color in SWATCHES {
                    let value = hex(color);
                    colors = colors.child(
                        Button::new(format!("anno-color-{}", &value[1..]))
                            .small()
                            .ghost()
                            .size(px(if compact { 25. } else { 30. }))
                            .accessibility_id(format!("anno-color-{}", &value[1..]))
                            .accessibility_label(value.clone())
                            .tooltip(value)
                            .selected(p.get_color(&self.values.settings) == Some(color))
                            .toggled(p.get_color(&self.values.settings) == Some(color))
                            .child(swatch(color, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_color(color, window, cx)
                            })),
                    );
                }
                let mut value = h_flex().gap_1().child(input(112., Label::Hex.get(cx)));
                if p == Property::CaptionColor {
                    value = value.child(
                        control("anno-inherit", IconId::Link2, Label::Inherit.get(cx))
                            .selected(self.values.settings.caption_color.is_none())
                            .toggled(self.values.settings.caption_color.is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mut next = this.values.clone();
                                next.settings.caption_color = None;
                                this.apply(Property::CaptionColor, next, false, cx);
                                this.finish_field(true, cx);
                                this.resize(cx);
                            })),
                    );
                }
                value = value.child(confirm).child(cancel);
                if compact {
                    body = body.child(colors).child(value);
                } else {
                    body = body.child(colors.child(div().flex_1()).child(value));
                }
                let mut adjust = h_flex().gap_1().w_full();
                for (i, label) in [Label::Hue, Label::Saturation, Label::Brightness]
                    .into_iter()
                    .enumerate()
                {
                    let text = label.get(cx);
                    adjust = adjust.child(
                        item(
                            format!("anno-channel-{i}"),
                            if compact { ["H", "S", "V"][i] } else { text },
                        )
                        .accessibility_label(text)
                        .tooltip(text)
                        .selected(i == field.channel)
                        .toggled(i == field.channel)
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.update_channel(i, window, cx),
                        )),
                    );
                }
                if let Some(slider) = &field.slider {
                    let field_name =
                        [Label::Hue, Label::Saturation, Label::Brightness][field.channel].get(cx);
                    adjust = adjust
                        .child(
                            div().flex_1().child(
                                Slider::new(slider)
                                    .horizontal()
                                    .accessibility_label(field_name),
                            ),
                        )
                        .child(
                            div()
                                .w(px(30.))
                                .text_sm()
                                .child(field.hsv[field.channel].to_string()),
                        );
                }
                body = body.child(adjust);
            }
            Form::Font | Form::Template | Form::Choice => {
                if field.form == Form::Template {
                    body = body.child(
                        h_flex()
                            .gap_1()
                            .child(input((width - PAD - 80.).min(590.), label))
                            .child(confirm)
                            .child(cancel),
                    );
                } else if field.form == Form::Font {
                    body = body.child(
                        h_flex()
                            .gap_1()
                            .child(input(
                                (width - PAD - 50.).min(390.),
                                Label::SearchFonts.get(cx),
                            ))
                            .child(cancel),
                    );
                }
                let options = match field.form {
                    Form::Font => self.filtered_fonts(cx),
                    Form::Template => TIMES.to_vec(),
                    _ => p.choices(cx),
                };
                if field.form == Form::Font && options.is_empty() {
                    let message = Label::NoMatchingFonts.get(cx);
                    return body
                        .child(
                            h_flex()
                                .id("anno-font-empty")
                                .test_support()
                                .accessibility_id("anno-font-empty")
                                .role(Role::Status)
                                .aria_label(message)
                                .h_7()
                                .px_2()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(message),
                        )
                        .into_any_element();
                }
                let per = field.page_capacity(width);
                let start =
                    field.first_visible(&options, &self.values.settings.text.font_family, per, cx);
                let active_font = (field.form == Form::Font)
                    .then(|| field.font_index(&options, &self.values.settings.text.font_family, cx))
                    .flatten();
                let pages = field.form != Form::Font || options.len() > per;
                let mut choices = h_flex().gap_1().when(pages, |row| {
                    row.child(self.page_button(true, false, start > 0, cx))
                });
                for (index, &text) in options.iter().enumerate().skip(start).take(per) {
                    let form = field.form;
                    let selected = match form {
                        Form::Font => active_font == Some(index),
                        Form::Template => false,
                        _ => p.selected(&self.values) == index,
                    };
                    let text_label = if form == Form::Template {
                        text.trim_matches('$')
                    } else {
                        text
                    };
                    let choice = item(format!("anno-option-{index}"), text_label)
                        .selected(selected)
                        .when(form == Form::Font && selected, |b| {
                            b.icon(icon(IconId::Check))
                        })
                        .when(form != Form::Template, |b| b.toggled(selected))
                        .max_w(px(if form == Form::Font { 162. } else { 114. }))
                        .tooltip(text_label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let mut values = this.values.clone();
                            match form {
                                Form::Template => {
                                    if let Some(field) = &this.field {
                                        field.input.insert_time(text, window, cx);
                                    }
                                    return;
                                }
                                Form::Font => {
                                    if !this.field.as_ref().is_some_and(|field| {
                                        field.form == Form::Font && !field.input.composing(cx)
                                    }) || this.filtered_fonts(cx).get(index).copied()
                                        != Some(text)
                                    {
                                        return;
                                    }
                                    values.settings.text.font_family = text.to_owned();
                                }
                                _ => p.choose(&mut values, index),
                            }
                            this.apply(p, values, false, cx);
                            this.finish_field(true, cx);
                            this.resize(cx);
                        }));
                    choices = choices.child(choice);
                }
                if pages {
                    choices = choices.child(self.page_button(
                        true,
                        true,
                        start + per < options.len(),
                        cx,
                    ));
                }
                body = body.child(choices);
            }
        }
        body.into_any_element()
    }
    fn move_pointer(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.moving.as_mut() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.moving = None;
            return;
        }
        let delta = event.position - drag.start;
        if delta.x.abs() + delta.y.abs() >= px(1.) {
            drag.sent += delta;
            cx.emit(ToolbarEvent::MoveBy(delta));
        }
    }
}
impl Render for Toolbar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = self.columns();
        let mut controls = self.controls(cx).into_iter();
        let mut body = v_flex()
            .id("annotation-toolbar")
            .test_support()
            .accessibility_id("annotation-toolbar")
            .role(Role::Group)
            .aria_label(Label::Tools.get(cx))
            .track_focus(&self.focus)
            .w(self.size.width)
            .h(self.size.height)
            .overflow_hidden()
            .p(px(9.))
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_mouse_move(cx.listener(Self::move_pointer))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.moving = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.moving = None),
            )
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" && this.cancel(cx) {
                        // A cancelled field is about to lose its input entity.
                        // Keep subsequent Enter and Ctrl+Z inside the owning canvas.
                        this.focus.focus(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if !this.desktop_actions
                        || this.input_active(cx)
                        || this.canvas.read(cx).text_editing()
                    {
                        return;
                    }
                    let k = &event.keystroke;
                    let m = k.modifiers;
                    if m.alt || m.platform || !m.control {
                        return;
                    }
                    match k.key.as_str() {
                        "s" if !event.is_held
                            && !m.shift
                            && this.actions.contains(&Action::Save) =>
                        {
                            cx.emit(ToolbarEvent::Action(Action::Save));
                        }
                        "z" if m.shift => this.invoke_key(Key::ShiftUndo, cx),
                        "z" => this.invoke_key(Key::Undo, cx),
                        "y" => this.invoke_key(Key::Redo, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }),
            );
        for row in 0..self.count().div_ceil(columns) {
            let chunk: Vec<_> = controls.by_ref().take(columns).collect();
            if chunk.is_empty() {
                break;
            }
            body = body.child(
                KitBar::new(("anno-tools", row))
                    .h(px(ROW))
                    .p_0()
                    .gap(px(4.))
                    .contents(chunk.into_iter().enumerate().map(|(index, element)| {
                        if index != 0 && matches!(row * columns + index, 2 | 8 | 11 | 16 | 20) {
                            div()
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(-2.))
                                        .top(px(7.))
                                        .h(px(18.))
                                        .w_px()
                                        .bg(cx.theme().border),
                                )
                                .child(element)
                                .into_any_element()
                        } else {
                            element
                        }
                    })),
            );
        }
        if !self.collapsed && self.more && self.desktop_actions {
            body = body.child(self.capture_options(cx));
        } else if !self.collapsed && self.more {
            let options = self
                .actions
                .iter()
                .copied()
                .filter(|a| a.secondary())
                .map(|a| self.action_button(a, true, cx));
            body = body.child(
                KitBar::new("anno-more-actions")
                    .p_0()
                    .gap_1()
                    .h(px(TEXT_HEIGHT))
                    .children(options),
            );
        } else if !self.collapsed && self.target.tool != Tool::Select {
            body = body.child(self.property_row(cx));
            if let Some(field) = &self.field {
                body = body.child(self.field_view(field, cx));
            }
            if let Some(error) = self.error {
                let language = cx.global::<Appearance>().language();
                let message: SharedString = match &self.field {
                    Some(f) if f.form == Form::Color => language
                        .text("请输入六位十六进制颜色", "Enter a six-digit hex color")
                        .into(),
                    Some(f) if f.form == Form::Numeric => f
                        .property
                        .number(&self.values)
                        .map(|(low, high, _)| {
                            format!(
                                "{} {low}–{high}",
                                language.text("可用范围", "Allowed range")
                            )
                            .into()
                        })
                        .unwrap_or_else(|| error.get(cx).into()),
                    _ => error.get(cx).into(),
                };
                body = body.child(
                    div()
                        .id("anno-input-error")
                        .test_support()
                        .accessibility_id("anno-input-error")
                        .role(Role::Status)
                        .aria_label(message.clone())
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(message),
                );
            }
        }
        body
    }
}

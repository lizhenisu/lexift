use super::*;
use crate::{
    labels::{Label as L, issue},
    menu::{Page, popup},
};
use gpui_kit::{
    AnyElement, Bounds, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, TestSupportExt as _,
    assets::IconName as I,
    canvas,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, TitleBar,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, Paste, Textarea},
        menu::{ContextMenuExt as _, DropdownMenu as _},
        spinner::Spinner,
        v_flex,
    },
    div, fill, img, point,
    prelude::FluentBuilder as _,
    px, size,
};
use lexift_picture::image_transform::Action as Turn;

fn icon(symbol: I) -> Icon {
    Icon::default().path(symbol.path()).size_4()
}
fn action(id: &'static str, label: L, symbol: I, cx: &App) -> Button {
    let text = label.get(cx);
    Button::new(id)
        .small()
        .ghost()
        .size(px(32.))
        .icon(icon(symbol))
        .accessibility_id(id)
        .accessibility_label(text)
        .tooltip(text)
}
fn text_button(id: &'static str, label: L, cx: &App) -> Button {
    Button::new(id)
        .small()
        .label(label.get(cx))
        .accessibility_id(id)
        .accessibility_label(label.get(cx))
}
fn separator(cx: &App) -> impl IntoElement {
    div().w_px().h_5().bg(cx.theme().border).mx_1()
}
fn dots(cx: &App) -> impl IntoElement {
    let color = cx.theme().border;
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = bounds.size.width.as_f32();
            let height = bounds.size.height.as_f32();
            let spacing = ((width * height / 12000.).sqrt().ceil() as usize).max(18);
            for y in (spacing / 2..height as usize).step_by(spacing) {
                for x in (spacing / 2..width as usize).step_by(spacing) {
                    let origin = bounds.origin + point(px(x as f32), px(y as f32));
                    window.paint_quad(fill(Bounds::new(origin, size(px(1.5), px(1.5))), color));
                }
            }
        },
    )
    .absolute()
    .size_full()
}
impl PictureEditor {
    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let wide = self.layout.width() > 798.;
        let compact = self.layout.width() < 634.;
        let class = if self.pin.is_some() {
            L::PinTitle
        } else {
            L::Title
        };
        let busy =
            self.busy() || self.confirm_close || self.draft.is_some() || self.edit_input.is_some();
        let prefix = h_flex()
            .w_full()
            .px_2()
            .gap_1()
            .items_center()
            .child(icon(I::FileImage).text_color(cx.theme().primary))
            .when(wide, |r| {
                r.child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(class.get(cx)),
                )
            })
            .child(separator(cx));
        // TitleBar marks its entire inner bar as draggable on Windows.
        // Keep the title and flexible gutter draggable, and explicitly
        // occlude that hitbox behind each interactive group.
        let controls = || {
            h_flex()
                .gap_1()
                .items_center()
                .flex_none()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let mut row = controls();
        for (redo, id, label, icon) in [
            (false, "picture-undo", L::Undo, I::Undo2),
            (true, "picture-redo", L::Redo, I::Redo2),
        ] {
            let available = if redo {
                self.document.session().can_redo()
            } else {
                self.document.session().can_undo()
            };
            let mutation = if redo { Change::Redo } else { Change::Undo };
            row = row.child(
                action(id, label, icon, cx)
                    .disabled(
                        busy || !available
                            || self.locked() && self.document.changes_geometry(mutation),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.history(redo, cx))),
            );
        }
        row = row
            .child(separator(cx))
            .child(
                action(
                    "picture-annotate",
                    if self.tools { L::Browse } else { L::Annotate },
                    I::Pencil,
                    cx,
                )
                .selected(self.tools)
                .disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_tools(cx))),
            )
            .child(
                action("picture-crop", L::Crop, I::Crop, cx)
                    .disabled(busy || self.locked())
                    .on_click(cx.listener(|this, _, _, cx| this.start_crop(cx))),
            );
        if !compact {
            for (id, label, symbol, turn) in [
                (
                    "picture-rotate-left",
                    L::RotateLeft,
                    I::RotateCcw,
                    Turn::Left,
                ),
                (
                    "picture-rotate-right",
                    L::RotateRight,
                    I::RotateCw,
                    Turn::Right,
                ),
            ] {
                row = row.child(
                    action(id, label, symbol, cx)
                        .disabled(busy || self.locked())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change(Change::Rotate(turn), cx);
                        })),
                );
            }
            let owner = cx.weak_entity();
            row = row
                .child(
                    action("picture-resize", L::Resize, I::Scaling, cx)
                        .disabled(busy || self.locked())
                        .on_click(cx.listener(|this, _, w, cx| this.start_resize(w, cx))),
                )
                .child(
                    action("picture-colors", L::Color, I::Contrast, cx)
                        .disabled(busy)
                        .dropdown_menu(move |menu, w, cx| {
                            popup(menu, Page::Color, owner.clone(), w, cx)
                        }),
                );
        }
        let prefix = prefix.child(row).child(div().flex_1().min_w_0());
        let mut row = controls();
        if !compact {
            for (id, label, symbol, target) in [
                ("picture-ocr", L::Ocr, I::ScanText, OutputKind::Ocr),
                ("picture-copy", L::Copy, I::Copy, OutputKind::Copy),
                ("picture-pin", L::Pin, I::Pin, OutputKind::Pin),
            ] {
                if self.output_enabled(target) && !(self.pin.is_some() && target == OutputKind::Pin)
                {
                    let disabled = if target.recognizes() {
                        self.recognition_blocked(cx)
                    } else {
                        busy
                    };
                    row = row.child(action(id, label, symbol, cx).disabled(disabled).on_click(
                        cx.listener(move |this, _, w, cx| {
                            if target.recognizes() {
                                this.request_recognition(target, w, cx);
                            } else {
                                this.output(target, cx);
                            }
                        }),
                    ));
                }
            }
        }
        let owner = cx.weak_entity();
        row = row.child(
            action("picture-more", L::More, I::Ellipsis, cx)
                .disabled(busy)
                .dropdown_menu(move |menu, w, cx| popup(menu, Page::Root, owner.clone(), w, cx)),
        );
        if self.pin.is_some() {
            row = row.child(
                text_button("picture-done", L::Done, cx)
                    .primary()
                    .disabled(busy)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PictureEvent::EndEdit))),
            );
        } else if self.output_enabled(OutputKind::Save) {
            row = row.child(
                text_button("picture-save", L::Save, cx)
                    .primary()
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.output(OutputKind::Save, cx);
                    })),
            );
            if self.output_enabled(OutputKind::Quick) {
                let owner = cx.weak_entity();
                let label = cx
                    .global::<Appearance>()
                    .language()
                    .text("快速保存选项", "Quick save options");
                row = row.child(
                    Button::new("picture-quick-options")
                        .small()
                        .ghost()
                        .size(px(26.))
                        .icon(icon(I::ChevronDown))
                        .accessibility_id("picture-quick-options")
                        .accessibility_label(label)
                        .tooltip(label)
                        .disabled(busy)
                        .dropdown_menu(move |menu, w, cx| {
                            popup(menu, Page::QuickSave, owner.clone(), w, cx)
                        }),
                );
            }
        }
        let row = prefix.child(row);
        if self.pin.is_none() {
            TitleBar::new()
                .h(px(geometry::HEADER))
                .child(row)
                .into_any_element()
        } else {
            row.h(px(geometry::HEADER)).flex_none().into_any_element()
        }
    }
    fn footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let [w, h] = self.document.size();
        let scale = self.layout.view.scale;
        let zoom_out = self.layout.view.next_scale(false);
        let zoom_in = self.layout.view.next_scale(true);
        let busy = self.navigation_blocked() || self.confirm_close || self.draft.is_some();
        let readout = format!("{w} × {h} px");
        let zoom = if scale < 0.01 {
            format!("{:.1}%", scale * 100.)
        } else {
            format!("{:.0}%", scale * 100.)
        };
        h_flex()
            .w_full()
            .h(px(geometry::FOOTER))
            .px_3()
            .gap_1()
            .flex_none()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("picture-dimensions")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(readout.clone())
                    .accessibility_id("picture-dimensions")
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(readout),
            )
            .child(div().flex_1())
            .child(
                action("picture-zoom-out", L::ZoomOut, I::ZoomOut, cx)
                    .disabled(busy || scale == zoom_out)
                    .on_click(cx.listener(move |this, _, _, cx| this.zoom(zoom_out, cx))),
            )
            .child(
                Button::new("picture-zoom-reset")
                    .small()
                    .ghost()
                    .w(px(76.))
                    .label(zoom.clone())
                    .accessibility_label(zoom)
                    .accessibility_id("picture-zoom-reset")
                    .tooltip(L::Actual.get(cx))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(1., cx))),
            )
            .child(
                action("picture-zoom-in", L::ZoomIn, I::ZoomIn, cx)
                    .disabled(busy || scale == zoom_in)
                    .on_click(cx.listener(move |this, _, _, cx| this.zoom(zoom_in, cx))),
            )
            .child(
                action("picture-fit", L::Fit, I::Expand, cx)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.fit_view(cx))),
            )
            .into_any_element()
    }
    fn image(&self) -> Option<AnyElement> {
        if let Some(bitmap) = self.frame_for_paint() {
            let opacity = self
                .pin_state
                .map_or(1., |p| f32::from(p.policy.opacity.percent()) / 100.);
            return Some(
                img(bitmap.clone())
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(opacity)
                    .into_any_element(),
            );
        }
        let frame = self.installed.as_ref()?;
        let dpi = self.layout.dpi;
        let opacity = self
            .pin_state
            .map_or(1., |p| f32::from(p.policy.opacity.percent()) / 100.);
        let large = frame.backing.is_some();
        let at = if large {
            point(px(0.), px(0.))
        } else {
            self.layout.tile_at()
        };
        let [w, h] = if large {
            [self.layout.width(), self.layout.height()]
        } else {
            self.layout
                .projection
                .size
                .map(|v| (f64::from(v) * self.layout.view.scale) as f32 / dpi)
        };
        Some(
            img(frame.bitmap.clone())
                .absolute()
                .left(at.x)
                .top(at.y)
                .object_fit(ObjectFit::Fill)
                .w(px(w))
                .h(px(h))
                .opacity(opacity)
                .into_any_element(),
        )
    }
    fn tool_surface(&self, cx: &App) -> AnyElement {
        let [x, y, w, h] = self.toolbar_bounds(cx);
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .shadow_lg()
            .rounded_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.toolbar.clone())
            .into_any_element()
    }

    fn handles(&self, cx: &App) -> Vec<AnyElement> {
        let mut items = Vec::new();
        if self.hide_marks || !self.tools || self.edit_input.is_some() || self.browsing_during_ocr()
        {
            return items;
        }
        let Some(item) = self.canvas.read(cx).editor().selected() else {
            return items;
        };
        use lexift_annotation::Kind;
        for (index, (x, y)) in item
            .edit_handles(self.layout.units())
            .into_iter()
            .enumerate()
        {
            let [x, y] = self.layout.screen([x.into(), y.into()]);
            let glyph = match (item.kind, index) {
                (Kind::Text, 0) => Some(I::RotateCw),
                (Kind::Text, 1) | (Kind::Sequence, 2) => Some(I::Trash),
                (Kind::Text, 2) | (Kind::Sequence, 3) => Some(I::Link2),
                (Kind::Text, 3) => Some(I::MoveDiagonal),
                (Kind::Sequence, 0) => Some(I::Plus),
                (Kind::Sequence, 1) => Some(I::Minus),
                (Kind::Sequence, 4) => Some(I::Type),
                _ => None,
            };
            let radius = if glyph.is_some() { 9. } else { 4. };
            items.push(
                div()
                    .absolute()
                    .left(px(x - radius))
                    .top(px(y - radius))
                    .size(px(radius * 2.))
                    .rounded_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(cx.theme().primary)
                    .bg(if glyph.is_some() {
                        cx.theme().primary
                    } else {
                        cx.theme().background
                    })
                    .text_color(cx.theme().primary_foreground)
                    .when_some(glyph, |d, g| d.child(icon(g).size(px(12.))))
                    .into_any_element(),
            );
        }
        items
    }
    fn crop_overlay(
        &self,
        crop: &lexift_annotation::image_crop::Crop,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let b = crop.bounds;
        let a = self.layout.screen([b.left.into(), b.top.into()]);
        let z = self.layout.screen([b.right.into(), b.bottom.into()]);
        let (w, h) = (self.layout.width(), self.layout.height());
        let l = a[0].min(z[0]);
        let r = a[0].max(z[0]);
        let t = a[1].min(z[1]);
        let bottom = a[1].max(z[1]);
        let shadow = gpui_kit::rgba(0x10111d88);
        let mut pane = div().absolute().inset_0().overflow_hidden();
        for [x, y, right, low] in [
            [0., 0., w, t],
            [0., bottom, w, h],
            [0., t, l, bottom],
            [r, t, w, bottom],
        ] {
            let (x, y, right, low) = (x.max(0.), y.max(0.), right.min(w), low.min(h));
            if x < right && y < low {
                pane = pane.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(right - x))
                        .h(px(low - y))
                        .bg(shadow),
                );
            }
        }
        pane = pane.child(
            div()
                .absolute()
                .left(px(l))
                .top(px(t))
                .w(px(r - l))
                .h(px(bottom - t))
                .border_1()
                .border_color(cx.theme().primary),
        );
        for point in lexift_capture::Bounds::from_corners((l, t), (r, bottom)).handles() {
            pane = pane.child(
                div()
                    .absolute()
                    .left(px(point.0 - 4.))
                    .top(px(point.1 - 4.))
                    .size(px(8.))
                    .rounded_sm()
                    .bg(cx.theme().background)
                    .border_1()
                    .border_color(cx.theme().primary),
            );
        }
        let text = format!("{} × {}", b.width(), b.height());
        let blocked = self.proposed || crop.dragging();
        pane.child(
            h_flex()
                .absolute()
                .bottom(px(10.))
                .w_full()
                .justify_center()
                .child(
                    h_flex()
                        .rounded_lg()
                        .shadow_lg()
                        .p_2()
                        .gap_2()
                        .bg(cx.theme().background)
                        .border_1()
                        .border_color(cx.theme().border)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .id("picture-crop-size")
                                .test_support()
                                .role(Role::Status)
                                .accessibility_id("picture-crop-size")
                                .aria_label(text.clone())
                                .text_sm()
                                .child(text),
                        )
                        .child(
                            action("picture-crop-reset", L::ResetCrop, I::Expand, cx)
                                .disabled(blocked)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(Draft::Crop { model, .. }) = &mut this.draft {
                                        model.bounds = this.document.full();
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            text_button("picture-crop-cancel", L::Cancel, cx)
                                .ghost()
                                .disabled(blocked)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dismiss_draft(cx);
                                })),
                        )
                        .child(
                            text_button("picture-crop-apply", L::ApplyCrop, cx)
                                .primary()
                                .disabled(blocked)
                                .on_click(cx.listener(|this, _, _, cx| this.apply_draft(cx))),
                        ),
                ),
        )
        .into_any_element()
    }
    fn editor_text(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.edit_input.as_ref()?;
        let [x, y] = self
            .layout
            .screen([form.request.at.0.into(), form.request.at.1.into()]);
        let width = self.layout.width().min(360.);
        let left = x.clamp(0., (self.layout.width() - width).max(0.));
        let top = y.clamp(0., (self.layout.height() - 154.).max(0.));
        Some(
            v_flex()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .gap_2()
                .p_2()
                .rounded_lg()
                .shadow_md()
                .bg(cx.theme().background)
                .border_1()
                .border_color(cx.theme().primary)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    Textarea::new(&form.field)
                        .w_full()
                        .h(px(82.))
                        .appearance(false)
                        .accessibility_id("picture-text-input")
                        .aria_label(L::Text.get(cx)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(
                            text_button("picture-text-cancel", L::Cancel, cx)
                                .ghost()
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.close_text(false, cx);
                                    this.focus.focus(w, cx);
                                })),
                        )
                        .child(
                            text_button("picture-text-apply", L::Done, cx)
                                .primary()
                                .tooltip("Ctrl+Enter")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.close_text(true, cx);
                                    this.focus.focus(w, cx);
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
    fn modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let resize = matches!(self.draft, Some(Draft::Resize(_)));
        if !self.confirm_close && !resize {
            return None;
        }
        let title = if resize { L::ResizeTitle } else { L::Confirm }.get(cx);
        let mut body = v_flex()
            .id("picture-modal")
            .test_support()
            .role(Role::Dialog)
            .aria_label(title)
            .accessibility_id("picture-modal")
            .w(px((self.layout.width() - 24.).clamp(250., 410.)))
            .rounded_lg()
            .shadow_lg()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .p_5()
            .gap_4();
        if let Some(Draft::Resize(form)) = &self.draft {
            let [x, y] = form.offset(&self.layout);
            let fields = [
                (&form.width, "picture-width", L::ImageWidth),
                (&form.height, "picture-height", L::ImageHeight),
            ];
            body = body
                .relative()
                .left(px(x))
                .top(px(y))
                .capture_action(cx.listener(|this, _: &Paste, w, cx| this.paste_dimension(w, cx)))
                .child(
                    h_flex()
                        .id("picture-size-title")
                        .accessibility_id("picture-size-title")
                        .role(Role::Group)
                        .aria_label(title)
                        .w_full()
                        .gap_2()
                        .cursor_move()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(icon(I::Scaling).text_color(cx.theme().primary))
                        .child(title)
                        .when(form.reading() || self.proposed, |header| {
                            header.child(div().flex_1()).child(
                                div()
                                    .id("picture-size-progress")
                                    .accessibility_id("picture-size-progress")
                                    .aria_label(L::Processing.get(cx))
                                    .role(Role::Group)
                                    .child(Spinner::new().small()),
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                                if let Some(Draft::Resize(form)) = &mut this.draft
                                    && !this.proposed
                                {
                                    form.start_drag(
                                        [event.position.x.as_f32(), event.position.y.as_f32()],
                                        &this.layout,
                                    );
                                    cx.stop_propagation();
                                }
                            }),
                        ),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .items_end()
                        .children(fields.into_iter().map(|(field, id, label)| {
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(div().text_sm().child(label.get(cx)))
                                .child(
                                    Input::new(field)
                                        .id(id)
                                        .disabled(self.proposed)
                                        .accessibility_id(id)
                                        .aria_label(label.get(cx)),
                                )
                        })),
                )
                .when_some(
                    form.problem.or_else(|| self.error.map(issue)),
                    |panel, label| {
                        let message = label.get(cx);
                        panel.child(
                            div()
                                .id("picture-size-error")
                                .test_support()
                                .accessibility_id("picture-size-error")
                                .role(Role::Group)
                                .aria_label(message)
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(message),
                        )
                    },
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            action("picture-scale-reset", L::Original, I::RotateCcw, cx)
                                .disabled(self.proposed)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(Draft::Resize(form)) = &mut this.draft {
                                        form.reset(window, cx);
                                        this.error = None;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            text_button("picture-size-cancel", L::Cancel, cx)
                                .ghost()
                                .disabled(self.proposed)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dismiss_draft(cx);
                                    this.focus.focus(w, cx);
                                })),
                        )
                        .child(
                            text_button("picture-size-apply", L::Apply, cx)
                                .primary()
                                .disabled(!form.can_apply(cx) || self.proposed)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.apply_draft(cx);
                                    this.focus.focus(w, cx);
                                })),
                        ),
                );
        } else {
            let save = self.output_enabled(OutputKind::Save);
            body = body
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(L::Unsaved.get(cx)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            text_button("picture-discard", L::Discard, cx)
                                .ghost()
                                .text_color(cx.theme().danger)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(PictureEvent::Close))),
                        )
                        .child(div().flex_1())
                        .child(text_button("picture-cancel-close", L::Cancel, cx).on_click(
                            cx.listener(|this, _, w, cx| {
                                this.confirm_close = false;
                                this.focus.focus(w, cx);
                                cx.notify();
                            }),
                        ))
                        .when(save, |row| {
                            row.child(
                                text_button("picture-save-close", L::Save, cx)
                                    .primary()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_close = false;
                                        if this.hide_marks {
                                            this.hide_marks = false;
                                            this.request_frame(cx);
                                        }
                                        this.after_save = this.output(OutputKind::Save, cx);
                                    })),
                            )
                        }),
                );
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(gpui_kit::rgba(0x14121d66))
                .when(resize, |panel| {
                    panel
                        .on_mouse_move(cx.listener(
                            |this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                                if let Some(Draft::Resize(form)) = &mut this.draft {
                                    if event.pressed_button != Some(MouseButton::Left) {
                                        form.finish_drag();
                                    } else if form.drag(
                                        [event.position.x.as_f32(), event.position.y.as_f32()],
                                        &this.layout,
                                    ) {
                                        cx.notify();
                                    }
                                }
                            },
                        ))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, _| {
                                if let Some(Draft::Resize(form)) = &mut this.draft {
                                    form.finish_drag();
                                }
                            }),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|this, _, _, _| {
                                if let Some(Draft::Resize(form)) = &mut this.draft {
                                    form.finish_drag();
                                }
                            }),
                        )
                })
                .child(body)
                .into_any_element(),
        )
    }

    fn status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.copy_delay.is_some() {
            return None;
        }
        let language = cx.global::<Appearance>().language();
        let copying = language.text("正在复制图片…", "Copying image…");
        if self.passive_state().is_some() && (self.recognizing() || self.passive_copy().is_some()) {
            let (id, label) = if self.recognizing() {
                ("picture-pin-reading", L::Reading.get(cx))
            } else if self.layout.width() >= 48. && self.layout.height() >= 40. {
                ("picture-pin-copying", copying)
            } else {
                // A pin can be as small as a single pixel. It still has a
                // separately hosted menu with Cancel copy and Close.
                return None;
            };
            return Some(
                h_flex()
                    .id(id)
                    .role(Role::Status)
                    .test_support()
                    .accessibility_id(id)
                    .aria_label(label)
                    .absolute()
                    .bottom(px(8.))
                    .left(px(8.))
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(cx.theme().background)
                    .text_color(cx.theme().muted_foreground)
                    .text_xs()
                    .child(Spinner::new().small())
                    .when(self.layout.width() > 180., |r| r.child(label))
                    .into_any_element(),
            );
        }
        if self.passive_state().is_some() || matches!(self.draft, Some(Draft::Resize(_))) {
            return None;
        }
        let label = if let Some(e) = self.error {
            match (self.retry, e) {
                (Some(OutputKind::Copy), Error::Write) => {
                    language.label(lexift_ui::Msg::CopyFailed)
                }
                (Some(OutputKind::Copy), Error::Conflict) => language.text(
                    "剪贴板或焦点已更改，请重试",
                    "Clipboard or focus changed. Try again.",
                ),
                _ => issue(e).get(cx),
            }
        } else if let Some(op) = &self.pending {
            if op.kind.recognizes() {
                L::Reading.get(cx)
            } else if op.kind.saves() {
                L::Saving.get(cx)
            } else if op.kind == OutputKind::Copy {
                copying
            } else {
                L::Processing.get(cx)
            }
        } else if self.proposed || !self.ready() {
            L::Processing.get(cx)
        } else {
            return None;
        };
        Some(
            h_flex()
                .absolute()
                .top(px(14.))
                .left(px(14.))
                .gap_2()
                .p_2()
                .rounded_md()
                .shadow_sm()
                // Keep a retry or cancellation press out of the canvas
                // underneath. Starting a pan would reject the same output.
                .occlude()
                .id("picture-feedback")
                .role(Role::Status)
                .test_support()
                .accessibility_id("picture-feedback")
                .aria_label(label)
                .bg(cx.theme().background)
                .text_sm()
                .when(self.error.is_none(), |r| r.child(Spinner::new().small()))
                .child(label)
                .when(
                    self.error.is_some()
                        && (self.retry.is_some() || self.error == Some(Error::Render)),
                    |r| {
                        r.child(
                            text_button("picture-retry", L::Retry, cx).on_click(cx.listener(
                                |this, _, _, cx| {
                                    if let Some(operation) = this.retry {
                                        this.output(operation, cx);
                                    } else {
                                        this.request_frame(cx);
                                    }
                                },
                            )),
                        )
                    },
                )
                .when(self.pending.is_some(), |r| {
                    r.child(
                        action("picture-output-cancel", L::Cancel, I::X, cx).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.stop_output(cx);
                                cx.notify()
                            },
                        )),
                    )
                })
                .into_any_element(),
        )
    }
    fn stage(&self, cx: &mut Context<Self>) -> AnyElement {
        let passive = self.passive_state().is_some();
        let body = div()
            .id("picture-stage")
            .test_support()
            .track_focus(&self.focus)
            .accessibility_id("picture-stage")
            .role(Role::Group)
            .aria_label(L::Canvas.get(cx))
            .relative()
            .size_full()
            .overflow_hidden()
            .when(!passive, |body| body.bg(cx.theme().muted).child(dots(cx)))
            .when(self.gesture.is_some(), |b| b.cursor_grabbing())
            .when(
                self.gesture.is_none()
                    && !passive
                    && (!self.tools
                        || self.browsing_during_ocr()
                        || self.canvas.read(cx).tool() == Tool::Select),
                |b| b.cursor_grab(),
            )
            .when(
                self.tools
                    && !self.browsing_during_ocr()
                    && self.canvas.read(cx).tool() != Tool::Select,
                |b| b.cursor_crosshair(),
            )
            .children(self.image())
            .children(self.handles(cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .on_scroll(cx.listener(Self::scroll));
        if self.pin.is_some() {
            return body
                .on_mouse_down(MouseButton::Right, cx.listener(Self::open_menu))
                .into_any_element();
        }
        if self.draft.is_some() || self.edit_input.is_some() || self.confirm_close {
            return body.into_any_element();
        }
        let owner = cx.weak_entity();
        body.context_menu(move |menu, window, cx| {
            popup(menu, Page::Root, owner.clone(), window, cx)
        })
        .into_any_element()
    }
}
impl Render for PictureEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.stage_paint(window, cx);
        #[cfg(feature = "native-tests")]
        if let Some(epoch) = self.pending_paint.take() {
            self.probe.paint(epoch, window);
        }
        let passive = self.passive_state().is_some();
        let title = if self.pin.is_some() {
            L::PinTitle
        } else {
            L::Title
        }
        .get(cx);
        let mut area = div()
            .relative()
            .min_h_0()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .child(self.stage(cx))
            .children(self.pause_badge(cx));
        if !passive {
            if let Some(Draft::Crop { model, .. }) = &self.draft {
                area = area.child(self.crop_overlay(model, cx));
            } else if self.tools
                && !self.browsing_during_ocr()
                && self.draft.is_none()
                && self.edit_input.is_none()
            {
                area = area.child(self.tool_surface(cx));
            }
            area = area.children(self.editor_text(cx));
        }
        area = area.children(self.status(cx));
        v_flex()
            .id("picture-root")
            .test_support()
            .role(Role::Group)
            .aria_label(title)
            .accessibility_id("picture-root")
            .relative()
            .size_full()
            .overflow_hidden()
            .text_color(cx.theme().foreground)
            .when(!passive, |root| {
                root.bg(cx.theme().background).child(self.header(cx))
            })
            .child(area)
            .when(!passive, |root| root.child(self.footer(cx)))
            .children(self.modal(cx))
    }
}

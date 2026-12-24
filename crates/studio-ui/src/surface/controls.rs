use super::*;
mod batch;

fn icon(name: IconName) -> Icon {
    Icon::default().path(name.path()).size_4()
}
fn card(cx: &App) -> Div {
    v_flex()
        .rounded_lg()
        .bg(cx.theme().popover)
        .text_color(cx.theme().popover_foreground)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_lg()
}

fn mode_label(mode: Mode, lang: Language) -> (&'static str, IconName, &'static str) {
    match mode {
        Mode::Rectangle => (
            "capture-rectangle",
            IconName::SquareDashed,
            lang.text("矩形", "Rectangle"),
        ),
        Mode::Polygon => (
            "capture-polygon",
            IconName::Spline,
            lang.text("多边形", "Polygon"),
        ),
        Mode::Freehand => (
            "capture-freehand",
            IconName::Pencil,
            lang.text("自由手绘", "Freehand"),
        ),
        Mode::Windows => (
            "capture-windows",
            IconName::Layers,
            lang.text("多窗口", "Windows"),
        ),
    }
}

fn toolbar_position(
    view: Size<Pixels>,
    area: Bounds<Pixels>,
    bar: Size<Pixels>,
    shift: Point<Pixels>,
) -> Point<Pixels> {
    let padding = px(12.);
    let gap = px(14.);
    let (x, y) = if area.bottom() + gap + bar.height + padding <= view.height {
        (area.right() - bar.width, area.bottom() + gap)
    } else if area.top() - gap - bar.height > padding + px(34.) {
        (area.right() - bar.width, area.top() - gap - bar.height)
    } else if area.left() - bar.width - gap >= padding {
        (area.left() - bar.width - gap, area.top())
    } else if area.right() + bar.width + gap + padding <= view.width {
        (area.right() + gap, area.top())
    } else {
        (
            (view.width - bar.width) / 2.,
            view.height - bar.height - px(24.),
        )
    };
    point(
        (x + shift.x).clamp(padding, (view.width - bar.width - padding).max(padding)),
        (y + shift.y).clamp(padding, (view.height - bar.height - padding).max(padding)),
    )
}

// Prefer the normal reading position above the selection. If the toolbar
// flips above it or has been dragged across it, try the two sides before
// placing the measurement next to the toolbar. Keep the control clickable
// even when the selection itself fills the monitor.
fn size_label_slot(
    view: Size<Pixels>,
    area: Bounds<Pixels>,
    toolbar: Option<Bounds<Pixels>>,
) -> Bounds<Pixels> {
    let gap = px(8.);
    let size = size(px(136.), px(28.));
    let clamp = |x: Pixels, y: Pixels| {
        point(
            x.clamp(gap, (view.width - size.width - gap).max(gap)),
            y.clamp(gap, (view.height - size.height - gap).max(gap)),
        )
    };
    let top = clamp(area.left(), area.top() - size.height - gap);
    let left = clamp(area.left() - size.width - gap, area.top() + gap);
    let right = clamp(area.right() + gap, area.top() + gap);
    let below = clamp(area.left(), area.bottom() + gap);
    let clear = |p: Point<Pixels>, other: Bounds<Pixels>| {
        p.x + size.width + gap <= other.left()
            || p.x >= other.right() + gap
            || p.y + size.height + gap <= other.top()
            || p.y >= other.bottom() + gap
    };
    let mut candidates = [top, left, right, below, top, top];
    if let Some(bar) = toolbar {
        candidates[4] = clamp(area.left(), bar.top() - size.height - gap);
        candidates[5] = clamp(area.left(), bar.bottom() + gap);
    }
    let accessible = |p| toolbar.is_none_or(|bar| clear(p, bar));
    let origin = candidates
        .iter()
        .copied()
        .find(|&p| accessible(p) && clear(p, area))
        .or_else(|| candidates.into_iter().find(|&p| accessible(p)))
        .unwrap_or(top);
    Bounds::new(origin, size)
}

impl Viewport {
    fn modes(&self, lang: Language, cx: &mut Context<Self>) -> AnyElement {
        let board = self.board.read(cx);
        let chosen = board.menu.unwrap_or_else(|| board.selection.mode());
        let allow_windows = board.selection.windows_available();
        let controls = Mode::ALL
            .into_iter()
            .filter(|&mode| mode != Mode::Windows || allow_windows)
            .map(|mode| {
                let (id, symbol, label) = mode_label(mode, lang);
                Button::new(id)
                    .accessibility_id(id)
                    .accessibility_label(label)
                    .small()
                    .ghost()
                    .selected(mode == chosen)
                    .toggled(mode == chosen)
                    .icon(icon(symbol))
                    .label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        this.board.update(cx, |board, cx| board.set_mode(mode, cx));
                    }))
            })
            .collect::<Vec<_>>();
        h_flex()
            .absolute()
            .top_6()
            .w_full()
            .justify_center()
            .child(
                card(cx)
                    .occlude()
                    .p_1p5()
                    .child(
                        h_flex()
                            .gap_1()
                            .children(controls)
                            .when(!board.historical, |row| {
                                row.child(
                                    Button::new("capture-multiple")
                                        .accessibility_id("capture-multiple")
                                        .accessibility_label(
                                            lang.text("多区域截图", "Capture multiple regions"),
                                        )
                                        .tooltip(
                                            lang.text("多区域截图", "Capture multiple regions"),
                                        )
                                        .small()
                                        .ghost()
                                        .icon(icon(IconName::Grid2x2))
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.focus.focus(w, cx);
                                            this.board.update(cx, |b, cx| b.start_multiple(cx));
                                        })),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
    fn sampler(&self, s: Space, cx: &App) -> Option<AnyElement> {
        let b = self.board.read(cx);
        let sample = b.selection.frozen().sample(b.pointer)?;
        let p = s.position(b.pointer);
        let size = s.area(s.bounds).size;
        let x = if p.x + px(213.) < size.width {
            p.x + px(22.)
        } else {
            p.x - px(210.)
        };
        let y = if p.y + px(176.) < size.height {
            p.y + px(20.)
        } else {
            p.y - px(174.)
        };
        let color = b.sample_string(false)?;
        let position = b.sample_string(true)?;
        Some(
            card(cx)
                .absolute()
                .left(x.max(px(6.)))
                .top(y.max(px(6.)))
                .p_2()
                .gap_2()
                .child(scene::grid(sample, cx.theme().primary))
                .child(
                    h_flex()
                        .w(px(165.))
                        .justify_between()
                        .text_xs()
                        .child(color)
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(position),
                        ),
                )
                .into_any_element(),
        )
    }
    fn help(&self, lang: Language, cx: &App) -> AnyElement {
        let b = self.board.read(cx);
        let s = &b.selection;
        let detail = match s.mode() {
            Mode::Rectangle if b.targets.windows_only => lang.text("仅窗口", "Windows only"),
            Mode::Rectangle => lang.text("窗口与控件", "Windows and controls"),
            Mode::Polygon => lang.text(
                "单击添加点，回车闭合",
                "Click to add points, Enter to close",
            ),
            Mode::Freehand => lang.text("按住拖动，松开完成", "Drag to draw, release to finish"),
            Mode::Windows => lang.text("点选窗口或拖动框选", "Pick a window or drag to select"),
        };
        let toggle = if s.mode() == Mode::Rectangle {
            "Tab"
        } else {
            "Ctrl Tab"
        };
        card(cx)
            .absolute()
            .bottom_6()
            .left_6()
            .py_2()
            .px_3()
            .child(
                h_flex()
                    .gap_2()
                    .text_sm()
                    .child(Kbd::label(toggle))
                    .child(detail)
                    .child(div().w_px().h_4().mx_1().bg(cx.theme().border))
                    .child(Kbd::label("Esc"))
                    .child(lang.text("退出", "Exit")),
            )
            .into_any_element()
    }

    fn size_label(
        &self,
        s: Space,
        r: Rect,
        toolbar: Option<Bounds<Pixels>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let board = self.board.read(cx);
        let editable = board.selection.confirmed() == Some(r)
            && board.selection.mode() == Mode::Rectangle
            && !board.selection.dragging()
            && !board.style.expanded()
            && board.multiple.is_none()
            && !board.selection.busy();
        let caption = cx
            .global::<Appearance>()
            .language()
            .text("调整选区", "Adjust selection");
        let view = s.area(s.bounds).size;
        let a = s.area(r);
        let label = format!("{} × {}", r.width(), r.height());
        let slot = size_label_slot(view, a, toolbar);
        let badge = card(cx)
            .flex_none()
            .h_7()
            .justify_center()
            .px_3()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .id("capture-size")
            .test_support()
            .accessibility_id("capture-size")
            .role(if editable { Role::Button } else { Role::Status })
            .when(editable, |v| {
                v.occlude()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().accent))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(caption).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.board.update(cx, |b, cx| b.request(Action::Size, cx))
                    }))
            })
            .aria_label(label.clone())
            .child(label);
        h_flex()
            .absolute()
            .left(slot.left())
            .top(slot.top())
            .w(slot.size.width)
            .h(slot.size.height)
            .when(slot.right() < a.left(), |row| row.justify_end())
            .child(badge)
            .into_any_element()
    }
    fn adjusters(
        &self,
        lang: Language,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items = [
            (
                "capture-add",
                IconName::Plus,
                lang.text("加选", "Add to selection"),
                combine::Mode::Add,
            ),
            (
                "capture-remove",
                IconName::Minus,
                lang.text("减选", "Subtract from selection"),
                combine::Mode::Remove,
            ),
        ]
        .map(|(id, symbol, label, mode)| {
            Button::new(id)
                .small()
                .ghost()
                .accessibility_id(id)
                .accessibility_label(label)
                .icon(icon(symbol))
                .label(label)
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.focus.focus(w, cx);
                    this.board.update(cx, |b, cx| b.adjust(mode, cx));
                }))
        });
        // A press on this elevated strip must not also reach the frozen
        // plane. A single outside click there dismisses a freehand outline.
        card(cx)
            .absolute()
            .occlude()
            .left(position.x)
            .top(position.y)
            .p_1()
            .child(h_flex().gap_1().children(items))
            .into_any_element()
    }
    fn confirm(&self, lang: Language, cx: &mut Context<Self>) -> AnyElement {
        let no = lang.text("继续编辑", "Keep editing");
        let action = self.board.read(cx).deferred;
        let (title, yes) = match action {
            Some(Action::Pin) => (
                lang.text(
                    "选区短边不足 24 像素，仍要贴图？",
                    "The short side is under 24 px. Pin it anyway?",
                ),
                lang.text("贴图", "Pin image"),
            ),
            Some(Action::Frame { .. }) => (
                lang.text(
                    "清除当前标注并切换画面？",
                    "Discard annotations and switch frames?",
                ),
                lang.text("切换画面", "Switch frame"),
            ),
            Some(Action::LivePin) => (
                lang.text(
                    "放弃标注并创建实时贴图？",
                    "Discard annotations and pin the live window?",
                ),
                lang.text("实时贴图", "Pin live window"),
            ),
            Some(Action::Scroll) => (
                lang.text(
                    "清除标注并开始长截图？",
                    "Discard annotations and start scrolling capture?",
                ),
                lang.text("开始", "Start"),
            ),
            _ => (
                lang.text(
                    "清除标注并重新选区？",
                    "Discard annotations and select again?",
                ),
                lang.text("重新选区", "Start over"),
            ),
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(rgba(0x10102844))
            .child(
                card(cx)
                    .w(px(352.))
                    .p_5()
                    .gap_5()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .when(action == Some(Action::Pin), |v| {
                        v.child(
                            gpui_kit::component::checkbox::Checkbox::new("capture-skip-small")
                                .label(lang.text("不再询问", "Don't ask again"))
                                .checked(self.board.read(cx).remember_pin)
                                .on_click(cx.listener(|this, checked, _, cx| {
                                    this.board.update(cx, |b, cx| {
                                        b.remember_pin = *checked;
                                        cx.notify();
                                    })
                                })),
                        )
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_end()
                            .child(
                                Button::new("capture-keep")
                                    .outline()
                                    .label(no)
                                    .accessibility_id("capture-keep")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.focus.focus(w, cx);
                                        this.board.update(cx, |b, cx| b.decide(false, cx));
                                    })),
                            )
                            .child(
                                Button::new("capture-reset")
                                    .when(action == Some(Action::Pin), |b| b.primary())
                                    .when(action != Some(Action::Pin), |b| b.danger())
                                    .label(yes)
                                    .accessibility_id("capture-reset")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.focus.focus(w, cx);
                                        this.board.update(cx, |b, cx| b.decide(true, cx));
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
    pub(super) fn controls(
        &self,
        s: Space,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut children = Vec::new();
        let state = self.board.read(cx);
        if state.multiple.is_some() {
            return self.multiple_controls(s, lang, cx);
        }
        let host = state.host == self.index;
        let pointer = s.bounds.contains(state.pointer);
        if state.historical && host && !state.confirm_reset && !state.selection.dragging() {
            children.push(
                card(cx)
                    .absolute()
                    .bottom_5()
                    .left_5()
                    .p_2()
                    .text_sm()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(icon(IconName::Clock))
                            .child(lang.text("历史画面", "Captured frame"))
                            .child(Kbd::label(","))
                            .child(Kbd::label(".")),
                    )
                    .into_any_element(),
            );
        }
        if state.confirm_reset {
            if host {
                children.push(self.confirm(lang, cx));
            }
            return children;
        }
        if host && (state.selection.busy() || state.notice.is_some()) {
            let detail = state
                .notice
                .unwrap_or_else(|| lang.text("正在处理…", "Processing…"));
            children.push(
                h_flex()
                    .absolute()
                    .w_full()
                    .justify_center()
                    .top_6()
                    .child(
                        card(cx)
                            .px_4()
                            .py_2()
                            .text_sm()
                            .id("capture-feedback")
                            .accessibility_id("capture-feedback")
                            .role(Role::Status)
                            .aria_label(detail)
                            .child(detail),
                    )
                    .into_any_element(),
            );
            if state.selection.busy() {
                return children;
            }
        }
        let view = s.area(s.bounds).size;
        let selection = &state.selection;
        let selected = selection.confirmed();
        let candidate = selection.bounds().or_else(|| state.candidate());
        let drawing = state.canvas.read(cx).dragging() || state.canvas.read(cx).text_editing();
        let adjusting = selection.adjustment().is_some();
        let active = selection.dragging() || adjusting || !selection.contour().is_empty();
        let want_tools = host
            && !active
            && selected.is_some()
            && state.bars
            && !drawing
            && !state.style.expanded();
        let want_modes =
            host && selected.is_none() && !active && state.notice.is_none() && !state.picking;
        let p = s.position(state.pointer);
        let help = host
            && (selected.is_none() || adjusting)
            && !drawing
            && !active
            && !(p.x < px(410.) && p.y > view.height - px(106.));
        if pointer
            && !drawing
            && (selected.is_none() || active)
            && state.menu.is_none()
            && let Some(sample) = self.sampler(s, cx)
        {
            children.push(sample);
        }
        if help {
            children.push(self.help(lang, cx));
        }
        let picking = host && state.picking && !active && !state.confirm_reset;
        let toolbar = selected.filter(|_| picking || want_tools).map(|r| {
            let (bar, shift) = if picking {
                (size(px(260.), px(48.)), Point::default())
            } else {
                (self.tools.read(cx).preferred_size(), self.shift)
            };
            Bounds::new(toolbar_position(view, s.area(r), bar, shift), bar)
        });
        let adjusters = toolbar
            .filter(|_| !picking && selection.mode() != Mode::Rectangle)
            .map(|bar| {
                let y = if bar.bottom() + px(52.) < view.height {
                    bar.bottom() + px(6.)
                } else {
                    (bar.top() - px(44.)).max(px(8.))
                };
                point(bar.left(), y)
            });
        if let Some(rect) = candidate
            && (if selection.dragging() { pointer } else { host })
            && !drawing
            && !adjusting
            && !state.style.editing_color()
        {
            let reserved = toolbar.map(|mut bar| {
                if let Some(origin) = adjusters {
                    let bottom = bar.bottom().max(origin.y + px(40.));
                    bar.origin.y = bar.top().min(origin.y);
                    bar.size.height = bottom - bar.top();
                }
                bar
            });
            children.push(self.size_label(s, rect, reserved, cx));
        }
        if picking {
            let bar = if let Some(bounds) = toolbar {
                let pos = bounds.origin;
                h_flex()
                    .absolute()
                    .left(pos.x)
                    .top(pos.y)
                    .gap_2()
                    .p_2()
                    .child(
                        Button::new("capture-region-back")
                            .accessibility_id("capture-region-back")
                            .ghost()
                            .label(lang.text("重新框选", "Reselect"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.board.update(cx, |b, cx| b.request(Action::Back, cx))
                            })),
                    )
                    .child(
                        Button::new("capture-region-save")
                            .accessibility_id("capture-region-save")
                            .primary()
                            .icon(icon(IconName::BookmarkPlus))
                            .label(lang.text("保存区域…", "Save region…"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.board
                                    .update(cx, |b, cx| b.request(Action::SaveRegion, cx))
                            })),
                    )
            } else {
                h_flex()
                    .absolute()
                    .left((view.width - px(232.)) / 2.)
                    .top(px(24.))
                    .gap_2()
                    .px_4()
                    .py_3()
                    .text_sm()
                    .child(icon(IconName::SquareDashed))
                    .child(lang.text("框选要保存的区域", "Select an area to save"))
            };
            children.push(
                bar.occlude()
                    .rounded_lg()
                    .bg(cx.theme().popover)
                    .text_color(cx.theme().popover_foreground)
                    .border_1()
                    .border_color(cx.theme().border)
                    .shadow_lg()
                    .into_any_element(),
            );
        } else if let Some(bounds) = toolbar {
            let bar = bounds.size;
            let at = bounds.origin;
            children.push(
                div()
                    .absolute()
                    .left(at.x)
                    .top(at.y)
                    .w(bar.width)
                    .h(bar.height)
                    .occlude()
                    .child(self.tools.clone())
                    .into_any_element(),
            );
            if let Some(at) = adjusters {
                children.push(self.adjusters(lang, at, cx));
            }
        }
        if want_modes {
            children.push(self.modes(lang, cx));
        }
        children
    }
}

use super::*;

fn selected(button: Button, active: bool, cx: &App) -> Button {
    button.selected(active).when(active, |button| {
        button
            .bg(cx.theme().accent)
            .text_color(cx.theme().accent_foreground)
    })
}

fn side(id: &'static str, symbol: IconName, name: &'static str, active: bool, cx: &App) -> Button {
    let button = Button::new(id)
        .ghost()
        .accessibility_id(id)
        .accessibility_label(name)
        .tooltip(name)
        .icon(Icon::default().path(symbol.path()).size_4());
    selected(button, active, cx)
}
fn card(cx: &App) -> Div {
    v_flex()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().popover)
        .text_color(cx.theme().popover_foreground)
        .shadow_lg()
}
impl Controls {
    fn rail(&self, l: Language, cx: &mut Context<Self>) -> Div {
        let b = self.board.read(cx);
        let locked = b.selection.editor().aspect().is_some();
        let (lock, name) = if locked {
            (
                IconName::Lock,
                l.text("解除比例锁定", "Unlock aspect ratio"),
            )
        } else {
            (IconName::LockOpen, l.text("锁定比例", "Lock aspect ratio"))
        };
        card(cx)
            .p_1()
            .gap_1()
            .items_center()
            .w(px(RAIL_WIDTH))
            .occlude()
            .child(
                side(
                    "style-radius",
                    IconName::Radius,
                    l.text("圆角", "Round corners"),
                    b.style.radius > 0 || b.style.page == Page::Radius,
                    cx,
                )
                .aria_expanded(b.style.page == Page::Radius)
                .on_click(cx.listener(|v, _, w, cx| v.show(Page::Radius, true, w, cx))),
            )
            .child(
                side("style-lock", lock, name, locked, cx)
                    .toggled(locked)
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.close(w, cx);
                        v.board.update(cx, |b, cx| b.change_lock(cx));
                    })),
            )
            .child(
                div()
                    .id("style-hover")
                    .on_hover(cx.listener(|v, over: &bool, w, cx| {
                        if *over {
                            v.show(Page::Decoration, false, w, cx)
                        }
                    }))
                    .child(
                        side(
                            "style-toggle",
                            IconName::Palette,
                            l.text("阴影与描边", "Shadow and border"),
                            b.style.enabled,
                            cx,
                        )
                        .toggled(b.style.enabled)
                        .aria_expanded(matches!(b.style.page, Page::Decoration | Page::Colour(_)))
                        .on_click(cx.listener(|v, _, w, cx| v.show(Page::Decoration, true, w, cx))),
                    ),
            )
            .child(
                side(
                    "style-refresh",
                    IconName::RefreshCw,
                    l.text(
                        "刷新画面，按住连续更新",
                        "Refresh screen · Hold for live updates",
                    ),
                    b.held_refresh().is_some(),
                    cx,
                )
                .disabled(b.historical)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, w, cx| {
                        v.close(w, cx);
                        v.board.update(cx, |b, cx| b.press_refresh(cx));
                    }),
                )
                .on_click(cx.listener(|v, e: &ClickEvent, w, cx| {
                    if !matches!(e, ClickEvent::Mouse(_)) {
                        v.close(w, cx);
                        v.board.update(cx, |b, cx| b.request(Action::Refresh, cx));
                    }
                })),
            )
    }
    fn panel(&self, l: Language, cx: &mut Context<Self>) -> Div {
        let b = self.board.read(cx);
        let state = &b.style;
        if let Page::Colour(kind) = state.page {
            return self.colour_panel(kind, l, cx);
        }
        let Some((axis, max)) = self.axis(cx) else {
            return div();
        };
        let radius = matches!(axis, Axis::Radius);
        let name = if radius {
            l.text("圆角半径", "Corner radius")
        } else {
            l.text("强度", "Strength")
        };
        let auto = l.text("每次截图自动应用", "Apply to every screenshot");
        let level = state.value(axis).min(max);
        v_flex()
            .gap_3()
            .w_full()
            .text_sm()
            .when(!radius, |panel| {
                panel.child(h_flex().w_full().justify_between().children(
                    [Kind::Shadow, Kind::Border].map(|kind| {
                        let (id, color, title, tooltip) = match kind {
                            Kind::Shadow => (
                                "style-shadow",
                                "style-shadow-color",
                                l.text("阴影", "Shadow"),
                                l.text("阴影颜色", "Shadow color"),
                            ),
                            Kind::Border => (
                                "style-border",
                                "style-border-color",
                                l.text("描边", "Border"),
                                l.text("描边颜色", "Border color"),
                            ),
                        };
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new(color)
                                    .ghost()
                                    .small()
                                    .accessibility_id(color)
                                    .accessibility_label(tooltip)
                                    .tooltip(tooltip)
                                    .child(
                                        div()
                                            .size_4()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(cx.theme().border)
                                            .bg(colour::paint(state.colour(kind))),
                                    )
                                    .on_click(
                                        cx.listener(move |v, _, w, cx| v.open_colour(kind, w, cx)),
                                    ),
                            )
                            .child(
                                selected(
                                    Button::new(id).ghost().small(),
                                    kind == state.selected.kind,
                                    cx,
                                )
                                .toggled(kind == state.selected.kind)
                                .label(title)
                                .accessibility_id(id)
                                .accessibility_label(title)
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        v.focus.focus(w, cx);
                                        v.board.update(cx, |b, cx| {
                                            b.style.selected.kind = kind;
                                            b.remember_style(false, cx);
                                            cx.notify();
                                        });
                                    },
                                )),
                            )
                    }),
                ))
            })
            .child(
                h_flex().w_full().justify_between().child(name).child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{level} px")),
                ),
            )
            .child(
                div()
                    .w_full()
                    .px_2()
                    .id("style-level")
                    .role(Role::Group)
                    .aria_label(name)
                    .accessibility_id("style-level")
                    .test_support()
                    .child(
                        Slider::new(&self.level)
                            .disabled(max == 0)
                            .accessibility_label(name),
                    ),
            )
            .when(!radius, |panel| {
                panel.child(
                    Checkbox::new("style-auto")
                        .label(auto)
                        .accessibility_id("style-auto")
                        .checked(state.selected.automatic)
                        .on_click(cx.listener(|v, yes, w, cx| {
                            v.focus.focus(w, cx);
                            v.board.update(cx, |b, cx| {
                                b.style.selected.automatic = *yes;
                                b.remember_style(true, cx);
                                cx.notify();
                            });
                        })),
                )
            })
    }
}

const PANEL_WIDTH: f32 = 288.;
const RAIL_WIDTH: f32 = 44.;

struct Placement {
    origin: Point<Pixels>,
    panel: Bounds<Pixels>,
    left: bool,
}

impl Placement {
    fn new(area: Bounds<Pixels>, view: Size<Pixels>, picker: bool) -> Self {
        let x = if area.right() + px(70.) < view.width {
            area.right() + px(14.)
        } else if area.left() > px(70.) {
            area.left() - px(58.)
        } else {
            view.width - px(64.)
        };
        let y = area
            .top()
            .clamp(px(48.), (view.height - px(262.)).max(px(48.)));
        let panel_width = px(PANEL_WIDTH);
        let left = x + panel_width + px(64.) > view.width;
        let height = if picker { px(346.) } else { px(180.) };
        let py = y.min(view.height - height).max(px(6.));
        let panel_x = if picker {
            (x - panel_width / 2.).clamp(px(8.), (view.width - panel_width - px(8.)).max(px(8.)))
        } else if left {
            x - panel_width - px(8.)
        } else {
            x + px(RAIL_WIDTH)
        };
        Self {
            origin: point(x, y),
            panel: Bounds::new(point(panel_x, py), size(panel_width + px(8.), height)),
            left,
        }
    }
}

impl Controls {
    pub(crate) fn reservation(
        &self,
        space: Space,
        view: Size<Pixels>,
        cx: &App,
    ) -> Option<Bounds<Pixels>> {
        let board = self.board.read(cx);
        if !self.visible(board, cx) {
            return None;
        }
        let picker = board.style.editing_color();
        let area = space.area(board.selection.confirmed()?);
        let layout = Placement::new(area, view, picker);
        if picker {
            return Some(layout.panel);
        }
        // Four standard controls and their padding. Reserve the same
        // vertical extent used by the popup's hover region.
        let rail = Bounds::new(layout.origin, size(px(RAIL_WIDTH), px(180.)));
        Some(if board.style.page == Page::Closed {
            rail
        } else {
            rail.union(&layout.panel)
        })
    }
}

impl Render for Controls {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let b = self.board.read(cx);
        let space = Space {
            bounds: self.display,
            scale: w.scale_factor(),
        };
        let tiles = Shape::new(b).and_then(|(r, key)| self.cache.get(key).map(|tiles| (r, tiles)));
        let picker = b.style.editing_color();
        let sampling = picker && b.host == self.index;
        let weak = cx.weak_entity();
        let overlay = div().absolute().inset_0().child(
            canvas(
                |_, _, _| {},
                move |_, _, w, _| {
                    if let Some((r, tiles)) = tiles {
                        tiles.paint(r, space, w)
                    }
                    if !sampling {
                        return;
                    }
                    let moving = weak.clone();
                    w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                        if phase.capture() {
                            let _ = moving.update(cx, |v, cx| v.sample_colour(e.position, w, cx));
                        }
                    });
                    w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                        if phase.capture() && e.button == MouseButton::Left {
                            let _ = weak.update(cx, |v, cx| {
                                v.sample_colour(e.position, w, cx);
                                v.palette.active = false;
                            });
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        );
        // The colour edit belongs to one display. Shield every other screen
        // so a click cannot start a second selection or send an output.
        let overlay = overlay.when(picker, |v| v.child(div().absolute().inset_0().occlude()));
        if !self.visible(b, cx) {
            return overlay;
        }
        let Some(r) = b.selection.confirmed() else {
            return overlay;
        };
        let l = cx.global::<Appearance>().language();
        let area = space.area(r);
        let view = w.viewport_size();
        let placement = Placement::new(area, view, picker);
        let Point { x, y } = placement.origin;
        let py = placement.panel.top();
        let left = placement.left;
        let height = placement.panel.size.height;
        let panel_width = px(PANEL_WIDTH);
        let panel = b.style.page;
        let mut row = div().absolute().left(x).top(y);
        if !picker {
            row = row.child(self.rail(l, cx));
        }
        if panel != Page::Closed {
            row = row.child(
                div()
                    .absolute()
                    .top(py - y)
                    .left(placement.panel.left() - x)
                    .w(placement.panel.size.width)
                    .when(left, |v| v.pr_2())
                    .when(!left, |v| v.pl_2())
                    .occlude()
                    .child(card(cx).p_4().child(self.panel(l, cx))),
            );
        }
        if panel == Page::Decoration {
            // Include the small gap and the occluding child controls in one
            // hover region. A hover handler on the rail alone loses them.
            let at = point(if left { x - panel_width - px(8.) } else { x }, py);
            let region = Bounds::new(at, size(panel_width + px(52.), height)).dilate(px(4.));
            let weak = cx.weak_entity();
            row = row.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, w, _| {
                        w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                            if phase.capture()
                                && event.pressed_button.is_none()
                                && !region.contains(&event.position)
                            {
                                let _ = weak.update(cx, |v, cx| {
                                    let state = &v.board.read(cx).style;
                                    if state.page == Page::Decoration && state.drag.is_none() {
                                        v.close(w, cx);
                                    }
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        overlay.child(row)
    }
}

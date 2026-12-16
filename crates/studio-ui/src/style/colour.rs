use super::*;
pub(super) fn from_hex(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}
fn hex([r, g, b]: [u8; 3]) -> String {
    format!("{r:02X}{g:02X}{b:02X}")
}
pub(super) fn paint([r, g, b]: [u8; 3]) -> Rgba {
    rgb(u32::from_be_bytes([0, r, g, b]))
}
fn hsv([r, g, b]: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.);
    let max = r.max(g).max(b);
    let span = max - r.min(g).min(b);
    if span == 0. {
        return [0., 0., max];
    }
    let hue = if r == max {
        (g - b) / span
    } else if g == max {
        2. + (b - r) / span
    } else {
        4. + (r - g) / span
    };
    [hue.rem_euclid(6.) / 6., span / max, max]
}
fn colour([h, s, v]: [f32; 3]) -> [u8; 3] {
    let h = h.rem_euclid(1.) * 6.;
    let c = s * v;
    let x = c * (1. - (h.rem_euclid(2.) - 1.).abs());
    let pure = match h as u8 {
        0 => [c, x, 0.],
        1 => [x, c, 0.],
        2 => [0., c, x],
        3 => [0., x, c],
        4 => [x, 0., c],
        _ => [c, 0., x],
    };
    pure.map(|t| ((t + v - c) * 255.).round() as u8)
}
#[derive(Default)]
pub(super) struct Palette {
    hsv: [f32; 3],
    pub(super) rgb: Option<[u8; 3]>,
    pub(super) active: bool,
    pub(super) armed: bool,
}
impl Controls {
    pub(super) fn open_colour(&mut self, target: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let start = self.board.read(cx).style.colour(target);
        self.palette = Palette {
            hsv: hsv(start),
            rgb: Some(start),
            ..Default::default()
        };
        self.board.update(cx, |b, cx| {
            b.style.page = Page::Colour(target);
            cx.notify()
        });
        self.hex.update(cx, |f, cx| {
            f.set_value(hex(start), w, cx);
            f.focus(w, cx);
            f.select_all(w, cx);
        });
        self.light
            .update(cx, |s, cx| s.set_value(self.palette.hsv[2] * 100., w, cx));
        cx.notify();
    }
    pub(super) fn close_colour(&mut self, apply: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Page::Colour(target) = self.board.read(cx).style.page else {
            return;
        };
        let selected = if apply {
            let Some(rgb) = from_hex(&self.hex.read(cx).value()) else {
                return;
            };
            Some(rgb)
        } else {
            None
        };
        self.palette = Palette::default();
        self.board.update(cx, |b, cx| {
            b.style.page = Page::Decoration;
            if let Some(rgb) = selected {
                match target {
                    Kind::Shadow => b.style.selected.shadow_rgb = rgb,
                    Kind::Border => b.style.selected.border_rgb = rgb,
                }
                b.remember_style(false, cx)
            }
            cx.notify()
        });
        self.focus.focus(w, cx);
        cx.notify();
    }
    pub(super) fn light_changed(&mut self, value: f32, w: &mut Window, cx: &mut Context<Self>) {
        if !self.board.read(cx).style.editing_color() {
            return;
        }
        self.palette.hsv[2] = value.clamp(0., 100.) / 100.;
        self.sync_hex(w, cx);
    }
    fn sync_hex(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let rgb = colour(self.palette.hsv);
        self.palette.rgb = Some(rgb);
        self.hex
            .update(cx, |field, cx| field.set_value(hex(rgb), w, cx));
        cx.notify();
    }
    pub(super) fn hex_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.board.read(cx).style.editing_color() {
            return;
        }
        let value = from_hex(&self.hex.read(cx).value());
        if value == self.palette.rgb {
            return;
        }
        self.palette.rgb = value;
        if let Some(rgb) = value {
            self.palette.hsv = hsv(rgb);
            self.light
                .update(cx, |s, cx| s.set_value(self.palette.hsv[2] * 100., w, cx));
        }
        cx.notify();
    }
    pub(super) fn sample_colour(
        &mut self,
        p: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.palette.active {
            return;
        }
        let bounds = self.spectrum.get();
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        self.palette.hsv[0] = ((p.x - bounds.left()) / bounds.size.width).clamp(0., 1.);
        self.palette.hsv[1] = 1. - ((p.y - bounds.top()) / bounds.size.height).clamp(0., 1.);
        self.sync_hex(w, cx)
    }
    pub(super) fn colour_panel(&self, kind: Kind, lang: Language, cx: &mut Context<Self>) -> Div {
        let [h, s, v] = self.palette.hsv;
        let names = match kind {
            Kind::Border => lang.text("描边颜色", "Border color"),
            Kind::Shadow => lang.text("阴影颜色", "Shadow color"),
        };
        let stops = [
            0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000,
        ];
        let marker = self.spectrum.clone();
        let spectrum = h_flex()
            .id("style-spectrum")
            .role(Role::Group)
            .accessibility_id("style-spectrum")
            .aria_label(lang.text("色谱", "Color spectrum"))
            .test_support()
            .w_full()
            .h(px(116.))
            .relative()
            .rounded(cx.theme().radius)
            .overflow_hidden()
            .cursor(CursorStyle::Crosshair)
            .children(stops.windows(2).map(|pair| {
                div().flex_1().h_full().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgb(pair[0]), 0.),
                    linear_color_stop(rgb(pair[1]), 1.),
                ))
            }))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0xffffff00), 0.),
                linear_color_stop(rgb(0xffffff), 1.),
            )))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(((1. - v) * 255.).round() as u32)),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(h))
                    .top(relative(1. - s))
                    .ml(px(-6.))
                    .mt(px(-6.))
                    .size_3()
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(0xffffff))
                    .shadow_md(),
            )
            .child(
                canvas(|_, _, _| {}, move |bounds, _, _, _| marker.set(bounds))
                    .absolute()
                    .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.palette.active = true;
                    this.sample_colour(e.position, w, cx);
                    cx.stop_propagation()
                }),
            );
        let apply = lang.text("应用", "Apply");
        let cancel = lang.text("取消", "Cancel");
        let brightness = lang.text("亮度", "Brightness");
        let value = lang.text("六位十六进制颜色", "Six-digit hex color");
        let ok = self.palette.rgb.is_some();
        v_flex()
            .gap_3()
            .w_full()
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div()
                            .size_5()
                            .rounded(cx.theme().radius)
                            .bg(paint(colour(self.palette.hsv)))
                            .border_1()
                            .border_color(cx.theme().border),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(names)),
            )
            .child(spectrum)
            .child(
                h_flex()
                    .gap_3()
                    .w_full()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(brightness),
                    )
                    .child(
                        div()
                            .id("style-brightness")
                            .role(Role::Group)
                            .accessibility_id("style-brightness")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .px_1()
                            .child(Slider::new(&self.light).accessibility_label(brightness)),
                    ),
            )
            .child(
                Input::new(&self.hex)
                    .id("style-hex")
                    .accessibility_id("style-hex")
                    .aria_label(value)
                    .prefix(div().text_xs().child("HEX")),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_1()
                    .child(
                        Button::new("style-cancel")
                            .accessibility_id("style-cancel")
                            .accessibility_label(cancel)
                            .label(cancel)
                            .ghost()
                            .on_click(
                                cx.listener(|this, _, w, cx| this.close_colour(false, w, cx)),
                            ),
                    )
                    .child(
                        Button::new("style-apply")
                            .accessibility_id("style-apply")
                            .accessibility_label(apply)
                            .label(apply)
                            .primary()
                            .disabled(!ok)
                            .on_click(cx.listener(|this, _, w, cx| this.close_colour(true, w, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{colour, from_hex, hex, hsv};
    #[test]
    fn palette_round_trips_extremes_and_rejects_non_rgb_values() {
        for r in [0, 1, 24, 64, 80, 254, 255] {
            for g in [0, 1, 64, 128, 160, 255] {
                for b in [0, 1, 80, 111, 255] {
                    let color = [r, g, b];
                    assert_eq!(colour(hsv(color)), color);
                    assert_eq!(from_hex(&hex(color)), Some(color));
                }
            }
        }
        assert_eq!(from_hex("#fF80Af"), Some([255, 128, 175]));
        for bad in ["", "#1234", "ＦＦFFFF", "zz8790", "12345678", "abc 89"] {
            assert_eq!(from_hex(bad), None)
        }
    }
}

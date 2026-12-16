use super::*;
use gpui_kit::component::{
    input::{InputEvent, InputState},
    slider::{SliderEvent, SliderState},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Form {
    Numeric,
    Color,
    Font,
    Template,
    Choice,
}
pub(super) struct Field {
    pub property: Property,
    pub form: Form,
    pub input: Entity<InputState>,
    pub slider: Option<Entity<SliderState>>,
    pub hsv: [i32; 3],
    pub channel: usize,
    pub page: usize,
    focus: bool,
    _events: Vec<Subscription>,
}
pub(super) fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}
pub(super) fn parse_color(raw: &str) -> Option<[u8; 3]> {
    let text = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        u8::from_str_radix(&text[..2], 16).ok()?,
        u8::from_str_radix(&text[2..4], 16).ok()?,
        u8::from_str_radix(&text[4..], 16).ok()?,
    ])
}
fn hsv(color: [u8; 3]) -> [i32; 3] {
    let [r, g, b] = color.map(|c| f32::from(c) / 255.);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    let h = if delta == 0. {
        0.
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.)
    } else if max == g {
        (b - r) / delta + 2.
    } else {
        (r - g) / delta + 4.
    };
    let s = if max == 0. { 0. } else { delta / max };
    [
        (h * 60.).round() as i32 % 360,
        (s * 100.).round() as i32,
        (max * 100.).round() as i32,
    ]
}
fn rgb([h, s, v]: [i32; 3]) -> [u8; 3] {
    let (h, s, v) = (h as f32 / 60., s as f32 / 100., v as f32 / 100.);
    let c = v * s;
    let m = v - c;
    let x = c * (1. - (h.rem_euclid(2.) - 1.).abs());
    match h.floor() as i32 % 6 {
        0 => [c, x, 0.],
        1 => [x, c, 0.],
        2 => [0., c, x],
        3 => [0., x, c],
        4 => [x, 0., c],
        _ => [c, 0., x],
    }
    .map(|component| ((component + m) * 255.).round() as u8)
}

impl Field {
    pub fn height(&self, width: f32) -> f32 {
        match self.form {
            Form::Color => {
                if width < 540. {
                    132.
                } else {
                    86.
                }
            }
            Form::Numeric => 44.,
            Form::Template => 86.,
            Form::Font => 112.,
            Form::Choice => 48.,
        }
    }
    pub fn focused(&self, _: &App) -> bool {
        self.focus
    }
    pub fn form_for(p: Property, v: &Values) -> Form {
        if p.number(v).is_some() {
            Form::Numeric
        } else if p.get_color(&v.settings).is_some() {
            Form::Color
        } else if p == Property::Font {
            Form::Font
        } else if p == Property::Template {
            Form::Template
        } else {
            Form::Choice
        }
    }
    pub fn page_capacity(&self, width: f32) -> usize {
        let item = if self.form == Form::Font { 170. } else { 118. };
        (((width - PAD - 80.) / item) as usize).max(1)
    }
    pub fn limit(&self) -> i32 {
        if self.channel == 0 { 359 } else { 100 }
    }
}

impl Toolbar {
    pub(super) fn step_number(
        &mut self,
        p: Property,
        difference: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut values = self.values.clone();
        let Some((_, _, n)) = p.number(&values) else {
            return;
        };
        let value = n.saturating_add(difference);
        if !p.set_number(&mut values, value) {
            return;
        }
        let Some(field) = self.field.as_ref().filter(|f| f.property == p) else {
            return;
        };
        field
            .input
            .update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
        if let Some(slider) = &field.slider {
            slider.update(cx, |s, cx| s.set_value(value as f32, window, cx));
        }
        self.apply(p, values, false, cx);
    }
    pub(super) fn open_field(&mut self, p: Property, window: &mut Window, cx: &mut Context<Self>) {
        let form = Field::form_for(p, &self.values);
        let color = p.get_color(&self.values.settings);
        let mut range = p.number(&self.values);
        let mut hsv_channels = [0; 3];
        let mut initial = String::new();
        if let Some(c) = color {
            initial = hex(c);
            hsv_channels = hsv(c);
            range = Some((0, 359, hsv_channels[0]));
        } else if let Some((_, _, n)) = range {
            initial = n.to_string();
        } else if p == Property::Template {
            initial = self.watermark.clone().unwrap_or_default();
        }
        let placeholder = match form {
            Form::Font => Label::SearchFonts.get(cx),
            Form::Template => Label::Template.get(cx),
            _ => "",
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial)
                .placeholder(placeholder)
                .validate(move |s, _| {
                    s.len() <= if form == Form::Template { 4096 } else { 256 }
                        && !s.chars().any(char::is_control)
                })
        });
        let event = cx.subscribe_in(&input, window, |this, entity, event, window, cx| {
            let Some(field) = this.field.as_mut().filter(|field| &field.input == entity) else {
                return;
            };
            match event {
                InputEvent::Change => {
                    if field.form == Form::Font {
                        field.page = 0;
                    }
                    this.error = None;
                    this.resize(cx);
                }
                InputEvent::PressEnter { .. } if !entity.read(cx).is_composing() => {
                    this.accept_field(window, cx)
                }
                InputEvent::Focus => field.focus = true,
                InputEvent::Blur => {
                    field.focus = false;
                    if matches!(field.form, Form::Numeric | Form::Color)
                        && !entity.read(cx).is_composing()
                    {
                        this.commit_input(window, cx);
                    }
                }
                _ => {}
            }
        });
        let mut events = vec![event];
        let slider = range
            .filter(|_| p != Property::Number)
            .map(|(min, max, n)| {
                let slider = cx.new(|_| {
                    SliderState::new()
                        .min(min as f32)
                        .max(max as f32)
                        .step(1.)
                        .default_value(n as f32)
                });
                let event = cx.subscribe_in(&slider, window, |this, entity, event, window, cx| {
                    let Some(field) = this
                        .field
                        .as_mut()
                        .filter(|f| f.slider.as_ref() == Some(entity))
                    else {
                        return;
                    };
                    let p = field.property;
                    let mut values = this.values.clone();
                    let (n, dragging) = match event {
                        SliderEvent::Change(v) => (v.start().round() as i32, true),
                        SliderEvent::Release(v) => (v.start().round() as i32, false),
                    };
                    let text = if field.form == Form::Color {
                        field.hsv[field.channel] = n;
                        let next = rgb(field.hsv);
                        p.set_color(&mut values.settings, next);
                        hex(next)
                    } else {
                        if !p.set_number(&mut values, n) {
                            return;
                        }
                        n.to_string()
                    };
                    field
                        .input
                        .update(cx, |input, cx| input.set_value(text, window, cx));
                    this.apply(p, values, dragging, cx);
                });
                events.push(event);
                slider
            });
        self.field = Some(Field {
            property: p,
            form,
            input: input.clone(),
            slider,
            hsv: hsv_channels,
            channel: 0,
            page: 0,
            focus: false,
            _events: events,
        });
        if matches!(form, Form::Template | Form::Numeric | Form::Font) {
            input.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        }
        self.resize(cx);
    }
    pub(super) fn accept_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.commit_input(window, cx) {
            self.finish_field(true, cx);
            self.focus.focus(window, cx);
            self.resize(cx);
        }
    }
    pub(super) fn update_channel(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.field.as_mut().filter(|f| f.form == Form::Color) else {
            return;
        };
        if index >= 3 {
            return;
        }
        field.channel = index;
        if let Some(slider) = &field.slider {
            slider.update(cx, |s, cx| {
                s.set_max(field.limit() as f32, window, cx);
                s.set_value(field.hsv[index] as f32, window, cx);
            });
        }
        cx.notify();
    }
    pub(super) fn set_color(
        &mut self,
        color: [u8; 3],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.field.as_mut().filter(|f| f.form == Form::Color) else {
            return;
        };
        let property = field.property;
        let mut values = self.values.clone();
        property.set_color(&mut values.settings, color);
        field.hsv = hsv(color);
        field
            .input
            .update(cx, |s, cx| s.set_value(hex(color), window, cx));
        if let Some(slider) = &field.slider {
            slider.update(cx, |s, cx| {
                s.set_value(field.hsv[field.channel] as f32, window, cx)
            });
        }
        self.apply(property, values, false, cx);
    }
    pub(super) fn commit_input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(field) = &self.field else {
            return false;
        };
        if field.input.read(cx).is_composing() {
            return false;
        }
        let raw = field.input.read(cx).value();
        let mut next = self.values.clone();
        let p = field.property;
        let success = match field.form {
            Form::Template => self.apply_mark(raw.to_string(), cx),
            Form::Numeric => {
                if let Ok(value) = raw.trim().parse::<i32>()
                    && p.set_number(&mut next, value)
                {
                    if let Some(slider) = &field.slider {
                        slider.update(cx, |s, cx| s.set_value(value as f32, window, cx));
                    }
                    self.apply(p, next, false, cx)
                } else {
                    false
                }
            }
            Form::Color => {
                if let Some(color) = parse_color(raw.as_ref()) {
                    if p.get_color(&next.settings) != Some(color) {
                        self.set_color(color, window, cx);
                    }
                    true
                } else {
                    false
                }
            }
            Form::Font => {
                if let Some(font) = self.filtered_fonts(cx).into_iter().next() {
                    next.settings.text.font_family.clone_from(font);
                    self.apply(p, next, false, cx)
                } else {
                    false
                }
            }
            Form::Choice => true,
        };
        self.error = (!success).then_some(Label::Invalid);
        self.resize(cx);
        success
    }
    pub(super) fn filtered_fonts(&self, cx: &App) -> Vec<&'static String> {
        let Some(field) = &self.field else {
            return vec![];
        };
        if self.canvas.read(cx).font_state() != FontState::Ready {
            return vec![];
        }
        let query = field.input.read(cx).value().trim().to_lowercase();
        lexift_annotation::font_families()
            .iter()
            .filter(|font| query.is_empty() || font.to_lowercase().contains(&query))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_and_hsv_preserve_primary_colors_grays_and_reject_invalid_input() {
        for expected in [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255; 3],
            [0; 3],
            [128; 3],
        ] {
            assert_eq!(parse_color(&hex(expected)), Some(expected));
            assert_eq!(rgb(hsv(expected)), expected);
        }
        assert_eq!(parse_color("  39daef "), Some([57, 218, 239]));
        for bad in ["##ABCDEF", "123", "#J47BDD", "01é000", "ABCDEF0"] {
            assert_eq!(parse_color(bad), None);
        }
    }
}

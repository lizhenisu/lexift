use super::{
    input::{FieldInput, TEMPLATE_BYTES, TEMPLATE_HEIGHT},
    *,
};
use gpui_kit::component::slider::{SliderEvent, SliderState};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Form {
    Numeric,
    Color,
    Font,
    Template,
    Choice,
}

pub(super) const TIMES: [&str; 11] = [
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

// The picker shows only these ASCII date patterns. Budget the visible
// pattern (without its delimiters), button padding and the gaps between
// items. Check every page, including a last page with the longer formats.
pub(super) fn time_width(token: &str) -> f32 {
    token.trim_matches('$').len() as f32 * 9. + 24.
}

fn time_capacity(available: f32) -> usize {
    (2..=TIMES.len())
        .rev()
        .find(|&count| {
            TIMES.chunks(count).all(|page| {
                page.iter().map(|token| time_width(token) + 4.).sum::<f32>() <= available
            })
        })
        .unwrap_or(1)
}

impl Form {
    fn placeholder(self, cx: &App) -> Option<&'static str> {
        match self {
            Self::Font => Some(Label::SearchFonts.get(cx)),
            Self::Template => Some(Label::Template.get(cx)),
            _ => None,
        }
    }
}
pub(super) struct Field {
    pub property: Property,
    pub form: Form,
    pub input: FieldInput,
    pub slider: Option<Entity<SliderState>>,
    pub hsv: [i32; 3],
    pub channel: usize,
    pub page: usize,
    // A highlighted result is local to the current query. It becomes a
    // tool preference only on a deliberate confirmation.
    pub(super) font_cursor: Option<usize>,
    pub(super) focus: bool,
    _events: Vec<Subscription>,
}

#[derive(Clone, Copy)]
pub(super) enum FontStep {
    First,
    Last,
    Previous,
    Next,
    Page(bool),
}

fn centered(index: usize, count: usize, capacity: usize) -> usize {
    index
        .saturating_sub(capacity / 2)
        .min(count.saturating_sub(capacity))
}

impl Field {
    pub(super) fn font_index(&self, names: &[&str], current: &str, cx: &App) -> Option<usize> {
        if names.is_empty() {
            return None;
        }
        if let Some(index) = self.font_cursor.filter(|&i| i < names.len()) {
            return Some(index);
        }
        let input = self.input.value(cx);
        let query = input.trim();
        if query.is_empty() {
            names.iter().position(|&name| name == current)
        } else {
            Some(
                names
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(query))
                    .unwrap_or(0),
            )
        }
    }

    pub(super) fn first_visible(
        &self,
        options: &[&str],
        current: &str,
        per: usize,
        cx: &App,
    ) -> usize {
        if self.form == Form::Font {
            centered(
                self.font_index(options, current, cx).unwrap_or(0),
                options.len(),
                per,
            )
        } else {
            self.page.min(options.len().div_ceil(per).saturating_sub(1)) * per
        }
    }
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
            Form::Template => TEMPLATE_HEIGHT + 50.,
            Form::Font => 80.,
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
        if self.form == Form::Template {
            return time_capacity(width - PAD - 68.);
        }
        let item = if self.form == Form::Font { 170. } else { 118. };
        (((width - PAD - 80.) / item) as usize).max(1)
    }
    pub fn limit(&self) -> i32 {
        if self.channel == 0 { 359 } else { 100 }
    }
}

impl Toolbar {
    pub(super) fn move_font(
        &mut self,
        step: FontStep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.field.as_ref().filter(|f| f.form == Form::Font) else {
            return;
        };
        if field.input.composing(cx) {
            return;
        }
        let names = self.filtered_fonts(cx);
        let Some(last) = names.len().checked_sub(1) else {
            return;
        };
        let index = field
            .font_index(&names, &self.values.settings.text.font_family, cx)
            .unwrap_or(0);
        let per = field.page_capacity(self.content_width());
        let next = match step {
            FontStep::First => 0,
            FontStep::Last => last,
            FontStep::Previous => index.saturating_sub(1),
            FontStep::Next => (index + 1).min(last),
            FontStep::Page(true) => index.saturating_add(per).min(last),
            FontStep::Page(false) => index.saturating_sub(per),
        };
        if let Some(field) = &mut self.field {
            field.font_cursor = Some(next);
            if let FieldInput::Line(input) = &field.input
                && !input.read(cx).focus_handle(cx).is_focused(window)
            {
                input.update(cx, |state, cx| state.focus(window, cx));
            }
        }
        self.error = None;
        cx.notify();
    }

    pub(super) fn translate_field(&self, window: &mut Window, cx: &mut App) {
        let Some(field) = &self.field else { return };
        let Some(hint) = field.form.placeholder(cx) else {
            return;
        };
        match &field.input {
            FieldInput::Line(input) => {
                input.update(cx, |v, cx| v.set_placeholder(hint, window, cx))
            }
            FieldInput::Template(input) => {
                input.update(cx, |v, cx| v.set_placeholder(hint, window, cx))
            }
        }
    }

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
        field.input.set_line(value.to_string(), window, cx);
        if let Some(slider) = &field.slider {
            slider.update(cx, |s, cx| s.set_value(value as f32, window, cx));
        }
        self.apply(p, values, false, cx);
    }
    pub(super) fn open_field(&mut self, p: Property, window: &mut Window, cx: &mut Context<Self>) {
        if self.desktop_actions {
            cx.emit(DesktopAction::RequestFocus);
        }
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
        let placeholder = form.placeholder(cx).unwrap_or_default();
        let (input, mut events) = FieldInput::create(form, initial, placeholder, window, cx);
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
                    field.input.set_line(text, window, cx);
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
            font_cursor: None,
            focus: false,
            _events: events,
        });
        if matches!(form, Form::Template | Form::Numeric | Form::Font) {
            input.select_all(window, cx);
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
        field.input.set_line(hex(color), window, cx);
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
        if field.input.composing(cx) {
            return false;
        }
        let raw = field.input.value(cx);
        let mut next = self.values.clone();
        let p = field.property;
        let success = match field.form {
            Form::Template => {
                raw.len() <= TEMPLATE_BYTES
                    && !raw
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                    && self.apply_mark(raw.replace("\r\n", "\n").replace('\r', "\n"), cx)
            }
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
                let names = self.filtered_fonts(cx);
                if field.font_cursor.is_none() && raw.trim().is_empty() {
                    // Reopening and accepting the unchanged field must not
                    // turn a language default or a restored object into a preference.
                    true
                } else if let Some(index) =
                    field.font_index(&names, &next.settings.text.font_family, cx)
                {
                    names[index].clone_into(&mut next.settings.text.font_family);
                    self.apply(p, next, false, cx)
                } else {
                    // The empty result row already explains this query.
                    // Keep focus without adding a second generic error.
                    return false;
                }
            }
            Form::Choice => true,
        };
        self.error = (!success).then_some(Label::Invalid);
        self.resize(cx);
        success
    }
    pub(super) fn filtered_fonts(&self, cx: &App) -> Vec<&'static str> {
        let Some(field) = &self.field else {
            return vec![];
        };
        if self.canvas.read(cx).font_state() != FontState::Ready {
            return vec![];
        }
        let query = field.input.value(cx).trim().to_lowercase();
        lexift_annotation::font_families()
            .iter()
            .filter(|font| query.is_empty() || font.to_lowercase().contains(&query))
            .map(String::as_str)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_results_keep_the_active_family_visible_from_one_to_five_columns() {
        for count in 1..=27 {
            for per in 1..=5 {
                for index in 0..count {
                    let first = centered(index, count, per);
                    assert!(first <= index && index < first + per);
                    assert!(first + per.min(count) <= count);
                    if first != 0 && first + per < count {
                        assert_eq!(first + per / 2, index);
                    }
                }
            }
        }
    }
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

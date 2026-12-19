//! One derived property list per drawing tool. Editors are mounted only when requested.
use crate::labels::{Label, endpoint};
use gpui_kit::App;
use lexift_annotation::{
    Endpoint, MagnifierConnector as Connector, MosaicEffect, SequenceFormat as Format,
    SequenceShape as Shape, Settings, StickerTexture, TextBackground, TextOutline, Tool,
    WatermarkPosition as Position,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Property {
    Color,
    Fill,
    Border,
    Width,
    Radius,
    Dash,
    Curve,
    Head,
    Start,
    End,
    Diameter,
    Strength,
    Effect,
    Texture,
    TextureSize,
    Zoom,
    Connector,
    LensShape,
    Include,
    Antialias,
    Shadow,
    Font,
    Size,
    Bold,
    Italic,
    Outline,
    OutlineColor,
    OutlineWidth,
    Background,
    BackgroundColor,
    BackgroundOpacity,
    BackgroundCorners,
    Inset,
    Number,
    Shape,
    Format,
    Caption,
    CaptionSize,
    CaptionColor,
    Guide,
    Position,
    Template,
    Link,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Values {
    pub settings: Settings,
    pub number: i32,
    pub position: Position,
}
pub(crate) const ENDPOINTS: [Endpoint; 9] = [
    Endpoint::None,
    Endpoint::OpenArrow,
    Endpoint::Arrow,
    Endpoint::FilledArrow,
    Endpoint::Circle,
    Endpoint::OpenCircle,
    Endpoint::Diamond,
    Endpoint::OpenDiamond,
    Endpoint::Bar,
];
const FORMATS: [Format; 5] = [
    Format::Decimal,
    Format::UpperAlpha,
    Format::LowerAlpha,
    Format::Roman,
    Format::Chinese,
];
const SHAPES: [Shape; 5] = [
    Shape::Circle,
    Shape::CircleWhiteBorder,
    Shape::Outline,
    Shape::Plain,
    Shape::Square,
];
const CONNECTORS: [Connector; 4] = [
    Connector::Plain,
    Connector::Dot,
    Connector::Frame,
    Connector::None,
];
const POSITIONS: [Position; 8] = [
    Position::Tile,
    Position::TopLeft,
    Position::TopCenter,
    Position::TopRight,
    Position::Center,
    Position::BottomLeft,
    Position::BottomCenter,
    Position::BottomRight,
];

pub(crate) fn properties(tool: Tool, v: &Settings, selected: bool) -> Vec<Property> {
    use Property::*;
    let mut fields = match tool {
        Tool::Select => vec![],
        Tool::Rectangle | Tool::Ellipse => {
            let mut items = vec![Color, Fill];
            if !v.style.fill {
                items.extend([Width, Dash]);
            }
            if tool == Tool::Rectangle {
                items.push(Radius);
            }
            items
        }
        Tool::SpotlightRectangle | Tool::SpotlightEllipse => {
            let mut items = vec![Strength, Border];
            if tool == Tool::SpotlightRectangle {
                items.push(Radius);
            }
            if v.style.outline {
                items.extend([Color, Width, Dash]);
            }
            items
        }
        Tool::Pencil => vec![Color, Width, Dash],
        Tool::HighlightLine => vec![Color, Width],
        Tool::HighlightRectangle => vec![Color, Radius],
        Tool::Arrow | Tool::Polyline => {
            let mut items = vec![Color, Width, Dash, Curve, Head];
            if v.head {
                items.extend([Start, End]);
            }
            items
        }
        Tool::MosaicArea => vec![Effect, Strength, Radius],
        Tool::MosaicBrush => vec![Effect, Strength, Diameter],
        Tool::StickerArea => vec![Texture, Strength, TextureSize, Radius],
        Tool::StickerBrush => vec![Texture, Strength, TextureSize, Diameter],
        Tool::Magnifier => vec![
            LensShape, Zoom, Color, Width, Connector, Include, Antialias, Shadow,
        ],
        Tool::Text => vec![Color, Size, Font, Bold, Italic, Outline, Background],
        Tool::Sequence => vec![
            Number,
            Shape,
            Format,
            Color,
            Size,
            Font,
            Bold,
            Italic,
            CaptionSize,
            CaptionColor,
            Outline,
            Guide,
            End,
        ],
        Tool::Watermark => vec![Template, Color, Font, Size, Strength, Position],
        Tool::EraserBrush => vec![Diameter],
        Tool::EraserRectangle => vec![],
    };
    if matches!(tool, Tool::Text | Tool::Sequence) && v.text.outline.is_some() {
        fields.extend([OutlineColor, OutlineWidth]);
    }
    if tool == Tool::Text && v.text.background.is_some() {
        fields.extend([BackgroundColor, BackgroundOpacity, BackgroundCorners, Inset]);
    }
    if selected && matches!(tool, Tool::Text | Tool::Sequence) {
        fields.insert(0, Caption);
        fields.insert(1, Link);
    }
    fields
}
impl Property {
    pub fn label(self, tool: Tool, selected: bool) -> Label {
        use Label as L;
        use Property::*;
        match self {
            Color => L::Color,
            Fill => L::Fill,
            Border => L::Border,
            Width => L::Width,
            Radius | BackgroundCorners => L::Radius,
            Dash => L::Dash,
            Curve => L::Curve,
            Head => L::Head,
            Start => L::Start,
            End => L::End,
            Diameter => L::Diameter,
            Strength if matches!(tool, Tool::MosaicArea | Tool::MosaicBrush) => L::Strength,
            Strength | BackgroundOpacity => L::Opacity,
            Effect => L::Effect,
            Texture => L::Texture,
            TextureSize => L::TextureSize,
            Zoom => L::Zoom,
            Connector => L::Connector,
            LensShape | Shape => L::Shape,
            Include => L::Include,
            Antialias => L::Antialias,
            Shadow => L::Shadow,
            Font => L::Font,
            Size => L::Size,
            Bold => L::Bold,
            Italic => L::Italic,
            Outline => L::Outline,
            OutlineColor => L::OutlineColor,
            OutlineWidth => L::OutlineWidth,
            Background => L::Background,
            BackgroundColor => L::BackgroundColor,
            Inset => L::Inset,
            Number if selected => L::CurrentNumber,
            Number => L::Number,
            Format => L::Format,
            Caption if tool == Tool::Text => L::EditText,
            Caption => L::Caption,
            CaptionSize => L::CaptionSize,
            CaptionColor => L::CaptionColor,
            Guide => L::Guide,
            Position => L::Position,
            Template => L::Template,
            Link => L::Link,
        }
    }
    pub fn get_color(self, v: &Settings) -> Option<[u8; 3]> {
        match self {
            Self::Color => Some(v.style.color),
            Self::CaptionColor => Some(v.caption_color.unwrap_or(v.style.color)),
            Self::OutlineColor => v.text.outline.as_ref().map(|o| o.color),
            Self::BackgroundColor => v.text.background.as_ref().map(|o| o.color),
            _ => None,
        }
    }
    pub fn set_color(self, v: &mut Settings, rgb: [u8; 3]) {
        match self {
            Self::Color => v.style.color = rgb,
            Self::CaptionColor => v.caption_color = Some(rgb),
            Self::OutlineColor => {
                if let Some(o) = v.text.outline.as_mut() {
                    o.color = rgb
                }
            }
            Self::BackgroundColor => {
                if let Some(b) = v.text.background.as_mut() {
                    b.color = rgb
                }
            }
            _ => {}
        }
    }
    pub fn toggle(self, v: &Settings) -> Option<bool> {
        use Property::*;
        Some(match self {
            Fill => v.style.fill,
            Border => v.style.outline,
            Curve => v.curved,
            Head => v.head,
            Include => v.include_annotations,
            Antialias => v.antialias,
            Shadow => v.shadow,
            Bold => v.text.bold,
            Italic => v.text.italic,
            Outline => v.text.outline.is_some(),
            Background => v.text.background.is_some(),
            Guide => v.guide,
            _ => return None,
        })
    }
    pub fn invert(self, v: &mut Settings) {
        use Property::*;
        match self {
            Fill => v.style.fill = !v.style.fill,
            Border => v.style.outline = !v.style.outline,
            Curve => v.curved = !v.curved,
            Head => {
                v.head = !v.head;
                if v.head && v.line_start == Endpoint::None && v.line_end == Endpoint::None {
                    v.line_end = Endpoint::FilledArrow;
                }
            }
            Include => v.include_annotations = !v.include_annotations,
            Antialias => v.antialias = !v.antialias,
            Shadow => v.shadow = !v.shadow,
            Bold => v.text.bold = !v.text.bold,
            Italic => v.text.italic = !v.text.italic,
            Guide => v.guide = !v.guide,
            Outline => {
                v.text.outline = v.text.outline.is_none().then_some(TextOutline {
                    width: 1.,
                    color: [255; 3],
                })
            }
            Background => {
                v.text.background = v.text.background.is_none().then_some(TextBackground {
                    opacity: 100,
                    padding: 4.,
                    rounding: 0.,
                    color: [255; 3],
                })
            }
            _ => {}
        }
    }
    pub fn number(self, v: &Values) -> Option<(i32, i32, i32)> {
        let s = &v.settings;
        use Property::*;
        Some(match self {
            Width => (1, 100, s.style.width.round() as i32),
            Diameter => (1, 100, s.diameter.round() as i32),
            Radius => (0, 100, s.style.rounding.round() as i32),
            Strength => (0, 100, s.strength as i32),
            TextureSize => (1, 64, s.texture_size.round() as i32),
            Zoom => (100, 800, (s.zoom * 100.).round() as i32),
            Size => (5, 144, s.text.font_size.round() as i32),
            OutlineWidth => (1, 20, s.text.outline.as_ref()?.width.round() as i32),
            BackgroundCorners => (0, 100, s.text.background.as_ref()?.rounding.round() as i32),
            BackgroundOpacity => (0, 100, s.text.background.as_ref()?.opacity as i32),
            Inset => (0, 100, s.text.background.as_ref()?.padding.round() as i32),
            Number => (1, 999999, v.number),
            _ => return None,
        })
    }
    pub fn set_number(self, v: &mut Values, value: i32) -> bool {
        let Some((min, max, _)) = self.number(v) else {
            return false;
        };
        if !(min..=max).contains(&value) {
            return false;
        }
        let s = &mut v.settings;
        use Property::*;
        match self {
            Width => s.style.width = value as f32,
            Diameter => s.diameter = value as f32,
            Radius => s.style.rounding = value as f32,
            Strength => s.strength = value as u8,
            TextureSize => s.texture_size = value as f32,
            Zoom => s.zoom = value as f32 / 100.,
            Size => s.text.font_size = value as f32,
            Number => v.number = value,
            OutlineWidth => {
                if let Some(o) = s.text.outline.as_mut() {
                    o.width = value as f32
                }
            }
            BackgroundCorners => {
                if let Some(b) = s.text.background.as_mut() {
                    b.rounding = value as f32
                }
            }
            BackgroundOpacity => {
                if let Some(b) = s.text.background.as_mut() {
                    b.opacity = value as u8
                }
            }
            Inset => {
                if let Some(b) = s.text.background.as_mut() {
                    b.padding = value as f32
                }
            }
            _ => return false,
        }
        true
    }

    pub fn choices(self, cx: &App) -> Vec<&'static str> {
        use Label as L;
        use Property::*;
        let names: &[Label] = match self {
            Dash => &[L::Solid, L::LongDash, L::Dotted, L::DashDot, L::DashDotDot],
            Start | End => {
                return ENDPOINTS
                    .into_iter()
                    .map(|style| endpoint(style).get(cx))
                    .collect();
            }
            Effect => &[L::Pixelate, L::Blur],
            Texture => &[L::Glass, L::Frost],
            Connector => &[L::Normal, L::Dot, L::Box, L::Empty],
            LensShape => &[L::Rectangle, L::Ellipse],
            Format => return vec!["1", "A", "a", "IV", "一"],
            Shape => &[L::Circle, L::Ring, L::OpenCircle, L::Plain, L::Box],
            CaptionSize => return vec!["60%", "80%", "100%", "125%", "150%"],
            Position => &[
                L::Tile,
                L::TopLeft,
                L::TopCenter,
                L::TopRight,
                L::Center,
                L::BottomLeft,
                L::BottomCenter,
                L::BottomRight,
            ],
            _ => &[],
        };
        names.iter().map(|l| l.get(cx)).collect()
    }
    pub fn selected(self, v: &Values) -> usize {
        let s = &v.settings;
        use Property::*;
        match self {
            Dash => s.style.dash as usize,
            Start | End => ENDPOINTS
                .iter()
                .position(|&e| {
                    e == if self == Start {
                        s.line_start
                    } else {
                        s.line_end
                    }
                })
                .unwrap_or_default(),
            Effect => usize::from(s.effect == MosaicEffect::Blur),
            Texture => usize::from(s.texture == StickerTexture::Frost),
            LensShape => usize::from(s.lens_ellipse),
            Connector => CONNECTORS
                .iter()
                .position(|&e| e == s.connector)
                .unwrap_or_default(),
            Format => FORMATS
                .iter()
                .position(|&e| e == s.sequence_format)
                .unwrap_or_default(),
            Shape => SHAPES
                .iter()
                .position(|&e| e == s.sequence_shape)
                .unwrap_or_default(),
            CaptionSize => s.caption_ratio,
            Position => POSITIONS
                .iter()
                .position(|&e| e == v.position)
                .unwrap_or_default(),
            _ => 0,
        }
    }
    pub fn choose(self, v: &mut Values, index: usize) {
        let s = &mut v.settings;
        use Property::*;
        match self {
            Dash => s.style.dash = index.min(4) as u8,
            Start => s.line_start = ENDPOINTS[index],
            End => s.line_end = ENDPOINTS[index],
            Effect => {
                s.effect = if index == 0 {
                    MosaicEffect::Pixelate
                } else {
                    MosaicEffect::Blur
                }
            }
            Texture => {
                s.texture = if index == 0 {
                    StickerTexture::Glass
                } else {
                    StickerTexture::Frost
                }
            }
            LensShape => s.lens_ellipse = index == 1,
            Connector => s.connector = CONNECTORS[index],
            Format => s.sequence_format = FORMATS[index],
            Shape => s.sequence_shape = SHAPES[index],
            CaptionSize => s.caption_ratio = index.min(4),
            Position => v.position = POSITIONS[index],
            _ => {}
        }
    }
}

#[cfg(test)]
mod caption_tests {
    use super::*;

    #[test]
    fn caption_outline_is_independent_of_the_badge_shape_and_field_fill() {
        let mut values = Settings::for_tool(Tool::Sequence);
        let initial = values.sequence_shape;
        assert!(properties(Tool::Sequence, &values, false).contains(&Property::Outline));
        Property::Outline.invert(&mut values);
        let fields = properties(Tool::Sequence, &values, true);
        assert!(fields.contains(&Property::OutlineColor));
        assert!(fields.contains(&Property::OutlineWidth));
        assert!(!fields.contains(&Property::Background));
        assert_eq!(values.sequence_shape, initial);
    }
}

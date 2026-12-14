//! Typed drawing parameters. Each tool retains its own settings within an editor.
use crate::{
    Bounds, EditScope, Endpoint, Extra, Kind, MagnifierConnector, MosaicAnnotation, MosaicEffect,
    SequenceAnnotation, SequenceFormat, SequenceShape, StickerAnnotation, StickerTexture, Style,
    TextAnnotation,
};

macro_rules! tools {
    ($($kind:ident),+ $(,)?)=>{
        #[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Hash)]
        #[repr(usize)]
        pub enum Tool {
            #[default] Select,
            $($kind,)+
            EraserBrush,EraserRectangle,Watermark,
        }
        impl Tool{
            pub const ALL:&[Self]=&[Self::Select,$(Self::$kind,)+Self::EraserBrush,Self::EraserRectangle,Self::Watermark];
            pub fn kind(self)->Option<Kind>{match self{$(Self::$kind=>Some(Kind::$kind),)+_=>None}}
        }
        impl From<Kind> for Tool{
            fn from(kind:Kind)->Self{match kind{$(Kind::$kind=>Self::$kind,)+}}
        }
    }
}
tools!(
    Rectangle,
    Ellipse,
    SpotlightRectangle,
    SpotlightEllipse,
    Pencil,
    HighlightLine,
    HighlightRectangle,
    Arrow,
    Polyline,
    Magnifier,
    Text,
    Sequence,
    MosaicArea,
    MosaicBrush,
    StickerArea,
    StickerBrush
);
impl Tool {
    /// Physical number-row key, with Shift handled by the host.
    pub fn shortcut(key: char) -> Option<Self> {
        Some(match key {
            '1' | '!' => Self::Rectangle,
            '2' | '@' => Self::Polyline,
            '3' | '#' => Self::Arrow,
            '4' | '$' => Self::Sequence,
            '5' | '%' => Self::Pencil,
            '6' | '^' => Self::HighlightLine,
            '7' | '&' => Self::MosaicArea,
            '8' | '*' => Self::Text,
            '9' | '(' => Self::EraserBrush,
            '0' | ')' => Self::SpotlightEllipse,
            '-' | '_' => Self::Watermark,
            '=' | '+' => Self::Magnifier,
            _ => return None,
        })
    }
    pub fn scope(self) -> EditScope {
        // Select is the non-drawing host mode. It never grabs an annotation.
        self.kind().map_or(EditScope::None, Kind::edit_scope)
    }
}
impl Default for TextAnnotation {
    fn default() -> Self {
        Self {
            content: String::new(),
            font_family: "Microsoft YaHei".into(),
            font_size: 22.,
            bold: false,
            italic: false,
            outline: None,
            background: None,
            rotation: 0.,
            linked_arrow: None,
            layout_scale: 1.,
            linked_arrow_control: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub style: Style,
    pub head: bool,
    pub curved: bool,
    pub line_start: Endpoint,
    pub line_end: Endpoint,
    pub diameter: f32,
    pub strength: u8,
    pub effect: MosaicEffect,
    pub texture: StickerTexture,
    pub texture_size: f32,
    pub zoom: f32,
    pub connector: MagnifierConnector,
    pub lens_ellipse: bool,
    pub include_annotations: bool,
    pub antialias: bool,
    pub shadow: bool,
    pub text: TextAnnotation,
    pub sequence_format: SequenceFormat,
    pub sequence_shape: SequenceShape,
    pub caption_color: Option<[u8; 3]>,
    pub caption_ratio: usize,
    pub guide: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self::for_tool(Tool::Rectangle)
    }
}

impl Settings {
    pub fn for_tool(tool: Tool) -> Self {
        let mut style = Style::default();
        if matches!(
            tool,
            Tool::Pencil
                | Tool::HighlightLine
                | Tool::HighlightRectangle
                | Tool::MosaicArea
                | Tool::MosaicBrush
                | Tool::StickerArea
                | Tool::StickerBrush
                | Tool::EraserBrush
                | Tool::EraserRectangle
        ) {
            style.width = 12.
        }
        if matches!(tool, Tool::HighlightLine | Tool::HighlightRectangle) {
            style.color = [255, 221, 39];
            style.rounding = 0.;
        }
        if tool == Tool::Magnifier {
            style.width = 2.;
        }
        let strength = match tool {
            Tool::StickerArea | Tool::StickerBrush => 95,
            Tool::SpotlightRectangle | Tool::SpotlightEllipse => 10,
            Tool::Watermark => 100,
            _ => 50,
        };
        Self {
            style,
            head: tool == Tool::Arrow,
            curved: false,
            line_start: Endpoint::None,
            line_end: if matches!(tool, Tool::Arrow | Tool::Sequence) {
                Endpoint::FilledArrow
            } else {
                Endpoint::None
            },
            diameter: 12.,
            strength,
            effect: MosaicEffect::Pixelate,
            texture: StickerTexture::Glass,
            texture_size: 12.,
            zoom: 1.5,
            connector: MagnifierConnector::Plain,
            lens_ellipse: false,
            include_annotations: true,
            antialias: true,
            shadow: false,
            text: TextAnnotation {
                font_size: if tool == Tool::Sequence { 16. } else { 22. },
                ..Default::default()
            },
            sequence_format: SequenceFormat::Decimal,
            sequence_shape: SequenceShape::Square,
            caption_color: None,
            caption_ratio: 2,
            guide: true,
        }
    }
    pub fn valid(&self) -> bool {
        (1.0..=100.).contains(&self.style.width)
            && (0.0..=100.).contains(&self.style.rounding)
            && self.style.dash <= 4
            && (1.0..=100.).contains(&self.diameter)
            && self.strength <= 100
            && (1.0..=64.).contains(&self.texture_size)
            && (1.0..=8.).contains(&self.zoom)
            && self.caption_ratio < 5
            && self.text.valid()
    }
    pub(super) fn sticker(&self, start: (f32, f32), scale: f32) -> Extra {
        let mut item = StickerAnnotation::new(start, scale);
        item.diameter = self.diameter.clamp(1., 100.) * item.creation_scale;
        item.texture = self.texture;
        item.opacity = self.strength.min(100);
        item.texture_size = self.texture_size.clamp(1., 64.) * item.creation_scale;
        Extra::Sticker(item)
    }
    pub(super) fn mosaic(&self, scale: f32) -> Extra {
        Extra::Mosaic(MosaicAnnotation::new(
            self.effect,
            self.strength,
            self.diameter,
            scale,
        ))
    }
    pub(super) fn sequence(&self, value: i32, scale: f32) -> Extra {
        Extra::Sequence(SequenceAnnotation {
            value: value.max(1),
            format: self.sequence_format,
            shape: self.sequence_shape,
            size: self.text.font_size,
            scale,
            caption: self.text.clone(),
            caption_bounds: Bounds::from_corners((0., 0.), (0., 0.)),
            caption_color: self.caption_color.unwrap_or(self.style.color),
            caption_custom_color: self.caption_color.is_some(),
            caption_ratio: self.caption_ratio,
            guide: self.guide,
            endpoint: self.line_end,
        })
    }
}
impl TextAnnotation {
    pub fn valid(&self) -> bool {
        self.content.len() <= crate::MAX_TEXT_BYTES
            && self.font_family.len() <= 1024
            && (1.0..=4096.).contains(&self.font_size)
            && self.rotation.is_finite()
            && (0.01..=64.).contains(&self.layout_scale)
            && self
                .outline
                .as_ref()
                .is_none_or(|o| (1.0..=20.).contains(&o.width))
            && self.background.as_ref().is_none_or(|b| {
                b.opacity <= 100
                    && (0.0..=100.).contains(&b.rounding)
                    && (0.0..=1024.).contains(&b.padding)
            })
    }
}

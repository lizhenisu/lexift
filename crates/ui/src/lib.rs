//! GPUI Kit presentation shared by Lexift Next windows.

mod appearance;
mod confirmation;
pub use confirmation::Confirmation;
mod messages;
mod reading_position;
mod tip;
mod transparency;
pub use appearance::{Accent, Appearance, Mode, Palette};
use gpui_kit::{
    AssetSource, SharedString,
    assets::{Assets, icon_assets},
};
pub use messages::Msg;
pub use reading_position::ReadingPosition;
use std::borrow::Cow;
pub use tip::{Receipt, Tip};
pub use transparency::transparency_grid;

icon_assets!(
    ProductIcons,
    [
        Search,
        Settings,
        Check,
        Languages,
        Keyboard,
        CircleCheck,
        SearchX,
        SunMoon,
        Power,
        CornerDownLeft,
        ArrowUp,
        ArrowDown,
        Layers,
        Palette,
        SlidersHorizontal,
        Sun,
        Moon,
        Monitor,
        Command,
        PanelsTopLeft,
        SquareTerminal,
        PanelTop,
        PanelLeft,
        Settings2,
        BookOpen,
        ShieldCheck,
        Info,
        TriangleAlert,
        RefreshCw,
        CircleAlert,
        MousePointer2,
        Trash,
        Clock,
        RotateCcw,
        FolderOpen,
        ClipboardList,
        Images,
        FileText,
        ExternalLink,
        MessageSquare,
        Shield,
        ListClock,
        Eye,
        Clipboard,
        ClipboardType,
        ScanText,
        Download,
        TextCursorInput,
        Image,
        Loader,
        Copy,
        Hash,
        Scissors,
        ImageDown,
        ChevronRight,
        ArrowLeft,
        Plus,
        EyeOff,
        X,
        Pencil,
        Undo2,
        ArrowRight,
        ArrowLeftRight,
        ChevronDown,
        ArrowUpRight,
        Pin,
        PinOff,
        Volume2,
        Square,
        CircleX,
        Ellipsis,
        WandSparkles,
        Globe,
        TextSearch,
        GripVertical,
        Circle,
        Spline,
        Highlighter,
        Spotlight,
        ZoomIn,
        Type,
        Eraser,
        Redo2,
        PaintBucket,
        Stamp,
        Sticker,
        Blend,
        Grid2x2,
        Minus,
        Bold,
        Italic,
        ChevronUp,
        Save,
        Link2,
        Link2Off,
        BookmarkPlus,
        Bookmark,
        Brush,
        Radius,
        RotateCw,
        MoveDiagonal,
        ScreenShare,
        Video,
        Play,
        Pause,
        Mic,
        MicOff,
        VolumeX,
        Volume1,
        Gauge,
        Timer,
        Film,
        AudioLines,
        Clapperboard,
        ChevronLeft,
        SquareDashed,
        Crop,
        FlipHorizontal2,
        FlipVertical2,
        Contrast,
        Expand,
        Scaling,
        Hand,
        FileImage,
        ZoomOut,
        Lock,
        LockOpen,
        MousePointerBan,
        SaveAll
    ]
);

/// Keep the default controls' SVGs and embed only the additional Lucide symbols we use.
#[derive(Clone, Copy)]
pub struct LexiftAssets;

impl AssetSource for LexiftAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match ProductIcons.load(path)? {
            Some(asset) => Ok(Some(asset)),
            None => Assets.load(path),
        }
    }
    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ProductIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    SimplifiedChinese,
    English,
}

impl Language {
    /// Language picker order. Display each language in its own writing system.
    pub const ALL: [Self; 2] = [Self::SimplifiedChinese, Self::English];

    pub fn from_locale(tag: &str) -> Self {
        let tag = tag.to_ascii_lowercase().replace('_', "-");
        if matches!(tag.as_str(), "zh" | "zh-cn" | "zh-sg" | "zh-hans")
            || tag.starts_with("zh-hans-")
        {
            Self::SimplifiedChinese
        } else {
            Self::English
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::SimplifiedChinese => "zh-CN",
            Self::English => "en",
        }
    }

    /// Select a label supplied by an external command or a test fixture.
    /// Product copy uses [Self::label] and [Msg] instead.
    pub fn text(self, zh: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::SimplifiedChinese => zh,
            Self::English => en,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::assets::IconName;

    #[test]
    fn localized_system_defaults() {
        assert_eq!(Language::ALL.map(Language::tag), ["zh-CN", "en"]);
        assert_eq!(
            Language::ALL.map(|lang| lang.label(Msg::LanguageName)),
            ["简体中文", "English"]
        );
        for tag in ["zh-Hans-CN", "ZH_cn", "zh-SG", "zh"] {
            assert_eq!(Language::from_locale(tag), Language::SimplifiedChinese);
        }
        for tag in [
            "en-US", "zh-Hant", "zh-TW", "en-GB", "ja", "ko", "de", "fr", "es", "it", "pt-PT",
            "pt-BR", "zh-hansx", "",
        ] {
            assert_eq!(Language::from_locale(tag), Language::English);
        }
    }

    #[test]
    fn all_probe_symbols_are_local_svg_assets() {
        for icon in [
            IconName::Search,
            IconName::Settings,
            IconName::Languages,
            IconName::CircleCheck,
        ] {
            let bytes = LexiftAssets.load(&icon.path()).unwrap().unwrap();
            assert!(std::str::from_utf8(&bytes).unwrap().contains("<svg"));
        }
    }
}

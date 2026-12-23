use crate::{Language, Msg};
use gpui_kit::{
    App, Global, Hsla, WindowAppearance,
    component::{Theme, ThemeMode, set_locale},
    px, rgb,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    Light,
    Dark,
    #[default]
    System,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Light => "theme-light",
            Self::Dark => "theme-dark",
            Self::System => "theme-system",
        }
    }
    pub fn label(self, language: Language) -> &'static str {
        match self {
            Self::Light => language.label(Msg::ModeLight),
            Self::Dark => language.label(Msg::ModeDark),
            Self::System => language.label(Msg::ModeSystem),
        }
    }
    fn resolve(self, system: WindowAppearance) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
            Self::System => system.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Accent {
    #[default]
    Lavender,
    Lake,
    Teal,
    Amber,
    Rose,
    Graphite,
}

impl Accent {
    pub const ALL: [Self; 6] = [
        Self::Lavender,
        Self::Lake,
        Self::Teal,
        Self::Amber,
        Self::Rose,
        Self::Graphite,
    ];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Lavender => "accent-lavender",
            Self::Lake => "accent-lake",
            Self::Teal => "accent-teal",
            Self::Amber => "accent-amber",
            Self::Rose => "accent-rose",
            Self::Graphite => "accent-graphite",
        }
    }
    pub fn label(self, language: Language) -> &'static str {
        match self {
            Self::Lavender => language.label(Msg::AccentLavender),
            Self::Lake => language.label(Msg::AccentLake),
            Self::Teal => language.label(Msg::AccentTeal),
            Self::Amber => language.label(Msg::AccentAmber),
            Self::Rose => language.label(Msg::AccentRose),
            Self::Graphite => language.label(Msg::AccentGraphite),
        }
    }
    pub fn color(self, dark: bool) -> Hsla {
        let (light, night) = match self {
            Self::Lavender => (0x7154bf, 0xbca6ff),
            Self::Lake => (0x1668ac, 0x82c3ff),
            Self::Teal => (0x00796b, 0x59d4be),
            Self::Amber => (0xae5612, 0xffb26c),
            Self::Rose => (0xb53b6b, 0xff96ba),
            Self::Graphite => (0x555965, 0xbfc3d0),
        };
        rgb(if dark { night } else { light }).into()
    }
}

/// Semantic preview colors are derived from the same values used by actual windows.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Palette {
    pub background: Hsla,
    pub foreground: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    pub selected: Hsla,
    pub on_selected: Hsla,
    pub hover: Hsla,
}

impl Palette {
    pub fn new(accent: Accent, dark: bool) -> Self {
        let pair = |light, night| -> Hsla { rgb(if dark { night } else { light }).into() };
        let background = pair(0xfcfcfe, 0x1c1c25);
        let primary = accent.color(dark);
        Self {
            background,
            primary,
            danger: pair(0xb52f45, 0xff939f),
            warning: pair(0x965100, 0xffc36a),
            foreground: pair(0x252431, 0xf1f0f7),
            surface: pair(0xf4f3f9, 0x24242f),
            border: pair(0xe3e2eb, 0x3a3a49),
            muted: pair(0xf0eff5, 0x30303d),
            muted_foreground: pair(0x686677, 0xb4b2c4),
            on_primary: pair(0xffffff, 0x181722),
            selected: background.blend(primary.opacity(if dark { 0.17 } else { 0.10 })),
            on_selected: primary.blend(pair(0x151127, 0xffffff).opacity(if dark {
                0.10
            } else {
                0.16
            })),
            hover: background.blend(primary.opacity(if dark { 0.10 } else { 0.055 })),
        }
    }

    fn apply(self, theme: &mut Theme) {
        // Leave the 44 DIP caption and its native hit targets unobscured.
        theme.notification.margins.top = px(56.);
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
        theme.font_size = px(16.);
        theme.font_family = "Segoe UI".into();
        let c = &mut theme.colors;
        c.background = self.background;
        c.foreground = self.foreground;
        c.title_bar = self.background;
        c.title_bar_border = self.border;
        c.border = self.border;
        c.window_border = self.border;
        c.group_box = self.surface;
        c.group_box_foreground = self.foreground;
        c.popover = self.background;
        c.popover_foreground = self.foreground;
        c.muted = self.muted;
        c.muted_foreground = self.muted_foreground;
        c.input = self.border;
        c.caret = self.primary;
        c.danger = self.danger;
        c.danger_foreground = self.on_primary;
        c.button_danger = self.danger;
        c.button_danger_foreground = self.on_primary;
        c.button_danger_hover = self.danger.blend(self.foreground.opacity(0.08));
        c.button_danger_active = self.danger.blend(self.foreground.opacity(0.15));
        c.warning = self.warning;
        c.warning_foreground = self.on_primary;
        c.primary = self.primary;
        c.primary_foreground = self.on_primary;
        c.primary_hover = self.primary.blend(self.foreground.opacity(0.08));
        c.primary_active = self.primary.blend(self.foreground.opacity(0.15));
        c.button_primary = c.primary;
        c.button_primary_foreground = c.primary_foreground;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button = self.background;
        c.button_foreground = self.foreground;
        c.button_hover = self.hover;
        c.button_active = self.selected;
        c.accent = self.selected;
        c.accent_foreground = self.on_selected;
        c.ring = self.primary;
        c.selection = self.primary.opacity(0.25);
        c.list = self.background;
        c.list_active = self.selected;
        c.list_active_border = self.primary;
        c.list_hover = self.hover;
        c.list_highlight_foreground = self.on_selected;
        c.sidebar = self.surface;
        c.sidebar_foreground = self.foreground;
        c.sidebar_primary = self.primary;
        c.sidebar_primary_foreground = self.on_primary;
        c.sidebar_accent = self.selected;
        c.sidebar_accent_foreground = self.on_selected;
        c.sidebar_border = self.border;
        // Kit uses the switch token for OFF. ON comes from primary.
        c.switch = self.muted_foreground.blend(self.background.opacity(0.20));
        c.switch_thumb = self.on_primary;
        c.link = self.primary;
        c.link_hover = c.primary_hover;
        c.link_active = c.primary_active;
        c.progress_bar = self.primary;
        c.slider_bar = self.primary;
    }
}

/// User preference and resolved theme are separate. Changing the OS appearance
/// must never turn the persisted "system" preference into a manual choice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Appearance {
    mode: Mode,
    accent: Accent,
    language: Language,
}
impl Global for Appearance {}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: Mode::System,
            accent: Accent::Lavender,
            language: Language::English,
        }
    }
}
impl Appearance {
    pub fn mode(self) -> Mode {
        self.mode
    }
    pub fn accent(self) -> Accent {
        self.accent
    }
    pub fn language(self) -> Language {
        self.language
    }
    pub fn with_language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }
    pub fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }
    pub fn with_accent(mut self, accent: Accent) -> Self {
        self.accent = accent;
        self
    }

    pub fn install(self, cx: &mut App) {
        let system = cx.window_appearance();
        if cx.try_global::<Self>().copied() == Some(self)
            && Theme::global(cx).mode == self.mode.resolve(system)
        {
            return;
        }
        set_locale(self.language.tag());
        cx.set_global(self);
        self.apply(system, cx);
    }

    pub fn sync_system(system: WindowAppearance, cx: &mut App) {
        let Some(pref) = cx.try_global::<Self>().copied() else {
            return;
        };
        if pref.mode == Mode::System && Theme::global(cx).mode != pref.mode.resolve(system) {
            pref.apply(system, cx);
        }
    }

    fn apply(self, system: WindowAppearance, cx: &mut App) {
        let resolved = self.mode.resolve(system);
        if Theme::global(cx).mode != resolved {
            Theme::change(resolved, None, cx);
        }
        Theme::update(cx, |theme| {
            Palette::new(self.accent, resolved.is_dark()).apply(theme)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let c = color.to_rgb();
            let linear = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b) + 0.05
        };
        let (a, b) = (luminance(a), luminance(b));
        a.max(b) / a.min(b)
    }
    #[test]
    fn palettes_keep_text_and_controls_readable() {
        for dark in [true, false] {
            for accent in Accent::ALL {
                let p = Palette::new(accent, dark);
                let off = p.muted_foreground.blend(p.background.opacity(0.20));
                assert!(contrast(off, p.on_primary) >= 3.0);
                assert!(contrast(off, p.background) >= 3.0);
                assert_ne!(off, p.primary);
                for (a, b) in [
                    (p.foreground, p.background),
                    (p.muted_foreground, p.surface),
                    (p.primary, p.on_primary),
                    (p.on_selected, p.selected),
                    (p.primary, p.background),
                    (p.danger, p.background),
                    (p.warning, p.background),
                    (p.danger, p.on_primary),
                    (p.danger.blend(p.foreground.opacity(0.08)), p.on_primary),
                    (p.danger.blend(p.foreground.opacity(0.15)), p.on_primary),
                    (p.warning, p.on_primary),
                ] {
                    assert!(
                        contrast(a, b) >= 4.5,
                        "{accent:?} {dark} {}",
                        contrast(a, b)
                    );
                }
            }
        }
    }
    #[test]
    fn explicit_choice_survives_an_os_change() {
        assert_eq!(Mode::Dark.resolve(WindowAppearance::Light), ThemeMode::Dark);
        assert_eq!(
            Mode::Light.resolve(WindowAppearance::Dark),
            ThemeMode::Light
        );
        assert_eq!(
            Mode::System.resolve(WindowAppearance::VibrantDark),
            ThemeMode::Dark
        );
        assert_eq!(
            Mode::System.resolve(WindowAppearance::Light),
            ThemeMode::Light
        );
    }
}

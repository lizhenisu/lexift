//! Settings owns navigation and edit intent. The app commits changes.
mod appearance;
pub mod shortcuts;
use shortcuts::{ShortcutEvent, Shortcuts};
#[cfg(test)]
mod tests;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon, Selectable, TitleBar,
        button::{Button, ButtonVariants},
        h_flex,
        kbd::Kbd,
        scroll::ScrollableElement,
        sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
        v_flex,
    },
    *,
};
use lexift_ui::{Appearance, Language};

actions!(settings, [OpenPanel]);

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-k", OpenPanel, Some("LexiftSettings"))]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Appearance,
    Shortcuts,
}

impl Page {
    fn label(self, language: Language) -> &'static str {
        match self {
            Self::General => language.text("通用", "General"),
            Self::Appearance => language.text("外观", "Appearance"),
            Self::Shortcuts => language.text("快捷键", "Shortcuts"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SettingsEvent {
    OpenPanel,
    Appearance(Appearance),
    Shortcut(ShortcutEvent),
}

pub struct Settings {
    page: Page,
    focus: FocusHandle,
    shortcuts: Entity<Shortcuts>,
    _subscriptions: [Subscription; 3],
}
impl EventEmitter<SettingsEvent> for Settings {}
impl Focusable for Settings {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub fn title(language: Language) -> &'static str {
    language.text("Lexift Next · 设置", "Lexift Next · Settings")
}

fn icon(name: IconName) -> Icon {
    Icon::default().path(name.path())
}

#[derive(Clone, Copy)]
struct PageLayout {
    narrow: bool,
    compact: bool,
    sidebar: Rems,
    inset: Rems,
    available: Pixels,
    scale: f32,
    rem: Pixels,
}

impl PageLayout {
    const MAX_WIDTH: Rems = rems(50.);
    fn measure(window: &Window) -> Self {
        let rem = window.rem_size();
        let size = window.viewport_size();
        let narrow = size.width < rem * 48.;
        let sidebar = if narrow { rems(10.) } else { rems(12.5) };
        let inset = if narrow { rems(1.5) } else { rems(2.) };
        let available = (size.width - sidebar.to_pixels(rem)).min(Self::MAX_WIDTH.to_pixels(rem))
            - inset.to_pixels(rem) * 2.;
        Self {
            narrow,
            compact: narrow || size.height < rem * 34.,
            sidebar,
            inset,
            available,
            scale: window.scale_factor(),
            rem,
        }
    }

    // Distribute fractional widths across cells, never the gaps. Rounding each
    // cell independently makes the fourth 125% gap a physical pixel too wide.
    fn columns<const N: usize>(self, spacing: Rems) -> ([Pixels; N], Pixels) {
        let gap = (spacing.to_pixels(self.rem) * self.scale).round();
        let usable =
            ((self.available * self.scale).round() - gap * (N - 1) as f32).max(Pixels::ZERO);
        let edge = |count: usize| (usable * (count as f32 / N as f32)).round();
        let widths = std::array::from_fn(|ix| (edge(ix + 1) - edge(ix)) / self.scale);
        (widths, gap / self.scale)
    }
}

impl Settings {
    pub fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let appearance = cx.observe_global_in::<Appearance>(window, |_, window, cx| {
            window.set_window_title(title(cx.global::<Appearance>().language()));
            cx.notify();
        });
        let activation = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        let shortcuts = cx.new(Shortcuts::new);
        let shortcut = cx.subscribe(&shortcuts, |_, _, event, cx| {
            cx.emit(SettingsEvent::Shortcut(*event))
        });
        Self {
            page,
            shortcuts,
            focus,
            _subscriptions: [appearance, activation, shortcut],
        }
    }

    pub fn is_recording(&self, cx: &App) -> bool {
        self.shortcuts.read(cx).is_recording()
    }

    pub fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.shortcuts
                .update(cx, |editor, cx| editor.cancel_recording(cx));
            self.page = page;
            cx.notify();
        }
    }

    fn navigation(
        &self,
        layout: PageLayout,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entries = [
            (Page::General, "general", IconName::SlidersHorizontal),
            (Page::Appearance, "appearance", IconName::Palette),
            (Page::Shortcuts, "shortcuts", IconName::Keyboard),
        ];
        let menu = SidebarMenu::new().children(entries.map(|(page, id, symbol)| {
            let name = page.label(language);
            SidebarMenuItem::new(name)
                .id(id)
                .accessibility_label(name)
                .icon(icon(symbol).size_4())
                .min_h_10()
                .px_3()
                .gap_3()
                .active(self.page == page)
                .on_click(cx.listener(move |this, _, _, cx| this.show(page, cx)))
        }));
        let open_panel = language.text("打开快捷面板", "Open command panel");
        Sidebar::new("settings-navigation")
            .collapsible(false)
            .w(layout.sidebar)
            .header(
                div()
                    .px_2()
                    .py_2()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child(language.text("设置", "Settings")),
            )
            .child(menu)
            .footer(
                Button::new("open-panel")
                    .ghost()
                    .w_full()
                    .h_10()
                    .accessibility_id("open-panel")
                    .accessibility_label(open_panel)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::OpenPanel)))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .text_color(cx.theme().muted_foreground)
                            .child(icon(IconName::PanelTop).size_4())
                            .child(div().flex_1().child(language.text(
                                if layout.narrow {
                                    "面板"
                                } else {
                                    "快捷面板"
                                },
                                "Panel",
                            )))
                            .child(Kbd::label("Ctrl K")),
                    ),
            )
    }

    fn general(&self, appearance: Appearance, cx: &mut Context<Self>) -> impl IntoElement {
        let language = appearance.language();
        v_flex()
            .gap_4()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(language.text("显示语言", "Display language")),
            )
            .child(
                h_flex().gap_3().children(
                    [
                        (Language::SimplifiedChinese, "简体中文"),
                        (Language::English, "English"),
                    ]
                    .map(|(lang, label)| {
                        let selected = lang == language;
                        Button::new(lang.tag())
                            .outline()
                            .h_10()
                            .px_4()
                            .toggled(selected)
                            .selected(selected)
                            .accessibility_id(lang.tag())
                            .label(label)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let pref = cx.global::<Appearance>().with_language(lang);
                                cx.emit(SettingsEvent::Appearance(pref))
                            }))
                    }),
                ),
            )
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let appearance = *cx.global::<Appearance>();
        let language = appearance.language();
        let layout = PageLayout::measure(window);
        let compact = layout.compact;
        let content = match self.page {
            Page::Shortcuts => self.shortcuts.clone().into_any_element(),
            Page::General => self.general(appearance, cx).into_any_element(),
            Page::Appearance => self
                .appearance(appearance, layout, window.is_window_active(), cx)
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .key_context("LexiftSettings")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &OpenPanel, _, cx| cx.emit(SettingsEvent::OpenPanel)))
            .child(
                TitleBar::new().h_11().pl_4().child(
                    h_flex()
                        .gap_2()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(
                            icon(IconName::Layers)
                                .size_5()
                                .text_color(cx.theme().primary),
                        )
                        .child("Lexift Next"),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.navigation(layout, language, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(
                                v_flex()
                                    .w_full()
                                    .max_w(PageLayout::MAX_WIDTH)
                                    .flex_shrink_0()
                                    .py(if compact { rems(1.) } else { rems(1.5) })
                                    .px(layout.inset)
                                    .gap(if compact { rems(1.) } else { rems(1.5) })
                                    .child(
                                        div()
                                            .text_xl()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(self.page.label(language)),
                                    )
                                    .child(content),
                            )
                            .overflow_y_scrollbar(),
                    ),
            )
    }
}

//! Settings owns navigation and edit intent. The app commits changes.
mod appearance;
mod operations;
mod pages;
pub mod panel_preferences;
pub use operations::{Operation, Resource, SystemState};
use panel_preferences::{PanelEvent, PanelPreferences, PanelStatus};
pub mod shortcuts;
use gpui_kit::prelude::FluentBuilder as _;
use lexift_capture_settings::{CaptureSettings, CaptureStatus};
use lexift_commands::Feature;
use lexift_history_ui::{HistoryPreferences, PreferenceEvent as HistoryPreference};
use lexift_ocr_settings::{OcrEvent, OcrSettings};
use lexift_service_settings::ServiceSettings;
use shortcuts::{FeatureStatus, ShortcutEvent, Shortcuts};
#[cfg(test)]
mod tests;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Icon, Selectable, TitleBar, WindowExt,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        h_flex,
        kbd::Kbd,
        scroll::ScrollableElement,
        sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
        spinner::Spinner,
        v_flex,
    },
    *,
};
use lexift_ui::{Appearance, Language, Msg, ReadingPosition};

actions!(settings, [OpenPanel]);

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-k", OpenPanel, Some("LexiftSettings"))]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Appearance,
    Panel,
    Translation,
    Ocr,
    Capture,
    History,
    Shortcuts,
    Privacy,
    Guide,
    About,
}

impl Page {
    // Keep the accessible name stable. Instructions that point to a visible
    // navigation item should use the very same caption as the sidebar.
    fn navigation_label(self, language: Language, narrow: bool) -> &'static str {
        match (narrow, self) {
            (true, Self::Ocr) => "OCR",
            (true, Self::History) => language.text("剪贴板", "Clipboard"),
            (true, Self::Panel) => language.label(Msg::PagePanelShort),
            (true, Self::Privacy) => language.label(Msg::PagePrivacyShort),
            _ => self.label(language),
        }
    }

    fn label(self, language: Language) -> &'static str {
        match self {
            Self::General => language.label(Msg::PageGeneral),
            Self::Appearance => language.label(Msg::PageAppearance),
            Self::Panel => language.label(Msg::CommandPanel),
            Self::Translation => language.label(Msg::PageTranslation),
            Self::Ocr => language.label(Msg::PageOcr),
            Self::Capture => language.text("截图", "Screenshots"),
            Self::History => language.text("剪贴板历史", "Clipboard history"),
            Self::Privacy => language.label(Msg::PagePrivacy),
            Self::Guide => language.label(Msg::PageGuide),
            Self::About => language.label(Msg::PageAbout),
            Self::Shortcuts => language.label(Msg::PageShortcuts),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SettingsEvent {
    OpenPanel,
    Appearance(Appearance),
    Shortcut(ShortcutEvent),
    FeatureShortcut(Feature, ShortcutEvent),
    Ocr(OcrEvent),
    Capture,
    History(HistoryPreference),
    SelectionToolbar(bool),
    Operation(Operation),
    Panel(PanelEvent),
}

pub struct Settings {
    page: Page,
    reading: ReadingPosition,
    resetting: bool,
    exiting: bool,
    focus: FocusHandle,
    sidebar: FocusHandle,
    guide_manage: FocusHandle,
    shortcuts: Entity<Shortcuts>,
    feature_shortcuts: Vec<Entity<Shortcuts>>,
    ocr: Option<Entity<OcrSettings>>,
    capture: Option<Entity<CaptureSettings>>,
    history: Option<Entity<HistoryPreferences>>,
    services: Option<Entity<ServiceSettings>>,
    panel: Entity<PanelPreferences>,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<SettingsEvent> for Settings {}
impl Focusable for Settings {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub fn title(language: Language) -> &'static str {
    language.label(Msg::SettingsWindowTitle)
}

fn icon(name: IconName) -> Icon {
    Icon::default().path(name.path())
}

#[derive(Clone, Copy)]
struct PageLayout {
    narrow: bool,
    compact: bool,
    height: Pixels,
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
            height: size.height,
            compact: narrow || size.height < rem * 34.,
            sidebar,
            inset,
            available,
            scale: window.scale_factor(),
            rem,
        }
    }

    // Eight bindings, including two two-line recording labels. Fit the
    // normal state before scrolling, leaving expanded reviews free to grow.
    fn shortcut_inset(self) -> Rems {
        let height = self.height.as_f32() / self.rem.as_f32();
        let chrome = if self.compact { 7.75 } else { 9.25 };
        let rows = 8. * 2.25 + 1.25;
        rems(((height - chrome - rows) / 14.).clamp(0.25, 0.875))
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
        if cx.try_global::<SystemState>().is_none() {
            cx.set_global(SystemState::default());
        }
        if cx.try_global::<PanelStatus>().is_none() {
            cx.set_global(PanelStatus::default());
        }
        if cx.try_global::<FeatureStatus>().is_none() {
            cx.set_global(FeatureStatus::default());
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let appearance = cx.observe_global_in::<Appearance>(window, |_, window, cx| {
            window.set_window_title(title(cx.global::<Appearance>().language()));
            cx.notify();
        });
        let activation = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        // A successful retry removes its own button. Restore the window's
        // key context without activating the OS window or stealing a dialog.
        let fallback = cx.on_focus_lost(window, |this, window, cx| {
            if window.focused(cx).is_none() && !window.has_active_dialog(cx) {
                this.focus.focus(window, cx);
            }
        });
        let shortcuts = cx.new(Shortcuts::new);
        let shortcut = cx.subscribe(&shortcuts, |_, _, event, cx| {
            cx.emit(SettingsEvent::Shortcut(*event))
        });
        let mut subscriptions = Vec::with_capacity(12);
        let feature_shortcuts = Feature::ALL
            .into_iter()
            .map(|feature| {
                let editor = cx.new(|cx| Shortcuts::feature(feature, cx));
                subscriptions.push(cx.subscribe(&editor, move |_, _, event, cx| {
                    cx.emit(SettingsEvent::FeatureShortcut(feature, *event))
                }));
                editor
            })
            .collect();
        let translation_status = cx.observe_global::<FeatureStatus>(|_, cx| cx.notify());
        let guide_ocr = cx.observe_global::<lexift_ocr_settings::OcrStatus>(|this, cx| {
            if this.page == Page::Guide {
                cx.notify();
            }
        });
        let panel = cx.new(|cx| PanelPreferences::new(window, cx));
        let panel_edit = cx.subscribe(&panel, |_, _, event, cx| {
            cx.emit(SettingsEvent::Panel(*event))
        });
        let state = cx.observe_global::<SystemState>(|_, cx| cx.notify());
        let guide = cx.observe_global::<shortcuts::ShortcutStatus>(|_, cx| cx.notify());
        let owner = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            owner
                .update(cx, |view, cx| view.allow_close(window, cx))
                .unwrap_or(true)
        });
        subscriptions.extend([
            appearance,
            activation,
            shortcut,
            panel_edit,
            state,
            guide,
            guide_ocr,
            fallback,
            translation_status,
        ]);
        Self {
            page,
            reading: Default::default(),
            resetting: false,
            exiting: false,
            sidebar: cx.focus_handle(),
            guide_manage: cx.focus_handle().tab_stop(true),
            shortcuts,
            feature_shortcuts,
            ocr: None,
            capture: None,
            history: None,
            services: None,
            panel,
            focus,
            _subscriptions: subscriptions,
        }
    }

    pub fn owns_history_confirmation(&self, token: u64, cx: &App) -> bool {
        self.page == Page::History
            && !self.resetting
            && self
                .history
                .as_ref()
                .is_some_and(|page| page.read(cx).owns_confirmation(token))
    }

    pub fn is_recording(&self, cx: &App) -> bool {
        self.shortcuts.read(cx).is_recording()
            || self
                .feature_shortcuts
                .iter()
                .any(|e| e.read(cx).is_recording())
    }

    pub fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if !self.resetting && !self.exiting && self.page != page {
            self.shortcuts
                .update(cx, |editor, cx| editor.cancel_recording(cx));
            for editor in &self.feature_shortcuts {
                editor.update(cx, |editor, cx| editor.cancel_recording(cx));
            }
            if self.page == Page::Ocr
                && let Some(ocr) = &self.ocr
            {
                ocr.update(cx, |editor, cx| editor.left_page(window, cx));
            }
            if self.page == Page::History
                && let Some(page) = &self.history
            {
                page.update(cx, |v, cx| v.left_page(window, cx));
            }
            if self.page == Page::Capture
                && let Some(capture) = &self.capture
            {
                capture.update(cx, |editor, cx| editor.left_page(window, cx));
            }
            if self.page == Page::Translation
                && let Some(services) = &self.services
            {
                services.update(cx, |editor, cx| editor.left_page(window, cx));
            }
            // An editor from the outgoing page must stop handling shortcuts.
            // The sidebar stays mounted. Keep its roving keyboard focus so a
            // second page change works without another Tab.
            if !self.sidebar.contains_focused(window, cx) && !window.has_active_dialog(cx) {
                self.focus.focus(window, cx);
            }
            self.reading = Default::default();
            self.page = page;
            cx.notify();
        }
    }

    fn page_guide(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.page != Page::Guide || key.modifiers != Default::default() {
            return;
        }
        let direction: f32 = match key.key.as_str() {
            "pageup" => 1.,
            "pagedown" => -1.,
            _ => return,
        };
        if self.resetting || self.exiting || window.has_active_dialog(cx) {
            return;
        }
        // Guide text after the one actionable row has no tab stops. Leave
        // enough overlap for a wrapped shortcut and its error to stay
        // together. Never move the navigation viewport.
        let scroll = self.reading.before_layout(window);
        let page = (scroll.bounds().size.height - window.rem_size() * 4.).max(window.rem_size());
        let before = scroll.offset();
        let y = (before.y + page * direction).clamp(-scroll.max_offset().y, px(0.));
        if before.y != y {
            scroll.set_offset(point(before.x, y));
            // An off-screen button must not still act on Enter or Space.
            if self.guide_manage.is_focused(window) {
                self.focus.focus(window, cx);
            }
            cx.notify();
        }
        cx.stop_propagation();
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
            (Page::Panel, "panel-options", IconName::PanelsTopLeft),
            (Page::Translation, "translation", IconName::Languages),
            (Page::Ocr, "ocr", IconName::ScanText),
            (Page::Capture, "capture", IconName::SquareDashed),
            (Page::History, "history", IconName::ClipboardList),
            (Page::Shortcuts, "shortcuts", IconName::Keyboard),
            (Page::Privacy, "privacy", IconName::ShieldCheck),
            (Page::Guide, "guide", IconName::BookOpen),
            (Page::About, "about", IconName::Info),
        ];
        // Reserve the title bar, footer and list insets before choosing row
        // density. Keep the footer separately reachable at the smallest size.
        let available = layout.height.as_f32() / layout.rem.as_f32() - 7.75;
        let preferred = entries.len() as f32 * 2.82 - 0.5;
        let roomy = available >= preferred + 3.25;
        let header = available >= entries.len() as f32 * 2.25 + 3.0;
        let dense = available < entries.len() as f32 * 2.25;
        let menu = SidebarMenu::new()
            .gap(if roomy {
                rems(0.5)
            } else if dense {
                rems(0.125)
            } else {
                rems(0.25)
            })
            .children(entries.map(|(page, id, symbol)| {
                let name = page.label(language);
                let visible = page.navigation_label(language, layout.narrow);
                SidebarMenuItem::new(visible)
                    .id(id)
                    .accessibility_label(name)
                    .icon(icon(symbol).size_4())
                    .min_h(if roomy {
                        rems(2.32)
                    } else if dense {
                        rems(1.875)
                    } else {
                        rems(2.)
                    })
                    .when(dense, |item| item.py_1())
                    .px_3()
                    .gap_3()
                    .active(self.page == page)
                    .on_click(cx.listener(move |this, _, window, cx| this.show(page, window, cx)))
            }));
        let open_panel = language.label(Msg::OpenPanel);
        Sidebar::new("settings-navigation")
            .collapsible(false)
            .w(layout.sidebar)
            .when(header, |sidebar| {
                sidebar.header(
                    div()
                        .px_2()
                        .py_2()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child(language.label(Msg::SettingsTitle)),
                )
            })
            .child(menu)
            .footer(
                Button::new("open-panel")
                    .ghost()
                    .when(layout.narrow, |button| button.px_2())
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
                            .when(!layout.narrow, |row| {
                                row.child(icon(IconName::PanelTop).size_4())
                            })
                            .child(div().flex_1().child(language.label(Msg::OpenPanelButton)))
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
                    .child(language.label(Msg::DisplayLanguage)),
            )
            .child(h_flex().gap_3().children(Language::ALL.map(|lang| {
                let label = lang.label(Msg::LanguageName);
                let selected = lang == language;
                Button::new(lang.tag())
                    .outline()
                    .w(rems(8.))
                    .h_10()
                    .px_3()
                    .toggled(selected)
                    .selected(selected)
                    .accessibility_id(lang.tag())
                    .accessibility_label(label)
                    .when(selected, |button| {
                        button.custom(
                            ButtonCustomVariant::new(cx)
                                .color(cx.theme().primary)
                                .foreground(cx.theme().accent_foreground)
                                .active(cx.theme().accent),
                        )
                    })
                    .child(div().flex_1().child(label))
                    .when(selected, |button| {
                        button.child(
                            icon(IconName::Check)
                                .size_4()
                                .text_color(cx.theme().primary),
                        )
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let pref = cx.global::<Appearance>().with_language(lang);
                        cx.emit(SettingsEvent::Appearance(pref))
                    }))
            })))
            .child(self.startup(language, cx))
            .child(self.selection_toolbar(language, cx))
    }
}

fn title_bar(cx: &App) -> impl IntoElement {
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
    )
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let appearance = *cx.global::<Appearance>();
        let language = appearance.language();
        if self.resetting || self.exiting {
            // Do not leave a focusable editor behind while defaults are
            // being applied. Keep the entities alive for a possible retry.
            let (id, label) = if self.exiting {
                ("quit-progress", language.text("正在退出…", "Quitting…"))
            } else {
                ("reset-progress", language.label(Msg::RestoringDefaults))
            };
            return v_flex()
                .size_full()
                .track_focus(&self.focus)
                .child(title_bar(cx))
                .child(
                    h_flex()
                        .id(id)
                        .accessibility_id(id)
                        .role(Role::Status)
                        .aria_label(label)
                        .flex_1()
                        .justify_center()
                        .gap_3()
                        .text_color(cx.theme().muted_foreground)
                        .child(Spinner::new().color(cx.theme().primary))
                        .child(label),
                )
                .into_any_element();
        }
        let layout = PageLayout::measure(window);
        let compact = layout.compact;
        let content = match self.page {
            Page::Panel => self.panel.clone().into_any_element(),
            Page::Privacy => self.privacy(language, cx).into_any_element(),
            Page::Guide => self.guide(language, layout, cx).into_any_element(),
            Page::About => self.about(language, cx).into_any_element(),
            Page::Shortcuts => v_flex()
                .w_full()
                .gap(layout.shortcut_inset())
                .child(self.shortcuts.clone())
                .children(self.feature_shortcuts.iter().map(|editor| {
                    div()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt(layout.shortcut_inset())
                        .child(editor.clone())
                }))
                .into_any_element(),
            Page::History => self
                .history
                .get_or_insert_with(|| {
                    let page = cx.new(|cx| HistoryPreferences::new(window, cx));
                    self._subscriptions
                        .push(cx.subscribe(&page, |_, _, event, cx| {
                            cx.emit(SettingsEvent::History(*event))
                        }));
                    page
                })
                .clone()
                .into_any_element(),
            Page::Capture => self
                .capture
                .get_or_insert_with(|| {
                    let page = cx.new(|cx| CaptureSettings::new(window, cx));
                    self._subscriptions
                        .push(cx.subscribe(&page, |this, _, event, cx| {
                            if this.resetting || this.page != Page::Capture {
                                return;
                            }
                            if let Some(mut status) = cx.try_global::<CaptureStatus>().cloned()
                                && status.busy.is_none()
                            {
                                // Only a wake-up travels through the command queue. Keep the
                                // working copy bounded to one request in this settings view.
                                status.busy = Some(event.clone());
                                status.error = None;
                                cx.set_global(status);
                                cx.emit(SettingsEvent::Capture);
                            }
                        }));
                    page
                })
                .clone()
                .into_any_element(),
            Page::Ocr => self
                .ocr
                .get_or_insert_with(|| {
                    let page = cx.new(|cx| OcrSettings::new(window, cx));
                    self._subscriptions.push(
                        cx.subscribe(&page, |_, _, event, cx| cx.emit(SettingsEvent::Ocr(*event))),
                    );
                    page
                })
                .clone()
                .into_any_element(),
            Page::Translation => self
                .services
                .get_or_insert_with(|| cx.new(|cx| ServiceSettings::new(window, cx)))
                .clone()
                .into_any_element(),
            Page::General => self.general(appearance, cx).into_any_element(),
            Page::Appearance => self
                .appearance(appearance, layout, window.is_window_active(), cx)
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .key_context("LexiftSettings")
            .track_focus(&self.focus)
            .when(self.page == Page::Guide, |body| {
                body.on_key_down(cx.listener(Self::page_guide))
            })
            .on_action(cx.listener(|_, _: &OpenPanel, window, cx| {
                if !window.has_active_dialog(cx) {
                    cx.emit(SettingsEvent::OpenPanel);
                }
            }))
            .child(title_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        div()
                            .track_focus(&self.sidebar)
                            .w(layout.sidebar)
                            .h_full()
                            .flex_none()
                            .child(self.navigation(layout, language, cx)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(
                                v_flex()
                                    .w_full()
                                    .max_w(PageLayout::MAX_WIDTH)
                                    .map(|body| {
                                        if matches!(
                                            self.page,
                                            Page::Translation | Page::Ocr | Page::Capture
                                        ) {
                                            body.flex_1().min_h_0()
                                        } else {
                                            body.flex_shrink_0()
                                        }
                                    })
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
                            .map(|body| {
                                if matches!(
                                    self.page,
                                    Page::Translation | Page::Ocr | Page::Capture
                                ) {
                                    body.into_any_element()
                                } else {
                                    let scroll = self.reading.before_layout(window);
                                    body.id("settings-page")
                                        .track_scroll(scroll)
                                        .overflow_y_scroll()
                                        .vertical_scrollbar(scroll)
                                        .into_any_element()
                                }
                            }),
                    ),
            )
            .into_any_element()
    }
}

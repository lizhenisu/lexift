use super::*;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Textarea,
        kbd::Kbd,
        menu::{DropdownMenu, PopupMenuItem},
        spinner::Spinner,
        v_flex,
    },
    prelude::FluentBuilder as _,
};

fn icon(name: IconName) -> Icon {
    Icon::default().path(name.path()).size_4()
}
fn control(id: &'static str, name: &'static str, symbol: IconName) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .size_8()
        .icon(icon(symbol))
        .accessibility_id(id)
        .accessibility_label(name)
        .tooltip(name)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Source(SourceLanguage),
    Target(TargetLanguage),
}
impl Choice {
    fn label(self, language: Language) -> &'static str {
        match self {
            Self::Source(item) => language.text(item.zh(), item.en()),
            Self::Target(item) => language.text(item.zh(), item.en()),
        }
    }
}

impl Translator {
    fn top(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.view_language;
        let pin = if self.pinned {
            Label::Unpin
        } else {
            Label::Pin
        };
        let target = !self.pinned;
        let title = Label::Title.get(lang);
        h_flex()
            .h(px(48.))
            .flex_none()
            .px_3()
            .gap_1()
            .child(
                h_flex()
                    .id("translation-title")
                    .h_full()
                    .flex_1()
                    .pl_2()
                    .gap_2()
                    .role(Role::Heading)
                    .aria_label(title)
                    .child(
                        icon(IconName::Languages)
                            .text_color(cx.theme().primary)
                            .size_5(),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        div()
                            .id("translation-provider")
                            .role(Role::Status)
                            .accessibility_id("translation-provider")
                            .aria_label(self.provider().name())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.provider().name()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.emit(Event::Drag)),
                    ),
            )
            .child(
                control(
                    "translator-settings",
                    Label::OpenSettings.get(lang),
                    IconName::Settings,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Settings))),
            )
            .child(
                control(
                    "translator-pin",
                    pin.get(lang),
                    if target {
                        IconName::Pin
                    } else {
                        IconName::PinOff
                    },
                )
                .selected(self.pinned)
                .toggled(self.pinned)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Pin(target)))),
            )
            .child(
                control("translator-close", Label::Close.get(lang), IconName::X)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
    }

    fn languages(&self, source: bool, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.view_language;
        let (id, current, access, choices) = if source {
            (
                "translation-from",
                Choice::Source(self.source),
                Label::From,
                SourceLanguage::ALL
                    .into_iter()
                    .map(Choice::Source)
                    .collect::<Vec<_>>(),
            )
        } else {
            (
                "translation-into",
                Choice::Target(self.target),
                Label::Into,
                TargetLanguage::ALL
                    .into_iter()
                    .map(Choice::Target)
                    .collect(),
            )
        };
        let name = if source
            && self.source == SourceLanguage::Auto
            && let Some(found) = self.detected
        {
            let found = Choice::Source(found).label(lang);
            format!("{} · {found}", lang.text("自动", "Auto"))
        } else {
            current.label(lang).to_owned()
        };
        let owner = cx.weak_entity();
        let changed = owner.clone();
        let rows = ((window.viewport_size().height.as_f32() - 126.) / 25.)
            .floor()
            .clamp(5., 12.);
        let height = px(rows * 25. + 10.);
        let width = ((window.viewport_size().width - px(72.)) * 0.5).max(px(154.));
        Button::new(id)
            .ghost()
            .small()
            .w(width)
            .h(px(32.))
            .px_2()
            .accessibility_id(id)
            .accessibility_label(format!("{} · {name}", access.get(lang)))
            .child(
                h_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .child(icon(IconName::ChevronDown).text_color(cx.theme().muted_foreground)),
            )
            .dropdown_menu_with_anchor(
                if source {
                    Anchor::TopLeft
                } else {
                    Anchor::TopRight
                },
                move |mut menu, _, _| {
                    menu = menu
                        .min_w(width.min(px(260.)))
                        .max_h(height)
                        .scrollable(true);
                    for &choice in &choices {
                        let owner = owner.clone();
                        let title = choice.label(lang);
                        // A checked scrollable popup in Kit 0.13 moves its
                        // rows on the first pointer event. Keep the list in
                        // fixed language order, with a Lucide selection mark.
                        let item = PopupMenuItem::new(title);
                        let item = if current == choice {
                            item.icon(icon(IconName::Check))
                        } else {
                            item
                        };
                        menu = menu.item(item.on_click(move |_, window, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                if current == choice {
                                    return;
                                }
                                match choice {
                                    Choice::Source(item) => this.source = item,
                                    Choice::Target(item) => this.target = item,
                                }
                                this.abort(window, cx);
                                this.submit(window, cx);
                            });
                        }));
                    }
                    menu
                },
            )
            .on_open_change(move |open, window, cx| {
                let _ = changed.update(cx, |this, cx| {
                    this.menu = *open;
                    if !*open {
                        this.input.focus_handle(cx).focus(window, cx);
                    }
                });
            })
    }

    fn side_buttons(&self, side: Side, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.view_language;
        let (copy, read, title, voice) = match side {
            Side::Source => (
                "copy-source",
                "speak-source",
                Label::CopySource,
                Label::ReadSource,
            ),
            Side::Output => (
                "copy-output",
                "speak-output",
                Label::CopyOutput,
                Label::ReadOutput,
            ),
        };
        let playing = self.speaking == Some(side);
        let copied = self.copied == Some(side);
        let usable = match side {
            Side::Source => !self.text.trim().is_empty(),
            Side::Output => matches!(self.status, Status::Done(_)),
        };
        h_flex()
            .gap_1()
            .text_color(cx.theme().muted_foreground)
            .child(
                control(
                    read,
                    if playing { Label::StopReading } else { voice }.get(lang),
                    if playing {
                        IconName::Square
                    } else {
                        IconName::Volume2
                    },
                )
                .disabled(!usable)
                .selected(playing)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Speak(side)))),
            )
            .child(
                control(
                    copy,
                    if copied { Label::Copied } else { title }.get(lang),
                    if copied {
                        IconName::Check
                    } else {
                        IconName::Copy
                    },
                )
                .disabled(!usable)
                .selected(copied)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Copy(side)))),
            )
    }

    pub(super) fn submit_label(&self) -> SharedString {
        let lang = self.view_language;
        if self.working() {
            return Label::Stop.get(lang).into();
        }
        // A pinned translation still belongs to the original service. Name
        // the next destination on the command before any text can be sent.
        let next = self.next_service.provider();
        if self.provider() != next {
            return words::translate_with(next, lang);
        }
        if matches!(self.status, Status::Failed(..)) {
            Label::Retry.get(lang).into()
        } else {
            Label::Title.get(lang).into()
        }
    }

    fn submit_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.working();
        let name = self.submit_label();
        let button = Button::new("translate-submit")
            .small()
            .label(name.clone())
            .accessibility_label(name)
            .accessibility_id("translate-submit")
            .h(px(32.))
            .px_4()
            .disabled(!active && self.text.trim().is_empty())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.working() {
                    this.abort(window, cx)
                } else {
                    this.submit(window, cx)
                }
            }));
        if active {
            button.outline().icon(icon(IconName::Square))
        } else {
            button.primary()
        }
    }

    fn output(&self, height: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.view_language;
        if let Status::Failed(problem, _) = self.status {
            let content = if problem == Error::Conflict {
                Label::SettingsChanged.get(lang)
            } else {
                lang.text(problem.zh(), problem.en())
            };
            let setup = Label::Configure.get(lang);
            return h_flex()
                .id("translation-error")
                .role(Role::Alert)
                .h(height)
                .w_full()
                .gap_2()
                .accessibility_id("translation-error")
                .aria_label(content)
                .child(icon(IconName::CircleAlert).text_color(cx.theme().warning))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .text_sm()
                        .child(content),
                )
                .child(
                    Button::new("translation-configure")
                        .small()
                        .outline()
                        .accessibility_id("translation-configure")
                        .accessibility_label(setup)
                        .label(setup)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Settings))),
                )
                .into_any_element();
        }
        if self.working() && self.result.read(cx).text().len() == 0 {
            let label = Label::Working.get(lang);
            return h_flex()
                .id("translation-pending")
                .role(Role::Status)
                .h(height)
                .gap_2()
                .accessibility_id("translation-pending")
                .aria_label(label)
                .child(Spinner::new().color(cx.theme().primary))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .into_any_element();
        }
        Textarea::new(&self.result)
            .appearance(false)
            .bordered(false)
            .readonly(true)
            .h(height)
            .w_full()
            .aria_label(Label::Output.get(lang))
            .accessibility_id("translation-output")
            .into_any_element()
    }
}

impl Render for Translator {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (source_height, output_height) = self.regions(window, cx);
        let lang = self.view_language;
        let from = self.languages(true, window, cx).into_any_element();
        let to = self.languages(false, window, cx).into_any_element();
        let theme = cx.theme();
        v_flex()
            .size_full()
            .id("translator")
            .key_context("LexiftTranslator")
            .role(Role::Group)
            .aria_label(Label::Title.get(lang))
            .accessibility_id("translator")
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .child(self.top(cx))
            .child(
                h_flex()
                    .mx_4()
                    .h(px(36.))
                    .gap_1()
                    .rounded_lg()
                    .justify_center()
                    .flex_none()
                    .bg(cx.theme().sidebar)
                    .child(from)
                    .child(icon(IconName::ArrowRight).text_color(cx.theme().muted_foreground))
                    .child(to),
            )
            .child(
                v_flex()
                    .px_4()
                    .pt_2()
                    .flex_none()
                    .child(
                        Textarea::new(&self.input)
                            .appearance(false)
                            .bordered(false)
                            .h(source_height)
                            .w_full()
                            .aria_label(Label::Source.get(lang))
                            .accessibility_id("translation-input"),
                    )
                    .child(
                        h_flex()
                            .h(px(48.))
                            .gap_3()
                            .child(self.side_buttons(Side::Source, cx))
                            .child(div().flex_1())
                            .when(!self.working(), |row| row.child(Kbd::label("Ctrl Enter")))
                            .child(self.submit_button(cx)),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .px_4()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().sidebar)
                    .child(self.output(output_height, cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h(px(36.))
                            .gap_2()
                            .pb_1()
                            .child(self.side_buttons(Side::Output, cx))
                            .when_some(self.notice, |row, notice| {
                                let label = notice.label(lang);
                                row.child(
                                    div()
                                        .id("translation-notice")
                                        .role(Role::Status)
                                        .flex_1()
                                        .accessibility_id("translation-notice")
                                        .aria_label(label)
                                        .text_xs()
                                        .text_color(cx.theme().warning)
                                        .child(label),
                                )
                            })
                            .when(
                                self.working() && self.result.read(cx).text().len() > 0,
                                |row| {
                                    row.child(div().flex_1())
                                        .child(Spinner::new().color(cx.theme().primary))
                                },
                            ),
                    ),
            )
    }
}

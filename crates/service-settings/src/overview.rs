use super::*;
use controls::{box_group, button, field, icon_button, note};
use gpui_kit::component::tab::{Tab, TabBar};

fn label(config: &Config, p: Provider, cx: &App) -> SharedString {
    if !config.enabled(p) {
        return text(cx, Label::Inactive).into();
    }
    if p == Provider::DeepL {
        return text(
            cx,
            if config.has_key(p) {
                Label::Stored
            } else {
                Label::Missing
            },
        )
        .into();
    }
    if p == Provider::DeepSeek
        && !config.has_key(p)
        && !config.use_deepseek_environment
        && config.draft(p).current().authentication == Authentication::Automatic
    {
        return text(cx, Label::Missing).into();
    }
    let total = config.models(p).count();
    let enabled = config.models(p).filter(|row| row.enabled).count();
    if total == 0 {
        return text(cx, Label::NoCatalog).into();
    }
    if enabled == 0 {
        return text(cx, Label::NoEnabled).into();
    }
    if config.provider == p && !config.is_ready(p) {
        return text(
            cx,
            if config.selected(p).is_none() {
                Label::NoModel
            } else {
                Label::Unavailable
            },
        )
        .into();
    }
    match language(cx) {
        Language::English => format!("{enabled} of {total} enabled"),
        Language::SimplifiedChinese => format!("已启用 {enabled} / {total} 个模型"),
    }
    .into()
}

impl ServiceSettings {
    fn switch(&self, config: &Config, p: Provider, cx: &mut Context<Self>) -> Switch {
        let name = format!("{} {}", text(cx, Label::Enabled), p.name());
        Switch::new(SharedString::from(format!("service-enable-{}", p.id())))
            .checked(config.enabled(p))
            .accessibility_label(name)
            .disabled(self.pending.is_some())
            .on_change(cx.listener(move |this, value, window, cx| {
                this.save(Change::Enabled(p, *value), window, cx);
            }))
    }

    pub(super) fn heading(&self, config: &Config, cx: &mut Context<Self>) -> AnyElement {
        let title: SharedString = match self.page {
            Page::Connection | Page::Models => self.provider.name().into(),
            Page::Prompt => text(cx, Label::Prompt).into(),
            Page::Choose => text(cx, Label::TranslationModel).into(),
            Page::Options => self
                .options
                .as_ref()
                .map(|opt| opt.model.id.clone().into())
                .unwrap_or_default(),
            Page::Overview => return div().into_any_element(),
        };
        let mut top = h_flex()
            .gap_2()
            .w_full()
            .min_w_0()
            .child(
                icon_button("services-back", IconName::ArrowLeft, text(cx, Label::Back))
                    .disabled(self.pending.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(title),
            );
        let provider = matches!(self.page, Page::Connection | Page::Models);
        if provider {
            top = top.child(self.switch(config, self.provider, cx));
        }
        let mut section = v_flex().w_full().min_w_0().gap_3().child(top);
        if provider && self.provider != Provider::DeepL {
            let models = self.page == Page::Models;
            let tabs = TabBar::new("service-sections")
                .underline()
                .selected_index(usize::from(models))
                .child(Tab::new().label(text(cx, Label::Connection)))
                .child(Tab::new().label(text(cx, Label::Models)))
                .on_click(cx.listener(|this, ix: &usize, window, cx| {
                    let page = if *ix == 0 {
                        Page::Connection
                    } else {
                        Page::Models
                    };
                    if !this.is_saving() && page != this.page {
                        this.navigate(page, window, cx);
                    }
                }));
            section = section.child(tabs);
        }
        section.into_any_element()
    }

    pub(super) fn overview(&self, config: &Config, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.pending.is_some();
        let (Some(source), Some(target)) = (&self.source, &self.target) else {
            return div().into_any_element();
        };
        let languages = h_flex()
            .items_stretch()
            .w_full()
            .min_w_0()
            .gap_4()
            .child(field(
                Label::Source,
                source.render("services-source", Label::Source, busy, cx),
                cx,
            ))
            .child(field(
                Label::Target,
                target.render("services-target", Label::Target, busy, cx),
                cx,
            ));
        let p = config.provider;
        let active = match config.selected(p) {
            Some(id) => format!("{} / {id}", p.name()),
            None => p.name().to_owned(),
        };
        let mut selection = box_group(cx).child(
            h_flex()
                .min_w_0()
                .gap_3()
                .child(div().text_sm().child(text(cx, Label::TranslationModel)))
                .child(
                    Button::new("services-select")
                        .accessibility_id("services-select")
                        .accessibility_label(active.clone())
                        .ghost()
                        .flex_1()
                        .min_w_0()
                        .disabled(busy)
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .gap_2()
                                .justify_end()
                                .child(div().min_w_0().truncate().child(active))
                                .child(Icon::new(IconName::ChevronRight).small()),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.navigate(Page::Choose, window, cx)
                        })),
                ),
        );
        if !config.is_ready(p) {
            selection = selection.child(note(label(config, p, cx), cx));
        }
        selection = selection.child(
            h_flex()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_3()
                .justify_between()
                .child(div().text_sm().child(text(cx, Label::Prompt)))
                .child(
                    button("services-prompt", text(cx, Label::Edit))
                        .ghost()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(saved) = &this.saved {
                                this.prompt = Some(Prompt::new(&saved.prompt, window, cx));
                                this.navigate(Page::Prompt, window, cx);
                            }
                        })),
                ),
        );
        let mut services = v_flex().w_full().gap_1();
        for provider in Provider::ALL {
            let id = SharedString::from(format!("service-{}", provider.id()));
            let status = label(config, provider, cx);
            let mut name = h_flex()
                .gap_2()
                .child(div().font_weight(FontWeight::MEDIUM).child(provider.name()));
            if provider == p {
                name = name.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().primary)
                        .child(text(cx, Label::Current)),
                );
            }
            let detail = Button::new(id.clone())
                .accessibility_id(id)
                .accessibility_label(provider.name())
                .ghost()
                .flex_1()
                .min_w_0()
                .h(rems(3.875))
                .disabled(busy)
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .items_start()
                                .gap_1()
                                .child(name)
                                .child(note(status, cx).truncate()),
                        )
                        .child(
                            Icon::new(IconName::ChevronRight)
                                .small()
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(config) = &this.saved {
                        this.provider = provider;
                        this.connection = Some(Connection::new(config.draft(provider), window, cx));
                        this.navigate(Page::Connection, window, cx);
                    }
                }));
            services = services.child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .pr_3()
                    .child(detail)
                    .child(self.switch(config, provider, cx)),
            );
        }
        v_flex()
            .w_full()
            .gap_5()
            .min_w_0()
            .child(languages)
            .child(selection)
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text(cx, Label::Providers)),
                    )
                    .child(services),
            )
            .into_any_element()
    }
}

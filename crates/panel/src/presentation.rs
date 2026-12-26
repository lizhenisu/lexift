//! Source labels contain only public metadata until explicit expansion.
use super::{ACQUIRE, Panel, Preview, context::previewable, view::height_in_rems};
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon, h_flex, scroll::ScrollableElement, spinner::Spinner, v_flex},
    prelude::FluentBuilder as _,
    *,
};
use lexift_commands::{Source, Target};
use lexift_ui::{Language, Msg};

const GROUP_INCREMENT: f32 = 2.;
pub(super) const NOTICE: f32 = 2.5;

pub(super) fn source_label(source: Source, lang: Language) -> &'static str {
    lang.label(match source {
        Source::App => Msg::SourceApp,
        Source::Selection(_) | Source::SelectionRequest(_) => Msg::SourceSelection,
        Source::ClipboardText(_) | Source::ClipboardImage(_) => Msg::SourceClipboard,
    })
}

pub(super) fn row_id(target: Target) -> SharedString {
    let id = target.id.as_str();
    match target.source {
        Source::App | Source::SelectionRequest(_) => id.into(),
        Source::Selection(_) => format!("selection-{id}").into(),
        Source::ClipboardText(_) | Source::ClipboardImage(_) => format!("clipboard-{id}").into(),
    }
}

// GPUI's text renderer can give horizontal tabs zero width. Keep the
// exact source for accessibility and all actions, and make columns distinct
// in the read-only display. Unicode separators should break lines, too.
pub(crate) fn visible_text(text: &SharedString) -> SharedString {
    if !text.contains(['\t', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        return text.clone();
    }
    text.replace("\r\n", "\n")
        .replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n")
        .replace('\t', "    ")
        .into()
}

impl Panel {
    pub(super) fn has_header(&self, index: usize) -> bool {
        let items = self.results.items();
        self.applied_query.trim().is_empty()
            && self
                .context
                .sources
                .iter()
                .any(|item| previewable(item.source()))
            && items.get(index).is_some_and(|item| {
                !matches!(item.source, Source::SelectionRequest(_))
                    && (index == 0 || items[index - 1].source != item.source)
            })
    }

    fn notification_height(&self) -> f32 {
        if self.notification.is_some() {
            Self::NOTIFICATION_HEIGHT
        } else {
            0.
        }
    }

    fn preview_height(&self) -> f32 {
        self.context.expanded.as_ref().map_or(0., |p| {
            let chosen: f32 = match p.request.target.source {
                Source::ClipboardImage(_) => 12.25,
                _ if p.request.target.id == lexift_tools::COUNT => 8.25,
                _ if matches!(&p.content,Some(Preview::Text{text,..}) if text.len()<=25 && !text.contains(['\r','\n'])) => 6.0,
                _ => 8.25,
            };
            chosen.min((self.max_height / self.rem - self.notification_height() - 13.).max(2.))
        })
    }

    pub(super) fn content_height(&self) -> f32 {
        let count = self.results.items().len();
        let notice = if self.notice().is_some() { NOTICE } else { 0. };
        let extra = self.preview_height() + notice + self.notification_height();
        Self::fit_rows(count, self.rem, self.max_height, extra, |i| {
            self.has_header(i)
        })
    }

    pub(super) fn fit_rows(
        count: usize,
        rem: f32,
        limit: f32,
        extra: f32,
        header: impl Fn(usize) -> bool,
    ) -> f32 {
        if count == 0 {
            return ((height_in_rems(0) + extra) * rem).min(limit);
        }
        let mut groups = 0.;
        let mut fitting = 0.;
        for i in 0..count {
            if header(i) {
                groups += GROUP_INCREMENT;
            }
            let next = (height_in_rems(i + 1) + groups + extra) * rem;
            if next > limit {
                // A group heading and its first command always enter the
                // clipped viewport together, even with a preview open.
                return if fitting == 0. { limit } else { fitting };
            }
            fitting = next;
        }
        fitting
    }

    pub(super) fn reveal_selection(&self) {
        if let Some(index) = self
            .results
            .items()
            .iter()
            .position(|t| Some(*t) == self.results.selected())
        {
            let headers = (0..=index).filter(|&i| self.has_header(i)).count();
            if index == 0 {
                self.scroll.set_offset(point(px(0.), px(0.)));
            } else {
                self.scroll.scroll_to_item(index + headers);
            }
        }
    }

    fn detail(&self, source: Source) -> String {
        self.context
            .sources
            .iter()
            .find(|i| i.source() == source)
            .map(|i| i.detail(self.language))
            .unwrap_or_default()
    }

    pub(super) fn header(&self, source: Source, cx: &App) -> AnyElement {
        let id = match source {
            Source::Selection(_) | Source::SelectionRequest(_) => "source-selection",
            Source::App => "source-app",
            _ => "source-clipboard",
        };
        let title = source_label(source, self.language);
        let detail = self.detail(source);
        let name = format!("{title} {detail}").trim().to_owned();
        h_flex()
            .id(id)
            .role(Role::Group)
            .accessibility_id(id)
            .aria_label(name)
            .test_support()
            .flex_none()
            .h(rems(GROUP_INCREMENT - 0.25))
            .w_full()
            .px_3()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().flex_1())
            .child(detail)
            .into_any_element()
    }

    fn notice(&self) -> Option<(Msg, bool)> {
        if let Some(message) = self.context.feedback {
            return Some((message, false));
        }
        if let Some(request) = self.context.pending {
            let message = match request.target.id {
                ACQUIRE => Some(Msg::ReadSelection),
                lexift_tools::COPY_PLAIN | lexift_tools::TRIM => Some(Msg::WritingText),
                lexift_tools::SAVE_PNG => Some(Msg::SavingPng),
                _ => None,
            };
            if let Some(message) = message {
                return Some((message, true));
            }
        }
        self.context.loading.then_some((Msg::LoadingSources, true))
    }

    pub(super) fn feedback_view(&self, cx: &App) -> Option<AnyElement> {
        let (message, pending) = self.notice()?;
        let label = self.language.label(message);
        Some(
            h_flex()
                .id("panel-feedback")
                .accessibility_id("panel-feedback")
                .role(Role::Status)
                .aria_label(label)
                .test_support()
                .h(rems(NOTICE))
                .flex_none()
                .px_6()
                .gap_2()
                .text_color(if pending {
                    cx.theme().muted_foreground
                } else {
                    cx.theme().warning
                })
                .text_sm()
                .when_else(
                    pending,
                    |row| row.child(Spinner::new().color(cx.theme().primary)),
                    |row| row.child(Icon::new(IconName::CircleAlert).size_4()),
                )
                .child(label)
                .into_any_element(),
        )
    }

    pub(super) fn preview_view(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let state = self.context.expanded.as_ref()?;
        let source = state.request.target.source;
        let counting = state.request.target.id == lexift_tools::COUNT;
        let title = if counting {
            self.language.label(Msg::CountTitle)
        } else {
            source_label(source, self.language)
        };
        let info = if counting {
            source_label(source, self.language).to_owned()
        } else {
            self.detail(source)
        };
        let loading = self.language.label(if counting {
            Msg::CountPending
        } else {
            Msg::LoadingPreview
        });
        let mut clipped = false;
        let (name, child) = match &state.content {
            None => (
                loading.to_owned(),
                h_flex()
                    .flex_1()
                    .justify_center()
                    .gap_2()
                    .child(Spinner::new().color(cx.theme().primary))
                    .child(loading)
                    .into_any_element(),
            ),
            Some(Preview::Text {
                text,
                clipped: short,
            }) => {
                clipped = *short;
                (
                    format!("{title}  {info}  {text}"),
                    v_flex()
                        .w_full()
                        .min_h_0()
                        .flex_1()
                        .overflow_y_scrollbar()
                        .child(div().w_full().whitespace_normal().child(visible_text(text)))
                        .into_any_element(),
                )
            }
            Some(Preview::Statistics(values)) => {
                let fields = [
                    ("count-words", Msg::CountWords, values.words),
                    ("count-characters", Msg::CountCharacters, values.characters),
                    ("count-nonspace", Msg::CountNonspace, values.nonspace),
                    ("count-lines", Msg::CountLines, values.lines),
                ];
                let children = fields.map(|(id, key, number)| {
                    let name = self.language.label(key);
                    v_flex()
                        .id(id)
                        .accessibility_id(id)
                        .test_support()
                        .role(Role::Status)
                        .aria_label(format!("{name} {number}"))
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(number.to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(name),
                        )
                });
                (
                    title.into(),
                    h_flex()
                        .w_full()
                        .gap_2()
                        .flex_1()
                        .children(children)
                        .id("stat-details")
                        .aria_description(self.language.label(Msg::CountHint))
                        .into_any_element(),
                )
            }
            Some(Preview::Image(image)) => {
                // Size both axes before flex layout. The image element
                // supplies its intrinsic aspect ratio, and percentage width
                // can otherwise cause it to grow beyond the preview viewport.
                let size = image.size(0);
                let w = size.width.0.max(1) as f32;
                let h = size.height.0.max(1) as f32;
                let available_w =
                    (window.viewport_size().width.as_f32() - 3.5 * self.rem - 4.).max(1.);
                let available_h = (self.preview_height() - 4.25).max(1.) * self.rem;
                let scale = (available_w / w).min(available_h / h).min(1.);
                (
                    format!("{title}  {info}"),
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .justify_center()
                        .items_center()
                        .overflow_hidden()
                        .child(
                            img(image.clone())
                                .flex_none()
                                .w(px(w * scale))
                                .h(px(h * scale))
                                .object_fit(ObjectFit::Contain),
                        )
                        .into_any_element(),
                )
            }
        };
        let theme = cx.theme();
        Some(
            div()
                .h(rems(self.preview_height()))
                .flex_none()
                .px_4()
                .pb_3()
                .child(
                    v_flex()
                        .id("panel-preview")
                        .test_support()
                        .accessibility_id("panel-preview")
                        .role(Role::Group)
                        .aria_label(name)
                        .size_full()
                        .rounded(theme.radius_lg)
                        .overflow_hidden()
                        .bg(theme.sidebar)
                        .border_1()
                        .border_color(theme.border)
                        .p_3()
                        .gap_2()
                        .text_sm()
                        .child(
                            h_flex()
                                .gap_2()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(
                                    Icon::new(if counting {
                                        IconName::Hash
                                    } else if matches!(source, Source::ClipboardImage(_)) {
                                        IconName::Image
                                    } else {
                                        IconName::Eye
                                    })
                                    .size_4(),
                                )
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                                .child(info)
                                .when(clipped, |row| {
                                    row.child(div().flex_1())
                                        .child(self.language.label(Msg::PreviewClipped))
                                }),
                        )
                        .child(child),
                )
                .into_any_element(),
        )
    }
}

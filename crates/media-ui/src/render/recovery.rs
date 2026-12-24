//! Decode failures leave the sealed recording saveable. A destination error
//! takes precedence even when there is no frame to display behind it.
use super::*;
use gpui_kit::component::empty::{
    Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle,
};
#[cfg(test)]
mod tests;

struct Issue {
    title: &'static str,
    detail: &'static str,
}

impl Issue {
    fn new(error: Option<Error>, l: Language) -> Self {
        match error {
            Some(Error::Exists | Error::Stale) => Self {
                title: l.text("保存位置或文件已改变", "Destination changed"),
                detail: l.text("请重新选择保存位置。", "Choose the file again."),
            },
            Some(Error::SourceLost | Error::Decode) => Self {
                title: l.text("保存失败", "Couldn’t save"),
                detail: l.text(
                    "暂时无法读取录制。请稍后重试。",
                    "Can’t read the recording. Try again shortly.",
                ),
            },
            Some(Error::PermissionDenied | Error::Io(_)) => Self {
                title: l.text("保存失败", "Couldn’t save"),
                detail: l.text("请更换位置后重试。", "Try another location."),
            },
            Some(_) => Self {
                title: l.text("保存失败", "Couldn’t save"),
                detail: l.text(
                    "录制仍在，请重试。",
                    "Your recording is still available. Try again.",
                ),
            },
            None => Self {
                title: l.text("预览失败", "Preview unavailable"),
                detail: l.text("仍可另存这段录制。", "You can still save this recording."),
            },
        }
    }

    fn alert(text: impl Into<SharedString>) -> impl IntoElement {
        let text = text.into();
        div()
            .id("video-issue")
            .test_support()
            .accessibility_id("video-issue")
            .role(Role::Alert)
            .aria_label(text.clone())
            .child(text)
    }

    fn message(&self, l: Language) -> String {
        format!("{}{}{}", self.title, l.text("，", ". "), self.detail)
    }

    // A save error should leave the current frame and crop visible.
    fn over_picture(&self, l: Language, cx: &App) -> AnyElement {
        let text = self.message(l);
        h_flex()
            .absolute()
            .top_2()
            .left_2()
            .py_2()
            .px_3()
            .gap_2()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .rounded(cx.theme().radius)
            .text_sm()
            .child(icon(I::CircleAlert).text_color(cx.theme().danger))
            .child(Self::alert(text))
            .into_any_element()
    }

    fn empty(&self, retry: Option<Button>, short: bool, cx: &App) -> AnyElement {
        let header = EmptyHeader::new()
            .gap_1()
            .media(
                EmptyMedia::new().mb_1().child(
                    h_flex()
                        .size_10()
                        .justify_center()
                        .rounded(cx.theme().radius_lg)
                        .bg(cx.theme().primary.opacity(0.12))
                        .child(icon(I::Film).size_6().text_color(cx.theme().primary)),
                ),
            )
            .title(
                EmptyTitle::new()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Self::alert(self.title)),
            )
            .description(
                EmptyDescription::new().child(
                    div()
                        .id("video-recovery-hint")
                        .test_support()
                        .accessibility_id("video-recovery-hint")
                        .role(Role::Status)
                        .aria_label(self.detail)
                        .child(self.detail),
                ),
            );
        v_flex()
            .absolute()
            .inset_0()
            .child(
                Empty::new()
                    .p_2()
                    .when(short, |s| s.gap_2())
                    .header(header)
                    .when_some(retry, |s, retry| {
                        s.content(EmptyContent::new().child(retry))
                    }),
            )
            .into_any_element()
    }
}

fn retry(l: Language) -> Button {
    let label = l.text("重试预览", "Retry preview");
    action("video-retry", label, I::RefreshCw)
        .outline()
        .label(label)
}

impl Editor {
    /// Recording controls can outlive the preview during publication.
    pub fn save_failure_message(error: Error, language: Language) -> String {
        Issue::new(Some(error), language).message(language)
    }

    pub(super) fn recovery(&self, l: Language, short: bool, cx: &mut Context<Self>) -> AnyElement {
        let issue = Issue::new(self.save_error, l);
        if self.preview_error.is_none() {
            return issue.over_picture(l, cx);
        }
        let retry = (self.saving == SaveState::Idle).then(|| {
            retry(l).on_click(cx.listener(|this, _, w, cx| {
                if this.preview_error.is_some() && this.saving == SaveState::Idle {
                    this.focus.focus(w, cx);
                    this.connect(cx);
                }
            }))
        });
        issue.empty(retry, short, cx)
    }
}

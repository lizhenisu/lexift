use super::{Appearance, Error, Issue, Language, retry};
use gpui_kit::{
    AnyWindowHandle, AppContext, Context, IntoElement, ParentElement, Render, Styled,
    TestAppContext, Window, base::Root, div, px, size, test::TestWindowExt,
};
use lexift_ui::Language::{English, SimplifiedChinese};

struct Recovery {
    language: Language,
    compact: bool,
    error: Option<Error>,
}

impl Render for Recovery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(Issue::new(self.error, self.language).empty(
                Some(retry(self.language)),
                self.compact,
                cx,
            ))
    }
}

#[gpui_kit::test]
fn failed_preview_keeps_a_centered_retry_and_the_actionable_reason(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        Appearance::default().install(cx);
    });
    for (width, height) in [(640., 180.), (958., 556.)] {
        for language in [English, SimplifiedChinese] {
            for (error, title, detail) in [
                (
                    None,
                    language.text("预览失败", "Preview unavailable"),
                    language.text("仍可另存这段录制。", "You can still save this recording."),
                ),
                (
                    Some(Error::Stale),
                    language.text("保存位置或文件已改变", "Destination changed"),
                    language.text("请重新选择保存位置。", "Choose the file again."),
                ),
                (
                    Some(Error::SourceLost),
                    language.text("保存失败", "Couldn’t save"),
                    language.text(
                        "暂时无法读取录制。请稍后重试。",
                        "Can’t read the recording. Try again shortly.",
                    ),
                ),
                (
                    Some(Error::PermissionDenied),
                    language.text("保存失败", "Couldn’t save"),
                    language.text("请更换位置后重试。", "Try another location."),
                ),
                (
                    Some(Error::Busy),
                    language.text("保存失败", "Couldn’t save"),
                    language.text(
                        "录制仍在，请重试。",
                        "Your recording is still available. Try again.",
                    ),
                ),
            ] {
                if let Some(reason) = error {
                    assert_eq!(
                        super::Editor::save_failure_message(reason, language),
                        format!("{title}{}{detail}", language.text("，", ". "))
                    );
                }
                let window: AnyWindowHandle = cx
                    .open_window(size(px(width), px(height)), |w, cx| {
                        let recovery = cx.new(|_| Recovery {
                            language,
                            compact: height < 200.,
                            error,
                        });
                        Root::new(recovery, w, cx)
                    })
                    .into();
                cx.run_until_parked();
                cx.update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    let mut last = px(0.);
                    for (id, text) in [
                        ("video-issue", title),
                        ("video-recovery-hint", detail),
                        ("video-retry", language.text("重试预览", "Retry preview")),
                    ] {
                        let node = w.find(id);
                        assert!(node.visible());
                        assert_eq!(node.label(), Some(text));
                        let b = node.bounds();
                        assert!(b.top() >= last && b.bottom() < px(height), "{id} {b:?}");
                        assert!(
                            (b.left() + b.right() - px(width)).abs() < px(3.),
                            "{id} {b:?}"
                        );
                        last = b.bottom();
                    }
                    w.remove_window();
                })
                .unwrap();
                cx.run_until_parked();
            }
        }
    }
}

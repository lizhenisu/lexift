use super::*;
use labels::{mib, package};
use lexift_ui::Confirmation;

fn dialog(operation: Operation, local: bool, cx: &App) -> Confirmation {
    let (title, description, accept): (SharedString, SharedString, Label) = match operation {
        Operation::Remove(pack) => {
            let (title, note) = match pack {
                Pack::Base => (Label::RemoveBaseTitle, Label::RemoveBaseNote),
                Pack::Korean => (Label::RemoveKoreanTitle, Label::RemoveKoreanNote),
            };
            (
                text(cx, title).into(),
                text(cx, note).into(),
                Label::AgreeRemove,
            )
        }
        Operation::Acquire(pack) => {
            let name = text(cx, package(pack));
            let bytes = pack.download_bytes();
            let size = mib(bytes);
            let installed = mib(pack.installed_bytes());
            let action = if local {
                Label::AgreeInstall
            } else {
                Label::AgreeDownload
            };
            let verb = text(cx, action);
            let (title, body) = match lang(cx) {
                Language::SimplifiedChinese => (
                    format!("{verb}{name}？"),
                    format!(
                        "压缩包为 {size}（{bytes} 字节）。校验通过后安装，预计占用 {installed}。"
                    ),
                ),
                Language::English => (
                    format!(
                        "{verb} the {}?",
                        if pack == Pack::Base {
                            "base package"
                        } else {
                            name
                        }
                    ),
                    format!(
                        "The {size} package ({bytes} bytes) will be verified before installation. It uses {installed} on disk."
                    ),
                ),
            };
            (title.into(), body.into(), action)
        }
        _ => unreachable!("only package mutations require confirmation"),
    };
    Confirmation {
        title,
        description: Some(description),
        cancel: text(cx, Label::Cancel).into(),
        accept: text(cx, accept).into(),
        cancel_id: "ocr-dialog-cancel",
        accept_id: "ocr-dialog-approve",
        destructive: matches!(operation, Operation::Remove(_)),
    }
}

impl OcrSettings {
    pub(super) fn confirm(
        &self,
        operation: Operation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(status) = cx.try_global::<OcrStatus>() else {
            return;
        };
        if self.is_busy()
            || !operation.allowed(status, self.resources)
            || operation.pack().is_none()
        {
            return;
        }
        let local = matches!(status.source, Source::Archives { .. });
        let source = status.source.clone();
        let epoch = self.epoch;
        let origin = self.page;
        let target = cx.weak_entity();
        Confirmation::open(
            window,
            cx,
            move |cx| dialog(operation, local, cx),
            move |window, cx| {
                let _ = target.update(cx, |this, cx| {
                    if this.epoch == epoch
                        && this.page == origin
                        && cx
                            .try_global::<OcrStatus>()
                            .is_some_and(|current| current.source == source)
                    {
                        this.start(operation, window, cx);
                    }
                });
            },
        );
    }
}

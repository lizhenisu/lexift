use super::*;
use gpui_kit::component::progress::Progress as ProgressBar;
use labels::{mib, package};
use lexift_ocr::{Resource, Stage};

fn id(pack: Pack, suffix: &str) -> SharedString {
    let key = match pack {
        Pack::Base => "base",
        Pack::Korean => "korean",
    };
    format!("ocr-{key}-{suffix}").into()
}

fn amount(label: Label, bytes: u64, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .min_w_0()
        .flex_1()
        .child(note(text(cx, label), cx))
        .child(div().text_sm().child(mib(bytes)))
}

fn contents(pack: Pack, cx: &App) -> Div {
    let mut body = v_flex()
        .gap_2()
        .pt_3()
        .border_t_1()
        .border_color(cx.theme().border);
    let names = match pack {
        Pack::Base => [Label::Detection, Label::Reading, Label::Runtime],
        Pack::Korean => [Label::Detection, Label::KoreanReading, Label::License],
    };
    for (label, bytes) in names.into_iter().zip(pack.component_bytes()) {
        if bytes > 0 {
            body = body.child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .text_sm()
                    .child(note(text(cx, label), cx).flex_1())
                    .child(mib(bytes)),
            );
        }
    }
    body
}

impl OcrSettings {
    fn package_label(&self, pack: Pack, resource: Resource, cx: &App) -> (String, Hsla) {
        let theme = cx.theme();
        if let Some(job) = &self.job
            && job.operation.pack() == Some(pack)
        {
            let label = if job.operation == Operation::Remove(pack) {
                Label::Removing
            } else if job.interrupted() {
                Label::Cancelling
            } else if let Some(progress) = job.progress {
                match progress.stage {
                    Stage::Verifying => Label::Verifying,
                    Stage::Installing => Label::Installing,
                    Stage::Transfer => {
                        let percent = progress.received.saturating_mul(100) / progress.total.max(1);
                        return (format!("{}%", percent.min(100)), theme.primary);
                    }
                }
            } else {
                Label::Checking
            };
            return (text(cx, label).to_owned(), theme.primary);
        }
        let (label, tint) = match resource.status {
            Status::Missing => (Label::Missing, theme.muted_foreground),
            Status::Ready => (Label::Ready, theme.primary),
            Status::Damaged => (Label::Damaged, theme.danger),
            Status::PendingRemoval => (Label::Pending, theme.warning),
        };
        (text(cx, label).to_owned(), tint)
    }

    fn actions(
        &self,
        pack: Pack,
        resource: Resource,
        status: &OcrStatus,
        cx: &mut Context<Self>,
    ) -> Div {
        // Reserve one aligned action column even when a damaged pack needs
        // both Repair and Remove. Storage figures must not move on progress.
        let mut row = h_flex().w(rems(9.)).justify_end().gap_1().flex_shrink_0();
        if let Some(job) = &self.job
            && job.operation == Operation::Acquire(pack)
        {
            return row.child(
                button(id(pack, "cancel"), text(cx, Label::Cancel))
                    .disabled(job.interrupted())
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            );
        }
        let name = text(cx, package(pack));
        if matches!(resource.status, Status::Missing | Status::Damaged) {
            let op = Operation::Acquire(pack);
            let label = if self.failure.is_some_and(|(failed, _)| failed == op) {
                Label::Retry
            } else if resource.status == Status::Damaged {
                Label::Repair
            } else if matches!(status.source, Source::Archives { .. }) {
                Label::Install
            } else {
                Label::Download
            };
            let label = text(cx, label);
            let action = button(id(pack, "download"), label)
                .icon(IconName::Download)
                .accessibility_label(format!("{label} {name}"))
                .disabled(self.is_busy() || !op.allowed(status, self.resources))
                .on_click(cx.listener(move |this, _, window, cx| this.confirm(op, window, cx)));
            row = row.child(if pack == Pack::Base {
                action.primary()
            } else {
                action
            });
        }
        if matches!(resource.status, Status::Ready | Status::Damaged) {
            let op = Operation::Remove(pack);
            let label = text(cx, Label::Remove);
            let remove = Button::new(id(pack, "remove"))
                .accessibility_id(id(pack, "remove"))
                .accessibility_label(format!("{label} {name}"))
                .icon(IconName::Trash)
                .ghost()
                .disabled(self.is_busy() || !op.allowed(status, self.resources))
                .on_click(cx.listener(move |this, _, window, cx| this.confirm(op, window, cx)));
            row = row.child(if resource.ready() {
                remove.label(label)
            } else {
                remove.tooltip(label)
            });
        }
        row
    }

    pub(super) fn package(
        &self,
        pack: Pack,
        snapshot: Resources,
        status: &OcrStatus,
        cx: &mut Context<Self>,
    ) -> Div {
        let resource = snapshot.get(pack);
        let name = text(cx, package(pack));
        let (label, color) = self.package_label(pack, resource, cx);
        let index = usize::from(pack == Pack::Korean);
        let expanded = self.expanded[index];
        let details = text(cx, Label::Details);
        let header = h_flex()
            .w_full()
            .gap_2()
            .min_w_0()
            .child(div().font_weight(FontWeight::MEDIUM).child(name))
            .child(note(resource.version, cx))
            .child(
                Button::new(id(pack, "details"))
                    .accessibility_id(id(pack, "details"))
                    .accessibility_label(format!("{name} · {details}"))
                    .aria_expanded(expanded)
                    .icon(if expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .small()
                    .ghost()
                    .tooltip(details)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.expanded[index] = !this.expanded[index];
                        cx.notify();
                    })),
            )
            .child(div().flex_1().min_w_0())
            .child(
                div()
                    .id(id(pack, "status"))
                    .test_support()
                    .role(Role::Status)
                    .accessibility_id(id(pack, "status"))
                    .aria_label(format!("{name} · {label}"))
                    .text_sm()
                    .text_color(color)
                    .child(label),
            );
        let mut body = v_flex()
            .w_full()
            .min_w_0()
            .gap_3()
            .p_4()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .child(header)
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_3()
                    .flex_wrap()
                    .child(amount(Label::DownloadSize, resource.download_bytes, cx))
                    .child(amount(Label::OnDisk, resource.installed_bytes, cx))
                    .child(self.actions(pack, resource, status, cx)),
            );
        if let Some(job) = &self.job
            && job.operation == Operation::Acquire(pack)
        {
            let progress = job.progress;
            let percent = progress.map_or(0., |p| p.received as f32 * 100. / p.total.max(1) as f32);
            body = body.child(
                ProgressBar::new(id(pack, "progress"))
                    .small()
                    .accessibility_label(name)
                    .value(percent)
                    .loading(progress.is_none_or(|p| p.stage != Stage::Transfer)),
            );
        }
        if let Some((op, error)) = self.failure
            && op.pack() == Some(pack)
        {
            body = body.child(feedback(
                id(pack, "error"),
                text(cx, labels::failure(error)),
                true,
                cx,
            ));
        }
        if expanded {
            body = body.child(contents(pack, cx));
        }
        if pack == Pack::Korean {
            body = body.child(self.korean_switch(status, cx));
        }
        body
    }
}

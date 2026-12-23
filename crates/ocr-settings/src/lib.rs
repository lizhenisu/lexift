//! On-device OCR preferences and verified package management.
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        spinner::Spinner,
        switch::Switch,
        v_flex,
    },
    *,
};
use lexift_ocr::{Error, LocalOcr, Pack, Resources, Status};
use lexift_ui::{Appearance, Language, ReadingPosition};
mod dialogs;
mod jobs;
mod labels;
mod language;
mod packages;
mod preferences;
mod state;
#[cfg(test)]
mod tests;
use jobs::{Job, Operation};
use labels::{Label, lang, text};
use language::Picker;
use state::Source;
pub use state::{OcrChange, OcrEvent, OcrStatus};

fn note(label: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w_0()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(label.into())
}

fn button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Button {
    let id = id.into();
    let label = label.into();
    Button::new(id.clone())
        .accessibility_id(id)
        .accessibility_label(label.clone())
        .label(label)
}

fn feedback(
    id: impl Into<SharedString>,
    message: &'static str,
    failed: bool,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    h_flex()
        .id(id.clone())
        .test_support()
        .role(Role::Status)
        .accessibility_id(id)
        .aria_label(message)
        .gap_2()
        .text_sm()
        .min_w_0()
        .flex_1()
        .text_color(if failed {
            cx.theme().danger
        } else {
            cx.theme().muted_foreground
        })
        .child(
            Icon::new(if failed {
                IconName::TriangleAlert
            } else {
                IconName::Info
            })
            .small(),
        )
        .child(div().min_w_0().flex_1().child(message))
        .into_any_element()
}

/// One editor per settings window. The host retains this entity while a
/// committed resource operation continues on a different settings page.
pub struct OcrSettings {
    picker: Picker,
    scroll: ReadingPosition,
    expanded: [bool; 2],
    resources: Option<Resources>,
    failure: Option<(Operation, Error)>,
    job: Option<Job>,
    epoch: u64,
    page: u64,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<OcrEvent> for OcrSettings {}

impl OcrSettings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = Picker::new(window, cx);
        let appearance = cx.observe_global_in::<Appearance>(window, |this, window, cx| {
            this.picker.synchronize(window, cx);
            cx.notify();
        });
        let status = cx.observe_global_in::<OcrStatus>(window, |this, window, cx| {
            this.picker.synchronize(window, cx);
            if this.resources.is_none() && this.failure.is_none() && !this.is_busy() {
                this.start(Operation::Inspect, window, cx);
            }
            cx.notify();
        });
        // The host subscribes before the initial inspection announces busy.
        cx.defer_in(window, |this, window, cx| {
            this.start(Operation::Inspect, window, cx)
        });
        Self {
            picker,
            scroll: ReadingPosition::default(),
            expanded: [false; 2],
            resources: None,
            failure: None,
            job: None,
            epoch: 0,
            page: 0,
            _subscriptions: [appearance, status],
        }
    }
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn left_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.page = self.page.wrapping_add(1);
        if !self.is_busy() {
            self.scroll.reset();
        }
        cx.notify();
    }

    fn resources_header(&self, status: &OcrStatus, cx: &mut Context<Self>) -> Div {
        let loading = self
            .job
            .as_ref()
            .is_some_and(|j| matches!(j.operation, Operation::Inspect | Operation::Refresh));
        let refresh = button(
            "ocr-refresh",
            text(
                cx,
                if self.failure.is_some() && self.resources.is_none() {
                    Label::Retry
                } else {
                    Label::Refresh
                },
            ),
        )
        .ghost()
        .small()
        .icon(IconName::RefreshCw)
        .disabled(self.is_busy() || status.capture_busy)
        .on_click(cx.listener(|this, _, window, cx| this.start(Operation::Refresh, window, cx)));
        let mut header = h_flex().w_full().gap_2().child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1()
                .child(text(cx, Label::Resources)),
        );
        if loading {
            header = header.child(Spinner::new().small());
        }
        header.child(refresh)
    }

    fn notice(&self, status: &OcrStatus) -> Option<(Label, bool)> {
        if status.capture_busy {
            return Some((Label::CaptureBusy, false));
        }
        if let Some((op, error)) = self.failure
            && (self.resources.is_none() || op.pack().is_none())
        {
            return Some((labels::failure(error), true));
        }
        let snapshot = self.resources?;
        if snapshot.base.status == Status::PendingRemoval {
            return Some((Label::PendingNote, false));
        }
        if !snapshot.base.ready() {
            return Some((Label::NeedBase, false));
        }
        if !snapshot.korean.ready()
            && (status.language == Some("ko")
                || (status.language == Some("auto") && status.korean_auto))
        {
            return Some((Label::NeedKorean, false));
        }
        None
    }
}

impl Render for OcrSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut column = v_flex()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .pl_1()
            .pr_3()
            .py_1()
            .gap_5();
        if let Some(status) = cx.try_global::<OcrStatus>().cloned() {
            let mut resources = v_flex()
                .w_full()
                .gap_3()
                .min_w_0()
                .child(self.resources_header(&status, cx));
            if let Some((label, failed)) = self.notice(&status) {
                resources = resources.child(feedback("ocr-feedback", text(cx, label), failed, cx));
            }
            if let Some(snapshot) = self.resources {
                for pack in [Pack::Base, Pack::Korean] {
                    resources = resources.child(self.package(pack, snapshot, &status, cx));
                }
            } else if self.is_busy() {
                resources = resources.child(note(text(cx, Label::Checking), cx));
            }
            column = column.child(self.preferences(&status, cx)).child(resources);
        } else {
            column = column.child(feedback(
                "ocr-feedback",
                text(cx, Label::Unavailable),
                true,
                cx,
            ));
        }
        let scroll = self.scroll.before_layout(window);
        v_flex()
            .id("ocr-viewport")
            .role(Role::Group)
            .accessibility_id("ocr-viewport")
            .aria_label(text(cx, Label::Page))
            .size_full()
            .min_h_0()
            .min_w_0()
            .track_scroll(scroll)
            .overflow_y_scroll()
            .vertical_scrollbar(scroll)
            .child(column)
    }
}

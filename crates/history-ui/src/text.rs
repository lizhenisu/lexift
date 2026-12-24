use super::*;
use controls::{alert, button, caption, empty, glyph, icon, window_shell};
use gpui_kit::base::A11yDisabledExt;
use std::{
    ops::Range,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Feedback {
    Copied(EntryId),
    Confirm(EntryId),
    Failure(Failure),
}

impl Feedback {
    fn timer(self) -> usize {
        usize::from(!matches!(self, Self::Copied(_)))
    }
}

pub struct ClipboardHistory {
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    empty_scroll: ScrollHandle,
    pinned: bool,
    pressed: Option<(EntryId, u64)>,
    pending: Option<Request>,
    feedback: Option<Feedback>,
    timers: [Option<Task<()>>; 2],
    until: Option<Instant>,
    controller: Option<AnyEntity>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<ClipboardEvent> for ClipboardHistory {}
impl Focusable for ClipboardHistory {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Drop for ClipboardHistory {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl ClipboardHistory {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        let state = cx.observe_global::<ClipboardStatus>(|this, cx| {
            let current = cx.try_global::<ClipboardStatus>();
            let valid = |id| current.is_some_and(|s| s.snapshot.get(id).is_some());
            if this.pending.as_ref().is_some_and(|r| !valid(r.id)) {
                this.cancel();
            }
            if let Some(Feedback::Copied(id) | Feedback::Confirm(id)) = this.feedback
                && !valid(id)
            {
                this.feedback = None;
                this.until = None;
            }
            cx.notify();
        });
        Self {
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            empty_scroll: ScrollHandle::new(),
            pinned: false,
            pressed: None,
            pending: None,
            feedback: None,
            timers: [None, None],
            until: None,
            controller: None,
            _subscriptions: [appearance, state],
        }
    }
    pub fn pinned(&self) -> bool {
        self.pinned
    }
    pub fn attach(&mut self, controller: AnyEntity) {
        self.controller = Some(controller)
    }
    pub fn controller<T: 'static>(&self) -> Option<Entity<T>> {
        self.controller.clone()?.downcast().ok()
    }
    pub fn cancel(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.cancel.store(true, Ordering::Release);
        }
    }
    fn close(&mut self, cx: &mut Context<Self>) {
        self.cancel();
        self.timers = [None, None];
        self.until = None;
        self.feedback = None;
        cx.emit(ClipboardEvent::Close);
    }
    fn inform(&mut self, feedback: Feedback, cx: &mut Context<Self>) {
        self.feedback = Some(feedback);
        let slot = feedback.timer();
        let mut deadline =
            cx.background_executor().now() + Duration::from_millis([1500, 5000][slot]);
        self.until = Some(deadline);
        // At most one timer per duration. Repeated clicks only extend that
        // deadline. A short receipt never waits for a prior long notice.
        if self.timers[slot].is_none() {
            self.timers[slot] = Some(cx.spawn(async move |view, cx| {
                loop {
                    let delay = deadline.saturating_duration_since(cx.background_executor().now());
                    cx.background_executor().timer(delay).await;
                    let Ok(Some(next)) = view.update(cx, |this, cx| {
                        if this.feedback.is_some_and(|visible| visible.timer() == slot) {
                            if let Some(end) = this.until
                                && end > cx.background_executor().now()
                            {
                                return Some(end);
                            }
                            this.feedback = None;
                            this.until = None;
                            cx.notify();
                        }
                        this.timers[slot] = None;
                        None
                    }) else {
                        break;
                    };
                    deadline = next;
                }
            }));
        }
        cx.notify();
    }
    pub fn complete(
        &mut self,
        request: Request,
        result: Result<(), Failure>,
        cx: &mut Context<Self>,
    ) {
        if !self
            .pending
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(&request.cancel, &p.cancel))
        {
            return;
        }
        self.pending = None;
        if !request.cancel.load(Ordering::Acquire)
            && cx
                .try_global::<ClipboardStatus>()
                .is_some_and(|s| s.snapshot.get(request.id).is_some())
        {
            match result {
                Ok(()) if !request.paste => self.inform(Feedback::Copied(request.id), cx),
                Ok(()) if !self.pinned => self.close(cx),
                Ok(()) => {}
                Err(error) => self.inform(Feedback::Failure(error), cx),
            }
        }
        cx.notify();
    }
    fn authorize(&mut self, id: EntryId, revision: u64, event: &ClickEvent, cx: &App) -> bool {
        if self.pending.is_some() {
            return false;
        }
        let pressed = self.pressed.take();
        if matches!(event, ClickEvent::Mouse(_)) && pressed != Some((id, revision)) {
            return false;
        }
        cx.try_global::<ClipboardStatus>().is_some_and(|s| {
            !s.busy && s.snapshot.revision() == revision && s.snapshot.get(id).is_some()
        })
    }
    fn transfer(
        &mut self,
        id: EntryId,
        revision: u64,
        paste: bool,
        event: &ClickEvent,
        cx: &mut Context<Self>,
    ) {
        if !self.authorize(id, revision, event, cx) {
            return;
        }
        let request = Request {
            id,
            paste,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        self.feedback = None;
        self.until = None;
        self.pending = Some(request.clone());
        cx.emit(ClipboardEvent::Transfer(request));
        cx.notify();
    }
    fn delete(&mut self, id: EntryId, revision: u64, event: &ClickEvent, cx: &mut Context<Self>) {
        if !self.authorize(id, revision, event, cx) {
            return;
        }
        if self.feedback == Some(Feedback::Confirm(id)) {
            self.feedback = None;
            self.until = None;
            cx.emit(ClipboardEvent::Delete(id));
            cx.notify();
        } else {
            self.inform(Feedback::Confirm(id), cx);
        }
    }

    fn header(&self, status: &ClipboardStatus, cx: &mut Context<Self>) -> Div {
        let pin = if self.pinned {
            Label::UnpinWindow
        } else {
            Label::PinWindow
        };
        let state = if status.recording {
            Label::Recording
        } else if status.snapshot.entries().is_empty() && !status.preferences.enabled {
            Label::Off
        } else {
            Label::Paused
        };
        let count = status.snapshot.entries().len();
        let title = Label::Clipboard.get(cx);
        let text = state.get(cx);
        let drag = h_flex()
            .id("clipboard-title")
            .role(Role::Heading)
            .accessibility_id("clipboard-title")
            .aria_label(format!("{title} · {text} · {count}"))
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .pl_4()
            .gap_2()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(ClipboardEvent::Drag)),
            )
            .child(
                icon(IconName::ClipboardList)
                    .size_5()
                    .text_color(cx.theme().primary),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text),
            )
            .child(
                h_flex()
                    .h(px(22.))
                    .px_2()
                    .rounded_full()
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().accent_foreground)
                    .text_xs()
                    .child(count.to_string()),
            );
        h_flex()
            .w_full()
            .h(px(52.))
            .flex_shrink_0()
            .pr_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(drag)
            .child(
                glyph(
                    "clipboard-pin",
                    pin,
                    if self.pinned {
                        IconName::PinOff
                    } else {
                        IconName::Pin
                    },
                    cx,
                )
                .toggled(self.pinned)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pinned = !this.pinned;
                    cx.emit(ClipboardEvent::Pin(this.pinned));
                    cx.notify();
                })),
            )
            .child(
                glyph("clipboard-close", Label::Close, IconName::X, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            )
    }

    fn row(
        &self,
        entry: &clipboard::Entry,
        status: &ClipboardStatus,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = entry.id();
        let revision = status.snapshot.revision();
        let ready = self.pending.is_none() && !status.busy;
        let pending = self.pending.as_ref().filter(|p| p.id == id);
        let deleting = self.feedback == Some(Feedback::Confirm(id));
        let copied = self.feedback == Some(Feedback::Copied(id));
        let text = excerpt(entry.text());
        let paste = row_id("paste", id);
        let mut body = h_flex()
            .id(paste.clone())
            .accessibility_id(paste)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{} · {text}", Label::Paste.get(cx)))
            .flex_1()
            .min_w_0()
            .h_full()
            .px_2()
            .gap_2()
            .rounded(cx.theme().radius);
        if ready {
            body = body
                .cursor_pointer()
                .hover(|s| s.bg(cx.theme().accent))
                .active(|s| s.bg(cx.theme().primary.opacity(0.16)))
                .on_click(
                    cx.listener(move |this, e, _, cx| this.transfer(id, revision, true, e, cx)),
                );
        }
        if pending.is_some_and(|p| p.paste) {
            body = body
                .child(Spinner::new().small())
                .child(Label::Pasting.get(cx));
        } else {
            body = body.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(text),
            );
        }
        let copy_id = row_id("copy", id);
        let mut copy = if pending.is_some_and(|p| !p.paste) {
            Button::new(copy_id.clone())
                .accessibility_id(copy_id)
                .accessibility_label(Label::Copying.get(cx))
                .small()
                .ghost()
                .size_8()
                .child(Spinner::new().small())
        } else if copied {
            glyph(copy_id, Label::Copied, IconName::Check, cx).text_color(cx.theme().primary)
        } else {
            glyph(copy_id, Label::Copy, IconName::Copy, cx)
        };
        copy = copy
            .disabled(!ready)
            .on_click(cx.listener(move |this, e, _, cx| this.transfer(id, revision, false, e, cx)));
        let delete = glyph(
            row_id("delete", id),
            if deleting {
                Label::ConfirmDelete
            } else {
                Label::Delete
            },
            if deleting {
                IconName::Check
            } else {
                IconName::Trash
            },
            cx,
        )
        .text_color(if deleting {
            cx.theme().danger
        } else {
            cx.theme().muted_foreground
        })
        .disabled(!ready)
        .on_click(cx.listener(move |this, e, _, cx| this.delete(id, revision, e, cx)));
        let row = h_flex()
            .id(row_id("row", id))
            .w_full()
            .h_full()
            .min_w_0()
            .p_1()
            .gap_1()
            .bg(cx.theme().background)
            .border_1()
            .border_color(if deleting {
                cx.theme().danger
            } else {
                cx.theme().border
            })
            .rounded(cx.theme().radius_lg)
            .capture_any_mouse_down(
                cx.listener(move |this, _, _, _| this.pressed = Some((id, revision))),
            )
            .child(body.a11y_disabled(!ready))
            .child(copy)
            .child(delete);
        div().w_full().h(px(86.)).px_3().pb_2().child(row)
    }
    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(status) = cx.try_global::<ClipboardStatus>().cloned() else {
            return Vec::new();
        };
        range
            .filter_map(|i| {
                status
                    .snapshot
                    .entries()
                    .get(i)
                    .map(|e| self.row(e, &status, cx))
            })
            .collect()
    }
    fn empty(&self, status: &ClipboardStatus, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        // A failed attempt to clear an unreadable archive does not make its
        // contents empty or authorize recording over them.
        let unreadable = matches!(status.error, Some(Failure::Corrupt | Failure::ClearFailed));
        let enable = !status.preferences.enabled && !unreadable;
        let mut contents = if compact && enable {
            v_flex()
                .w_full()
                .min_w_0()
                .items_center()
                .gap_2()
                .px_3()
                .text_center()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Label::Clipboard.get(cx)),
                )
                .child(controls::description(Label::Consent, true, cx))
        } else if enable {
            empty(
                IconName::ClipboardList,
                Label::Clipboard,
                Label::Consent,
                cx,
            )
        } else if unreadable {
            empty(IconName::Shield, Label::Clipboard, Label::Corrupt, cx)
        } else {
            empty(IconName::ClipboardList, Label::Empty, Label::CopyText, cx)
        };
        if enable {
            contents = contents.child(
                button("clipboard-enable", Label::Enable, cx)
                    .primary()
                    .disabled(status.busy)
                    .on_click(cx.listener(|_, _, _, cx| {
                        if cx
                            .try_global::<ClipboardStatus>()
                            .is_some_and(|s| !s.busy && !s.preferences.enabled)
                        {
                            cx.emit(ClipboardEvent::Enable);
                        }
                    })),
            );
        }
        v_flex()
            .id("clipboard-empty")
            .flex_1()
            .min_h_0()
            .w_full()
            .track_scroll(&self.empty_scroll)
            .overflow_y_scroll()
            .vertical_scrollbar(&self.empty_scroll)
            .child(
                v_flex()
                    .items_center()
                    .justify_center()
                    .min_h_full()
                    .py_3()
                    .w_full()
                    .flex_shrink_0()
                    .child(contents),
            )
            .into_any_element()
    }
    fn footer(&self, narrow: bool, has_rows: bool, cx: &mut Context<Self>) -> Div {
        let name = if narrow {
            Label::ShortPaste
        } else {
            Label::ClickPaste
        };
        let mut settings = glyph(
            "clipboard-settings",
            Label::Settings,
            IconName::Settings,
            cx,
        );
        if !narrow {
            settings = button("clipboard-settings", Label::Settings, cx)
                .ghost()
                .small()
                .icon(icon(IconName::Settings));
        }
        let mut row = h_flex()
            .w_full()
            .gap_2()
            .h_12()
            .px_3()
            .flex_shrink_0()
            .border_t_1()
            .border_color(cx.theme().border);
        if has_rows {
            row = row.child(caption(name.get(cx), cx).flex_1().text_xs());
        } else {
            row = row.child(div().flex_1());
        }
        row.child(
            settings
                .disabled(self.pending.is_some())
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ClipboardEvent::Settings))),
        )
    }
}
fn row_id(verb: &str, id: EntryId) -> SharedString {
    format!("clipboard-{verb}-{}", id.value()).into()
}
fn excerpt(value: &str) -> String {
    let mut chars = value.chars();
    let mut title = String::new();
    for ch in chars.by_ref().take(240) {
        if ch != '\r' {
            title.push(ch);
        }
    }
    if chars.next().is_some() {
        title.push('…');
    }
    title
}

impl Render for ClipboardHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = window.viewport_size().width < px(396.);
        let mut root = window_shell(&self.focus, cx).on_key_down(cx.listener(
            |this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && e.keystroke.modifiers == Modifiers::default() {
                    cx.stop_propagation();
                    this.close(cx);
                }
            },
        ));
        let Some(status) = cx.try_global::<ClipboardStatus>().cloned() else {
            return root.child(alert("clipboard-error", Label::Unavailable, cx));
        };
        root = root.child(self.header(&status, cx));
        let count = status.snapshot.entries().len();
        if count == 0 {
            root = root.child(self.empty(&status, window.viewport_size().height < px(356.), cx));
        } else {
            root = root.child(
                div()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .pt_2()
                    .child(
                        uniform_list(
                            "clipboard-list",
                            count,
                            cx.processor(|this, range, _window, cx| this.rows(range, cx)),
                        )
                        .track_scroll(&self.scroll)
                        .size_full(),
                    )
                    .vertical_scrollbar(&self.scroll),
            );
        }
        let temporary = if let Some(Feedback::Failure(error)) = self.feedback {
            Some(error)
        } else {
            None
        };
        // Persistent errors must reserve their own space. An undismissable
        // overlay could hide the exact row or switch needed to retry.
        if temporary.is_none()
            && let Some(error) = status.error.filter(|e| *e != Failure::Corrupt || count > 0)
        {
            let message = if narrow && error == Failure::DeleteFailed {
                Label::CompactDeleteFailed
            } else {
                error.label()
            };
            root = root.child(h_flex().w_full().px_3().py_2().flex_shrink_0().child(alert(
                "clipboard-error",
                message,
                cx,
            )));
        }
        let mut shell = root.child(self.footer(narrow, count > 0, cx));
        if let Some(error) = temporary {
            let banner = h_flex()
                .id("clipboard-banner")
                .absolute()
                .bottom(px(56.))
                .left_3()
                .right_3()
                .p_2()
                .gap_1()
                .rounded(cx.theme().radius_lg)
                .bg(cx.theme().background)
                .border_1()
                .border_color(cx.theme().border)
                .occlude()
                .child(alert("clipboard-error", error.label(), cx));
            shell = shell.child(banner.child(
                glyph("clipboard-dismiss", Label::Dismiss, IconName::X, cx).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.feedback = None;
                        this.until = None;
                        cx.notify();
                    },
                )),
            ));
        }
        shell
    }
}

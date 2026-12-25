use super::*;
use document::Selection;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Copy as CopyAction, Cut, Paste, SelectAll, Textarea},
        spinner::Spinner,
        v_flex,
    },
};

// Header, toolbar and borders stay in place while copy feedback appears.
// Reserve one line for the receipt so a long document keeps the same scroll
// extent and the last selected character does not move as the receipt fades.
const CHROME: f32 = 108.;
const RECEIPT: f32 = 24.;
const TEXT_PADDING: f32 = 20.;

fn glyph(icon: IconName) -> Icon {
    Icon::default().path(icon.path()).size_4()
}
fn icon_button(id: &'static str, label: Label, icon: IconName, cx: &App) -> Button {
    let name = label.get(cx);
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(name)
        .small()
        .ghost()
        .size_8()
        .icon(glyph(icon))
        .tooltip(name)
}

fn button(id: &'static str, label: Label, cx: &App) -> Button {
    let name = label.get(cx);
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(name)
        .small()
        .h_8()
        .px_3()
        .label(name)
}

fn busy(cx: &App) -> impl IntoElement {
    let label = Label::Working.get(cx);
    h_flex()
        .id("ocr-pending")
        .test_support()
        .role(Role::Status)
        .accessibility_id("ocr-pending")
        .aria_label(label)
        .gap_3()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(Spinner::new().color(cx.theme().primary))
        .child(label)
}

/// Short, passive task indicator for hosts that will display their own result.
pub struct OcrProgress {
    focus: FocusHandle,
    controller: Option<AnyEntity>,
    _appearance: Subscription,
}
impl EventEmitter<Event> for OcrProgress {}
impl Focusable for OcrProgress {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl OcrProgress {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            controller: None,
            _appearance: cx.observe_global::<Appearance>(|_, cx| cx.notify()),
        }
    }
    pub fn attach(&mut self, controller: AnyEntity) {
        self.controller = Some(controller);
    }
    pub fn controller<T: 'static>(&self) -> Option<Entity<T>> {
        self.controller.clone()?.downcast().ok()
    }
}

impl Render for OcrProgress {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("ocr-progress")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape"
                    && event.keystroke.modifiers == Default::default()
                {
                    cx.stop_propagation();
                    cx.emit(Event::Close);
                }
            }))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .pl_4()
            .pr_3()
            .gap_2()
            .justify_between()
            .child(busy(cx))
            .child(
                icon_button("ocr-cancel", Label::Cancel, IconName::X, cx)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
    }
}

impl OcrResult {
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let title = Label::Title.get(cx);
        h_flex()
            .w_full()
            .h_12()
            .px_3()
            .gap_1()
            .flex_shrink_0()
            .child(
                h_flex()
                    .id("ocr-title")
                    .role(Role::Heading)
                    .accessibility_id("ocr-title")
                    .aria_label(title)
                    .flex_1()
                    .h_full()
                    .pl_2()
                    .gap_2()
                    .child(
                        glyph(IconName::ScanText)
                            .size_5()
                            .text_color(cx.theme().primary),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.emit(Event::Drag)),
                    ),
            )
            .child(
                icon_button("ocr-settings", Label::Settings, IconName::Settings, cx)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Settings))),
            )
            .child(
                icon_button("ocr-close", Label::Close, IconName::X, cx)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
    }

    fn pending(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_4()
            .items_center()
            .justify_center()
            .pb_4()
            .child(busy(cx))
            .child(
                button("ocr-cancel", Label::Cancel, cx)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
    }

    fn error(&self, error: Error, cx: &mut Context<Self>) -> Div {
        let message = words::explain(error, cx);
        let resource = matches!(
            error,
            Error::Required(_)
                | Error::Integrity
                | Error::Model
                | Error::Incompatible
                | Error::Language
                | Error::Storage
                | Error::UnsafePath
                | Error::PendingRemoval
        );
        let mut actions = h_flex().gap_2();
        if resource {
            actions = actions.child(
                button("ocr-configure", Label::Settings, cx)
                    .outline()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Settings))),
            );
        }
        if self.retryable {
            actions = actions.child(
                button("ocr-retry", Label::Retry, cx)
                    .primary()
                    .icon(glyph(IconName::RefreshCw))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.retryable && this.phase == Phase::Failed(error) {
                            cx.emit(Event::Retry);
                        }
                    })),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_4()
            .items_center()
            .justify_center()
            .px_5()
            .pb_4()
            .child(
                v_flex()
                    .id("ocr-error")
                    .test_support()
                    .role(Role::Alert)
                    .accessibility_id("ocr-error")
                    .aria_label(message)
                    .gap_3()
                    .w_full()
                    .items_center()
                    .child(
                        glyph(if error == Error::NoText {
                            IconName::SearchX
                        } else {
                            IconName::CircleAlert
                        })
                        .size_6()
                        .text_color(cx.theme().warning),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .whitespace_normal()
                            .child(message),
                    ),
            )
            .child(actions)
    }

    fn feedback(&self, receipt: CopyFeedback, cx: &App) -> AnyElement {
        let label = match receipt {
            CopyFeedback::Copied => Label::Copied,
            CopyFeedback::ClipboardChanged => Label::ClipboardChanged,
            CopyFeedback::Failed => Label::FailedCopy,
        }
        .get(cx);
        let success = receipt == CopyFeedback::Copied;
        h_flex()
            .id("ocr-feedback")
            .test_support()
            .role(Role::Status)
            .accessibility_id("ocr-feedback")
            .aria_label(label)
            .h(px(RECEIPT))
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .text_sm()
            .text_color(if success {
                cx.theme().primary
            } else {
                cx.theme().danger
            })
            .child(glyph(if success {
                IconName::Check
            } else {
                IconName::CircleAlert
            }))
            .child(label)
            .into_any_element()
    }

    fn toolbar(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let selection = self.selected != Selection::Empty;
        let copying = self.copying();
        let full = button("ocr-copy-all", Label::CopyAll, cx).primary();
        let full = if compact && selection {
            full.px_2()
        } else {
            full.icon(glyph(IconName::Copy))
        };
        let mut row = h_flex()
            .h(rems(3.5))
            .w_full()
            .px_4()
            .flex_shrink_0()
            .gap_2()
            .child(
                full.disabled(copying)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_all(cx))),
            );
        if selection {
            let control = if compact {
                icon_button(
                    "ocr-copy-selection",
                    Label::CopySelection,
                    IconName::Clipboard,
                    cx,
                )
            } else {
                button("ocr-copy-selection", Label::CopySelection, cx).ghost()
            };
            row = row.child(
                control
                    .disabled(copying)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_selection(cx))),
            );
        }
        let label = if selection {
            Label::TranslateSelection
        } else {
            Label::Translate
        };
        let translate = button("ocr-translate", label, cx)
            .outline()
            .disabled(self.selected == Selection::Whitespace);
        let translate = if compact && selection {
            translate.px_2()
        } else {
            translate.icon(glyph(IconName::Languages))
        };
        row.child(div().flex_1().min_w_0())
            .child(translate.on_click(cx.listener(|this, _, _, cx| {
                if this.translation_text(cx).is_some() {
                    cx.emit(Event::Translate);
                }
            })))
    }

    fn document(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let size = window.viewport_size();
        if size.width.as_f32() != self.last_width {
            self.last_width = size.width.as_f32();
            let revision = self.revision();
            let width = size.width;
            let owner = cx.weak_entity();
            // The first hidden frame still has GPUI's provisional geometry.
            // Never classify that size as the user's manual resize.
            window.on_next_frame(move |window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    if this.revision() != revision || this.phase != Phase::Ready {
                        return;
                    }
                    if window.viewport_size().width != width {
                        cx.notify();
                        return;
                    }
                    let input = this.input.read(cx);
                    let lines = input.display_map().display_row_count().min(80);
                    let height = input.line_height().map_or(20., |h| h.as_f32()).max(18.);
                    let requested = (CHROME + RECEIPT + TEXT_PADDING + height * lines as f32)
                        .ceil()
                        .clamp(HEIGHT as f32, 720.) as i32;
                    if this.last_height != requested {
                        this.last_height = requested;
                        cx.emit(Event::Resize(requested));
                    }
                });
            });
        }
        let height = (size.height.as_f32() - CHROME - RECEIPT).max(64.);
        let field = self.input.downgrade();
        let area = v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div().px_4().min_w_0().h(px(height)).child(
                    Textarea::new(&self.input)
                        .readonly(true)
                        .appearance(false)
                        .bordered(false)
                        .h(px(height))
                        .w_full()
                        .aria_label(Label::Body.get(cx))
                        .accessibility_id("ocr-text")
                        .context_menu(move |menu, _, cx| {
                            menu.menu_with_disabled(
                                Label::CopySelection.get(cx),
                                field.upgrade().is_none_or(|field| {
                                    Selection::read(field.read(cx)) == Selection::Empty
                                }),
                                Box::new(CopyAction),
                            )
                            .menu(Label::SelectAll.get(cx), Box::new(SelectAll))
                        }),
                ),
            );
        let receipt = self.feedback.map_or_else(
            || div().flex_shrink_0().h(px(RECEIPT)).into_any_element(),
            |feedback| self.feedback(feedback, cx),
        );
        area.child(receipt)
            .child(self.toolbar(size.width.as_f32() < 528., cx))
    }
}

impl Render for OcrResult {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.phase {
            Phase::Working => self.pending(cx),
            Phase::Failed(issue) => self.error(issue, cx),
            Phase::Ready => self.document(window, cx),
        };
        v_flex()
            .id("ocr-result")
            .role(Role::Group)
            .aria_label(Label::Title.get(cx))
            .accessibility_id("ocr-result")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .text_sm()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .capture_action(cx.listener(|this, _: &CopyAction, _, cx| {
                cx.stop_propagation();
                this.copy_selection(cx);
            }))
            .capture_action(|_: &Cut, _, cx| cx.stop_propagation())
            .capture_action(|_: &Paste, _, cx| cx.stop_propagation())
            .child(self.header(cx))
            .child(body)
    }
}

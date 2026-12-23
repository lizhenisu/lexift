use super::*;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable,
        button::{Button, ButtonGroup, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::FluentBuilder as _,
};
use lexift_ui::{Appearance, Language};

fn icon(value: IconName) -> Icon {
    Icon::default().path(value.path()).size_4()
}
fn button(id: &'static str, text: impl Into<SharedString>, symbol: IconName) -> Button {
    let text = text.into();
    Button::new(id)
        .ghost()
        .small()
        .h_8()
        .icon(icon(symbol))
        .accessibility_id(id)
        .accessibility_label(text.clone())
        .tooltip(text)
}
fn divider(cx: &App) -> impl IntoElement {
    div()
        .h_5()
        .border_l_1()
        .border_color(cx.theme().border)
        .mx_1()
}
fn audio(mode: AudioMode, lang: Language) -> (&'static str, IconName, &'static str) {
    match mode {
        AudioMode::Silent => (
            "record-silent",
            IconName::MicOff,
            lang.text("无声", "Silent"),
        ),
        AudioMode::System => (
            "record-system",
            IconName::Volume2,
            lang.text("系统声音", "System audio"),
        ),
        AudioMode::Microphone => (
            "record-mic",
            IconName::Mic,
            lang.text("麦克风", "Microphone"),
        ),
        AudioMode::Mixed => (
            "record-mixed",
            IconName::AudioLines,
            lang.text("系统与麦克风", "System + mic"),
        ),
    }
}
fn quality(value: Quality, lang: Language) -> &'static str {
    if value == Quality::High {
        lang.text("高清", "High")
    } else {
        lang.text("标准", "Standard")
    }
}

impl Toolbar {
    fn options(
        &self,
        section: Section,
        lang: Language,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = match section {
            Section::Audio => lang.text("声音", "Audio"),
            Section::Video => lang.text("画质", "Video"),
            Section::Delay => lang.text("倒计时", "Timer"),
        };
        let row = h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(
                button(
                    "record-back",
                    lang.text("返回", "Back"),
                    IconName::ArrowLeft,
                )
                .when(!compact, |back| back.label(name))
                .on_click(cx.listener(|this, _, window, cx| this.section(None, window, cx))),
            )
            .child(divider(cx));
        match section {
            Section::Audio => {
                let modes = [
                    AudioMode::Silent,
                    AudioMode::System,
                    AudioMode::Microphone,
                    AudioMode::Mixed,
                ];
                row.child(
                    ButtonGroup::new("record-audio-options")
                        .small()
                        .flex_1()
                        .min_w_0()
                        .children(modes.map(|mode| {
                            let (id, symbol, text) = audio(mode, lang);
                            // Preserve the natural widths of longer source names, then
                            // distribute the rest. A narrow strip retains every label.
                            Button::new(id)
                                .h_8()
                                .flex_auto()
                                .min_w_0()
                                .label(text)
                                .when(!compact, |b| b.icon(icon(symbol)))
                                .when(compact, |b| b.px_1())
                                .selected(self.presentation.audio == mode)
                                .toggled(self.presentation.audio == mode)
                                .accessibility_id(id)
                                .accessibility_label(text)
                        }))
                        .on_click(cx.listener(move |this, choices: &Vec<usize>, window, cx| {
                            if let Some(&mode) = choices.first().and_then(|&i| modes.get(i)) {
                                this.select(Event::ConfigureAudio(mode), window, cx)
                            }
                        })),
                )
                .into_any_element()
            }
            Section::Video => {
                let video = self.presentation.video;
                let rates = [FrameRate::Fps30, FrameRate::Fps60];
                let qualities = [Quality::Standard, Quality::High];
                row.child(
                    ButtonGroup::new("record-rates")
                        .small()
                        .flex_1()
                        .min_w_0()
                        .children(rates.map(|rate| {
                            let id = if rate == FrameRate::Fps30 {
                                "record-30"
                            } else {
                                "record-60"
                            };
                            let label = format!("{} fps", rate.get());
                            Button::new(id)
                                .h_8()
                                .flex_1()
                                .min_w_0()
                                .selected(video.frame_rate == rate)
                                .toggled(video.frame_rate == rate)
                                .accessibility_id(id)
                                .accessibility_label(label.clone())
                                .label(label)
                        }))
                        .on_click(cx.listener(move |this, choices: &Vec<usize>, window, cx| {
                            if let Some(&frame_rate) = choices.first().and_then(|&i| rates.get(i)) {
                                this.select(
                                    Event::ConfigureVideo(Video {
                                        frame_rate,
                                        ..video
                                    }),
                                    window,
                                    cx,
                                );
                            }
                        })),
                )
                .child(
                    ButtonGroup::new("record-qualities")
                        .small()
                        .flex_1()
                        .min_w_0()
                        .children(qualities.map(|q| {
                            let id = if q == Quality::High {
                                "record-high"
                            } else {
                                "record-standard"
                            };
                            let label = quality(q, lang);
                            Button::new(id)
                                .h_8()
                                .flex_1()
                                .min_w_0()
                                .selected(video.quality == q)
                                .toggled(video.quality == q)
                                .accessibility_id(id)
                                .accessibility_label(label)
                                .label(label)
                        }))
                        .on_click(cx.listener(move |this, choices: &Vec<usize>, window, cx| {
                            if let Some(&quality) = choices.first().and_then(|&i| qualities.get(i))
                            {
                                this.select(
                                    Event::ConfigureVideo(Video { quality, ..video }),
                                    window,
                                    cx,
                                );
                            }
                        })),
                )
                .into_any_element()
            }
            Section::Delay => row
                // The timer opens on the right. Keep its choices near the
                // original pointer, with a generous but bounded hit target.
                .child(h_flex().flex_1().min_w_0().justify_end().gap_2().children(
                    [(3, "delay-3"), (5, "delay-5"), (10, "delay-10")].map(|(delay, id)| {
                        let text = format!("{delay} {}", lang.text("秒", "s"));
                        Button::new(id)
                            .small()
                            .h_8()
                            .flex_1()
                            .min_w_0()
                            .max_w(rems(7.))
                            .label(text.clone())
                            .accessibility_id(id)
                            .accessibility_label(text)
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                // A second release at the former timer button
                                // must not start capturing without a choice.
                                if event.click_count() == 1 {
                                    this.select(Event::StartAfter(delay), window, cx)
                                }
                            }))
                    }),
                ))
                .into_any_element(),
        }
    }

    fn controls(&self, lang: Language, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.presentation;
        let area = format!("{} × {}", p.width, p.height);
        let (ready, running, paused) = (
            p.phase == Phase::Ready,
            p.phase == Phase::Recording,
            p.phase == Phase::Paused,
        );
        let mut row = h_flex().flex_1().min_w_0().gap_1();
        if self.confirm_discard {
            let keep = lang.text("保留", "Keep");
            let discard = lang.text("丢弃", "Discard");
            return row
                .child(lang.text("丢弃未保存的录制？", "Discard this unsaved recording?"))
                .child(div().flex_1())
                .child(
                    button("record-keep", keep, IconName::ArrowLeft)
                        .label(keep)
                        .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
                )
                .child(
                    Button::new("record-discard")
                        .danger()
                        .label(discard)
                        .accessibility_id("record-discard")
                        .accessibility_label(discard)
                        .on_click(
                            cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::DiscardOriginal)),
                        ),
                )
                .into_any_element();
        }
        if p.phase == Phase::PendingSave && p.preview_failed {
            let retry = lang.text("重试预览", "Retry preview");
            let save = lang.text("保存原片", "Save original");
            return row
                .child(icon(IconName::TriangleAlert).text_color(cx.theme().danger))
                .child(lang.text("预览不可用", "Preview unavailable"))
                .child(div().flex_1())
                .child(
                    button("record-retry", retry, IconName::RefreshCw)
                        .label(retry)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::RetryPreview))),
                )
                .child(
                    Button::new("record-save")
                        .primary()
                        .label(save)
                        .accessibility_id("record-save")
                        .accessibility_label(save)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::SaveOriginal))),
                )
                .into_any_element();
        }
        if !ready && !running && !paused {
            let status = match p.phase {
                Phase::PreparingAudio => lang.text("正在检查音源", "Checking audio"),
                Phase::PreparingVideo => lang.text("正在检查画质", "Checking video"),
                Phase::Starting | Phase::Resuming => {
                    lang.text("正在启动录制", "Starting recording")
                }
                Phase::Pausing => lang.text("正在暂停", "Pausing"),
                Phase::PresentingFinalContent | Phase::Finishing => {
                    lang.text("正在完成录制", "Finishing recording")
                }
                Phase::PendingSave => lang.text("正在打开预览", "Opening preview"),
                Phase::Saving => lang.text("正在保存录制", "Saving recording"),
                Phase::Retiring | Phase::Closed => lang.text("正在关闭", "Closing"),
                _ => lang.text("正在准备录制", "Preparing recording"),
            };
            return row
                .id("record-status")
                .test_support()
                .accessibility_id("record-status")
                .justify_center()
                .gap_2()
                .role(Role::Status)
                .aria_label(status)
                .child(gpui_kit::component::spinner::Spinner::new().small())
                .child(status)
                .into_any_element();
        }
        let (_, audio_icon, sound) = audio(p.audio, lang);
        if !ready {
            let status = if running {
                lang.text("录制中", "Recording")
            } else {
                lang.text("已暂停", "Paused")
            };
            let elapsed = time(p.elapsed);
            row = row
                .child(
                    icon(if running {
                        IconName::Circle
                    } else {
                        IconName::Pause
                    })
                    .text_color(if running {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    }),
                )
                .child(
                    div()
                        .id("record-time")
                        .flex_none()
                        .test_support()
                        .accessibility_id("record-time")
                        .role(Role::Status)
                        .aria_label(format!("{status} {elapsed}"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(elapsed),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(status),
                )
                .child(divider(cx));
        }
        if let Some((feedback, _)) = &self.feedback {
            let feedback = feedback.text(lang);
            row = row
                .child(icon(IconName::TriangleAlert).text_color(cx.theme().danger))
                .child(
                    div()
                        .id("record-feedback")
                        .test_support()
                        .accessibility_id("record-feedback")
                        .role(Role::Alert)
                        .aria_label(feedback.clone())
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .child(feedback),
                )
                .when(ready, |r| {
                    r.child(
                        button(
                            "record-audio",
                            lang.text("录制声音", "Record audio"),
                            audio_icon,
                        )
                        .on_click(
                            cx.listener(|this, _, w, cx| this.section(Some(Section::Audio), w, cx)),
                        ),
                    )
                });
        } else if ready {
            let video = format!(
                "{}   {} fps",
                quality(p.video.quality, lang),
                p.video.frame_rate.get()
            );
            row = row
                .when(!compact, |r| {
                    r.child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .px_1()
                            .child(area),
                    )
                    .child(divider(cx))
                })
                .child(
                    button(
                        "record-audio",
                        format!("{}  {sound}", lang.text("录制声音", "Record audio")),
                        audio_icon,
                    )
                    .when(!compact, |b| b.label(sound))
                    .on_click(
                        cx.listener(|this, _, w, cx| this.section(Some(Section::Audio), w, cx)),
                    ),
                )
                .child(
                    button(
                        "record-video",
                        lang.text("视频选项", "Video options"),
                        IconName::Film,
                    )
                    .label(video)
                    .on_click(
                        cx.listener(|this, _, w, cx| this.section(Some(Section::Video), w, cx)),
                    ),
                );
        } else {
            row = row
                .child(icon(audio_icon).text_color(cx.theme().muted_foreground))
                .when(!compact, |r| {
                    r.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(sound),
                    )
                });
        }
        let drawing = if p.drawing {
            lang.text("操作鼠标", "Use pointer")
        } else {
            lang.text("绘制标注", "Draw")
        };
        row = row
            .when(self.feedback.is_none(), |r| r.child(div().flex_1()))
            .child(
                button(
                    "record-drawing",
                    drawing,
                    if p.drawing {
                        IconName::MousePointer2
                    } else {
                        IconName::Pencil
                    },
                )
                .selected(p.drawing)
                .toggled(p.drawing)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.emit(ToolbarEvent::Drawing(!this.presentation.drawing))
                })),
            );
        if ready {
            let title = lang.text("开始录制", "Record");
            row.child(
                button(
                    "record-timer",
                    lang.text("倒计时录制", "Start with timer"),
                    IconName::Timer,
                )
                .disabled(!p.audio_ready)
                .on_click(cx.listener(|this, _, w, cx| this.section(Some(Section::Delay), w, cx))),
            )
            .child(
                Button::new("record-start")
                    .primary()
                    .icon(icon(IconName::Circle))
                    .label(title)
                    .accessibility_id("record-start")
                    .accessibility_label(title)
                    .disabled(!p.audio_ready)
                    .on_click(cx.listener(|this, _, _, cx| this.request(Event::Start, cx))),
            )
            .into_any_element()
        } else {
            let pause = if running {
                lang.text("暂停", "Pause")
            } else {
                lang.text("继续", "Resume")
            };
            let stop = lang.text("完成", "Finish");
            row.child(
                button(
                    "record-pause",
                    pause,
                    if running {
                        IconName::Pause
                    } else {
                        IconName::Play
                    },
                )
                .label(pause)
                .when_some(p.pause.as_ref(), |b, key| {
                    b.tooltip(format!("{pause}  {key}"))
                })
                .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
            )
            .child(
                Button::new("record-finish")
                    .primary()
                    .label(stop)
                    .icon(icon(IconName::Square))
                    .accessibility_id("record-finish")
                    .accessibility_label(stop)
                    .when_some(p.finish.as_ref(), |b, key| {
                        b.tooltip(format!("{stop}  {key}"))
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.request(Event::Finish, cx))),
            )
            .into_any_element()
        }
    }
}

impl Render for Toolbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let compact = window.viewport_size().width < window.rem_size() * 35.;
        let controls = match self.section {
            Some(section) => self.options(section, lang, compact, cx),
            None => self.controls(lang, compact, cx),
        };
        h_flex()
            .size_full()
            .px_2()
            .gap_1()
            .text_sm()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .track_focus(&self.focus)
            .key_context("RecordingToolbar")
            .on_action(cx.listener(|this, _: &Back, window, cx| this.back(window, cx)))
            .on_action(cx.listener(|this, _: &Commit, window, cx| {
                if this.focus.is_focused(window) {
                    this.commit(cx)
                } else {
                    cx.propagate()
                }
            }))
            .child(
                h_flex()
                    .id("record-drag")
                    .test_support()
                    .accessibility_id("record-drag")
                    .role(Role::Group)
                    .aria_label(lang.text("移动录制控制条", "Move recording controls"))
                    .h_full()
                    .px_1()
                    .cursor_grab()
                    .text_color(cx.theme().muted_foreground)
                    .child(icon(IconName::GripVertical))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.emit(ToolbarEvent::Drag)),
                    ),
            )
            .child(controls)
            .when(self.section.is_none() && !self.confirm_discard, |r| {
                r.child(divider(cx)).child(
                    button(
                        "record-cancel",
                        if self.presentation.preview_failed {
                            if self.presentation.phase == Phase::Saving {
                                lang.text("取消保存", "Cancel save")
                            } else {
                                lang.text("关闭", "Close")
                            }
                        } else {
                            lang.text("取消录制", "Cancel recording")
                        },
                        IconName::X,
                    )
                    .disabled(
                        !self.presentation.preview_failed
                            && matches!(
                                self.presentation.phase,
                                Phase::Retiring
                                    | Phase::Closed
                                    | Phase::PendingSave
                                    | Phase::Saving
                            ),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
                )
            })
    }
}

impl Render for Countdown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let label = lang.text("取消", "Cancel");
        let seconds = self.seconds.to_string();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(cx.theme().popover)
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("record-seconds")
                    .test_support()
                    .accessibility_id("record-seconds")
                    .text_3xl()
                    .role(Role::Status)
                    .aria_label(seconds.clone())
                    .text_color(cx.theme().primary)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(seconds),
            )
            .child(
                Button::new("record-delay-cancel")
                    .small()
                    .ghost()
                    .label(label)
                    .accessibility_id("record-delay-cancel")
                    .accessibility_label(label)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::CountdownCancelled))),
            )
    }
}

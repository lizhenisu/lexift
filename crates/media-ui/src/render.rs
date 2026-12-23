use super::*;
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable, TitleBar,
        button::{Button, ButtonVariants},
        h_flex,
        menu::{DropdownMenu, PopupMenuItem},
        spinner::Spinner,
        v_flex,
    },
    prelude::FluentBuilder as _,
};
use interaction::time;
use lexift_media::{ExportStage, Speed};
use lexift_ui::Language;
mod graphics;

fn icon(symbol: I) -> Icon {
    Icon::default().path(symbol.path()).size_4()
}
fn action(id: &'static str, label: impl Into<SharedString>, symbol: I) -> Button {
    let label = label.into();
    Button::new(id)
        .ghost()
        .small()
        .h_8()
        .icon(icon(symbol))
        .accessibility_id(id)
        .accessibility_label(label.clone())
        .tooltip(label)
}
fn title(stage: ExportStage, l: Language) -> &'static str {
    match stage {
        ExportStage::Copying => l.text("正在保存原片", "Saving original"),
        ExportStage::AnalyzingColors => l.text("正在分析 GIF 颜色", "Analyzing GIF colors"),
        ExportStage::EncodingGif => l.text("正在生成 GIF", "Encoding GIF"),
        ExportStage::Transcoding => l.text("正在导出视频", "Encoding video"),
        ExportStage::Finalizing => l.text("正在完成编码", "Finalizing media"),
        ExportStage::Publishing => l.text("正在保存", "Saving"),
    }
}
fn audio(mode: ExportAudio, l: Language) -> (&'static str, I) {
    match mode {
        ExportAudio::Original => (l.text("原声", "Original"), I::Volume2),
        ExportAudio::HalfVolume => (l.text("50% 音量", "50% volume"), I::Volume1),
        ExportAudio::RemoveTrack => (l.text("移除音轨", "Remove audio"), I::VolumeX),
    }
}
fn speed(speed: Speed) -> &'static str {
    match speed {
        Speed::Normal => "1×",
        Speed::OneAndHalf => "1.5×",
        Speed::Double => "2×",
    }
}

impl Editor {
    fn header(&self, l: Language, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let range = self
            .presentation
            .confirmed
            .edit
            .crop
            .unwrap_or(FrameCrop::full(self.info.width, self.info.height));
        let (width, height) = range.size();
        let facts = format!(
            "{width} × {height}    {} fps",
            self.info.video.frame_rate.get()
        );
        let detail = self
            .info
            .interrupted
            .map(|reason| interruption::interruption(reason, l));
        let name = if detail.is_some() {
            l.text("录制已中断", "Recording interrupted")
        } else {
            l.text("录制预览", "Recording preview")
        };
        let row = h_flex()
            .w_full()
            .px_2()
            .gap_2()
            .child(if detail.is_some() {
                icon(I::TriangleAlert).text_color(cx.theme().danger)
            } else {
                icon(I::Clapperboard).text_color(cx.theme().primary)
            })
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .when_some(detail, |r, reason| {
                r.child(
                    div()
                        .id("video-interruption")
                        .test_support()
                        .accessibility_id("video-interruption")
                        .role(Role::Alert)
                        .aria_label(format!("{name} · {reason}"))
                        .min_w_0()
                        .text_xs()
                        .child(reason),
                )
            })
            .when(wide, |r| {
                r.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(facts),
                )
            })
            .child(div().flex_1().min_w_0());
        TitleBar::new().h_10().child(row).into_any_element()
    }
    fn publication(&self, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let mut row = h_flex().gap_2().flex_none();
        if self.saving == SaveState::Idle {
            let save = l.text("另存为", "Save as");
            row = row.child(
                Button::new("video-save")
                    .primary()
                    .small()
                    .h_8()
                    .icon(icon(I::Save))
                    .label(save)
                    .accessibility_id("video-save")
                    .accessibility_label(save)
                    .disabled(!self.can_save())
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            );
        } else {
            let label = match self.saving {
                SaveState::Choosing => l.text("选择保存位置", "Choose destination").to_owned(),
                SaveState::Cancelling => l.text("正在取消", "Cancelling").to_owned(),
                SaveState::Writing(p) => {
                    let label = title(p.stage, l);
                    if p.total > 0 {
                        format!(
                            "{label}  {}%",
                            (100_u128 * u128::from(p.completed) / u128::from(p.total)).min(100)
                        )
                    } else {
                        label.to_owned()
                    }
                }
                SaveState::Idle => unreachable!(),
            };
            row = row
                .child(Spinner::new().small())
                .child(
                    div()
                        .id("video-progress")
                        .test_support()
                        .accessibility_id("video-progress")
                        .role(Role::Status)
                        .aria_label(label.clone())
                        .text_sm()
                        .child(label),
                )
                .child(
                    action(
                        "video-cancel-save",
                        l.text("取消保存", "Cancel export"),
                        I::X,
                    )
                    .disabled(matches!(
                        self.saving,
                        SaveState::Cancelling
                            | SaveState::Writing(ExportProgress {
                                stage: ExportStage::Publishing,
                                ..
                            })
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_export(cx))),
                );
        }
        row.into_any_element()
    }
    fn crop_options(&self, crop: FrameCrop, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let full = FrameCrop::full(self.info.width, self.info.height);
        let (w, h) = crop.size();
        let dimensions = format!("{w} × {h}");
        let label = l.text("画面裁剪尺寸", "Crop size");
        let cancel = l.text("取消", "Cancel");
        let reset = l.text("完整画面", "Full frame");
        let accept = l.text("应用裁剪", "Apply crop");
        h_flex()
            .w_full()
            .gap_2()
            .h_9()
            .flex_none()
            .child(icon(I::Crop).text_color(cx.theme().primary))
            .child(
                div()
                    .id("video-crop-size")
                    .test_support()
                    .accessibility_id("video-crop-size")
                    .role(Role::Status)
                    .aria_label(format!("{label}  {dimensions}"))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(dimensions),
            )
            .child(div().flex_1())
            .child(
                action("video-full", reset, I::Expand)
                    .label(reset)
                    .disabled(crop == full)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.draft = Some(full);
                        cx.notify()
                    })),
            )
            .child(
                action("video-crop-back", cancel, I::X)
                    .label(cancel)
                    .on_click(cx.listener(|this, _, _, cx| this.finish_crop(false, cx))),
            )
            .child(
                Button::new("video-crop-apply")
                    .primary()
                    .small()
                    .h_8()
                    .accessibility_id("video-crop-apply")
                    .accessibility_label(accept)
                    .label(accept)
                    .disabled(self.waiting || self.preview_error.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.finish_crop(true, cx))),
            )
            .into_any_element()
    }
    fn playback(&self, l: Language, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let current = self.presentation.confirmed;
        let fps = self.info.video.frame_rate.get();
        let index = self.displayed().map_or(current.index, |p| p.0);
        let stamp = format!("{} / {}", time(index, fps), time(self.info.frames, fps));
        let paused = !self.current.playing;
        let play = if paused {
            l.text("播放", "Play")
        } else {
            l.text("暂停", "Pause")
        };
        let mute = if !self.has_audio() {
            l.text("没有音轨", "No audio track")
        } else if !self.sound() {
            l.text("已移除音轨", "Audio removed")
        } else if current.muted {
            l.text("开启试听", "Unmute preview")
        } else {
            l.text("试听静音", "Mute preview")
        };
        let blocked = !self.editable();
        let crop = l.text("裁剪画面", "Crop");
        let speed_label = l.text("播放与导出速度", "Playback and export speed");
        let (volume, icon) = if self.has_audio() {
            audio(current.edit.audio, l)
        } else {
            (mute, I::VolumeX)
        };
        let sound_label = l.text("成品声音", "Export audio");
        let owner = cx.weak_entity();
        let volume_owner = owner.clone();
        h_flex()
            .w_full()
            .h_9()
            .flex_none()
            .gap_1()
            .child(
                action("video-play", play, if paused { I::Play } else { I::Pause })
                    .primary()
                    .w_9()
                    .disabled(blocked)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
            )
            .child(
                action(
                    "video-mute",
                    mute,
                    if current.muted || !self.sound() {
                        I::VolumeX
                    } else {
                        I::Volume2
                    },
                )
                .toggled(current.muted)
                .disabled(blocked || !self.sound())
                .on_click(cx.listener(|this, _, _, cx| this.mute(cx))),
            )
            .child(
                div()
                    .id("video-position")
                    .test_support()
                    .accessibility_id("video-position")
                    .role(Role::Status)
                    .aria_label(stamp.clone())
                    .text_sm()
                    .child(stamp),
            )
            .when(self.waiting && !self.current.playing, |r| {
                r.child(Spinner::new().small())
            })
            .child(div().flex_1().min_w_0())
            .child(
                action("video-crop", crop, I::Crop)
                    .when(wide, |b| b.label(crop))
                    .selected(current.edit.crop.is_some())
                    .disabled(blocked || self.info.width < 16 || self.info.height < 16)
                    .on_click(cx.listener(|this, _, _, cx| this.start_crop(cx))),
            )
            .child(
                action("video-speed", speed_label, I::Gauge)
                    .accessibility_label(format!("{speed_label}  {}", speed(current.edit.speed)))
                    .label(speed(current.edit.speed))
                    .disabled(blocked)
                    .dropdown_menu(move |mut menu, _, _| {
                        for rate in [Speed::Normal, Speed::OneAndHalf, Speed::Double] {
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(speed(rate))
                                    .checked(current.edit.speed == rate)
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |this, cx| {
                                            this.commit_edit(
                                                Edit {
                                                    speed: rate,
                                                    ..this.edit()
                                                },
                                                cx,
                                            )
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .child(
                action("video-audio", format!("{sound_label}  {volume}"), icon)
                    .when(wide || !self.has_audio(), |b| b.label(volume))
                    .disabled(blocked || !self.has_audio())
                    .dropdown_menu(move |mut menu, _, _| {
                        for mode in [
                            ExportAudio::Original,
                            ExportAudio::HalfVolume,
                            ExportAudio::RemoveTrack,
                        ] {
                            let owner = volume_owner.clone();
                            let (label, _) = audio(mode, l);
                            menu = menu.item(
                                PopupMenuItem::new(label)
                                    .checked(current.edit.audio == mode)
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |this, cx| {
                                            this.commit_edit(
                                                Edit {
                                                    audio: mode,
                                                    ..this.edit()
                                                },
                                                cx,
                                            )
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .child(self.publication(l, cx))
            .into_any_element()
    }
    fn duration(&self, l: Language, cx: &mut Context<Self>) -> AnyElement {
        let fps = self.info.video.frame_rate.get();
        let r = self.range();
        let end = time(r.end, fps);
        let start = time(r.start, fps);
        let duration = time(
            self.presentation
                .confirmed
                .edit
                .speed
                .output_frames(r.len()),
            fps,
        );
        let reset = l.text("恢复完整时段", "Restore full range");
        let output = l.text("成品时长", "Output");
        let mut row = h_flex().w_full().gap_1().h_8().text_xs().flex_none().child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child(l.text("保留", "Keep")),
        );
        for (id, handle, text, label) in [
            (
                "video-start",
                Handle::Start,
                start,
                l.text("起点", "In point"),
            ),
            ("video-end", Handle::End, end, l.text("终点", "Out point")),
        ] {
            if handle == Handle::End {
                row = row.child(icon(I::ArrowRight).text_color(cx.theme().muted_foreground));
            }
            row = row.child(
                Button::new(id)
                    .ghost()
                    .small()
                    .h_7()
                    .accessibility_id(id)
                    .accessibility_label(format!("{label}  {text}"))
                    .label(text)
                    .tooltip(l.text("左右键逐帧调整", "Use arrow keys to adjust by one frame"))
                    .selected(self.handle == handle)
                    .disabled(!self.editable())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.handle = handle;
                        this.focus.focus(w, cx);
                        this.step(0, cx)
                    })),
            );
        }
        row.child(
            action("video-reset", reset, I::RotateCcw)
                .disabled(!self.editable() || r == Range::full(self.info.frames))
                .on_click(cx.listener(|this, _, w, cx| {
                    this.current.index = 0;
                    this.handle = Handle::Position;
                    this.focus.focus(w, cx);
                    this.commit_edit(
                        Edit {
                            range: Range::full(this.info.frames),
                            ..this.edit()
                        },
                        cx,
                    )
                })),
        )
        .child(div().flex_1().min_w_0())
        .child(div().text_color(cx.theme().muted_foreground).child(output))
        .child(
            div()
                .id("video-duration")
                .test_support()
                .accessibility_id("video-duration")
                .role(Role::Status)
                .aria_label(format!("{output} {duration}"))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().primary)
                .child(duration),
        )
        .into_any_element()
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.global::<Appearance>().language();
        let wide = w.viewport_size().width >= w.rem_size() * 49.;
        let short = w.viewport_size().height < w.rem_size() * 29.;
        let label = l.text("视频画面", "Video frame");
        let stage = div()
            .id("video-stage")
            .test_support()
            .accessibility_id("video-stage")
            .role(Role::Image)
            .aria_label(label)
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .bg(cx.theme().muted)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::stage_down))
            .child(self.screen(cx))
            .when(
                self.picture.is_none() && self.preview_error.is_none(),
                |r| r.child(h_flex().size_full().justify_center().child(Spinner::new())),
            )
            .when(
                self.preview_error.is_some() || self.save_error.is_some(),
                |r| {
                    let retry_preview =
                        self.preview_error.is_some() && self.saving == SaveState::Idle;
                    // A failed preview still permits saving the sealed source.
                    // If that save fails too, surface the newer, actionable error.
                    let issue = match self.save_error {
                        Some(Error::Exists | Error::Stale) => l.text(
                            "保存位置或文件已改变，请重新确认",
                            "Destination changed. Choose the file again.",
                        ),
                        Some(_) => l.text(
                            "保存失败，请更换位置后重试",
                            "Couldn’t save. Try another location.",
                        ),
                        None => l.text(
                            "预览失败，仍可保存录制",
                            "Preview unavailable. You can still save.",
                        ),
                    };
                    let retry = l.text("重试预览", "Retry preview");
                    r.child(
                        h_flex()
                            .absolute()
                            .top_2()
                            .left_2()
                            .py_1()
                            .px_3()
                            .gap_2()
                            .bg(cx.theme().popover)
                            .rounded(cx.theme().radius)
                            .text_sm()
                            .child(
                                div()
                                    .id("video-issue")
                                    .test_support()
                                    .accessibility_id("video-issue")
                                    .role(Role::Alert)
                                    .aria_label(issue)
                                    .child(issue),
                            )
                            .when(retry_preview, |row| {
                                row.child(
                                    action("video-retry", retry, I::RefreshCw)
                                        .label(retry)
                                        .on_click(cx.listener(|this, _, _, cx| this.connect(cx))),
                                )
                            }),
                    )
                },
            );
        let controls = if self.saving != SaveState::Idle {
            h_flex()
                .w_full()
                .justify_end()
                .h_9()
                .child(self.publication(l, cx))
                .into_any_element()
        } else if let Some(draft) = self.draft {
            self.crop_options(draft, l, cx)
        } else {
            self.playback(l, wide, cx)
        };
        let footer = v_flex()
            .flex_none()
            .w_full()
            .px_4()
            .py_2()
            .gap_1()
            .child(controls)
            .when(self.draft.is_none(), |r| {
                r.child(self.timeline(short, cx))
                    .child(self.duration(l, cx))
            });
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .key_context("RecordingEditor")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Close, w, cx| this.escape(w, cx)))
            .on_action(cx.listener(|this, _: &Save, _, cx| this.save(cx)))
            .on_action(cx.listener(|this, _: &Toggle, w, cx| {
                if this.focus.is_focused(w) {
                    this.toggle(cx)
                } else {
                    cx.propagate()
                }
            }))
            .on_action(cx.listener(|this, _: &Mute, _, cx| this.mute(cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Apply, w, cx| {
                if this.focus.is_focused(w) && !this.waiting {
                    this.finish_crop(true, cx)
                } else {
                    cx.propagate()
                }
            }))
            .capture_key_down(cx.listener(|this, _: &KeyDownEvent, w, cx| {
                this.active_drag(w, cx);
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
                if !this.active_drag(w, cx) {
                    return;
                }
                if e.pressed_button == Some(MouseButton::Left) {
                    this.drag_to(e.position, cx)
                } else {
                    this.cancel_drag(cx)
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .child(self.header(l, wide, cx))
            .child(stage)
            .child(footer)
    }
}

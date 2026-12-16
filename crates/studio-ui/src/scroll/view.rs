use super::{Action, *};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::FluentBuilder as _,
};

fn icon(symbol: IconName) -> Icon {
    Icon::default().path(symbol.path()).size_4()
}

#[derive(Clone, Copy)]
enum Choice {
    Action(Action),
    Menu(Menu),
}

fn button(id: &'static str, label: &'static str, image: IconName) -> Button {
    Button::new(id)
        .accessibility_id(id)
        .accessibility_label(label)
        .small()
        .ghost()
        .icon(icon(image))
}

impl Controls {
    fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        match choice {
            Choice::Action(action) => self.act(action, cx),
            Choice::Menu(menu) => self.open(menu, cx),
        }
    }
    fn pointer_action(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        commit: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(start) = self.moving else { return };
        let delta = position - start;
        if commit {
            self.moving = None;
        }
        cx.emit(Action::Move {
            dx: (delta.x.as_f32() * window.scale_factor()).round() as i32,
            dy: (delta.y.as_f32() * window.scale_factor()).round() as i32,
            commit,
        });
    }
    fn movement(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button == Some(MouseButton::Left) {
            if let Some(anchor) = self.grip {
                let delta = event.position - anchor;
                let dx = (delta.x.as_f32() * window.scale_factor()).round() as i32;
                let dy = (delta.y.as_f32() * window.scale_factor()).round() as i32;
                if dx != 0 || dy != 0 {
                    cx.emit(Action::ShiftBar { dx, dy });
                }
            } else {
                self.pointer_action(event.position, window, false, cx);
            }
        } else if let Some(start) = self.moving {
            self.pointer_action(start, window, true, cx);
        }
    }
    fn released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.grip = None;
        self.pointer_action(event.position, window, true, cx);
    }

    fn grip(
        &self,
        range: bool,
        side: Pixels,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, image, label) = if range {
            (
                "capture-scroll-range",
                IconName::Hand,
                lang.text("移动选区", "Move capture area"),
            )
        } else {
            (
                "capture-scroll-drag",
                IconName::GripVertical,
                lang.text("移动工具条", "Move toolbar"),
            )
        };
        div()
            .id(id)
            .role(Role::Group)
            .aria_label(label)
            .accessibility_id(id)
            .cursor_move()
            .size(side)
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .text_color(if range {
                cx.theme().foreground
            } else {
                cx.theme().muted_foreground
            })
            .hover(|d| d.bg(cx.theme().muted))
            .child(icon(image))
            .on_hover(
                cx.listener(move |this, over: &bool, _, cx| this.hint(id, label.into(), *over, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                    this.focus.focus(w, cx);
                    if range && this.state.phase == Phase::Waiting {
                        this.moving = Some(event.position);
                        cx.notify();
                    } else if !range {
                        this.grip = Some(event.position);
                    }
                    cx.stop_propagation();
                }),
            )
            .into_any_element()
    }

    fn hint(&mut self, id: &'static str, label: SharedString, over: bool, cx: &mut Context<Self>) {
        if over {
            self.hover = Some((id, label));
        } else if self
            .hover
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
        {
            self.hover = None;
        }
        cx.notify();
    }

    fn commands(&self, width: f32, lang: Language, cx: &mut Context<Self>) -> Div {
        use super::Action::*;
        use Choice::{Action as Act, Menu as Show};
        use IconName as I;
        let s = self.state;
        let waiting = s.phase == Phase::Waiting;
        let vertical = s.axis == Axis::Vertical;
        let stopped = s.phase == Phase::Paused;
        let auto = s.automatic != Mode::Manual;
        let side = px(((width - 26.) / 13.).clamp(18., 32.));
        let mut row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(self.grip(false, side, lang, cx));
        if waiting {
            row = row.child(self.grip(true, side, lang, cx));
        }
        let border = cx.theme().border;
        let action =
            |id: &'static str, symbol, label: &'static str, key: &'static str, choice: Choice| {
                let enabled = match choice {
                    Act(value) => s.permits(value),
                    Show(Menu::Crop) => s.phase == Phase::Running,
                    Show(_) => s.ready(),
                };
                let primary = matches!(
                    choice,
                    Act(Start { automatic: false } | Finish(Output::Copy) | Resume)
                );
                let selected = match choice {
                    Act(StopAutomatic) => auto,
                    Act(ChangeAxis) => !vertical,
                    _ => false,
                };
                let hint: SharedString = if s.shortcuts && !key.is_empty() {
                    format!("{label}   {key}").into()
                } else {
                    SharedString::from(label)
                };
                button(id, label, symbol)
                    .size(side)
                    .when(primary && enabled, |button| button.primary())
                    .selected(selected)
                    .disabled(!enabled)
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        this.hint(id, hint.clone(), *over, cx)
                    }))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.choose(choice, window, cx)),
                    )
            };
        let clear = if s.entry == EntryMode::StartStopButton {
            (I::Square, lang.text("停止并清空", "Stop and clear"))
        } else {
            (
                I::RotateCcw,
                lang.text("清空并重新采集", "Clear and restart"),
            )
        };
        if waiting {
            row = row.child(action(
                "capture-scroll-start",
                I::Play,
                lang.text("开始采集", "Start capturing"),
                "L",
                Act(Start { automatic: false }),
            ));
        } else {
            row = row.child(action(
                "capture-scroll-clear",
                clear.0,
                clear.1,
                "L",
                Act(Clear { remember: false }),
            ));
        }
        let (direction, change) = if vertical {
            (
                I::ArrowDown,
                lang.text("切换为横向", "Switch to horizontal"),
            )
        } else {
            (I::ArrowRight, lang.text("切换为纵向", "Switch to vertical"))
        };
        row = row
            .child(action(
                "capture-scroll-axis",
                direction,
                change,
                "",
                Act(ChangeAxis),
            ))
            .child(action(
                "capture-scroll-auto",
                I::WandSparkles,
                if auto {
                    lang.text("停止自动滚动", "Stop automatic scrolling")
                } else {
                    lang.text("自动滚动", "Scroll automatically")
                },
                "A",
                Act(s.automatic_action()),
            ));
        if !waiting {
            row = row.child(if stopped {
                action(
                    "capture-scroll-resume",
                    I::Play,
                    lang.text("继续", "Resume"),
                    "",
                    Act(Resume),
                )
            } else {
                action(
                    "capture-scroll-pause",
                    I::Pause,
                    lang.text("暂停", "Pause"),
                    "",
                    Act(Pause),
                )
            });
        }
        let separator = || div().w(px(1.)).h_4().bg(border);
        row.child(separator())
            .child(action(
                "capture-scroll-crop",
                I::Crop,
                lang.text("裁剪", "Trim"),
                "",
                Show(Menu::Crop),
            ))
            .child(action(
                "capture-scroll-edit",
                I::Pencil,
                lang.text("编辑长图", "Edit image"),
                "E",
                Act(Finish(Output::Edit)),
            ))
            .child(action(
                "capture-scroll-ocr",
                I::ScanText,
                lang.text("识别并复制文字", "Recognize and copy text"),
                "Shift+C",
                Act(Finish(Output::Ocr)),
            ))
            .child(separator())
            .child(action(
                "capture-scroll-pin",
                I::Pin,
                lang.text("贴图", "Pin image"),
                "Ctrl+T",
                Act(Finish(Output::Pin)),
            ))
            .child(action(
                "capture-scroll-save",
                I::Save,
                lang.text("保存", "Save"),
                "Ctrl+S",
                Act(Finish(Output::Save)),
            ))
            .child(action(
                "capture-scroll-options",
                I::ChevronDown,
                lang.text("快速保存选项", "Quick save options"),
                "",
                Show(Menu::Save),
            ))
            .child(action(
                "capture-scroll-copy",
                I::Copy,
                lang.text("复制图片", "Copy image"),
                "Ctrl+C",
                Act(Finish(Output::Copy)),
            ))
            .child(action(
                "capture-scroll-close",
                I::X,
                lang.text("退出", "Exit"),
                "Esc",
                Act(Exit),
            ))
    }
    fn menu(&self, lang: Language, cx: &mut Context<Self>) -> Div {
        use Choice::{Action as Act, Menu as Show};
        use IconName as I;
        let s = self.state;
        let item = |id, label, symbol, choice| {
            button(id, label, symbol)
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| this.choose(choice, window, cx)))
        };
        let back = item(
            "capture-scroll-back",
            lang.text("返回", "Back"),
            I::ArrowLeft,
            Show(Menu::Main),
        );
        let row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(back);
        match self.menu {
            Menu::Main => row,
            Menu::Clear(remember) => row
                .child(
                    item(
                        "capture-scroll-remember",
                        lang.text("不再提醒", "Don't ask again"),
                        if remember { I::CircleCheck } else { I::Circle },
                        Show(Menu::Clear(!remember)),
                    )
                    .selected(remember),
                )
                .child(
                    item(
                        "capture-scroll-confirm",
                        lang.text("清空", "Clear"),
                        I::Trash,
                        Act(Action::Clear { remember }),
                    )
                    .danger(),
                ),
            Menu::Save => row
                .child(item(
                    "capture-scroll-directory",
                    lang.text("选择目录", "Choose folder"),
                    I::FolderOpen,
                    Act(Action::Directory),
                ))
                .child(
                    item(
                        "capture-scroll-quick",
                        lang.text("快速保存", "Quick save"),
                        I::SaveAll,
                        Act(Action::Finish(Output::Quick)),
                    )
                    .primary(),
                ),
            Menu::Crop => {
                let (first, last) = match s.axis {
                    Axis::Vertical => (
                        (I::ArrowUp, lang.text("裁上", "Above")),
                        (I::ArrowDown, lang.text("裁下", "Below")),
                    ),
                    Axis::Horizontal => (
                        (I::ArrowLeft, lang.text("裁左", "Left")),
                        (I::ArrowRight, lang.text("裁右", "Right")),
                    ),
                };
                row.child(
                    item(
                        "capture-scroll-above",
                        first.1,
                        first.0,
                        Act(Action::Trim(Trim::Above)),
                    )
                    .disabled(!s.can_trim[0]),
                )
                .child(
                    item(
                        "capture-scroll-below",
                        last.1,
                        last.0,
                        Act(Action::Trim(Trim::Below)),
                    )
                    .disabled(!s.can_trim[1]),
                )
                .child(
                    item(
                        "capture-scroll-reverse",
                        lang.text("回滚裁剪", "Trim on return"),
                        if s.auto_trim {
                            I::CircleCheck
                        } else {
                            I::Circle
                        },
                        Act(Action::AutoTrim(!s.auto_trim)),
                    )
                    .selected(s.auto_trim),
                )
            }
        }
    }
}

impl Render for Controls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Appearance>().language();
        let row = if self.menu == Menu::Main {
            self.commands(window.viewport_size().width.as_f32(), lang, cx)
        } else {
            self.menu(lang, cx)
        };
        let note: SharedString = match self.menu {
            Menu::Clear(_) => lang
                .text("清空已采集的长图？", "Clear the captured image?")
                .into(),
            Menu::Crop => lang
                .text("保留当前画面和固定区域", "Keep this view and fixed edges")
                .into(),
            Menu::Save if self.state.shortcuts => lang
                .text("快速保存  Ctrl+Shift+S", "Quick save  Ctrl+Shift+S")
                .into(),
            _ => self
                .hover
                .as_ref()
                .map(|(_, label)| label.clone())
                .unwrap_or_else(|| self.state.guidance(lang).into()),
        };
        let [w, h] = self.state.dimensions;
        let size = SharedString::from(format!("{w} × {h}"));
        let warning = !matches!(self.state.notice, Notice::Normal | Notice::SavedFolder)
            && self.hover.is_none()
            && self.menu == Menu::Main;
        let status = h_flex()
            .w_full()
            .px_1()
            .items_center()
            .gap_3()
            .text_xs()
            .child(
                div()
                    .id("capture-scroll-size")
                    .accessibility_id("capture-scroll-size")
                    .role(Role::Status)
                    .aria_label(size.clone())
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .child(size),
            )
            .child(
                div()
                    .id("capture-scroll-status")
                    .accessibility_id("capture-scroll-status")
                    .role(Role::Status)
                    .aria_label(note.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if warning {
                        cx.theme().warning
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(note),
            );
        div()
            .size_full()
            .p_1()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::movement))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::released))
            .track_focus(&self.focus)
            .child(
                v_flex()
                    .size_full()
                    .justify_between()
                    .px_2()
                    .py_1p5()
                    .rounded_lg()
                    .bg(cx.theme().popover)
                    .text_color(cx.theme().popover_foreground)
                    .border_1()
                    .border_color(cx.theme().border)
                    .shadow_sm()
                    .child(row)
                    .child(status),
            )
    }
}

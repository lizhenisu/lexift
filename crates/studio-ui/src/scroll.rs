//! One keyboard owner for the duration of scrolling. Passive windows render
//! the physical range and the last accepted viewport without owning input.
mod preview;
mod view;
pub use preview::{Guide, Miniature, Thumbnail};

use gpui_kit::*;
use lexift_capture::long_capture::{Axis, EntryMode, Trim, auto_scroll::Mode};
use lexift_ui::{Appearance, Language};

pub const WIDTH: i32 = 488;
pub const HEIGHT: i32 = 78;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Output {
    Copy,
    Save,
    Quick,
    Pin,
    Edit,
    Ocr,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    ShiftBar { dx: i32, dy: i32 },
    LostFocus,
    Move { dx: i32, dy: i32, commit: bool },
    Start { automatic: bool },
    StopAutomatic,
    Pause,
    Resume,
    ChangeAxis,
    Trim(Trim),
    AutoTrim(bool),
    Clear { remember: bool },
    Finish(Output),
    Directory,
    Exit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Waiting,
    Running,
    Paused,
    Busy,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Notice {
    #[default]
    Normal,
    Lost,
    Limit,
    Uncertain,
    Outside,
    Target,
    Step,
    NoTrim,
    Directory,
    Failed,
    Clipboard,
    Recognition,
    Unavailable,
    Preferences,
    Moved,
    SavedFolder,
}

impl Notice {
    fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Normal => "",
            Self::Lost => lang.text(
                "已暂停，检查屏幕和窗口后继续",
                "Paused. Check the display and windows, then resume.",
            ),
            Self::Limit => lang.text(
                "已达上限，可导出已采集的部分",
                "Limit reached. Export the captured portion.",
            ),
            Self::Uncertain => lang.text(
                "暂未对齐，请滚回已采集的内容",
                "Scroll back to previously captured content to align.",
            ),
            Self::Outside => lang.text(
                "移回选区可继续自动滚动",
                "Move back inside to continue scrolling.",
            ),
            Self::Target => lang.text(
                "未找到原窗口，已停止自动滚动",
                "Window unavailable. Automatic scrolling stopped.",
            ),
            Self::Step => lang.text(
                "无法自动滚动，请手动滚动",
                "Automatic scrolling is unavailable. Scroll manually.",
            ),
            Self::NoTrim => lang.text("当前位置无法裁剪", "Cannot trim at this position."),
            Self::Directory => {
                lang.text("请先选择快速保存目录", "Choose a quick save folder first.")
            }
            Self::Failed => lang.text(
                "未完成，可重试或继续滚动",
                "Could not finish. Retry or resume scrolling.",
            ),
            Self::Clipboard => lang.text(
                "剪贴板已更改或正忙，请重试",
                "Clipboard changed or busy. Try again.",
            ),
            Self::Recognition => {
                lang.text("未识别到文字，请重试", "No text recognized. Try again.")
            }
            Self::Unavailable => lang.text(
                "请启用文字识别并安装资源",
                "Enable text recognition and install its resources.",
            ),
            Self::Preferences => {
                lang.text("设置未保存，请重试", "Could not save settings. Try again.")
            }
            Self::Moved => lang.text(
                "选区必须完整落在屏幕内",
                "Keep the entire capture area on screen.",
            ),
            Self::SavedFolder => lang.text("快速保存目录已更新", "Quick save folder updated."),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct State {
    pub entry: EntryMode,
    pub axis: Axis,
    pub locked: bool,
    pub phase: Phase,
    pub automatic: Mode,
    pub dimensions: [u32; 2],
    pub can_trim: [bool; 2],
    pub auto_trim: bool,
    pub shortcuts: bool,
    pub confirm_clear: bool,
    pub notice: Notice,
}

impl State {
    pub fn ready(self) -> bool {
        matches!(self.phase, Phase::Paused | Phase::Running)
    }
    pub fn permits(self, action: Action) -> bool {
        match action {
            Action::Exit | Action::ShiftBar { .. } | Action::LostFocus => true,
            Action::Move { .. } => self.phase == Phase::Waiting,
            Action::Start { automatic: false } => self.phase == Phase::Waiting,
            Action::Start { automatic: true } => {
                matches!(self.phase, Phase::Waiting | Phase::Running)
                    && self.automatic == Mode::Manual
            }
            Action::StopAutomatic => self.phase == Phase::Running && self.automatic != Mode::Manual,
            Action::Pause => self.phase == Phase::Running,
            Action::Resume => self.phase == Phase::Paused && self.notice != Notice::Limit,
            Action::ChangeAxis => {
                !self.locked && self.phase != Phase::Busy && self.automatic == Mode::Manual
            }
            Action::Trim(_) | Action::AutoTrim(_) => self.phase == Phase::Running,
            Action::Finish(_) | Action::Directory | Action::Clear { .. } => self.ready(),
        }
    }
    fn automatic_action(self) -> Action {
        if self.automatic == Mode::Manual {
            Action::Start { automatic: true }
        } else {
            Action::StopAutomatic
        }
    }
    fn guidance(self, lang: Language) -> &'static str {
        if self.notice != Notice::Normal {
            return self.notice.label(lang);
        }
        match (self.phase, self.automatic, self.axis) {
            (Phase::Busy, _, _) => lang.text("正在处理…", "Working…"),
            (Phase::Waiting, _, _) if self.shortcuts => lang.text(
                "按 L 开始，按 A 自动滚动",
                "L to start · A to scroll automatically",
            ),
            (Phase::Waiting, _, _) => lang.text(
                "移动选区后开始采集",
                "Position the area and start capturing",
            ),
            (Phase::Paused, _, _) => lang.text(
                "已暂停，可导出或继续采集",
                "Paused. Export or resume capturing.",
            ),
            (_, Mode::Waiting, _) => lang.text("正在确认滚动窗口…", "Checking the target window…"),
            (_, Mode::Running, _) => lang.text(
                "自动滚动中，移出选区可暂停",
                "Scrolling automatically. Move outside to pause.",
            ),
            (_, _, Axis::Vertical) => lang.text(
                "在选区内向上或向下滚动",
                "Scroll up or down inside the area",
            ),
            (_, _, Axis::Horizontal) => lang.text(
                "在选区内向左或向右滚动",
                "Scroll left or right inside the area",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Menu {
    #[default]
    Main,
    Crop,
    Save,
    Clear(bool),
}

pub struct Controls {
    focus: FocusHandle,
    state: State,
    menu: Menu,
    moving: Option<Point<Pixels>>,
    grip: Option<Point<Pixels>>,
    hover: Option<(&'static str, SharedString)>,
    _activation: Subscription,
}
impl EventEmitter<Action> for Controls {}
impl Focusable for Controls {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Controls {
    pub fn new(state: State, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let activation = cx.observe_window_activation(window, |this, w, cx| {
            if !w.is_window_active() {
                this.grip = None;
                cx.emit(Action::LostFocus);
                if this.moving.take().is_some() {
                    cx.emit(Action::Move {
                        dx: 0,
                        dy: 0,
                        commit: true,
                    });
                }
                this.open(Menu::Main, cx);
            }
        });
        Self {
            focus,
            state,
            menu: Menu::Main,
            moving: None,
            grip: None,
            hover: None,
            _activation: activation,
        }
    }
    pub fn update_state(&mut self, state: State, cx: &mut Context<Self>) {
        if self.state == state {
            return;
        }
        self.state = state;
        if !self.state.ready() || (self.state.phase == Phase::Paused && self.menu == Menu::Crop) {
            self.open(Menu::Main, cx);
        }
        cx.notify();
    }
    fn open(&mut self, menu: Menu, cx: &mut Context<Self>) {
        if menu != Menu::Main && self.state.permits(Action::StopAutomatic) {
            cx.emit(Action::StopAutomatic);
        }
        self.menu = menu;
        self.hover = None;
        cx.notify();
    }
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if !self.state.permits(action)
            || (self.moving.is_some() || self.grip.is_some()) && action != Action::Exit
        {
            return;
        }
        if matches!(action, Action::Clear { .. })
            && self.state.confirm_clear
            && !matches!(self.menu, Menu::Clear(_))
        {
            self.open(Menu::Clear(false), cx);
            return;
        }
        self.open(Menu::Main, cx);
        cx.emit(action);
    }
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.shortcuts || !window.is_window_active() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let m = event.keystroke.modifiers;
        let action = if m.alt || m.platform {
            return;
        } else if self.menu != Menu::Main {
            match (key.as_str(), self.menu) {
                ("escape", _) => {
                    self.open(Menu::Main, cx);
                    cx.stop_propagation();
                    return;
                }
                ("enter", Menu::Clear(remember)) if !m.control && !m.shift => {
                    Action::Clear { remember }
                }
                ("w", _) if m.control && !m.shift => Action::Exit,
                ("j", Menu::Crop) if !m.control && !m.shift => Action::Trim(Trim::Above),
                ("k", Menu::Crop) if !m.control && !m.shift => Action::Trim(Trim::Below),
                _ => return,
            }
        } else {
            let Some(action) = shortcut(&key, m.control, m.shift, self.state) else {
                return;
            };
            action
        };
        cx.stop_propagation();
        if !event.is_held {
            self.act(action, cx);
        }
    }
}

fn shortcut(key: &str, ctrl: bool, shift: bool, state: State) -> Option<Action> {
    Some(match (key, ctrl, shift) {
        ("escape", false, false) | ("w", true, false) => Action::Exit,
        ("l", false, false) if state.phase == Phase::Waiting => Action::Start { automatic: false },
        ("l", false, false) => Action::Clear { remember: false },
        ("j", false, false) => Action::Trim(Trim::Above),
        ("k", false, false) => Action::Trim(Trim::Below),
        ("a", false, false) => state.automatic_action(),
        ("e", false, false) => Action::Finish(Output::Edit),
        ("c", false, true) => Action::Finish(Output::Ocr),
        ("c", true, false) => Action::Finish(Output::Copy),
        ("t", true, false) => Action::Finish(Output::Pin),
        ("s", true, false) => Action::Finish(Output::Save),
        ("s", true, true) => Action::Finish(Output::Quick),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;

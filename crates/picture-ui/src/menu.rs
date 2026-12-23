//! The same commands back the editor menu and the separately hosted pin menu.
//! Tiny image windows never impose a size constraint on menu content.
use super::*;
use crate::labels::Label as L;
use gpui_kit::{
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    WeakEntity,
    assets::IconName as I,
    base::A11yDisabledExt as _,
    component::{
        ActiveTheme as _, Icon, h_flex,
        list::ListItem,
        menu::{PopupMenu, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use lexift_capture::{Point, Rect};
use lexift_picture::{
    Brightness, Contrast, Opacity, ZOOM_PRESETS, image_color::Action as Tone,
    image_transform::Action as Turn,
};

pub fn pin_menu_bounds(anchor: Point, area: Rect, dpi_scale: f32) -> Rect {
    menu_placement(anchor, area, dpi_scale, 484)
}
pub fn menu_placement(anchor: Point, area: Rect, dpi_scale: f32, logical_height: u32) -> Rect {
    let dpi = if dpi_scale.is_finite() {
        dpi_scale.clamp(0.25, 16.)
    } else {
        1.
    };
    let fit = |pos: i32, min: i32, max: i32, logical: f32| {
        let len = ((logical * dpi).round() as i32).min(max.saturating_sub(min).max(1));
        let gap = (4. * dpi).round() as i32;
        let start = if pos.saturating_add(gap).saturating_add(len) <= max {
            pos.saturating_add(gap)
        } else {
            pos.saturating_sub(len).saturating_sub(gap)
        };
        let start = start.clamp(min, max.saturating_sub(len).max(min));
        (start, start.saturating_add(len))
    };
    let (left, right) = fit(anchor.x, area.left, area.right, 272.);
    let (top, bottom) = fit(anchor.y, area.top, area.bottom, logical_height as f32);
    Rect::new(left, top, right, bottom)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinCommand {
    Freeze,
    CancelRecognition(u64),
    CloseRecognition(u64),
    CancelCopy(u64),
    CloseCopy(u64),
    BeginEdit,
    EndEdit,
    ToggleTools,
    ToggleMarks,
    Close,
    Crop,
    Resize,
    Output(OutputKind),
    Rotate(Turn),
    Color(Tone),
    Window(PinAction),
    History(bool),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinMenuEvent {
    Size(u32),
    Dismiss,
    Choose(PinCommand),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Root,
    QuickSave,
    Zoom,
    Color,
    Brightness,
    Contrast,
    Direction,
    Window,
    Opacity,
}
impl Page {
    fn title(self) -> L {
        match self {
            Self::Root => L::More,
            Self::QuickSave => L::Save,
            Self::Zoom => L::Zoom,
            Self::Color => L::Color,
            Self::Brightness => L::Brightness,
            Self::Contrast => L::Contrast,
            Self::Direction => L::Direction,
            Self::Window => L::WindowSettings,
            Self::Opacity => L::Opacity,
        }
    }
}
#[derive(Clone, Copy)]
enum Target {
    Page(Page),
    Command(PinCommand),
}
#[derive(Clone)]
struct Row {
    id: String,
    text: SharedString,
    symbol: I,
    target: Target,
    checked: bool,
    enabled: bool,
}
impl Row {
    fn new(id: &str, text: impl Into<SharedString>, icon: I, target: Target) -> Self {
        Self {
            id: format!("picture-menu-{id}"),
            text: text.into(),
            symbol: icon,
            target,
            checked: false,
            enabled: true,
        }
    }
    fn active(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    fn available(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}
impl PictureEditor {
    pub fn menu_action(
        &mut self,
        command: PinCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use PinCommand as C;
        if command == C::Close {
            self.request_close(window, cx);
            return;
        }
        if let C::CloseRecognition(request) = command {
            if self.pin.is_some() && self.next_output == request {
                self.request_close(window, cx);
            }
            return;
        }
        if let C::CloseCopy(request) = command {
            if self.passive_state().is_some() && self.next_output == request {
                self.request_close(window, cx);
            }
            return;
        }
        if let C::CancelCopy(request) = command {
            if self.passive_copy() == Some(request) {
                self.stop_output(cx);
                cx.notify();
            }
            return;
        }
        if self.recognizing() {
            match command {
                C::CancelRecognition(id) if self.recognition_request() == Some(id) => {
                    self.stop_output(cx);
                    cx.notify();
                }
                C::Window(
                    action @ (PinAction::Topmost(_)
                    | PinAction::Shadow(_)
                    | PinAction::Preset(_)
                    | PinAction::Fit),
                ) if self.pin.is_some() => {
                    cx.emit(PictureEvent::PinAction(action));
                }
                _ => {}
            }
            return;
        }
        if self.live.is_some() {
            match command {
                C::Freeze => cx.emit(PictureEvent::Freeze),
                C::Window(action) => cx.emit(PictureEvent::PinAction(action)),
                _ => {}
            }
            return;
        }
        if let C::Output(kind) = command
            && kind.recognizes()
        {
            self.request_recognition(kind, window, cx);
            return;
        }
        if self.blocked() || self.confirm_close || self.draft.is_some() || self.edit_input.is_some()
        {
            return;
        }
        if self.passive_state().is_some() && matches!(command, C::Crop | C::Resize) {
            if self.locked() {
                return;
            }
            self.postponed = Some(command);
            cx.emit(PictureEvent::BeginEdit);
            return;
        }
        match command {
            C::BeginEdit if self.passive_state().is_some() => cx.emit(PictureEvent::BeginEdit),
            C::EndEdit if self.editing => cx.emit(PictureEvent::EndEdit),
            C::ToggleTools => self.toggle_tools(cx),
            C::ToggleMarks => {
                if self.pin.is_some() {
                    cx.emit(PictureEvent::PinAction(PinAction::HideMarks(
                        !self.hide_marks,
                    )))
                } else {
                    self.hide_marks = !self.hide_marks;
                    self.request_frame(cx);
                }
            }
            C::Window(action) if self.pin.is_some() => cx.emit(PictureEvent::PinAction(action)),
            C::Output(output) => {
                self.output(output, cx);
            }
            C::Crop => self.start_crop(cx),
            C::Resize => self.start_resize(window, cx),
            C::Rotate(turn) => {
                self.change(Change::Rotate(turn), cx);
            }
            C::Color(tone) => {
                self.change(Change::Color(tone), cx);
            }
            C::History(redo) => self.history(redo, cx),
            _ => {}
        }
    }
    fn menu_rows(&self, page: Page, cx: &App) -> Vec<Row> {
        use PinCommand as C;
        use Target::{Command as Do, Page as Sub};
        let mut rows = Vec::new();
        let item =
            |id: &str, label: L, icon: I, command| Row::new(id, label.get(cx), icon, Do(command));
        let sub =
            |id: &str, page: Page, icon: I| Row::new(id, page.title().get(cx), icon, Sub(page));
        let color = self.document.session().image_color;
        let movable = !self.locked();
        if let Some(request) = self.passive_copy()
            && page == Page::Root
        {
            rows.push(Row::new(
                "cancel-copy",
                cx.global::<Appearance>()
                    .language()
                    .text("取消复制", "Cancel copy"),
                I::Square,
                Do(C::CancelCopy(request)),
            ));
            rows.push(item("close", L::Close, I::X, C::CloseCopy(request)));
            return rows;
        }
        if let Some(request) = self.recognition_request()
            && page == Page::Root
        {
            rows.push(item(
                "cancel-ocr",
                L::StopOcr,
                I::Square,
                C::CancelRecognition(request),
            ));
            if self.pin.is_some() {
                if !self.editing {
                    rows.push(sub("zoom", Page::Zoom, I::ZoomIn).available(movable));
                }
                rows.push(sub("window", Page::Window, I::PanelTop));
            }
            rows.push(item("close", L::Close, I::X, C::CloseRecognition(request)));
            return rows;
        }
        if self.live.is_some() && page == Page::Root {
            let lang = cx.global::<Appearance>().language();
            rows.push(Row::new(
                "freeze",
                lang.text("冻结为普通贴图", "Freeze as image pin"),
                I::Pause,
                Do(C::Freeze),
            ));
            rows.push(sub("zoom", Page::Zoom, I::ZoomIn).available(movable));
            rows.push(sub("window", Page::Window, I::PanelTop));
            rows.push(item(
                "hide",
                L::Hide,
                I::EyeOff,
                C::Window(PinAction::Hidden(true)),
            ));
            rows.push(item("close", L::Close, I::X, C::Close));
            return rows;
        }
        match page {
            Page::QuickSave => {
                let lang = cx.global::<Appearance>().language();
                for (id, text, icon, kind) in [
                    (
                        "quick",
                        lang.text("快速保存 PNG", "Quick save PNG"),
                        I::SaveAll,
                        OutputKind::Quick,
                    ),
                    (
                        "folder",
                        lang.text("更改快速保存目录", "Change quick save folder"),
                        I::FolderOpen,
                        OutputKind::Folder,
                    ),
                ] {
                    if self.output_enabled(kind) {
                        rows.push(Row::new(id, text, icon, Do(C::Output(kind))));
                    }
                }
            }
            Page::Root => {
                if let Some(_pin) = self.pin {
                    rows.push(if self.editing {
                        item("done", L::StopEditing, I::Check, C::EndEdit)
                    } else {
                        item("edit", L::Edit, I::Pencil, C::BeginEdit)
                    });
                } else {
                    rows.push(
                        item("annotate", L::Annotate, I::Pencil, C::ToggleTools).active(self.tools),
                    );
                }
                for (id, label, icon, kind) in [
                    ("copy", L::Copy, I::Copy, OutputKind::Copy),
                    ("save", L::Save, I::Save, OutputKind::Save),
                    ("save-as", L::SaveAs, I::SaveAll, OutputKind::SaveAs),
                    ("ocr", L::Ocr, I::ScanText, OutputKind::Ocr),
                    ("ocr-view", L::ViewText, I::Eye, OutputKind::ViewText),
                    ("pin", L::Pin, I::Pin, OutputKind::Pin),
                ] {
                    if self.output_enabled(kind)
                        && !(self.pin.is_some()
                            && matches!(kind, OutputKind::Pin | OutputKind::SaveAs))
                    {
                        rows.push(item(id, label, icon, C::Output(kind)));
                    }
                }
                if self.pin.is_some() {
                    rows.push(
                        sub("zoom", Page::Zoom, I::ZoomIn).available(movable && !self.editing),
                    );
                }
                rows.push(sub("direction", Page::Direction, I::RotateCw).available(movable));
                rows.push(sub("color", Page::Color, I::Contrast));
                rows.push(item("crop", L::Crop, I::Crop, C::Crop).available(movable));
                rows.push(item("resize", L::Resize, I::Scaling, C::Resize).available(movable));
                if self.document.session().has_content() {
                    rows.push(if self.hide_marks {
                        item("show-marks", L::ShowMarks, I::Eye, C::ToggleMarks)
                    } else {
                        item("hide-marks", L::HideMarks, I::EyeOff, C::ToggleMarks)
                    });
                }
                if self.pin.is_some() {
                    rows.push(sub("window", Page::Window, I::PanelTop));
                    rows.push(
                        item(
                            "hide",
                            L::Hide,
                            I::EyeOff,
                            C::Window(PinAction::Hidden(true)),
                        )
                        .available(!self.editing),
                    );
                    rows.push(item("close", L::Close, I::X, C::Close));
                }
            }
            Page::Direction => {
                for (id, label, symbol, op) in [
                    ("left", L::RotateLeft, I::RotateCcw, Turn::Left),
                    ("right", L::RotateRight, I::RotateCw, Turn::Right),
                    (
                        "horizontal",
                        L::FlipHorizontal,
                        I::FlipHorizontal2,
                        Turn::Horizontal,
                    ),
                    (
                        "vertical",
                        L::FlipVertical,
                        I::FlipVertical2,
                        Turn::Vertical,
                    ),
                ] {
                    rows.push(item(id, label, symbol, C::Rotate(op)).available(movable));
                }
            }
            Page::Color => {
                rows.push(
                    item("gray", L::Grayscale, I::Blend, C::Color(Tone::Grayscale))
                        .active(color.grayscale),
                );
                rows.push(
                    item("invert", L::Invert, I::SunMoon, C::Color(Tone::Invert))
                        .active(color.inverted),
                );
                rows.push(sub("brightness", Page::Brightness, I::Sun));
                rows.push(sub("contrast", Page::Contrast, I::Contrast));
                rows.push(
                    item("reset", L::ResetColor, I::RotateCcw, C::Color(Tone::Reset))
                        .available(color != Default::default()),
                );
            }
            Page::Brightness | Page::Contrast => {
                for (i, step) in Brightness::ALL.into_iter().enumerate() {
                    let n = step.value();
                    let (tone, active) = if page == Page::Brightness {
                        (Tone::Brightness(step), color.brightness == step)
                    } else {
                        let contrast = Contrast::levels()[i];
                        (Tone::Contrast(contrast), color.contrast == contrast)
                    };
                    let label = if n > 0 {
                        format!("+{n}%")
                    } else {
                        format!("{n}%")
                    };
                    rows.push(
                        Row::new(
                            &format!("level-{i}"),
                            label,
                            I::Contrast,
                            Do(C::Color(tone)),
                        )
                        .active(active),
                    );
                }
            }
            Page::Zoom => {
                if let Some(pin) = self.pin_state {
                    let lang = cx.global::<Appearance>().language();
                    for value in ZOOM_PRESETS {
                        let fits = pin.placement.preset(value).is_ok();
                        let label = if fits {
                            format!("{value}%")
                        } else {
                            format!("{value}% · {}", lang.text("超出限制", "Too large"))
                        };
                        rows.push(
                            Row::new(
                                &format!("zoom-{value}"),
                                label,
                                I::ZoomIn,
                                Do(C::Window(PinAction::Preset(value))),
                            )
                            .available(fits && movable && !self.editing)
                            .active((pin.placement.zoom() * 100. - f64::from(value)).abs() < 0.01),
                        );
                    }
                    rows.push(
                        item("fit", L::FitWork, I::Expand, C::Window(PinAction::Fit))
                            .available(movable && !self.editing),
                    );
                }
            }
            Page::Window => {
                if let Some(pin) = self.pin_state {
                    rows.push(
                        item(
                            "topmost",
                            L::Topmost,
                            I::Pin,
                            C::Window(PinAction::Topmost(!pin.topmost)),
                        )
                        .active(pin.topmost),
                    );
                    rows.push(
                        item(
                            "shadow",
                            L::Shadow,
                            I::Layers,
                            C::Window(PinAction::Shadow(!pin.shadow)),
                        )
                        .active(pin.shadow),
                    );
                    if self.recognizing() {
                        return rows;
                    }
                    rows.push(
                        item(
                            "lock",
                            L::Locked,
                            if movable { I::LockOpen } else { I::Lock },
                            C::Window(PinAction::Lock(movable)),
                        )
                        .active(!movable),
                    );
                    rows.push(sub("opacity", Page::Opacity, I::Blend).available(!self.editing));
                    rows.push(
                        item(
                            "passthrough",
                            L::PassThrough,
                            I::MousePointerBan,
                            C::Window(PinAction::Passthrough(true)),
                        )
                        .available(!self.editing),
                    );
                }
            }
            Page::Opacity => {
                if let Some(pin) = self.pin_state {
                    for level in Opacity::ALL {
                        let value = level.percent();
                        rows.push(
                            Row::new(
                                &format!("opacity-{value}"),
                                format!("{value}%"),
                                I::Blend,
                                Do(C::Window(PinAction::Opacity(level))),
                            )
                            .active(pin.policy.opacity == level),
                        );
                    }
                }
            }
        }
        rows
    }
}

pub(super) fn popup(
    mut menu: PopupMenu,
    page: Page,
    owner: WeakEntity<PictureEditor>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(view) = owner.upgrade() else {
        return menu;
    };
    let rows = view.read(cx).menu_rows(page, cx);
    for row in rows {
        let weak = owner.clone();
        match row.target {
            Target::Page(page) => {
                menu = menu.submenu_with_icon(
                    Some(Icon::default().path(row.symbol.path())),
                    row.text,
                    window,
                    cx,
                    move |menu, window, cx| popup(menu, page, weak.clone(), window, cx),
                )
            }
            Target::Command(command) => {
                menu = menu.item(
                    PopupMenuItem::new(row.text)
                        .icon(Icon::default().path(row.symbol.path()))
                        .checked(row.checked)
                        .disabled(!row.enabled)
                        .on_click(move |_, window, cx| {
                            let _ = weak
                                .update(cx, |editor, cx| editor.menu_action(command, window, cx));
                        }),
                );
            }
        }
    }
    menu
}

/// Dedicated menu for non-activating pins. A single pane navigates deeper for
/// each submenu so it still fits adjacent to a small pin at a monitor edge.
pub struct PinMenu {
    copy_request: Option<u64>,
    reading_request: Option<u64>,
    owner: WeakEntity<PictureEditor>,
    focus: FocusHandle,
    page: Page,
    stack: Vec<(Page, usize)>,
    selected: usize,
    scroll: ScrollHandle,
    ended: bool,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<PinMenuEvent> for PinMenu {}
impl Focusable for PinMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl PinMenu {
    fn height(rows: usize, submenu: bool) -> u32 {
        16 + (rows as u32) * 34 + if submenu { 36 } else { 0 }
    }
    pub fn preferred_height(owner: &PictureEditor, cx: &App) -> u32 {
        Self::height(owner.menu_rows(Page::Root, cx).len(), false)
    }
    fn resize(&self, cx: &mut Context<Self>) {
        cx.emit(PinMenuEvent::Size(Self::height(
            self.rows(cx).len(),
            !self.stack.is_empty(),
        )));
    }
    pub fn new(owner: Entity<PictureEditor>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let blur = cx.observe_window_activation(window, |this, w, cx| {
            if !w.is_window_active() {
                this.end(PinMenuEvent::Dismiss, cx)
            }
        });
        let lost = cx.observe_release(&owner, |this, _, cx| this.end(PinMenuEvent::Dismiss, cx));
        let appearance = cx.observe_global::<Appearance>(|_, cx| cx.notify());
        let mut subscriptions = vec![blur, lost, appearance];
        // The first row changes from Cancel to Edit. A completion or
        // preference change must never reinterpret a stationary pointer.
        let reading = owner.read(cx).recognition_request();
        let copying = owner.read(cx).passive_copy();
        let available = owner.read(cx).output_enabled(OutputKind::Ocr);
        subscriptions.push(cx.observe(&owner, move |this, view, cx| {
            let editor = view.read(cx);
            if editor.recognition_request() != reading
                || editor.passive_copy() != copying
                || editor.output_enabled(OutputKind::Ocr) != available
            {
                this.end(PinMenuEvent::Dismiss, cx);
            }
        }));
        let mut result = Self {
            owner: owner.downgrade(),
            copy_request: copying,
            reading_request: reading,
            focus: cx.focus_handle(),
            page: Page::Root,
            stack: Vec::with_capacity(3),
            selected: 0,
            scroll: ScrollHandle::new(),
            ended: false,
            _subscriptions: subscriptions,
        };
        result.selected = result
            .rows(cx)
            .iter()
            .position(|r| r.enabled)
            .unwrap_or_default();
        result
    }
    fn rows(&self, cx: &App) -> Vec<Row> {
        self.owner
            .upgrade()
            .map(|view| view.read(cx).menu_rows(self.page, cx))
            .unwrap_or_default()
    }
    fn end(&mut self, action: PinMenuEvent, cx: &mut Context<Self>) {
        if !self.ended {
            self.ended = true;
            cx.emit(action);
            // An overloaded desktop inbox can delay or reject the command.
            // Revoke publication on this input turn. The regular menu event
            // still restores focus and closes the pin when requested.
            let (request, reading) =
                match action {
                    PinMenuEvent::Choose(
                        PinCommand::CancelCopy(id) | PinCommand::CloseCopy(id),
                    ) if self.copy_request == Some(id) => (id, false),
                    PinMenuEvent::Choose(
                        PinCommand::CancelRecognition(id) | PinCommand::CloseRecognition(id),
                    ) if self.reading_request == Some(id) => (id, true),
                    _ => return,
                };
            if let Some(owner) = self.owner.upgrade() {
                owner.update(cx, |editor, cx| {
                    let active = if reading {
                        editor.recognition_request()
                    } else {
                        editor.passive_copy()
                    };
                    if active == Some(request) {
                        editor.stop_output(cx);
                        cx.notify();
                    }
                });
            }
        }
    }
    fn choose(&mut self, index: usize, enter_only: bool, cx: &mut Context<Self>) {
        if self.ended {
            return;
        }
        if self.owner.upgrade().is_none_or(|owner| {
            let e = owner.read(cx);
            e.passive_copy() != self.copy_request || e.recognition_request() != self.reading_request
        }) {
            self.end(PinMenuEvent::Dismiss, cx);
            return;
        }
        let rows = self.rows(cx);
        let Some(row) = rows.get(index).filter(|row| row.enabled) else {
            return;
        };
        match row.target {
            Target::Page(next) => {
                self.stack.push((self.page, index));
                self.page = next;
                self.selected = self
                    .rows(cx)
                    .iter()
                    .position(|r| r.enabled)
                    .unwrap_or_default();
                self.scroll.scroll_to_item(self.selected);
                self.resize(cx);
                cx.notify();
            }
            Target::Command(command) if !enter_only => self.end(PinMenuEvent::Choose(command), cx),
            _ => {}
        }
    }
    fn back(&mut self, cx: &mut Context<Self>) {
        if let Some((page, index)) = self.stack.pop() {
            self.page = page;
            self.selected = index;
            self.scroll.scroll_to_item(index);
            self.resize(cx);
            cx.notify();
        } else {
            self.end(PinMenuEvent::Dismiss, cx)
        }
    }
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.ended {
            return;
        }
        let key = event.keystroke.key.as_str();
        match key {
            "escape" | "left" => self.back(cx),
            "right" | "enter" | "space" => self.choose(self.selected, key == "right", cx),
            "up" | "down" | "home" | "end" => {
                let rows = self.rows(cx);
                let n = rows.len();
                if n == 0 {
                    return;
                }
                let forward = matches!(key, "down" | "home");
                let mut index = match key {
                    "home" => n - 1,
                    "end" => 0,
                    _ => self.selected,
                };
                for _ in 0..n {
                    index = if forward {
                        (index + 1) % n
                    } else {
                        (index + n - 1) % n
                    };
                    if rows[index].enabled {
                        self.selected = index;
                        self.scroll.scroll_to_item(index);
                        break;
                    }
                }
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}
impl Render for PinMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows(cx);
        let page = self.page;
        let mut menu = v_flex()
            .id("pin-menu")
            .test_support()
            .accessibility_id("pin-menu")
            .role(Role::Menu)
            .aria_label(page.title().get(cx))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .p_1p5()
            .gap_1()
            .text_sm();
        if let Some((parent, _)) = self.stack.last() {
            let back = format!("{} · {}", L::Back.get(cx), parent.title().get(cx));
            menu = menu.child(
                ListItem::new("pin-menu-back")
                    .h(px(32.))
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx)))
                    .role(Role::MenuItem)
                    .accessibility_id("pin-menu-back")
                    .accessibility_label(back)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::default().path(I::ChevronLeft.path()).size_4())
                            .child(page.title().get(cx)),
                    ),
            );
        }
        let foreground = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        menu.child(
            v_flex()
                .id("pin-menu-list")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows.into_iter().enumerate().map(|(index, row)| {
                    let enabled = row.enabled;
                    let is_page = matches!(row.target, Target::Page(_));
                    let selected = index == self.selected;
                    let content = h_flex()
                        .px_2()
                        .w_full()
                        .h_full()
                        .gap_2()
                        .text_color(if enabled { foreground } else { muted })
                        .child(Icon::default().path(row.symbol.path()).size_4())
                        .child(div().min_w_0().flex_1().truncate().child(row.text.clone()))
                        .when(row.checked, |r| {
                            r.child(Icon::default().path(I::Check.path()).size_4())
                        })
                        .when(is_page, |r| {
                            r.child(Icon::default().path(I::ChevronRight.path()).size_4())
                        });
                    if !enabled {
                        // ListItem suppresses disabled clicks but does not set
                        // the AccessKit disabled state. Keep the same insets
                        // and expose a single inert node for assistive tools.
                        return div()
                            .id(row.id.clone())
                            .role(Role::MenuItem)
                            .test_support()
                            .h(px(34.))
                            .w_full()
                            .flex_none()
                            .rounded_md()
                            .py_1()
                            .px_3()
                            .accessibility_id(row.id)
                            .aria_label(row.text)
                            .child(content)
                            .a11y_disabled(true)
                            .into_any_element();
                    }
                    ListItem::new(row.id.clone())
                        .role(Role::MenuItem)
                        .h(px(34.))
                        .w_full()
                        .flex_none()
                        .rounded_md()
                        .selected(selected)
                        .accessibility_id(row.id)
                        .accessibility_label(row.text.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.page == page {
                                this.choose(index, false, cx)
                            }
                        }))
                        .on_mouse_enter(cx.listener(move |this, _, _, cx| {
                            if enabled && this.page == page {
                                this.selected = index;
                                cx.notify();
                            }
                        }))
                        .child(content)
                        .into_any_element()
                })),
        )
    }
}

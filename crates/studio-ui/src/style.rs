//! Rectangle appearance is shared by the frozen views. Each window owns its
//! controls, focus, drag subscriptions and a single bounded preview cache.
use super::*;
use crate::scene::Space;
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Sizable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        slider::{Slider, SliderEvent, SliderState},
        v_flex,
    },
    prelude::FluentBuilder as _,
};
use lexift_capture::{
    decoration::{Decoration, Kind, MAX_STRENGTH, Preference},
    rounding,
};
use std::{cell::Cell, rc::Rc};

mod colour;
mod edges;
mod state;
mod view;
use edges::Shape;
pub use state::State;
use state::{Axis, Page};

pub struct Controls {
    board: Entity<Board>,
    index: usize,
    display: Rect,
    focus: FocusHandle,
    level: Entity<SliderState>,
    light: Entity<SliderState>,
    hex: Entity<InputState>,
    palette: colour::Palette,
    spectrum: Rc<Cell<Bounds<Pixels>>>,
    cache: edges::Cache,
    _events: Vec<Subscription>,
}

impl Controls {
    pub fn new(
        board: Entity<Board>,
        index: usize,
        display: Rect,
        focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let level = cx.new(|_| SliderState::new().min(0.).max(256.).step(1.));
        let light = cx.new(|_| SliderState::new().min(0.).max(100.).step(1.));
        let hex = cx.new(|cx| {
            InputState::new(window, cx)
                .validate(|v, _| v.len() <= 32 && !v.chars().any(char::is_control))
        });
        let listeners = vec![
            cx.observe(&board, |v, board, cx| {
                let b = board.read(cx);
                let key = Shape::new(b).map(|(_, shape)| shape);
                let close = b.host == v.index && b.style.expanded() && !v.visible(b, cx);
                if close {
                    board.update(cx, |b, cx| {
                        b.style.close();
                        cx.notify()
                    });
                    v.palette = colour::Palette::default();
                }
                v.cache.refresh(key, cx);
                cx.notify();
            }),
            cx.subscribe(&level, |v, _, event, cx| {
                let (value, release) = match event {
                    SliderEvent::Change(v) => (v.start(), false),
                    SliderEvent::Release(v) => (v.start(), true),
                };
                v.adjust(value.round() as u32, release, cx)
            }),
            cx.subscribe_in(&light, window, |v, _, event, w, cx| {
                if let SliderEvent::Change(value) = event {
                    v.light_changed(value.start(), w, cx)
                }
            }),
            cx.subscribe_in(&hex, window, |v, field, event, w, cx| match event {
                InputEvent::Change if !field.read(cx).is_composing() => v.hex_changed(w, cx),
                InputEvent::PressEnter { .. } if !field.read(cx).is_composing() => {
                    v.palette.armed = true
                }
                _ => {}
            }),
            cx.on_release(|v, cx| v.cache.retire(cx)),
        ];
        Self {
            board,
            index,
            display,
            focus,
            level,
            light,
            hex,
            palette: Default::default(),
            spectrum: Default::default(),
            cache: Default::default(),
            _events: listeners,
        }
    }

    fn visible(&self, b: &Board, cx: &App) -> bool {
        let selection = &b.selection;
        let canvas = b.canvas.read(cx);
        (b.active() || b.held_refresh().is_some())
            && !b.picking
            && b.multiple.is_none()
            && b.host == self.index
            && b.bars
            && !b.confirm_reset
            && b.menu.is_none()
            && selection.confirmed().is_some()
            && selection.mode() == Mode::Rectangle
            && selection.mask().is_none()
            && !selection.busy()
            && !selection.dragging()
            && selection.adjustment().is_none()
            && canvas.tool() == Tool::Select
            && !canvas.dragging()
            && !canvas.text_editing()
    }

    fn axis(&self, cx: &App) -> Option<(Axis, u32)> {
        let b = self.board.read(cx);
        if self.index != b.host {
            return None;
        }
        match b.style.page {
            Page::Radius => Some((Axis::Radius, rounding::limit(b.selection.confirmed()?))),
            Page::Decoration => Some((Axis::Strength, MAX_STRENGTH.into())),
            _ => None,
        }
    }
    fn sync_level(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((axis, max)) = self.axis(cx) {
            let value = self.board.read(cx).style.value(axis).min(max);
            self.level.update(cx, |slider, cx| {
                slider.set_max(max.max(1) as f32, w, cx);
                slider.set_value(value as f32, w, cx);
            });
        }
    }
    fn show(&mut self, page: Page, toggle: bool, w: &mut Window, cx: &mut Context<Self>) {
        let b = self.board.read(cx);
        if !self.visible(b, cx) || b.style.editing_color() || b.style.drag.is_some() {
            return;
        }
        if !toggle && (b.style.page != Page::Closed || !b.style.enabled) {
            return;
        }
        self.focus.focus(w, cx);
        self.board.update(cx, |b, cx| {
            b.notice = None;
            match page {
                Page::Radius if b.style.page == page => b.style.close(),
                Page::Decoration if toggle => {
                    b.style.enabled = !b.style.enabled;
                    b.style.page = if b.style.enabled { page } else { Page::Closed };
                    b.remember_style(false, cx);
                }
                _ => b.style.page = page,
            }
            cx.notify()
        });
        self.sync_level(w, cx);
    }
    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.palette = colour::Palette::default();
        self.board.update(cx, |b, cx| {
            b.style.close();
            cx.notify()
        });
        self.focus.focus(w, cx);
    }
    fn adjust(&mut self, value: u32, release: bool, cx: &mut Context<Self>) {
        let Some((axis, max)) = self.axis(cx) else {
            return;
        };
        self.board.update(cx, |b, cx| {
            if release {
                b.style.drag = None;
            } else if b.style.drag.is_none() {
                b.style.drag = Some((axis, b.style.value(axis)));
            }
            b.style.set(axis, value.min(max));
            if release && matches!(axis, Axis::Strength) {
                b.remember_style(false, cx)
            }
            cx.notify();
        });
    }
    pub fn key_down(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let b = self.board.read(cx);
        if b.host != self.index || !b.style.expanded() {
            return false;
        }
        let key = e.keystroke.key.as_str();
        if b.style.editing_color() {
            if !self.hex.read(cx).is_composing() {
                match key {
                    "escape" => self.close_colour(false, w, cx),
                    "enter" if !e.is_held => self.palette.armed = true,
                    _ => {}
                }
            }
            return true;
        }
        if key == "escape" {
            self.close(w, cx);
            return true;
        }
        if b.style.drag.is_some() {
            return true;
        }
        if matches!(key, "left" | "right")
            && let Some((axis, max)) = self.axis(cx)
        {
            let value = b.style.value(axis).min(max);
            self.adjust(
                if key == "left" {
                    value.saturating_sub(1)
                } else {
                    value + 1
                },
                true,
                cx,
            );
            self.sync_level(w, cx);
            return true;
        }
        false
    }
    pub fn key_up(&mut self, e: &KeyUpEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let b = self.board.read(cx);
        if b.host != self.index || !b.style.editing_color() {
            return false;
        }
        if e.keystroke.key == "enter"
            && std::mem::take(&mut self.palette.armed)
            && !self.hex.read(cx).is_composing()
        {
            self.close_colour(true, w, cx);
        }
        true
    }
}

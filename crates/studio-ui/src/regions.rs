//! Named physical regions are resolved against the current display layout.
//! They deliberately do not share IDs with numeric capture presets.
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use lexift_capture::{
    Rect,
    presets::{CustomPresets, Edit, LastRegion, Regions},
};
use lexift_ui::{Appearance, Language};

mod view;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Event {
    Drag,
    Cancel,
    Capture(u64),
    Pick(Option<u64>),
    Commit,
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Page {
    Browse,
    Name(Option<u64>),
    Delete(u64),
    Replace(u64),
}

pub struct Library {
    original: Regions,
    pending: Option<Regions>,
    page: Page,
    layout: Vec<Rect>,
    region: Option<LastRegion>,
    selected: Option<u64>,
    name: Entity<InputState>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    failed: bool,
    _events: Subscription,
}

impl EventEmitter<Event> for Library {}
impl Focusable for Library {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Library {
    pub fn new(
        original: Regions,
        layout: Vec<Rect>,
        region: Option<LastRegion>,
        replace: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected = replace.or_else(|| original.entries.first().map(|p| p.id));
        let page = if region.is_none() {
            Page::Browse
        } else if let Some(id) = replace {
            Page::Replace(id)
        } else if original.entries.len() >= CustomPresets::LIMIT {
            Page::Browse
        } else {
            Page::Name(None)
        };
        let name = cx.new(|cx| InputState::new(window, cx));
        let events = cx.subscribe(&name, |this, field, event: &InputEvent, cx| {
            if this.pending.is_some() {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } if !field.read(cx).is_composing() => this.commit(cx),
                InputEvent::Change => {
                    this.failed = false;
                    cx.notify();
                }
                _ => {}
            }
        });
        Self {
            original,
            pending: None,
            page,
            layout,
            region,
            selected,
            name,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            failed: false,
            _events: events,
        }
    }
    pub fn focus_first(&self, w: &mut Window, cx: &mut App) {
        if matches!(self.page, Page::Name(_)) {
            self.name.update(cx, |name, cx| {
                name.focus(w, cx);
                name.select_all(w, cx)
            });
        } else {
            self.focus.focus(w, cx);
        }
    }
    pub fn change(&self) -> Option<(Regions, Regions)> {
        Some((self.original.clone(), self.pending.clone()?))
    }
    pub fn written(&mut self, ok: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.pending.take() else {
            return;
        };
        self.failed = !ok;
        if ok {
            let old = self
                .selected
                .and_then(|id| self.original.entries.iter().position(|p| p.id == id))
                .unwrap_or(0);
            self.original = next;
            self.selected = self
                .original
                .entries
                .get(old.min(self.original.entries.len().saturating_sub(1)))
                .map(|p| p.id);
            self.page = Page::Browse;
        }
        self.focus_first(w, cx);
        cx.notify();
    }
    pub fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() || self.name.read(cx).is_composing() {
            return;
        }
        if self.page == Page::Browse || matches!(self.page, Page::Name(None)) {
            cx.emit(Event::Cancel)
        } else {
            self.navigate(Page::Browse, w, cx);
        }
    }
    fn chosen(&self, id: u64) -> Option<&lexift_capture::presets::Preset> {
        self.original.entries.iter().find(|p| p.id == id)
    }
    fn navigate(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        if let Page::Name(id) = page {
            let name = id
                .and_then(|id| self.chosen(id))
                .map(|p| p.name.clone())
                .unwrap_or_default();
            self.name
                .update(cx, |field, cx| field.set_value(name, w, cx));
        }
        self.page = page;
        self.failed = false;
        self.focus_first(w, cx);
        cx.notify();
    }
    fn edit(&self, cx: &App) -> Option<Edit> {
        let name = || self.name.read(cx).value().trim().to_owned();
        Some(match self.page {
            Page::Name(None) => Edit::Create {
                name: name(),
                region: self.region.clone()?,
            },
            Page::Name(Some(id)) => Edit::Rename { id, name: name() },
            Page::Delete(id) => Edit::Delete { id },
            Page::Replace(id) => Edit::Update {
                id,
                region: self.region.clone()?,
            },
            Page::Browse => return None,
        })
    }
    fn commit(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_some() || self.name.read(cx).is_composing() {
            return;
        }
        let Some(edit) = self.edit(cx) else { return };
        let Ok(next) = self.original.changed(&edit) else {
            return;
        };
        self.pending = Some(next);
        cx.notify();
        cx.emit(Event::Commit);
    }
    fn run(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() || self.page != Page::Browse || self.chosen(id).is_none() {
            return;
        }
        if self.region.is_some() {
            self.navigate(Page::Replace(id), w, cx)
        } else if self.original.resolve(id, &self.layout).is_some() {
            cx.emit(Event::Capture(id))
        } else {
            cx.emit(Event::Pick(Some(id)))
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() || self.name.read(cx).is_composing() {
            return;
        }
        let key = e.keystroke.key.as_str();
        if key == "escape" && !e.is_held {
            self.cancel(w, cx);
        } else if matches!(self.page, Page::Name(_)) {
            return;
        } else if self.page != Page::Browse {
            if key == "enter" && !e.is_held {
                self.commit(cx)
            }
        } else if let Some(id) = self.selected {
            match key {
                "enter" if !e.is_held => self.run(id, w, cx),
                "f2" if self.region.is_none() && !e.is_held => {
                    self.navigate(Page::Name(Some(id)), w, cx)
                }
                "delete" if self.region.is_none() && !e.is_held => {
                    self.navigate(Page::Delete(id), w, cx)
                }
                "home" | "end" | "up" | "down" => {
                    let Some(at) = self.original.entries.iter().position(|p| p.id == id) else {
                        return;
                    };
                    let end = self.original.entries.len() - 1;
                    let next = match key {
                        "home" => 0,
                        "end" => end,
                        "up" => at.saturating_sub(1),
                        _ => end.min(at + 1),
                    };
                    self.selected = Some(self.original.entries[next].id);
                    self.scroll.scroll_to_item(next);
                    cx.notify();
                }
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
    }
}

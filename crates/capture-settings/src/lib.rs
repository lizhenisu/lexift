//! Screenshot preferences. The application owns native dialogs and persistence.

use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Enter, Escape, Input, InputEvent, InputState},
        scroll::ScrollableElement,
        slider::{Slider, SliderEvent, SliderState},
        switch::Switch,
        tab::{Tab, TabBar},
        tooltip::Tooltip,
        v_flex,
    },
    *,
};
use lexift_capture::{
    Mode, filename::Prefix, long_capture::EntryMode, polygon::CornerRadius,
    preferences::Preferences,
};
use lexift_ui::{Appearance, Language, ReadingPosition};
mod labels;
mod picker;
pub mod presets;
mod saving;
#[cfg(test)]
mod tests;
mod view;
use labels::{Label, language, text};
use picker::{Picker, Value};

/// A single persistence request. Keep the prefix and folder out of logs.
#[derive(Clone, Eq, PartialEq)]
pub enum CaptureChange {
    PinCopy(bool),
    AutoSave(bool),
    ChooseDirectory { enable_auto_save: bool },
    Prefix(Prefix),
    PolygonRadius(CornerRadius),
    Entry(EntryMode),
    AutoTrim(bool),
    Shortcuts(bool),
    DefaultMode(Mode),
    AskMode(bool),
    ConfirmSmallPin(bool),
    ConfirmClearLong(bool),
}

#[derive(Clone, Default)]
pub struct CaptureStatus {
    pub saved: Preferences,
    pub busy: Option<CaptureChange>,
    pub error: Option<CaptureChange>,
}
impl Global for CaptureStatus {}

impl CaptureStatus {
    fn accepts(&self, change: &CaptureChange) -> bool {
        if self.busy.is_some() {
            return false;
        }
        let saved = &self.saved;
        match change {
            CaptureChange::PinCopy(v) => saved.pin_copy != *v,
            CaptureChange::AutoSave(v) => {
                saved.auto_save != *v && (!*v || saved.directory.is_some())
            }
            CaptureChange::ChooseDirectory { enable_auto_save } => {
                !*enable_auto_save || (!saved.auto_save && saved.directory.is_none())
            }
            CaptureChange::Prefix(v) => saved.prefix != *v,
            CaptureChange::PolygonRadius(v) => saved.polygon_radius != *v,
            CaptureChange::Entry(v) => saved.entry != *v,
            CaptureChange::AutoTrim(v) => saved.auto_trim != *v,
            CaptureChange::Shortcuts(v) => saved.shortcuts != *v,
            CaptureChange::DefaultMode(v) => saved.mode != *v,
            CaptureChange::AskMode(v) => saved.ask_mode != *v,
            CaptureChange::ConfirmSmallPin(v) => saved.confirm_small_pin != *v,
            CaptureChange::ConfirmClearLong(v) => saved.confirm_clear_long != *v,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Section {
    Saving,
    Selection,
    Scrolling,
}

pub struct CaptureSettings {
    section: Section,
    scroll: ReadingPosition,
    input: Entity<InputState>,
    confirmed: Prefix,
    mode: Picker,
    entry: Picker,
    slider: Entity<SliderState>,
    dispatching: bool,
    _subscriptions: [Subscription; 4],
}
impl EventEmitter<CaptureChange> for CaptureSettings {}

impl CaptureSettings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = cx
            .try_global::<CaptureStatus>()
            .map(|s| s.saved.clone())
            .unwrap_or_default();
        let mode = Picker::new(Value::Region(saved.mode), window, cx);
        let entry = Picker::new(Value::Entry(saved.entry), window, cx);
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(saved.prefix.as_str().to_owned())
                .validate(|raw, _| raw.len() <= 1024)
        });
        let edit = cx.subscribe(&input, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(10.)
                .step(1.)
                .default_value(f32::from(saved.polygon_radius.get()))
        });
        let gesture = cx.subscribe(&slider, |this, _, event, cx| {
            if let SliderEvent::Release(position) = event
                && this.section == Section::Selection
            {
                let value = CornerRadius::new(position.start().round() as u8);
                this.change(CaptureChange::PolygonRadius(value), cx);
            }
            cx.notify();
        });
        let state = cx.observe_global_in::<CaptureStatus>(window, |this, window, cx| {
            this.synchronize(window, cx);
        });
        let appearance = cx.observe_global_in::<Appearance>(window, |this, window, cx| {
            this.sync_pickers(window, cx);
            cx.notify();
        });
        Self {
            section: Section::Saving,
            scroll: ReadingPosition::default(),
            input,
            confirmed: saved.prefix,
            mode,
            entry,
            slider,
            dispatching: false,
            _subscriptions: [edit, gesture, state, appearance],
        }
    }

    pub fn has_draft(&self, cx: &App) -> bool {
        self.input.read(cx).value().as_ref() != self.confirmed.as_str()
    }

    pub fn left_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll.reset();
        self.synchronize(window, cx);
    }

    pub fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.synchronize(window, cx);
        self.restore(self.confirmed.clone(), window, cx);
    }

    fn restore(&mut self, value: Prefix, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.set_value(value.as_str().to_owned(), window, cx)
        });
        cx.notify();
    }

    fn sync_pickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(status) = cx.try_global::<CaptureStatus>() {
            let (mode, entry) = (status.saved.mode, status.saved.entry);
            self.mode.sync(Value::Region(mode), window, cx);
            self.entry.sync(Value::Entry(entry), window, cx);
        }
    }

    fn synchronize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_pickers(window, cx);
        if let Some(status) = cx.try_global::<CaptureStatus>() {
            let radius = match status.busy {
                Some(CaptureChange::PolygonRadius(r)) => r,
                _ => status.saved.polygon_radius,
            };
            let prefix = status.saved.prefix.clone();
            if self.confirmed != prefix {
                let clean = !self.has_draft(cx)
                    || Prefix::parse(&self.input.read(cx).value()).as_ref() == Some(&prefix);
                self.confirmed = prefix;
                if clean {
                    self.restore(self.confirmed.clone(), window, cx);
                }
            }
            self.slider.update(cx, |slider, cx| {
                slider.set_value(f32::from(radius.get()), window, cx)
            });
        }
        cx.notify();
    }

    fn change(&mut self, change: CaptureChange, cx: &mut Context<Self>) {
        if self.dispatching
            || !cx
                .try_global::<CaptureStatus>()
                .is_some_and(|s| s.accepts(&change))
        {
            return;
        }
        // Close the small interval between emitting and the host installing
        // its busy snapshot. This also guards two gestures in one input batch.
        self.dispatching = true;
        cx.emit(change);
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = view.update(cx, |this, _| this.dispatching = false);
        });
        cx.notify();
    }
}

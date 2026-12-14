//! On-screen selection and annotation for a single frozen desktop.
mod frames;
mod input;
#[cfg(test)]
mod tests;
pub use frames::FrameUpdate;
mod scene;
mod surface;
pub use surface::Viewport;
mod targets;
use gpui_kit::*;
use lexift_annotation_ui::{Canvas, Host, Key, Tool};
use lexift_capture::{
    Frozen, Mode, Point as Physical, Rect, RegionDragKeys, RegionNudge, Selection, combine,
    preferences::Preferences,
};
use lexift_commands::{Catalog, Command, CommandId, Intent, RegistrationError};
use lexift_ui::{Appearance, Language};
use std::sync::Arc;
pub use targets::Elements;

pub const SCREENSHOT: CommandId = CommandId::new("capture.screen");
pub const ANNOTATE: CommandId = CommandId::new("capture.annotate");
pub const CUSTOM: CommandId = CommandId::new("capture.custom");

pub fn register(catalog: &mut Catalog) -> Result<(), RegistrationError> {
    catalog.register(
        Command::new(
            SCREENSHOT,
            "截图",
            "Take screenshot",
            "square-dashed",
            Intent::OpenWindow,
        )
        .with_aliases(&[
            "screenshot",
            "capture",
            "snapshot",
            "snip",
            "screen capture",
            "屏幕截图",
            "截图标注",
            "jietu",
            "jt",
        ]),
    )?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Copy,
    Save,
    QuickSave,
    Pin,
    Recognize,
    CopyText,
    Record,
    Scroll,
    Refresh,
    CopyColor,
    CopyPosition,
    Back,
    Options,
    StartCapture,
    OpenImage,
    ClipboardPin,
    Region { newer: bool },
    Frame { newer: bool },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Cancel,
    Focus,
    ChangedDisplay,
    MovePointer { dx: i32, dy: i32 },
    Requested(Action),
    Activate(usize),
    Transparent(bool),
}

#[derive(Default, Clone, Copy)]
pub struct SampleOptions {
    pub rgb: bool,
    pub local: bool,
}

pub struct Scene {
    pub id: u64,
    pub frozen: Frozen,
    pub point: Physical,
    pub layers: Vec<lexift_capture::Layer>,
    pub windows: Vec<lexift_capture::WindowCandidate>,
    pub elements: Option<Arc<dyn Elements>>,
    pub cursor: Option<lexift_capture::Cursor>,
    pub sample: SampleOptions,
}

pub struct Board {
    selection: Selection,
    canvas: Entity<Canvas>,
    targets: targets::Targets,
    pointer: Physical,
    host: usize,
    active: bool,
    done: bool,
    menu: Option<Mode>,
    sample: SampleOptions,
    pub cursor: Option<lexift_capture::Cursor>,
    cursor_visible: bool,
    bars: bool,
    space: bool,
    guides: bool,
    shift_only: bool,
    alt_only: bool,
    displays: lexift_capture::region::DisplaySelection,
    notice: Option<&'static str>,
    _listen: Subscription,
    drawn: Option<(usize, Rect)>,
    scrolling: f32,
    confirm_reset: bool,
    historical: bool,
    deferred: Option<Action>,
    confirm_pin: bool,
    remember_pin: bool,
}
impl EventEmitter<Event> for Board {}

impl Board {
    pub fn new(scene: Scene, prefs: &Preferences, cx: &mut Context<Self>) -> Self {
        let mut selection = Selection::new(&scene.frozen);
        selection.set_layers(scene.layers);
        selection.set_radius(prefs.polygon_radius.get());
        selection.set_mode(prefs.mode);
        let canvas = cx.new(|cx| Canvas::new(scene.frozen.monitors(), Host::Screenshot, cx));
        canvas.update(cx, |c, cx| c.replace_source(Some(scene.frozen.clone()), cx));
        let listen = cx.subscribe(
            &canvas,
            |_, _, _: &lexift_annotation_ui::CanvasEvent, cx| cx.notify(),
        );
        let host = scene
            .frozen
            .frames()
            .iter()
            .position(|f| f.bounds().contains(scene.point))
            .unwrap_or(0);
        let targets = targets::Targets::new(
            scene.id,
            scene.windows,
            scene.elements,
            scene.frozen.bounds(),
        );
        Self {
            selection,
            canvas,
            targets,
            pointer: scene.point,
            host,
            active: false,
            done: false,
            menu: None,
            sample: scene.sample,
            cursor: scene.cursor,
            cursor_visible: false,
            bars: true,
            space: false,
            guides: false,
            shift_only: false,
            alt_only: false,
            displays: Default::default(),
            notice: None,
            _listen: listen,
            drawn: None,
            scrolling: 0.,
            confirm_reset: false,
            historical: false,
            deferred: None,
            confirm_pin: prefs.confirm_small_pin,
            remember_pin: false,
        }
    }
    pub fn arm(&mut self, cx: &mut Context<Self>) {
        self.active = true;
        self.inspect(cx);
        cx.notify();
    }
    pub fn active(&self) -> bool {
        self.active && !self.done
    }
    pub fn host(&self) -> usize {
        self.host
    }
    pub fn sample_options(&self) -> SampleOptions {
        self.sample
    }
    pub fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }
    pub fn restore(
        &mut self,
        bounds: Rect,
        mask: Option<Arc<lexift_capture::Mask>>,
        mode: Mode,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.active()
            || self.canvas.read(cx).dragging()
            || !self.selection.restore(bounds, mask, mode)
        {
            return false;
        }
        self.targets.invalidate();
        self.bars = true;
        self.notice = None;
        cx.notify();
        true
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    pub fn canvas(&self) -> &Entity<Canvas> {
        &self.canvas
    }
    pub fn export_snapshot(&self, pin: bool, cx: &App) -> lexift_annotation::Session {
        self.canvas.read(cx).editor().export_snapshot(pin)
    }
    pub fn pointer(&self) -> Physical {
        self.pointer
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.done {
            self.done = true;
            self.selection.cancel_output();
            cx.emit(Event::Cancel);
        }
    }
    pub fn note(&mut self, zh: &'static str, en: &'static str, cx: &mut Context<Self>) {
        self.notice = Some(cx.global::<Appearance>().language().text(zh, en));
        cx.notify();
    }
    pub fn begin_output(&mut self, cx: &mut Context<Self>) -> Option<lexift_capture::Output> {
        if !self.active() || self.menu.is_some() {
            return None;
        }
        self.notice = None;
        self.targets.invalidate();
        let out = self.selection.begin_output()?;
        cx.notify();
        Some(out)
    }
    pub fn finish_output(
        &mut self,
        output: &lexift_capture::Output,
        close: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let accepted = self.selection.complete(output, close);
        if accepted && close {
            self.cancel(cx);
        }
        cx.notify();
        accepted
    }
    fn inspect(&mut self, cx: &mut Context<Self>) {
        if self.selection.mode() != Mode::Rectangle
            || self.selection.confirmed().is_some()
            || self.selection.dragging()
            || !self.active()
            || self.menu.is_some()
        {
            self.targets.invalidate();
            return;
        }
        self.targets.lookup(self.pointer, self.host, cx);
    }
    fn candidate(&self) -> Option<Rect> {
        if self.selection.confirmed().is_none()
            && !self.selection.dragging()
            && self.selection.mode() == Mode::Rectangle
        {
            self.targets.highlighted()
        } else {
            None
        }
    }
    pub fn sample_string(&self, position: bool) -> Option<String> {
        let sample = self.selection.frozen().sample(self.pointer)?;
        if position {
            let origin = self
                .selection
                .frozen()
                .frames()
                .iter()
                .find(|f| f.bounds().contains(self.pointer))?
                .bounds();
            let (x, y) = if self.sample.local {
                (self.pointer.x - origin.left, self.pointer.y - origin.top)
            } else {
                (self.pointer.x, self.pointer.y)
            };
            Some(format!("{x}, {y}"))
        } else if self.sample.rgb {
            let lexift_capture::Rgb(r, g, b) = sample.color;
            Some(format!("rgb({r}, {g}, {b})"))
        } else {
            Some(sample.color.hex())
        }
    }
}

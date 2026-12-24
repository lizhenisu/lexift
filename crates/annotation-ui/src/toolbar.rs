//! A compact toolbar backed by the shared Canvas. All control and input entities
//! belong to this window and are dropped when a tool or the target changes.
use crate::{
    Canvas, CanvasEvent, FontState, Host, Key, Tool,
    labels::Label,
    properties::{Property, Values},
};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Point,
    Size, Subscription, Window, px, size,
};
use lexift_annotation::{ObjectId, Watermark, WatermarkPosition};
use lexift_ui::Appearance;
mod fields;
mod input;
mod view;
use fields::Field;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenImage,
    ClipboardPin,
    Ocr,
    LongCapture,
    Record,
    OutputOptions,
    Save,
    Copy,
    Pin,
    Close,
    Back,
}
impl Action {
    pub fn for_host(host: Host) -> &'static [Self] {
        use Action::*;
        match host {
            Host::Screenshot => &[
                Back,
                LongCapture,
                Ocr,
                Record,
                OutputOptions,
                Pin,
                Save,
                Copy,
            ],
            Host::Desktop => &[OpenImage, ClipboardPin, Save, Close],
            Host::Image => &[Ocr, Copy, Pin, Save],
            Host::Pin => &[Ocr, Copy, Save, Close],
            Host::Recording => &[],
        }
    }
    fn secondary(self) -> bool {
        matches!(self, Self::LongCapture | Self::Record | Self::OutputOptions)
    }
}
/// Only a desktop host that wires these actions opts into the capture strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopAction {
    Capture,
    Delay(u8),
    Custom,
    Regions,
    Multiple,
    ImageHistory,
    Drag,
    RequestFocus,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolbarEvent {
    MoveBy(Point<Pixels>),
    Resized(Size<Pixels>),
    Action(Action),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    tool: Tool,
    selected: Option<ObjectId>,
}

impl Target {
    fn current(canvas: &Canvas) -> Self {
        Self {
            tool: canvas.tool(),
            selected: canvas.editor.selected().map(|object| object.id),
        }
    }
}

const ROW: f32 = 36.;
const PAD: f32 = 20.;
const MAX_WIDTH: f32 = 956.;
const MIN_WIDTH: f32 = 264.;
const TEXT_HEIGHT: f32 = 38.;
#[derive(Clone, Copy)]
struct Move {
    start: Point<Pixels>,
    sent: Point<Pixels>,
}
type Overflow = std::rc::Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

pub struct Toolbar {
    desktop_actions: bool,
    overflow: Option<Overflow>,
    actions: Vec<Action>,
    more: bool,
    canvas: Entity<Canvas>,
    focus: FocusHandle,
    host: Host,
    target: Target,
    values: Values,
    chosen: [Tool; 5],
    property_page: usize,
    field: Option<Field>,
    watermark: Option<String>,
    moving: Option<Move>,
    collapsed: bool,
    max_width: f32,
    error: Option<Label>,
    size: Size<Pixels>,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<DesktopAction> for Toolbar {}
impl EventEmitter<ToolbarEvent> for Toolbar {}
impl Focusable for Toolbar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Toolbar {
    /// One row of tools and one row of properties, without an expanded field.
    pub const STANDARD_HEIGHT_DIP: f32 = ROW + PAD + TEXT_HEIGHT;

    pub fn new(canvas: Entity<Canvas>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = canvas.read(cx);
        let host = state.host;
        let target = Target::current(state);
        let values = Self::read(state);
        let watermark = state
            .editor
            .session()
            .watermark
            .as_ref()
            .map(|w| w.template.clone());
        let changed = cx.subscribe_in(
            &canvas,
            window,
            |this, _, event: &CanvasEvent, window, cx| this.sync(*event, window, cx),
        );
        let fonts = cx.subscribe_in(
            &canvas,
            window,
            |this, _, event: &crate::canvas::fonts::FontsChanged, window, cx| {
                let state = this.canvas.read(cx);
                if this.target != Target::current(state) {
                    return;
                }
                // An asynchronously completed scan must not overwrite
                // numeric, color or text edits made while it was pending.
                this.values.settings.text.font_family = Self::read(state).settings.text.font_family;
                if event.loaded
                    && this.target.tool == Tool::Watermark
                    && !this.collapsed
                    && this.field.is_none()
                    && !this.more
                {
                    this.open_field(Property::Template, window, cx);
                }
                this.resize(cx);
            },
        );
        let theme = cx.observe_global_in::<Appearance>(window, |this, window, cx| {
            this.translate_field(window, cx);
            cx.notify();
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.moving = None;
                this.canvas
                    .update(cx, |canvas, _| canvas.finish_parameter_drag(true));
            }
        });
        let mut value = Self {
            desktop_actions: false,
            actions: Action::for_host(host).to_vec(),
            overflow: None,
            more: false,
            canvas,
            host,
            target,
            values,
            focus: cx.focus_handle(),
            chosen: [
                Tool::Rectangle,
                Tool::HighlightLine,
                Tool::MosaicArea,
                Tool::StickerArea,
                Tool::EraserBrush,
            ],
            property_page: 0,
            field: None,
            watermark,
            moving: None,
            collapsed: false,
            max_width: MAX_WIDTH,
            error: None,
            size: size(px(0.), px(0.)),
            _subscriptions: vec![changed, theme, activation, fonts],
        };
        value.remember();
        value.size = value.measure();
        value
    }
    fn read(canvas: &Canvas) -> Values {
        let mut settings = canvas.editor.active_settings();
        let mut position = WatermarkPosition::Tile;
        if canvas.tool() == Tool::Watermark
            && let Some(w) = &canvas.editor.session().watermark
        {
            settings.text.font_family.clone_from(&w.font_family);
            settings.text.font_size = canvas.editor.watermark_font_size(w.font_size);
            settings.style.color = w.color;
            settings.strength = w.opacity;
            position = w.position;
        }
        if let Some(text) = canvas.text_request() {
            settings.text = text.text;
        }
        Values {
            settings,
            number: canvas.editor.sequence_value(),
            position,
        }
    }
    pub fn enable_desktop_actions(&mut self, cx: &mut Context<Self>) {
        if self.host == Host::Desktop {
            self.desktop_actions = true;
            self.resize(cx);
        }
    }
    pub fn set_max_width(&mut self, available: f32, cx: &mut Context<Self>) {
        if !available.is_finite() {
            return;
        }
        self.max_width = available.clamp(MIN_WIDTH, MAX_WIDTH);
        self.property_page = 0;
        self.resize(cx);
    }
    pub fn preferred_size(&self) -> Size<Pixels> {
        self.size
    }
    pub fn collapsed(&self) -> bool {
        self.collapsed
    }
    pub fn input_active(&self, cx: &App) -> bool {
        self.field.as_ref().is_some_and(|field| field.focused(cx))
    }
    pub fn busy(&self, cx: &App) -> bool {
        self.moving.is_some() || self.more || self.canvas.read(cx).parameter_drag.is_some()
    }
    pub fn commit_for_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy(cx) {
            return false;
        }
        if self.field.is_some() {
            if !self.commit_input(window, cx) {
                return false;
            }
            self.finish_field(true, cx);
            self.resize(cx);
        }
        true
    }
    pub fn set_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if self.collapsed == collapsed {
            return;
        }
        self.finish_field(true, cx);
        self.more = false;
        self.collapsed = collapsed;
        self.resize(cx);
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(drag) = self.moving.take() {
            cx.emit(ToolbarEvent::MoveBy(gpui_kit::point(
                -drag.sent.x,
                -drag.sent.y,
            )));
            return true;
        }
        if self.more {
            self.more = false;
            self.resize(cx);
            return true;
        }
        if self.field.is_none() {
            return false;
        }
        self.finish_field(false, cx);
        self.resize(cx);
        true
    }
    fn sync(&mut self, event: CanvasEvent, window: &mut Window, cx: &mut Context<Self>) {
        let canvas = self.canvas.read(cx);
        let target = Target::current(canvas);
        let updated = Self::read(canvas);
        let watermark = canvas
            .editor
            .session()
            .watermark
            .as_ref()
            .map(|w| w.template.clone());
        let changed = self.target != target;
        let switch = matches!(event, CanvasEvent::ToolChanged(_));
        if changed || switch {
            self.more = false;
            self.target = target;
            self.values = updated;
            self.watermark = watermark;
            self.field = None;
            self.error = None;
            self.property_page = 0;
            self.remember();
            if self.target.tool == Tool::Watermark
                && !self.collapsed
                && self.canvas.read(cx).font_state() == FontState::Ready
            {
                self.open_field(Property::Template, window, cx);
            }
        } else if !matches!(self.target.tool, Tool::Watermark) || self.field.is_none() {
            self.values = updated;
            self.watermark = watermark;
        }
        self.resize(cx)
    }
    fn remember(&mut self) {
        match self.target.tool {
            t @ (Tool::Rectangle | Tool::Ellipse) => self.chosen[0] = t,
            t @ (Tool::HighlightLine | Tool::HighlightRectangle) => self.chosen[1] = t,
            t @ (Tool::MosaicArea | Tool::MosaicBrush) => self.chosen[2] = t,
            t @ (Tool::StickerArea | Tool::StickerBrush) => self.chosen[3] = t,
            t @ (Tool::EraserBrush | Tool::EraserRectangle) => self.chosen[4] = t,
            _ => {}
        }
    }
    fn main_tools(&self) -> [Tool; 14] {
        [
            Tool::Select,
            self.chosen[0],
            Tool::Arrow,
            Tool::Polyline,
            Tool::Pencil,
            self.chosen[1],
            Tool::Text,
            Tool::Sequence,
            self.chosen[2],
            self.chosen[3],
            if self.target.tool == Tool::SpotlightRectangle {
                Tool::SpotlightRectangle
            } else {
                Tool::SpotlightEllipse
            },
            Tool::Magnifier,
            Tool::Watermark,
            self.chosen[4],
        ]
    }
    fn variants(&self) -> &'static [Tool] {
        match self.target.tool {
            Tool::Rectangle | Tool::Ellipse => &[Tool::Rectangle, Tool::Ellipse],
            Tool::HighlightLine | Tool::HighlightRectangle => {
                &[Tool::HighlightLine, Tool::HighlightRectangle]
            }
            Tool::MosaicArea | Tool::MosaicBrush => &[Tool::MosaicArea, Tool::MosaicBrush],
            Tool::StickerArea | Tool::StickerBrush => &[Tool::StickerArea, Tool::StickerBrush],
            Tool::SpotlightRectangle | Tool::SpotlightEllipse => {
                &[Tool::SpotlightRectangle, Tool::SpotlightEllipse]
            }
            Tool::EraserBrush | Tool::EraserRectangle => {
                &[Tool::EraserBrush, Tool::EraserRectangle]
            }
            _ => &[],
        }
    }
    /// Replace supported actions in host order. Missing or unconnected actions
    /// never become masked dead controls, and stale open menus retire here.
    pub fn set_actions(&mut self, requested: &[Action], cx: &mut Context<Self>) {
        let mut next = Vec::new();
        for &action in requested {
            if Action::for_host(self.host).contains(&action) && !next.contains(&action) {
                next.push(action)
            }
        }
        if self.actions != next {
            self.actions = next;
            self.more = false;
            self.resize(cx);
        }
    }
    /// A window may provide contextual entries without coupling the shared
    /// drawing toolbar to capture, file or recording commands.
    pub fn set_overflow(
        &mut self,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
        cx: &mut Context<Self>,
    ) {
        self.overflow = Some(std::rc::Rc::new(build));
        self.more = false;
        self.resize(cx);
    }
    pub fn actions(&self) -> &[Action] {
        &self.actions
    }
    fn has_more(&self) -> bool {
        self.actions
            .iter()
            .filter(|a| a.secondary())
            .take(2)
            .count()
            > 1
    }
    fn columns(&self) -> usize {
        (((self.max_width - PAD) / ROW) as usize).max(1)
    }
    fn count(&self) -> usize {
        let outputs = if self.has_more() {
            self.actions.iter().filter(|a| !a.secondary()).count() + 1
        } else {
            self.actions.len()
        };
        self.main_tools().len() + 6 + outputs + if self.desktop_actions { 2 } else { 0 }
    }
    fn content_width(&self) -> f32 {
        (self.count() as f32 * ROW + PAD).min(self.max_width)
    }
    fn measure(&self) -> Size<Pixels> {
        if self.collapsed {
            return size(px(2. * ROW + PAD), px(ROW + PAD));
        }
        let mut height = self.count().div_ceil(self.columns()) as f32 * ROW + PAD;
        if self.more {
            height += if self.desktop_actions && self.content_width() < 420. {
                2. * TEXT_HEIGHT
            } else {
                TEXT_HEIGHT
            };
        } else if self.target.tool != Tool::Select {
            height += TEXT_HEIGHT;
            if let Some(field) = &self.field {
                height += field.height(self.content_width());
            }
            if self.error.is_some() {
                height += 28.;
            }
        }
        size(px(self.content_width()), px(height))
    }
    fn resize(&mut self, cx: &mut Context<Self>) {
        let next = self.measure();
        if self.size != next {
            self.size = next;
            cx.emit(ToolbarEvent::Resized(next));
        }
        cx.notify();
    }
    fn activate(&mut self, tool: Tool, toggle: bool, cx: &mut Context<Self>) {
        self.more = false;
        self.finish_field(true, cx);
        let next = if toggle && self.target.tool == tool {
            Tool::Select
        } else {
            tool
        };
        self.canvas
            .update(cx, |canvas, cx| canvas.set_tool(next, cx));
    }
    fn finish_field(&mut self, commit: bool, cx: &mut Context<Self>) {
        if self.field.take().is_some() {
            self.canvas.update(cx, |canvas, cx| {
                if canvas.parameter_drag.is_some() {
                    canvas.finish_parameter_drag(commit);
                    canvas.changed(cx);
                }
            });
        }
        self.error = None;
    }
    fn invoke_key(&mut self, key: Key, cx: &mut Context<Self>) {
        self.finish_field(true, cx);
        self.canvas.update(cx, |canvas, cx| canvas.key(key, cx));
    }

    fn apply(
        &mut self,
        property: Property,
        values: Values,
        sliding: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let chosen = (property == Property::Font).then(|| values.settings.text.font_family.clone());
        let applied = self.apply_value(property, values, sliding, cx);
        if applied && let Some(family) = chosen {
            crate::canvas::fonts::remember(self.target.tool, family, cx);
        }
        applied
    }
    fn apply_value(
        &mut self,
        property: Property,
        values: Values,
        sliding: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let target = self.target;
        if Target::current(self.canvas.read(cx)) != target || !values.settings.valid() {
            return false;
        }
        // Image lengths are projected from the full-resolution document. A
        // 12 px border can read as 8 px after resizing to 68.5% while still
        // measuring 8.22 px. Confirming that integer on blur must preserve
        // the underlying stroke and the redo stack.
        if matches!(self.host, Host::Image | Host::Pin)
            && let Some(shown) = property.number(&self.values)
            && property.number(&values) == Some(shown)
            && self.canvas.read(cx).parameter_drag.is_none()
        {
            return true;
        }
        if target.tool == Tool::Watermark {
            self.values = values;
            if let Some(template) = self.watermark.clone().filter(|s| !s.is_empty()) {
                return self.update_mark(template, true, cx);
            }
            self.resize(cx);
            return true;
        }
        let applied = self.canvas.update(cx, |canvas, cx| {
            if canvas.editor.has_draft() {
                return false;
            }
            if sliding
                && canvas.parameter_drag.is_none()
                && let Some(id) = target.selected
            {
                canvas.editor.session_mut().begin_drag();
                canvas.parameter_drag = Some(id);
            }
            let applied = if property == Property::Number {
                canvas.editor.set_sequence_value(values.number)
            } else {
                canvas.editor.set_parameters(values.settings.clone())
            };
            if !sliding {
                canvas.finish_parameter_drag(true);
            }
            if applied {
                canvas.changed(cx)
            }
            applied
        });
        if applied {
            self.error = None;
            self.values = values;
            self.resize(cx);
        }
        applied
    }
    fn apply_mark(&mut self, template: String, cx: &mut Context<Self>) -> bool {
        self.update_mark(template, false, cx)
    }
    fn update_mark(&mut self, template: String, restyle: bool, cx: &mut Context<Self>) -> bool {
        if self.target.tool != Tool::Watermark
            || self.canvas.read(cx).tool() != Tool::Watermark
            || self.canvas.read(cx).font_state() != FontState::Ready
        {
            return false;
        }
        let v = &self.values;
        let mark = Watermark {
            template: template.clone(),
            content: String::new(),
            font_family: v.settings.text.font_family.clone(),
            font_size: v.settings.text.font_size,
            opacity: v.settings.strength,
            color: v.settings.style.color,
            position: v.position,
        };
        let success = self.canvas.update(cx, |canvas, cx| {
            let result = if restyle {
                canvas.editor.restyle_watermark(mark)
            } else {
                canvas.editor.apply_watermark(mark)
            };
            if result.is_err() {
                return false;
            }
            canvas.changed(cx);
            true
        });
        if success {
            self.watermark = Some(template);
            self.error = None;
        } else {
            self.error = Some(Label::Invalid);
        }
        self.resize(cx);
        success
    }
    fn edit(&mut self, property: Property, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            property,
            Property::Font | Property::Template | Property::Caption
        ) && self.canvas.read(cx).font_state() != FontState::Ready
        {
            return;
        }
        if self.target != Target::current(self.canvas.read(cx)) {
            return;
        }
        if self
            .field
            .as_ref()
            .is_some_and(|field| field.property == property)
        {
            self.finish_field(true, cx);
            self.resize(cx);
            return;
        }
        self.finish_field(true, cx);
        let mut values = self.values.clone();
        if property.toggle(&values.settings).is_some() {
            property.invert(&mut values.settings);
            self.apply(property, values, false, cx);
            return;
        }
        if property == Property::Caption
            && let Some(id) = self.target.selected
        {
            self.canvas.update(cx, |canvas, cx| {
                let scale = canvas
                    .editor
                    .selected()
                    .map_or(1., lexift_annotation::annotation_text::object_scale);
                canvas.edit_text(id, scale, cx)
            });
            return;
        }
        if property == Property::Link {
            self.canvas.update(cx, |canvas, cx| {
                let scale = canvas
                    .editor
                    .selected()
                    .map_or(1., lexift_annotation::annotation_text::object_scale);
                canvas
                    .editor
                    .session_mut()
                    .update_selected(|item| item.toggle_text_arrow(scale));
                canvas.changed(cx);
            });
            return;
        }
        self.open_field(property, window, cx);
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;
    use gpui_kit::{AppContext, TestAppContext, base::Root, test::TestWindowExt};
    use lexift_annotation::{Session, image_resize::ImageScale};
    use lexift_capture::Rect;

    #[gpui_kit::test]
    fn projected_numeric_confirmation_preserves_the_exact_stroke_and_next_undo(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx);
        });
        for host in [Host::Image, Host::Pin] {
            let mut document = None;
            let bounds = Rect::new(-100, -60, 300, 180);
            let window = cx.open_window(size(px(960.), px(520.)), |window, cx| {
                let canvas = cx.new(|cx| Canvas::new(vec![(bounds, 1.)], host, cx));
                canvas.update(cx, |canvas, cx| {
                    let mut source = Session::new();
                    source.image_source = Some(bounds);
                    source.image_pixel_parameters = true;
                    canvas.restore(source, cx);
                    canvas.set_tool(Tool::Rectangle, cx);
                    canvas.editor.settings_mut().style.width = 12.;
                    assert!(canvas.begin((30., 40.), 1., cx));
                    assert!(canvas.finish((174., 99.), false, cx));
                    let scale = ImageScale::new(137, 200).unwrap();
                    assert!(canvas.editor.session_mut().resize_image(scale).unwrap());
                });
                let bar = cx.new(|cx| Toolbar::new(canvas.clone(), window, cx));
                document = Some(canvas);
                window.activate_window();
                Root::new(bar, window, cx)
            });
            cx.run_until_parked();
            let canvas = document.unwrap();
            for id in ["anno-prop-width", "anno-apply"] {
                cx.update_window(window.into(), |_, w, cx| {
                    w.render_frame(cx);
                    w.click(id.to_owned(), cx);
                })
                .unwrap();
                cx.run_until_parked();
            }
            canvas.update(cx, |canvas, cx| {
                let editor = canvas.editor();
                assert!((editor.active_settings().style.width - 8.22).abs() < 0.001);
                assert_eq!(editor.selected().unwrap().style.width, 12.);
                assert!(canvas.key(Key::Undo, cx));
                assert_eq!(canvas.editor().session().image_scale.factor(), 1.);
                assert!(canvas.editor().session().can_redo());
            });
        }
    }
}

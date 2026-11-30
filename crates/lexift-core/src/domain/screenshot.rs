//! Screenshot workflow identities; image ownership and native resources stay in adapters.
use super::{annotation_export::ExportRequest, geometry::Rect};
use super::{geometry::Point, screen_snapshot::Rgb};
use crate::ports::annotation_save::SaveOutcome;
use crate::{AppCommand, AppState, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerValue {
    Hex(Rgb),
    Rgb(Rgb),
    Coordinates(Point),
}
impl PickerValue {
    pub fn text(self) -> String {
        match self {
            Self::Hex(color) => color.hex().to_ascii_lowercase(),
            Self::Rgb(Rgb(r, g, b)) => format!("rgb({r}, {g}, {b})"),
            Self::Coordinates(Point { x, y }) => format!("({x:>4} , {y:>4})"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorRequest {
    pub id: u64,
    pub point: Point,
    pub value: PickerValue,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenshotPhase {
    #[default]
    Idle,
    CountingDown,
    Preparing,
    Selecting,
    Editing,
    Output,
    Recognizing,
    Refreshing,
    Recording,
}
#[path = "screenshot_recording.rs"]
pub mod recording;
#[path = "screenshot_refresh.rs"]
pub mod refresh;
pub use super::ocr::OcrOutcome;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotOutput {
    QuickSave,
    Copy,
    Save,
    Pin,
}
/// Geometry only: no pixels, document, or persisted screenshot history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastRegion {
    pub bounds: Rect,
    pub layout: Vec<Rect>,
}
/// Native input context captured before the request can wait in the UI queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShortcutTrigger {
    pub point: Option<Point>,
    pub foreground: Option<crate::ports::magnifier::WindowToken>,
}
/// Parameters confirmed before freezing a new desktop frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomCapture {
    pub size: Option<(u32, u32)>,
    pub position: Option<Point>,
    pub delay_ms: u32,
}

impl CustomCapture {
    pub const DELAYS: [u32; 8] = [0, 500, 1000, 3000, 5000, 10000, 30000, 60000];

    pub fn valid(self) -> bool {
        Self::DELAYS.contains(&self.delay_ms)
            && self
                .size
                .is_none_or(|(width, height)| width != 0 && height != 0)
    }

    /// Place the fixed rectangle on the requested display, fitting oversized
    /// dimensions proportionally. Position alone leaves normal selection active.
    pub fn initial_bounds(self, layout: &[Rect], cursor: Point) -> Option<Rect> {
        let (width, height) = self.size?;
        if !self.valid() {
            return None;
        }
        let point = self.position.unwrap_or(cursor);
        let area = layout
            .iter()
            .find(|area| {
                point.x >= area.left
                    && point.x < area.right
                    && point.y >= area.top
                    && point.y < area.bottom
            })
            .or_else(|| layout.first())?;
        let extent_x = i64::from(area.right) - i64::from(area.left);
        let extent_y = i64::from(area.bottom) - i64::from(area.top);
        if extent_x <= 0 || extent_y <= 0 {
            return None;
        }
        let (mut width, mut height) = (i64::from(width), i64::from(height));
        if width > extent_x || height > extent_y {
            // The largest product of a u32 dimension and a signed physical
            // extent can exceed i64, so keep the ratio comparison widened.
            let scaled_height = i128::from(height) * i128::from(extent_x);
            let scaled_width = i128::from(width) * i128::from(extent_y);
            if scaled_height <= scaled_width {
                height = (scaled_height / i128::from(width)).max(1) as i64;
                width = extent_x;
            } else {
                width = (scaled_width / i128::from(height)).max(1) as i64;
                height = extent_y;
            }
        }
        let x = i64::from(point.x)
            - if self.position.is_some() {
                0
            } else {
                width / 2
            };
        let y = i64::from(point.y)
            - if self.position.is_some() {
                0
            } else {
                height / 2
            };
        let left = x.clamp(i64::from(area.left), i64::from(area.right) - width);
        let top = y.clamp(i64::from(area.top), i64::from(area.bottom) - height);
        Some(Rect {
            left: left as i32,
            top: top as i32,
            right: (left + width) as i32,
            bottom: (top + height) as i32,
        })
    }
}

/// Distinguishes a windowless desktop snapshot from an existing toolbar document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureOrigin {
    #[default]
    Toolbar,
    Background,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionMode {
    #[default]
    Rectangle,
    Windows,
    Polygon,
    Combine,
    Freehand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModePreference {
    pub mode: SelectionMode,
    pub ask: bool,
}

impl Default for ModePreference {
    fn default() -> Self {
        Self {
            mode: SelectionMode::Rectangle,
            ask: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeOffer {
    pub session: u64,
    pub operation: u64,
    pub mode: SelectionMode,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskedEdit {
    pub mask: std::sync::Arc<Vec<Rect>>,
    pub bounds: Rect,
    pub request: u64,
    pub preparing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaskChange {
    Polygon(Vec<Point>),
    Freehand(super::screenshot_freehand::Stroke),
    Rectangle(Rect),
    Window(Point),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskRevision {
    pub edit: MaskedEdit,
    windows: Option<super::screenshot_windows::Selection>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenshotState {
    pub decoration: super::screenshot_decoration::Preference,
    pub decoration_pending: Option<u64>,
    pub cursor: Option<std::sync::Arc<super::screenshot_cursor::Cursor>>,
    pub include_cursor: bool,
    pub recording: Option<recording::Session>,
    pub frame_version: u64,
    pub mode_version: u64,
    pub mode_offer: Option<ModeOffer>,
    pub masked_edit: Option<MaskedEdit>,
    pub mask_revision: Option<MaskRevision>,
    pub frozen_layers: Option<std::sync::Arc<Vec<super::screenshot_windows::Layer>>>,
    pub quick_directory_pending: bool,
    pub save_directory_picker: Option<u64>,
    pub output_kind: Option<ScreenshotOutput>,
    pub refresh: Option<refresh::State>,
    pub shortcut_sequence: u64,
    pub combine: Option<super::screenshot_combine::Selection>,
    pub freehand: bool,
    pub polygon: Option<super::screenshot_polygon::Polygon>,
    pub shape_adjustment: Option<super::screenshot_polygon::Adjustment>,
    pub windows: Option<super::screenshot_windows::Selection>,
    pub multi: Option<super::screenshot_multi::Batch>,
    pub preset_region: Option<LastRegion>,
    pub custom_capture: Option<CustomCapture>,
    pub shortcut_pending: Option<u64>,
    pub origin: CaptureOrigin,
    pub long: Option<super::long_capture::workflow::State>,
    pub session: u64,
    pub source_session: u64,
    pub phase: ScreenshotPhase,
    pub operation: u64,
    pub bounds: Option<Rect>,
    pub layout: Vec<Rect>,
    pub last_region: Option<LastRegion>,
    pub reuse_sequence: u64,
    pub error: Option<String>,
    pub masked_ocr_from: Option<ScreenshotPhase>,
    pub masked_ocr_view: bool,
    pub ocr_result: Option<OcrOutcome>,
    pub ocr_output: super::ocr::Output,
    pub element_sequence: u64,
    pub element_pending: Option<super::element_candidate::ElementQuery>,
    pub color_sequence: u64,
    pub color_pending: Option<ColorRequest>,
    pub color_result: Option<ColorRequest>,
}
impl ScreenshotState {
    fn offer_mode(&mut self, preference: ModePreference) {
        let mode = self.selection_mode();
        if preference.ask
            && mode != preference.mode
            && matches!(
                mode,
                SelectionMode::Windows | SelectionMode::Freehand | SelectionMode::Polygon
            )
        {
            self.mode_offer = Some(ModeOffer {
                session: self.session,
                operation: self.operation,
                mode,
            });
        }
    }

    fn apply_preferred_mode(&mut self, mode: SelectionMode) {
        if self.multi.is_some()
            || self.preset_region.is_some()
            || self
                .custom_capture
                .is_some_and(|custom| custom.size.is_some())
            || self.selection_mode() != SelectionMode::Rectangle
        {
            return;
        }
        match mode {
            SelectionMode::Windows => {
                self.windows = self.frozen_layers.as_ref().map(|layers| {
                    super::screenshot_windows::Selection {
                        layers: layers.as_ref().clone(),
                        ..Default::default()
                    }
                });
            }
            SelectionMode::Freehand => self.freehand = true,
            SelectionMode::Polygon => self.polygon = Some(Default::default()),
            SelectionMode::Rectangle | SelectionMode::Combine => {}
        }
    }

    pub fn cursor_available(&self) -> bool {
        let Some(cursor) = &self.cursor else {
            return false;
        };
        if self.long.is_some() || self.recording.is_some() {
            return false;
        }
        if let Some(batch) = &self.multi {
            return batch
                .areas
                .iter()
                .any(|area| cursor.intersects(area.bounds));
        }
        if let Some(edit) = &self.masked_edit {
            return edit.mask.iter().any(|&rect| cursor.intersects(rect));
        }
        if self.selection_mode() != SelectionMode::Rectangle {
            return self
                .confirmed_mask()
                .is_some_and(|mask| mask.iter().any(|&rect| cursor.intersects(rect)));
        }
        self.bounds.is_some_and(|bounds| cursor.intersects(bounds))
    }

    pub fn cursor_toggle_allowed(&self) -> bool {
        self.cursor_available()
            && matches!(
                self.phase,
                ScreenshotPhase::Selecting | ScreenshotPhase::Editing
            )
            && self.masked_edit.as_ref().is_none_or(|edit| !edit.preparing)
            && self
                .multi
                .as_ref()
                .is_none_or(|batch| !batch.running && !batch.sealed)
    }

    pub fn output_cursor(&self) -> Option<std::sync::Arc<super::screenshot_cursor::Cursor>> {
        (self.include_cursor && self.long.is_none() && self.recording.is_none())
            .then(|| self.cursor.clone())
            .flatten()
    }

    pub fn preview_cursor(&self) -> Option<std::sync::Arc<super::screenshot_cursor::Cursor>> {
        match self.refresh.as_ref() {
            Some(refresh)
                if self.include_cursor
                    && matches!(
                        refresh.stage,
                        refresh::Stage::Presenting | refresh::Stage::Committing
                    ) =>
            {
                refresh.cursor.clone()
            }
            _ => self.output_cursor(),
        }
    }

    pub fn selection_mode(&self) -> SelectionMode {
        if self.windows.is_some() {
            SelectionMode::Windows
        } else if self.freehand {
            SelectionMode::Freehand
        } else if self.polygon.is_some() {
            SelectionMode::Polygon
        } else if self.combine.is_some() {
            SelectionMode::Combine
        } else {
            SelectionMode::Rectangle
        }
    }

    pub fn has_selection_to_discard(&self) -> bool {
        self.windows.as_ref().is_some_and(|w| !w.mask.is_empty())
            || self.polygon.as_ref().is_some_and(|p| !p.points.is_empty())
            || self
                .combine
                .as_ref()
                .is_some_and(|c| c.can_undo() || !c.mask.is_empty())
    }

    pub fn confirmed_mask(&self) -> Option<std::sync::Arc<Vec<Rect>>> {
        self.polygon
            .as_ref()
            .and_then(|p| p.mask.clone())
            .or_else(|| self.combine.as_ref().map(|p| p.mask.clone()))
            .or_else(|| {
                self.windows
                    .as_ref()
                    .map(|p| std::sync::Arc::new(p.mask.clone()))
            })
            .filter(|mask| !mask.is_empty())
    }

    pub fn can_switch_mode(&self) -> bool {
        self.phase == ScreenshotPhase::Selecting
            && self.masked_edit.is_none()
            && self.shape_adjustment.is_none()
            && self.windows.as_ref().is_none_or(|w| w.adjustment.is_none())
            && self.multi.is_none()
            && self.preset_region.is_none()
            && self.color_pending.is_none()
    }

    pub fn editable(&self) -> bool {
        self.masked_edit.is_none()
            && self.phase == ScreenshotPhase::Editing
            && !self.quick_directory_pending
            && self
                .long
                .as_ref()
                .is_none_or(|l| l.phase == super::long_capture::workflow::Phase::Editing)
    }
    /// Physical layout equality ignores enumeration order and logical DPI.
    pub fn reusable_region(&self) -> Option<Rect> {
        let last = self.last_region.as_ref()?;
        if self.freehand
            || self.combine.is_some()
            || self.polygon.is_some()
            || self.windows.is_some()
            || self.multi.is_some()
            || self.phase != ScreenshotPhase::Selecting
            || self.layout.is_empty()
        {
            return None;
        }
        super::screenshot_presets::matches_layout(&last.layout, &self.layout).then_some(last.bounds)
    }
    pub fn active(&self) -> bool {
        self.phase != ScreenshotPhase::Idle || self.shortcut_pending.is_some()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaskTarget {
    Copy,
    Pin,
    Save {
        owner: Option<crate::ports::magnifier::WindowToken>,
        title: String,
    },
}

/// Pixel ownership crosses the completion boundary without exposing pixels in diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub struct CopiedImage(pub std::sync::Arc<crate::ports::screen_capture::CapturedRegion>);

impl std::fmt::Debug for CopiedImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("CopiedImage").field(&self.0.bounds).finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenshotEvent {
    RememberDecoration {
        session: u64,
        preference: super::screenshot_decoration::Preference,
    },
    ChooseQuickDirectory {
        session: u64,
        owner: Option<crate::ports::magnifier::WindowToken>,
        title: String,
    },
    QuickDirectoryChosen {
        session: u64,
        operation: u64,
        result: Result<()>,
    },
    Recording(recording::Event),
    Refresh(refresh::Event),
    ShortcutRequested(ShortcutTrigger),
    CustomRequested(ShortcutTrigger, CustomCapture),
    MultiRequested(ShortcutTrigger),
    WindowsRequested(ShortcutTrigger),
    PolygonRequested(ShortcutTrigger),
    FreehandRequested(ShortcutTrigger),
    FreehandStroke(u64, super::screenshot_freehand::Stroke),
    CombineRequested(ShortcutTrigger),
    CombineEdit(u64, super::screenshot_combine::Edit),
    PolygonEdit(u64, super::screenshot_polygon::Edit),
    ResolveModeOffer {
        offer: ModeOffer,
        keep: bool,
        do_not_ask: bool,
    },
    DismissModeOffer(ModeOffer),
    ShapeAdjustment(u64, Option<super::screenshot_combine::Mode>),
    SwitchMode {
        session: u64,
        version: u64,
        mode: SelectionMode,
        discard: bool,
    },
    WindowLayers(u64, Vec<super::screenshot_windows::Layer>),
    ToggleWindow(u64, Point),
    WindowAdjustment(u64, Option<super::screenshot_combine::Mode>),
    WindowAdjustmentRect(u64, Rect),
    AnnotateMask {
        session: u64,
        version: u64,
    },
    MaskEditorPrepared {
        session: u64,
        request: u64,
        result: Result<()>,
    },
    MaskEditorUnavailable {
        session: u64,
        request: u64,
    },
    ReturnToMask {
        session: u64,
        request: u64,
    },
    ReviseMask {
        session: u64,
        request: u64,
        mode: super::screenshot_combine::Mode,
        change: MaskChange,
    },
    CancelMaskRevision(u64, u64),
    OutputMask(u64, MaskTarget),
    CursorFrozen(
        u64,
        Option<std::sync::Arc<super::screenshot_cursor::Cursor>>,
    ),
    ToggleCursor(u64),
    MaskedOutputFinished(u64, u64, Result<SaveOutcome>),
    Multi(u64, super::screenshot_multi::Action),
    PresetRequested {
        id: u64,
        trigger: ShortcutTrigger,
        layout: Vec<Rect>,
    },
    ShortcutFrozen {
        id: u64,
        origin: CaptureOrigin,
        request: ExportRequest,
    },
    ShortcutUnavailable {
        id: u64,
    },
    Delayed {
        request: ExportRequest,
        seconds: u8,
    },
    DelayElapsed {
        session: u64,
        request: ExportRequest,
    },
    Long(super::long_capture::workflow::Event),
    ReuseRegion {
        session: u64,
        host: u64,
        request: u64,
    },
    Recognize {
        session: u64,
        bounds: Rect,
    },
    ViewRecognition {
        session: u64,
        bounds: Rect,
    },
    RecognizeMask {
        session: u64,
        version: u64,
        output: super::ocr::Output,
    },
    CloseMaskRecognition {
        session: u64,
        operation: u64,
    },
    RecognitionText {
        session: u64,
        operation: u64,
        text: super::ocr::ResultText,
    },
    Recognized {
        session: u64,
        operation: u64,
        outcome: OcrOutcome,
    },
    CopyColor {
        session: u64,
        point: Point,
        value: PickerValue,
    },
    ColorCopied {
        session: u64,
        request: u64,
        result: Result<()>,
    },
    QueryElements(super::element_candidate::ElementQuery),
    ElementsPrepared(super::element_candidate::ElementQueryResult),
    CancelElements {
        session: u64,
        request: u64,
    },
    Requested(ExportRequest),
    Prepared {
        session: u64,
        result: Result<Vec<Rect>>,
    },
    Selected {
        session: u64,
        bounds: Rect,
    },
    Output {
        session: u64,
        operation: u64,
        kind: ScreenshotOutput,
        request: ExportRequest,
    },
    SaveDirectoryRequested {
        owner: Option<crate::ports::magnifier::WindowToken>,
        request: u64,
        enable: bool,
    },
    SaveDirectoryClosed(u64),
    SaveDirectorySelected {
        request: u64,
        enable: bool,
        directory: Result<Option<String>>,
    },
    ImageCopied {
        session: u64,
        operation: u64,
        name: String,
        image: CopiedImage,
    },
    Completed {
        session: u64,
        operation: u64,
        result: Result<SaveOutcome>,
    },
    Cancelled {
        session: u64,
    },
    Failed {
        session: u64,
        error: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenshotCommand {
    PickSaveDirectory {
        owner: Option<crate::ports::magnifier::WindowToken>,
        request: u64,
        enable: bool,
    },
    AutoSave {
        session: u64,
        operation: u64,
        name: String,
        directory: String,
        image: CopiedImage,
    },
    PrepareMaskEditor {
        session: u64,
        mode: SelectionMode,
        edit: MaskedEdit,
    },
    OutputMask {
        session: u64,
        operation: u64,
        mask: Vec<Rect>,
        mode: SelectionMode,
        target: MaskTarget,
        cursor: Option<std::sync::Arc<super::screenshot_cursor::Cursor>>,
    },

    SaveRegions {
        session: u64,
        request: u64,
        areas: Vec<(usize, super::screenshot_multi::Area)>,
        owner: Option<crate::ports::magnifier::WindowToken>,
        title: String,
        cursor: Option<std::sync::Arc<super::screenshot_cursor::Cursor>>,
    },
    StopRegions(u64, u64),
    ChooseQuickDirectory {
        session: u64,
        operation: u64,
        owner: Option<crate::ports::magnifier::WindowToken>,
        title: String,
    },
    Recording(recording::Command),
    Refresh(refresh::Command),
    FreezeShortcut {
        id: u64,
        trigger: ShortcutTrigger,
    },
    Countdown {
        session: u64,
        delay: std::time::Duration,
        request: ExportRequest,
    },
    Long(super::long_capture::workflow::Command),
    ReuseRegion {
        session: u64,
        host: u64,
        request: u64,
        bounds: Option<Rect>,
    },
    QueryElements(super::element_candidate::ElementQuery),
    UpdateElements(super::element_candidate::ElementQueryResult),
    CancelElements {
        session: u64,
    },
    PresentRecognition(super::ocr::ResultText),
    PresentMaskedRecognition(u64, u64, super::ocr::ResultText),
    Recognize {
        output: super::ocr::Output,
        session: u64,
        operation: u64,
        bounds: Rect,
        mask: Option<std::sync::Arc<Vec<Rect>>>,
        raw: bool,
        strategy: super::ocr::OcrRecognitionStrategy,
    },
    CopyColor {
        session: u64,
        request: ColorRequest,
    },
    Prepare {
        session: u64,
        request: ExportRequest,
    },
    Show {
        session: u64,
    },
    Output {
        session: u64,
        operation: u64,
        kind: ScreenshotOutput,
        request: ExportRequest,
        quick_save_name: Option<String>,
    },
    Restore {
        session: u64,
    },
}
/// Shared eligibility for the domain request and its local menu affordance.
pub fn delay_available(state: &AppState) -> bool {
    state.pin_visibility.pending.is_none()
        && !state.screenshot.active()
        && state.image_import.request.is_none()
        && state.image_history.window.as_ref().is_none_or(|w| !w.busy)
        && state.image_history.editor.is_none()
        && state.annotation_export.request.is_none()
        && !state
            .pinned_images
            .values()
            .any(|p| p.editing.is_some() || p.busy)
        && !matches!(
            state.ocr.phase,
            super::ocr::OcrPhase::Checking
                | super::ocr::OcrPhase::Capturing
                | super::ocr::OcrPhase::Recognizing
                | super::ocr::OcrPhase::Translating
        )
}
fn start_capture(
    state: &mut AppState,
    request: ExportRequest,
    origin: CaptureOrigin,
    custom: Option<CustomCapture>,
) -> Vec<AppCommand> {
    let s = &mut state.screenshot;
    s.decoration = state.settings.screenshot_decoration;
    s.mode_offer = None;
    s.origin = origin;
    s.multi = None;
    s.windows = None;
    s.polygon = None;
    s.shape_adjustment = None;
    s.freehand = false;
    s.combine = None;
    s.preset_region = None;
    s.custom_capture = custom;
    s.refresh = None;
    s.recording = None;
    s.frame_version = 0;
    s.cursor = None;
    s.include_cursor = false;
    s.mode_version = 0;
    s.masked_ocr_from = None;
    s.masked_ocr_view = false;
    s.masked_edit = None;
    s.mask_revision = None;
    s.frozen_layers = None;
    s.session = s
        .session
        .checked_add(1)
        .expect("screenshot identity exhausted");
    s.source_session = request.session;

    s.element_sequence = 0;
    s.element_pending = None;
    s.operation = 0;
    s.long = None;
    s.layout.clear();
    s.reuse_sequence = 0;
    s.ocr_result = None;
    s.bounds = None;
    s.error = None;
    s.color_pending = None;
    s.color_result = None;
    state.toolbar_selection = None;
    let command = if let Some(custom) = custom.filter(|custom| custom.delay_ms != 0) {
        s.phase = ScreenshotPhase::CountingDown;
        ScreenshotCommand::Countdown {
            session: s.session,
            delay: std::time::Duration::from_millis(u64::from(custom.delay_ms)),
            request,
        }
    } else {
        s.phase = ScreenshotPhase::Preparing;
        ScreenshotCommand::Prepare {
            session: s.session,
            request,
        }
    };
    vec![AppCommand::Screenshot(command)]
}
fn revise_mask(
    state: &ScreenshotState,
    mode: super::screenshot_combine::Mode,
    change: MaskChange,
) -> Result<Option<MaskRevision>> {
    use super::screenshot_polygon::{Edit, Polygon, bounds};
    let current = state.masked_edit.as_ref().unwrap();
    let mut windows = state.windows.clone();
    let mask = match (change, windows.as_mut()) {
        (MaskChange::Window(point), Some(selection)) => {
            selection.adjustment = Some(mode);
            if selection.candidate_at(point).is_none() {
                return Ok(None);
            }
            selection.pick(point, &state.layout)?;
            selection.mask.clone()
        }
        (change, _) => {
            let parts = match change {
                MaskChange::Rectangle(rect) => state
                    .layout
                    .iter()
                    .filter_map(|&b| super::screenshot_windows::intersection(b, rect))
                    .collect(),
                MaskChange::Polygon(points) if state.polygon.is_some() && !state.freehand => {
                    let mut polygon = Polygon::default();
                    for point in points {
                        polygon.edit(Edit::Add(point), &state.layout)?;
                    }
                    polygon.edit(Edit::Close, &state.layout)?;
                    polygon.mask.map(|mask| (*mask).clone()).unwrap_or_default()
                }
                MaskChange::Freehand(stroke) if state.freehand => {
                    (*stroke.finish(&state.layout)?.mask.unwrap()).clone()
                }
                _ => return Ok(None),
            };
            super::screenshot_combine::combine_masks(&current.mask, &parts, mode)?
        }
    };
    if mask == *current.mask {
        return Ok(None);
    }
    let bounds =
        bounds(&mask).ok_or_else(|| crate::Error::new("Polygon contains no screen pixels"))?;
    if let Some(selection) = windows.as_mut() {
        selection.mask = mask.clone();
    }
    Ok(Some(MaskRevision {
        edit: MaskedEdit {
            mask: std::sync::Arc::new(mask),
            bounds,
            request: state.operation + 1,
            preparing: true,
        },
        windows,
    }))
}

pub(crate) fn reduce(state: &mut AppState, event: ScreenshotEvent) -> Vec<AppCommand> {
    let command = |command| vec![AppCommand::Screenshot(command)];
    let event = match event {
        ScreenshotEvent::RememberDecoration {
            session,
            mut preference,
        } => {
            let capture = &mut state.screenshot;
            if capture.session != session
                || capture.phase != ScreenshotPhase::Editing
                || capture.selection_mode() != SelectionMode::Rectangle
                || capture.masked_edit.is_some()
                || capture.decoration_pending.is_some()
                || capture.long.is_some()
                || capture.recording.is_some()
            {
                return vec![];
            }
            preference.enabled &= preference.automatic;
            preference.strength = preference
                .strength
                .min(super::screenshot_decoration::MAX_STRENGTH);
            if preference == state.settings.screenshot_decoration {
                return vec![];
            }
            capture.decoration_pending = Some(session);
            capture.error = None;
            return state.request_settings_change(
                super::settings::SettingsChange::ScreenshotDecoration(preference),
            );
        }
        ScreenshotEvent::ResolveModeOffer {
            offer,
            keep,
            do_not_ask,
        } if !state.screenshot.active() && state.screenshot.mode_offer == Some(offer) => {
            state.screenshot.mode_offer = None;
            return state.request_settings_change(super::settings::SettingsChange::ScreenshotMode(
                ModePreference {
                    mode: if keep {
                        offer.mode
                    } else {
                        SelectionMode::Rectangle
                    },
                    ask: !do_not_ask,
                },
            ));
        }
        ScreenshotEvent::SaveDirectoryRequested {
            owner,
            request,
            enable,
        } if state.screenshot.save_directory_picker.is_none() && !state.settings_saving => {
            state.screenshot.save_directory_picker = Some(request);
            return command(ScreenshotCommand::PickSaveDirectory {
                owner,
                request,
                enable,
            });
        }
        ScreenshotEvent::SaveDirectoryClosed(request) => {
            if state.screenshot.save_directory_picker == Some(request) {
                state.screenshot.save_directory_picker = None;
            }
            return vec![];
        }
        ScreenshotEvent::SaveDirectorySelected {
            request,
            enable,
            directory,
        } if state.screenshot.save_directory_picker == Some(request) => {
            state.screenshot.save_directory_picker = None;
            return match directory {
                Ok(Some(directory)) => state.request_settings_change(
                    super::settings::SettingsChange::ScreenshotAutoSave {
                        enabled: enable.then_some(true),
                        directory: Some(directory),
                    },
                ),
                Ok(None) => vec![],
                Err(_) => vec![AppCommand::ShowSettingsFeedback {
                    feedback: super::settings::SettingsFeedback::SettingsSaveFailed(
                        super::settings::SettingsField::ScreenshotAutoSave,
                    ),
                }],
            };
        }
        ScreenshotEvent::ImageCopied {
            session,
            operation,
            name,
            image,
        } if state.screenshot.session == session
            && state.screenshot.operation == operation
            && state.screenshot.phase == ScreenshotPhase::Output
            && state.screenshot.output_kind == Some(ScreenshotOutput::Copy) =>
        {
            let directory = state.settings.quick_save_directory.clone().filter(|_| {
                state.settings.screenshot_auto_save
                    && state.screenshot.masked_edit.is_none()
                    && state.screenshot.selection_mode() == SelectionMode::Rectangle
            });
            let mut commands = reduce(
                state,
                ScreenshotEvent::Completed {
                    session,
                    operation,
                    result: Ok(SaveOutcome::Saved),
                },
            );
            if let Some(directory) = directory {
                commands.insert(
                    0,
                    AppCommand::Screenshot(ScreenshotCommand::AutoSave {
                        session,
                        operation,
                        name: state.settings.screenshot_save_prefix.for_snapshot(&name),
                        directory,
                        image,
                    }),
                );
            }
            return commands;
        }
        event => event,
    };
    let delay_allowed = delay_available(state);
    let preference = state.settings.screenshot_mode;
    let s = &mut state.screenshot;
    let event = match event {
        ScreenshotEvent::Completed {
            session,
            operation,
            result,
        } if s.masked_edit.is_none()
            && (s.windows.is_some() || s.polygon.is_some() || s.combine.is_some()) =>
        {
            ScreenshotEvent::MaskedOutputFinished(session, operation, result)
        }
        event => event,
    };
    match event {
        ScreenshotEvent::DismissModeOffer(offer) if s.mode_offer == Some(offer) => {
            s.mode_offer = None;
            vec![]
        }
        ScreenshotEvent::WindowLayers(session, layers)
            if s.session == session && s.phase == ScreenshotPhase::Preparing =>
        {
            if let Some(selection) = s.windows.as_mut() {
                selection.layers.clone_from(&layers);
            }
            s.frozen_layers = Some(std::sync::Arc::new(layers));
            vec![]
        }
        ScreenshotEvent::SwitchMode {
            session,
            version,
            mode,
            discard,
        } if s.session == session
            && s.mode_version == version
            && s.can_switch_mode()
            && s.selection_mode() != mode
            && (discard || !s.has_selection_to_discard())
            && (mode != SelectionMode::Windows || s.frozen_layers.is_some()) =>
        {
            s.windows =
                (mode == SelectionMode::Windows).then(|| super::screenshot_windows::Selection {
                    layers: s.frozen_layers.as_ref().unwrap().as_ref().clone(),
                    ..Default::default()
                });
            s.polygon = (mode == SelectionMode::Polygon).then(Default::default);
            s.combine = (mode == SelectionMode::Combine).then(Default::default);
            s.freehand = mode == SelectionMode::Freehand;
            s.mode_version += 1;
            s.error = None;
            if s.element_pending.take().is_some() {
                command(ScreenshotCommand::CancelElements { session })
            } else {
                vec![]
            }
        }
        ScreenshotEvent::ToggleWindow(session, point)
            if s.session == session
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none() =>
        {
            if let Some(selection) = s.windows.as_mut() {
                s.error = selection
                    .pick(point, &s.layout)
                    .err()
                    .map(|e| e.to_string());
            }
            vec![]
        }
        ScreenshotEvent::WindowAdjustment(session, mode)
            if s.session == session
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none() =>
        {
            if let Some(selection) = s.windows.as_mut() {
                selection.adjustment = mode;
                s.error = None;
            }
            vec![]
        }
        ScreenshotEvent::WindowAdjustmentRect(session, rect)
            if s.session == session
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none() =>
        {
            if let Some(selection) = s.windows.as_mut() {
                s.error = selection
                    .adjust_rect(rect, &s.layout)
                    .err()
                    .map(|error| error.to_string());
            }
            vec![]
        }
        ScreenshotEvent::CombineEdit(session, edit)
            if s.session == session
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none() =>
        {
            if let Some(selection) = s.combine.as_mut() {
                s.error = selection
                    .edit(edit, &s.layout)
                    .err()
                    .map(|error| error.to_string());
            }
            vec![]
        }
        ScreenshotEvent::FreehandStroke(session, stroke)
            if s.session == session
                && s.freehand
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none() =>
        {
            match stroke.finish(&s.layout) {
                Ok(polygon) => {
                    s.error = match (
                        s.shape_adjustment.take(),
                        s.polygon.as_mut(),
                        polygon.mask.as_ref(),
                    ) {
                        (Some(adjustment), Some(confirmed), Some(mask)) => adjustment
                            .apply(confirmed, mask)
                            .err()
                            .map(|error| error.to_string()),
                        _ => {
                            s.polygon = Some(polygon);
                            None
                        }
                    };
                }
                Err(error) => s.error = Some(error.to_string()),
            }
            vec![]
        }
        ScreenshotEvent::ShapeAdjustment(session, mode)
            if s.session == session
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none() =>
        {
            if s.polygon
                .as_ref()
                .is_some_and(|polygon| polygon.mask.is_some())
            {
                s.shape_adjustment = mode.map(super::screenshot_polygon::Adjustment::new);
                s.error = None;
            }
            vec![]
        }
        ScreenshotEvent::PolygonEdit(session, edit)
            if s.session == session
                && !s.freehand
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none() =>
        {
            if let Some(adjustment) = s.shape_adjustment.as_mut() {
                s.error = adjustment
                    .draft
                    .edit(edit, &s.layout)
                    .err()
                    .map(|error| error.to_string());
                if let Some(mask) = adjustment.draft.mask.clone() {
                    if let Some(confirmed) = s.polygon.as_mut() {
                        s.error = s
                            .shape_adjustment
                            .take()
                            .unwrap()
                            .apply(confirmed, &mask)
                            .err()
                            .map(|error| error.to_string());
                    }
                } else if matches!(edit, super::screenshot_polygon::Edit::FinishDrawing)
                    && adjustment.draft.points.is_empty()
                    && s.error.is_none()
                {
                    s.shape_adjustment = None;
                }
            } else if let Some(polygon) = s.polygon.as_mut() {
                s.error = polygon
                    .edit(edit, &s.layout)
                    .err()
                    .map(|error| error.to_string());
            }
            vec![]
        }
        ScreenshotEvent::AnnotateMask { session, version }
            if session == s.session && version == s.mode_version && s.can_switch_mode() =>
        {
            let Some(mask) = s.confirmed_mask() else {
                return vec![];
            };
            let Some(bounds) = super::screenshot_polygon::bounds(&mask) else {
                return vec![];
            };
            let width = i64::from(bounds.right) - i64::from(bounds.left);
            let height = i64::from(bounds.bottom) - i64::from(bounds.top);
            if width <= 0 || height <= 0 || width.checked_mul(height).is_none_or(|n| n > 40_000_000)
            {
                s.error = Some("Window selection is too large".into());
                return vec![];
            }
            s.operation += 1;
            let edit = MaskedEdit {
                mask,
                bounds,
                request: s.operation,
                preparing: true,
            };
            s.masked_edit = Some(edit.clone());
            s.error = None;
            command(ScreenshotCommand::PrepareMaskEditor {
                session,
                mode: s.selection_mode(),
                edit,
            })
        }
        ScreenshotEvent::ReviseMask {
            session,
            request,
            mode,
            change,
        } if session == s.session
            && s.phase == ScreenshotPhase::Editing
            && s.mask_revision.is_none()
            && s.masked_edit
                .as_ref()
                .is_some_and(|edit| edit.request == request && !edit.preparing) =>
        {
            match revise_mask(s, mode, change) {
                Ok(Some(revision)) => {
                    s.operation = revision.edit.request;
                    let edit = revision.edit.clone();
                    s.mask_revision = Some(revision);
                    s.error = None;
                    command(ScreenshotCommand::PrepareMaskEditor {
                        session,
                        mode: s.selection_mode(),
                        edit,
                    })
                }
                Ok(None) => vec![],
                Err(error) => {
                    s.error = Some(error.to_string());
                    vec![]
                }
            }
        }
        ScreenshotEvent::CancelMaskRevision(session, request)
            if session == s.session
                && s.mask_revision
                    .as_ref()
                    .is_some_and(|r| r.edit.request == request) =>
        {
            s.mask_revision = None;
            vec![]
        }
        ScreenshotEvent::MaskEditorPrepared {
            session,
            request,
            result,
        } if s.session == session
            && s.phase == ScreenshotPhase::Editing
            && s.mask_revision
                .as_ref()
                .is_some_and(|r| r.edit.request == request) =>
        {
            let mut revision = s.mask_revision.take().unwrap();
            match result {
                Ok(()) => {
                    revision.edit.preparing = false;
                    let mask = &revision.edit.mask;
                    if let Some(window) = revision.windows {
                        s.windows = Some(window);
                    }
                    if let Some(polygon) = s.polygon.as_mut() {
                        polygon.points.clear();
                        polygon.mask = Some(mask.clone());
                    }
                    if let Some(combine) = s.combine.as_mut() {
                        combine.mask = mask.clone();
                    }
                    s.bounds = Some(revision.edit.bounds);
                    s.masked_edit = Some(revision.edit);
                }
                Err(error) => s.error = Some(error.to_string()),
            }
            vec![]
        }
        ScreenshotEvent::MaskEditorPrepared {
            session,
            request,
            result,
        } if s.session == session
            && s.phase == ScreenshotPhase::Selecting
            && s.masked_edit
                .as_ref()
                .is_some_and(|e| e.request == request && e.preparing) =>
        {
            match result {
                Ok(()) => {
                    let edit = s.masked_edit.as_mut().unwrap();
                    edit.preparing = false;
                    s.bounds = Some(edit.bounds);
                    s.phase = ScreenshotPhase::Editing;
                }
                Err(error) => {
                    s.masked_edit = None;
                    s.error = Some(error.to_string());
                }
            }
            vec![]
        }
        ScreenshotEvent::MaskEditorUnavailable { session, request }
            if s.session == session
                && s.operation == request
                && s.phase == ScreenshotPhase::Selecting =>
        {
            s.error = Some("Screenshot unavailable".into());
            vec![]
        }
        ScreenshotEvent::ReturnToMask { session, request }
            if s.session == session
                && s.phase == ScreenshotPhase::Editing
                && s.mask_revision.is_none()
                && s.masked_edit.as_ref().is_some_and(|e| e.request == request) =>
        {
            s.masked_edit = None;
            s.mask_revision = None;
            s.bounds = None;
            s.error = None;
            s.phase = ScreenshotPhase::Selecting;
            command(ScreenshotCommand::Show { session })
        }
        ScreenshotEvent::CursorFrozen(session, cursor)
            if s.session == session && s.phase == ScreenshotPhase::Preparing =>
        {
            s.cursor = cursor;
            vec![]
        }
        ScreenshotEvent::ToggleCursor(session)
            if s.session == session && s.cursor_toggle_allowed() =>
        {
            s.include_cursor = !s.include_cursor;
            vec![]
        }
        ScreenshotEvent::OutputMask(session, target)
            if s.session == session
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none()
                && s.shape_adjustment.is_none()
                && s.windows.as_ref().is_none_or(|w| w.adjustment.is_none()) =>
        {
            let Some(mask) = s
                .polygon
                .as_ref()
                .and_then(|p| p.mask.as_deref())
                .or_else(|| s.combine.as_ref().map(|selection| selection.mask.as_ref()))
                .or_else(|| s.windows.as_ref().map(|s| &s.mask))
                .filter(|mask| !mask.is_empty())
            else {
                return vec![];
            };
            s.operation += 1;
            s.error = None;
            s.phase = ScreenshotPhase::Output;
            command(ScreenshotCommand::OutputMask {
                session,
                operation: s.operation,
                mask: mask.clone(),
                mode: s.selection_mode(),
                target,
                cursor: s.output_cursor(),
            })
        }
        ScreenshotEvent::MaskedOutputFinished(session, operation, result)
            if s.session == session
                && s.operation == operation
                && (s.windows.is_some() || s.polygon.is_some() || s.combine.is_some())
                && s.phase == ScreenshotPhase::Output =>
        {
            match result {
                Ok(SaveOutcome::Saved) => {
                    s.offer_mode(preference);
                    s.windows = None;
                    s.frozen_layers = None;
                    s.polygon = None;
                    s.shape_adjustment = None;
                    s.freehand = false;
                    s.combine = None;
                    s.phase = ScreenshotPhase::Idle;
                    command(ScreenshotCommand::Restore { session })
                }
                result => {
                    s.error = result.err().map(|e| e.to_string());
                    s.phase = ScreenshotPhase::Selecting;
                    vec![]
                }
            }
        }
        ScreenshotEvent::Multi(session, action)
            if s.session == session && s.phase == ScreenshotPhase::Selecting =>
        {
            use super::screenshot_multi::Action;
            let Some(batch) = s.multi.as_mut() else {
                return vec![];
            };
            match action {
                Action::Put(id, bounds) => {
                    batch.put(id, bounds, &s.layout);
                }
                Action::Delete => batch.delete(),
                Action::Save(owner, title) => {
                    if let Some((request, areas)) = batch.begin() {
                        s.error = None;
                        return command(ScreenshotCommand::SaveRegions {
                            session,
                            request,
                            areas,
                            owner,
                            title,
                            cursor: s.output_cursor(),
                        });
                    }
                }
                Action::Stop if batch.running => {
                    return command(ScreenshotCommand::StopRegions(session, batch.request));
                }
                Action::DirectoryAccepted(request) if batch.request == request && batch.running => {
                    batch.sealed = true;
                }
                Action::Item(request, id, result) => {
                    if batch.complete(request, id, result.is_ok())
                        && let Some(area) = batch.areas.iter_mut().find(|area| area.id == id)
                    {
                        area.error = result.err();
                    }
                }
                Action::Finished(request, error) if batch.request == request && batch.running => {
                    batch.finish(request);
                    s.error = error.or(s.error.take());
                }
                _ => {}
            }
            vec![]
        }
        ScreenshotEvent::Recording(event) => recording::reduce(s, event),
        ScreenshotEvent::Refresh(event) => refresh::reduce(s, event),
        event @ (ScreenshotEvent::ShortcutRequested(trigger)
        | ScreenshotEvent::CustomRequested(trigger, _)
        | ScreenshotEvent::MultiRequested(trigger)
        | ScreenshotEvent::WindowsRequested(trigger)
        | ScreenshotEvent::PolygonRequested(trigger)
        | ScreenshotEvent::FreehandRequested(trigger)
        | ScreenshotEvent::CombineRequested(trigger)
        | ScreenshotEvent::PresetRequested { trigger, .. })
            if delay_allowed
                && state.editor_ocr.request.is_none()
                && !state
                    .pinned_images
                    .values()
                    .any(|p| p.recognition.is_some() || p.interaction.pending.is_some()) =>
        {
            s.custom_capture = if let ScreenshotEvent::CustomRequested(_, custom) = &event {
                if !custom.valid() {
                    return vec![];
                }
                Some(*custom)
            } else {
                None
            };
            s.combine =
                matches!(event, ScreenshotEvent::CombineRequested(_)).then(Default::default);
            s.freehand = matches!(event, ScreenshotEvent::FreehandRequested(_));
            s.polygon =
                matches!(event, ScreenshotEvent::PolygonRequested(_)).then(Default::default);
            s.windows =
                matches!(event, ScreenshotEvent::WindowsRequested(_)).then(Default::default);
            s.multi = matches!(event, ScreenshotEvent::MultiRequested(_)).then(Default::default);
            s.preset_region = match event {
                ScreenshotEvent::PresetRequested { id, layout, .. } => {
                    let Some(preset) = state
                        .settings
                        .screenshot_presets
                        .iter()
                        .find(|p| p.id == id)
                    else {
                        return vec![];
                    };
                    if !super::screenshot_presets::matches_layout(&preset.region.layout, &layout)
                        || !super::screenshot_presets::covers(preset.region.bounds, &layout)
                    {
                        return vec![];
                    }
                    Some(preset.region.clone())
                }
                _ => None,
            };
            s.shortcut_sequence = s
                .shortcut_sequence
                .checked_add(1)
                .expect("screenshot shortcut identity exhausted");
            let id = s.shortcut_sequence;
            s.shortcut_pending = Some(id);
            command(ScreenshotCommand::FreezeShortcut { id, trigger })
        }
        ScreenshotEvent::ShortcutUnavailable { id } if s.shortcut_pending == Some(id) => {
            s.shortcut_pending = None;
            s.custom_capture = None;
            s.multi = None;
            s.windows = None;
            s.polygon = None;
            s.shape_adjustment = None;
            s.freehand = false;
            s.combine = None;
            vec![]
        }
        ScreenshotEvent::ShortcutFrozen {
            id,
            origin,
            request,
        } if s.shortcut_pending == Some(id)
            && (origin == CaptureOrigin::Background
                || state.annotation_export.session == Some(request.session)) =>
        {
            s.shortcut_pending = None;
            let preset = s.preset_region.take();
            let custom = s.custom_capture.take();
            let multi = s.multi.take();
            let windows = s.windows.take();
            let polygon = s.polygon.take();
            let freehand = s.freehand;
            let combine = s.combine.take();
            let commands = start_capture(state, request, origin, custom);
            state.screenshot.preset_region = preset;
            state.screenshot.multi = multi;
            state.screenshot.windows = windows;
            state.screenshot.polygon = polygon;
            state.screenshot.freehand = freehand;
            state.screenshot.combine = combine;
            commands
        }

        ScreenshotEvent::ShortcutFrozen { id, .. } if s.shortcut_pending == Some(id) => {
            s.shortcut_pending = None;
            s.custom_capture = None;
            s.multi = None;
            s.windows = None;
            s.polygon = None;
            s.shape_adjustment = None;
            s.freehand = false;
            s.combine = None;
            vec![]
        }

        ScreenshotEvent::Delayed { request, seconds }
            if matches!(seconds, 3 | 5 | 10)
                && delay_allowed
                && state.annotation_export.session == Some(request.session) =>
        {
            s.session = s
                .session
                .checked_add(1)
                .expect("screenshot identity exhausted");
            s.source_session = request.session;
            s.mode_offer = None;
            s.origin = CaptureOrigin::Toolbar;
            s.multi = None;
            s.windows = None;
            s.polygon = None;
            s.shape_adjustment = None;
            s.freehand = false;
            s.combine = None;
            s.phase = ScreenshotPhase::CountingDown;
            s.reuse_sequence = 0;
            s.element_sequence = 0;
            s.error = None;
            s.ocr_result = None;
            s.bounds = None;
            s.layout.clear();
            s.long = None;
            s.element_pending = None;
            s.color_pending = None;
            s.color_result = None;
            s.operation = 0;
            state.toolbar_selection = None;
            command(ScreenshotCommand::Countdown {
                session: s.session,
                delay: std::time::Duration::from_secs(u64::from(seconds)),
                request,
            })
        }
        ScreenshotEvent::DelayElapsed { session, request }
            if s.session == session
                && s.phase == ScreenshotPhase::CountingDown
                && s.source_session == request.session =>
        {
            s.phase = ScreenshotPhase::Preparing;
            command(ScreenshotCommand::Prepare { session, request })
        }
        ScreenshotEvent::Long(event) => super::long_capture::workflow::reduce(s, event)
            .into_iter()
            .map(AppCommand::Screenshot)
            .collect(),
        ScreenshotEvent::ReuseRegion {
            session,
            host,
            request,
        } if s.session == session
            && s.phase == ScreenshotPhase::Selecting
            && request > s.reuse_sequence =>
        {
            s.reuse_sequence = request;
            command(ScreenshotCommand::ReuseRegion {
                session,
                host,
                request,
                bounds: s.reusable_region(),
            })
        }
        ScreenshotEvent::RecognizeMask {
            session,
            version,
            output,
        } if session == s.session
            && version == s.mode_version
            && s.color_pending.is_none()
            && s.mask_revision.is_none()
            && (s.can_switch_mode()
                || s.phase == ScreenshotPhase::Editing
                    && s.masked_edit.as_ref().is_some_and(|edit| !edit.preparing)) =>
        {
            let mask = match &s.masked_edit {
                Some(edit) => Some(edit.mask.clone()),
                None => s.confirmed_mask(),
            };
            let Some(mask) = mask else { return vec![] };
            let Some(bounds) = super::screenshot_polygon::bounds(&mask) else {
                return vec![];
            };
            s.masked_ocr_from = Some(s.phase);
            s.masked_ocr_view = false;
            s.phase = ScreenshotPhase::Recognizing;
            s.operation = s
                .operation
                .checked_add(1)
                .expect("screenshot operation exhausted");
            s.ocr_result = None;
            s.error = None;
            s.ocr_output = output;
            command(ScreenshotCommand::Recognize {
                output,
                session,
                operation: s.operation,
                bounds,
                mask: Some(mask),
                raw: s.windows.is_some(),
                strategy: super::ocr::copy_strategy(&state.settings),
            })
        }
        ScreenshotEvent::CloseMaskRecognition { session, operation }
            if s.session == session
                && s.operation == operation
                && s.phase == ScreenshotPhase::Recognizing =>
        {
            if let Some(phase) = s.masked_ocr_from.take() {
                s.phase = phase;
                s.masked_ocr_view = false;
            }
            vec![]
        }
        event @ (ScreenshotEvent::Recognize { session, bounds }
        | ScreenshotEvent::ViewRecognition { session, bounds })
            if s.session == session && s.editable() && s.bounds == Some(bounds) =>
        {
            let strategy = super::ocr::copy_strategy(&state.settings);
            s.operation = s
                .operation
                .checked_add(1)
                .expect("screenshot operation exhausted");
            s.phase = ScreenshotPhase::Recognizing;
            s.color_pending = None;
            s.color_result = None;
            s.error = None;
            s.ocr_result = None;
            s.ocr_output = if matches!(event, ScreenshotEvent::ViewRecognition { .. }) {
                super::ocr::Output::View
            } else {
                super::ocr::Output::Copy
            };
            command(ScreenshotCommand::Recognize {
                output: s.ocr_output,
                session,
                operation: s.operation,
                bounds,
                mask: None,
                raw: false,
                strategy,
            })
        }
        ScreenshotEvent::RecognitionText {
            session,
            operation,
            text,
        } if s.session == session
            && s.operation == operation
            && s.phase == ScreenshotPhase::Recognizing
            && s.ocr_output == super::ocr::Output::View =>
        {
            if s.masked_ocr_from.is_some() {
                if s.masked_ocr_view {
                    return vec![];
                }
                s.masked_ocr_view = true;
                return command(ScreenshotCommand::PresentMaskedRecognition(
                    session, operation, text,
                ));
            }
            s.phase = ScreenshotPhase::Idle;
            vec![
                AppCommand::Screenshot(ScreenshotCommand::Restore { session }),
                AppCommand::Screenshot(ScreenshotCommand::PresentRecognition(text)),
            ]
        }
        ScreenshotEvent::Recognized {
            session,
            operation,
            outcome,
        } if s.session == session
            && s.operation == operation
            && s.phase == ScreenshotPhase::Recognizing =>
        {
            if s.masked_ocr_view {
                return vec![];
            }
            s.ocr_result = Some(outcome);
            if let Some(phase) = s.masked_ocr_from.take() {
                s.phase = phase;
                return vec![];
            }
            if s.ocr_output == super::ocr::Output::View {
                s.phase = ScreenshotPhase::Editing;
                return vec![];
            }
            s.phase = ScreenshotPhase::Idle;
            s.long = None;
            command(ScreenshotCommand::Restore { session })
        }
        ScreenshotEvent::CopyColor {
            session,
            point,
            value,
        } if s.session == session
            && s.long.is_none()
            && matches!(
                s.phase,
                ScreenshotPhase::Selecting | ScreenshotPhase::Editing
            )
            && s.color_pending.is_none() =>
        {
            s.color_sequence = s
                .color_sequence
                .checked_add(1)
                .expect("color identity exhausted");
            let request = ColorRequest {
                id: s.color_sequence,
                point,
                value,
            };
            s.color_pending = Some(request);
            s.color_result = None;
            command(ScreenshotCommand::CopyColor { session, request })
        }
        ScreenshotEvent::ColorCopied {
            session,
            request,
            result,
        } if s.session == session
            && s.long.is_none()
            && matches!(
                s.phase,
                ScreenshotPhase::Selecting | ScreenshotPhase::Editing
            )
            && s.color_pending.is_some_and(|p| p.id == request) =>
        {
            if result.is_ok() {
                return reduce(state, ScreenshotEvent::Cancelled { session });
            }
            s.color_result = s.color_pending.take();
            vec![]
        }
        ScreenshotEvent::Requested(request)
            if !s.active()
                && state.annotation_export.session == Some(request.session)
                && state.annotation_export.request.is_none() =>
        {
            start_capture(state, request, CaptureOrigin::Toolbar, None)
        }

        ScreenshotEvent::QueryElements(query)
            if query.session == s.session
                && s.phase == ScreenshotPhase::Selecting
                && s.multi.is_none()
                && s.selection_mode() == SelectionMode::Rectangle
                && query.request > s.element_sequence =>
        {
            s.element_sequence = query.request;
            s.element_pending = Some(query.clone());
            command(ScreenshotCommand::QueryElements(query))
        }
        ScreenshotEvent::CancelElements { session, request }
            if session == s.session && request >= s.element_sequence =>
        {
            s.element_sequence = request;
            s.element_pending = None;
            command(ScreenshotCommand::CancelElements { session })
        }
        ScreenshotEvent::ElementsPrepared(result)
            if s.phase == ScreenshotPhase::Selecting
                && s.element_pending.as_ref() == Some(&result.query) =>
        {
            s.element_pending = None;
            command(ScreenshotCommand::UpdateElements(result))
        }
        ScreenshotEvent::Prepared { session, result }
            if s.session == session && s.phase == ScreenshotPhase::Preparing =>
        {
            match result {
                Ok(layout) => {
                    if s.preset_region.as_ref().is_some_and(|p| {
                        !super::screenshot_presets::matches_layout(&p.layout, &layout)
                    }) {
                        s.phase = ScreenshotPhase::Idle;
                        s.preset_region = None;
                        s.error =
                            Some("Display layout changed. Reselect the screenshot region.".into());
                        return command(ScreenshotCommand::Restore { session });
                    }
                    s.layout = layout;
                    s.apply_preferred_mode(preference.mode);
                    s.phase = ScreenshotPhase::Selecting;
                    command(ScreenshotCommand::Show { session })
                }
                Err(error) => {
                    s.windows = None;
                    s.frozen_layers = None;
                    s.polygon = None;
                    s.shape_adjustment = None;
                    s.freehand = false;
                    s.combine = None;
                    s.phase = ScreenshotPhase::Idle;
                    s.error = Some(error.to_string());
                    command(ScreenshotCommand::Restore { session })
                }
            }
        }
        ScreenshotEvent::Selected { session, bounds }
            if s.multi.is_none()
                && !s.freehand
                && s.polygon.is_none()
                && s.combine.is_none()
                && s.windows.is_none()
                && s.session == session
                && s.long.is_none()
                && matches!(
                    s.phase,
                    ScreenshotPhase::Selecting | ScreenshotPhase::Editing
                )
                && bounds.right > bounds.left
                && bounds.bottom > bounds.top =>
        {
            s.preset_region = None;
            s.custom_capture = None;
            s.bounds = Some(bounds);
            s.frozen_layers = None;
            s.phase = ScreenshotPhase::Editing;
            s.element_pending = None;
            vec![]
        }
        ScreenshotEvent::ChooseQuickDirectory {
            session,
            owner,
            title,
        } if s.session == session
            && s.phase == ScreenshotPhase::Editing
            && !s.quick_directory_pending
            && s.long.as_ref().is_none_or(|long| {
                matches!(
                    long.phase,
                    super::long_capture::workflow::Phase::Capturing
                        | super::long_capture::workflow::Phase::Paused
                        | super::long_capture::workflow::Phase::Frozen
                        | super::long_capture::workflow::Phase::Editing
                ) && !long.trim_pending
            }) =>
        {
            s.operation += 1;
            s.quick_directory_pending = true;
            if let Some(long) = &mut s.long {
                long.auto_scroll.stop(None);
            }
            s.error = None;
            command(ScreenshotCommand::ChooseQuickDirectory {
                session,
                operation: s.operation,
                owner,
                title,
            })
        }
        ScreenshotEvent::QuickDirectoryChosen {
            session,
            operation,
            result,
        } if s.session == session && s.operation == operation && s.quick_directory_pending => {
            s.quick_directory_pending = false;
            s.error = result.err().map(|error| error.to_string());
            vec![]
        }
        ScreenshotEvent::Output {
            session,
            operation,
            kind,
            request,
        } if s.session == session
            && (s.editable()
                || (s.phase == ScreenshotPhase::Editing && s.masked_edit.is_some())
                || s.phase == ScreenshotPhase::Editing
                    && s.long.as_ref().is_some_and(|l| {
                        l.phase == super::long_capture::workflow::Phase::Frozen
                    }))
            && s.masked_edit.as_ref().is_none_or(|edit| {
                kind != ScreenshotOutput::QuickSave
                    && request.snapshot.session.image_mask.as_ref() == Some(&edit.mask)
            })
            && !s.quick_directory_pending
            && s.mask_revision.is_none()
            && operation > s.operation
            && request.session == session
            && request.request == operation
            && (s.bounds == Some(request.snapshot.monitor)
                || s.long
                    .as_ref()
                    .is_some_and(|l| l.phase == super::long_capture::workflow::Phase::Editing)
                    && s.bounds.is_some_and(|full| {
                        let b = request.snapshot.monitor;
                        request.snapshot.session.image_crop == Some(b)
                            && b.left >= full.left
                            && b.top >= full.top
                            && b.right <= full.right
                            && b.bottom <= full.bottom
                            && b.right > b.left
                            && b.bottom > b.top
                    })) =>
        {
            s.operation = operation;
            s.phase = ScreenshotPhase::Output;
            s.output_kind = Some(kind);
            s.color_pending = None;
            s.color_result = None;
            s.error = None;
            let mut request = request;
            let cursor = s.output_cursor();
            if cursor.is_some() || request.snapshot.cursor.is_some() {
                std::sync::Arc::make_mut(&mut request.snapshot).cursor = cursor;
            }
            command(ScreenshotCommand::Output {
                session,
                operation,
                kind,
                quick_save_name: (kind == ScreenshotOutput::QuickSave).then(|| {
                    state
                        .settings
                        .screenshot_save_prefix
                        .for_snapshot(&request.snapshot.name)
                }),
                request,
            })
        }
        ScreenshotEvent::Completed {
            session,
            operation,
            result,
        } if s.session == session
            && s.operation == operation
            && s.phase == ScreenshotPhase::Output =>
        {
            s.output_kind = None;
            match result {
                Ok(SaveOutcome::Saved) => {
                    s.offer_mode(preference);
                    if let Some(bounds) = s.bounds.filter(|_| {
                        !s.layout.is_empty() && s.long.is_none() && s.masked_edit.is_none()
                    }) {
                        s.last_region = Some(LastRegion {
                            bounds,
                            layout: s.layout.clone(),
                        });
                    }
                    if s.masked_edit.take().is_some() {
                        s.windows = None;
                        s.polygon = None;
                        s.shape_adjustment = None;
                        s.freehand = false;
                        s.combine = None;
                        s.frozen_layers = None;
                    }
                    s.phase = ScreenshotPhase::Idle;
                    s.long = None;
                    command(ScreenshotCommand::Restore { session })
                }
                Ok(SaveOutcome::Cancelled) => {
                    s.phase = ScreenshotPhase::Editing;
                    vec![]
                }
                Err(error) => {
                    s.phase = ScreenshotPhase::Editing;
                    s.error = Some(error.to_string());
                    vec![]
                }
            }
        }
        ScreenshotEvent::Cancelled { session }
            if s.session == session && s.masked_ocr_from.is_some() =>
        {
            if !s.masked_ocr_view {
                s.phase = s.masked_ocr_from.take().unwrap();
            }
            vec![]
        }
        ScreenshotEvent::Cancelled { session }
            if s.session == session && s.multi.as_ref().is_some_and(|batch| batch.running) =>
        {
            command(ScreenshotCommand::StopRegions(
                session,
                s.multi.as_ref().unwrap().request,
            ))
        }
        ScreenshotEvent::Cancelled { session } | ScreenshotEvent::Failed { session, .. }
            if s.session == session && s.active() =>
        {
            if let Some(recording) = &s.recording {
                return recording::reduce(
                    s,
                    recording::Event::Input {
                        identity: recording.lifecycle.identity,
                        event: super::screen_recording::Event::Cancel,
                    },
                );
            }
            s.quick_directory_pending = false;
            if let ScreenshotEvent::Failed { error, .. } = event {
                s.error = Some(error);
            }
            s.shortcut_pending = None;
            s.custom_capture = None;
            s.multi = None;
            s.masked_edit = None;
            s.mask_revision = None;
            s.masked_ocr_from = None;
            s.masked_ocr_view = false;
            s.windows = None;
            s.polygon = None;
            s.shape_adjustment = None;
            s.freehand = false;
            s.combine = None;
            s.refresh = None;
            s.phase = ScreenshotPhase::Idle;
            s.element_pending = None;
            s.long = None;
            s.color_pending = None;
            s.color_result = None;
            command(ScreenshotCommand::Restore { session })
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppEvent,
        domain::{
            annotation::Session,
            annotation_export::{ExportEvent, ExportSnapshot},
            settings::Settings,
        },
    };
    use std::sync::Arc;
    #[test]
    fn masked_recognition_restores_selection_and_rejects_late_results() {
        let mut state = begin();
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.combine = Some(Default::default());
        state.screenshot.combine.as_mut().unwrap().mask = Arc::new(vec![bounds()]);
        let start = AppEvent::Screenshot(ScreenshotEvent::RecognizeMask {
            session: 1,
            version: 0,
            output: super::super::ocr::Output::View,
        });
        assert!(matches!(
            state.reduce(start).as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Recognize {
                mask: Some(_),
                raw: false,
                ..
            })]
        ));
        let operation = state.screenshot.operation;
        let text = || {
            AppEvent::Screenshot(ScreenshotEvent::RecognitionText {
                session: 1,
                operation,
                text: super::super::ocr::ResultText("fixture".into()),
            })
        };
        assert!(matches!(
            state.reduce(text()).as_slice(),
            [AppCommand::Screenshot(
                ScreenshotCommand::PresentMaskedRecognition(..)
            )]
        ));
        assert!(state.reduce(text()).is_empty());
        state.reduce(AppEvent::Screenshot(
            ScreenshotEvent::CloseMaskRecognition {
                session: 1,
                operation,
            },
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert!(state.screenshot.confirmed_mask().is_some());
        assert!(state.reduce(text()).is_empty());
    }

    #[test]
    fn masked_copy_returns_to_editing_after_failure_or_cancel() {
        use super::super::ocr::Output;
        let mut state = begin();
        state.screenshot.phase = ScreenshotPhase::Editing;
        state.screenshot.masked_edit = Some(MaskedEdit {
            bounds: bounds(),
            mask: Arc::new(vec![bounds()]),
            request: 9,
            preparing: false,
        });
        for outcome in [
            Some(OcrOutcome::Copied),
            Some(OcrOutcome::RecognitionFailed),
            None,
        ] {
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::RecognizeMask {
                session: 1,
                version: 0,
                output: Output::Copy,
            }));
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Recognizing);
            let operation = state.screenshot.operation;
            state.reduce(AppEvent::Screenshot(match outcome {
                Some(outcome) => ScreenshotEvent::Recognized {
                    session: 1,
                    operation,
                    outcome,
                },
                None => ScreenshotEvent::CloseMaskRecognition {
                    session: 1,
                    operation,
                },
            }));
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Editing);
            assert_eq!(state.screenshot.masked_edit.as_ref().unwrap().request, 9);
            assert!(state.screenshot.last_region.is_none());
        }
    }

    #[test]
    fn masked_editor_roundtrip_preserves_shape_and_r_and_rejects_old_preparation() {
        let mut state = begin();
        let mask = Arc::new(vec![bounds()]);
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.layout = vec![bounds()];
        state.screenshot.freehand = true;
        let polygon = super::super::screenshot_polygon::Polygon {
            points: vec![Point { x: -1, y: -1 }],
            mask: Some(mask.clone()),
        };
        state.screenshot.polygon = Some(polygon.clone());
        let last = LastRegion {
            bounds: bounds(),
            layout: vec![bounds()],
        };
        state.screenshot.last_region = Some(last.clone());
        let start = || {
            AppEvent::Screenshot(ScreenshotEvent::AnnotateMask {
                session: 1,
                version: 0,
            })
        };
        let ready = |request| {
            AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
                session: 1,
                request,
                result: Ok(()),
            })
        };
        assert!(matches!(
            state.reduce(start()).as_slice(),
            [AppCommand::Screenshot(
                ScreenshotCommand::PrepareMaskEditor { .. }
            )]
        ));
        assert!(state.reduce(start()).is_empty());
        let first = state.screenshot.operation;
        state.reduce(ready(first));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Editing);
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::ReturnToMask {
            session: 1,
            request: first,
        }));
        assert_eq!(state.screenshot.polygon, Some(polygon));
        state.reduce(start());
        let second = state.screenshot.operation;
        state.reduce(ready(first));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        state.reduce(ready(second));
        state.screenshot.phase = ScreenshotPhase::Output;
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
            session: 1,
            operation: second,
            result: Ok(SaveOutcome::Cancelled),
        }));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Editing);
        state.screenshot.phase = ScreenshotPhase::Output;
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
            session: 1,
            operation: second,
            result: Ok(SaveOutcome::Saved),
        }));
        assert_eq!(state.screenshot.last_region, Some(last));
        assert!(state.screenshot.masked_edit.is_none());
    }

    #[test]
    fn annotated_mask_revision_commits_only_the_current_prepared_selection() {
        use super::super::{screenshot_combine::Mode, screenshot_polygon::Polygon};
        let mut app = begin();
        let s = &mut app.screenshot;
        let rect = bounds();
        let original = Arc::new(vec![rect]);
        s.phase = ScreenshotPhase::Editing;
        s.bounds = Some(rect);
        s.operation = 8;
        s.layout = vec![rect];
        s.polygon = Some(Polygon {
            points: Vec::new(),
            mask: Some(original.clone()),
        });
        s.masked_edit = Some(MaskedEdit {
            mask: original.clone(),
            bounds: rect,
            request: 8,
            preparing: false,
        });
        let change = || {
            AppEvent::Screenshot(ScreenshotEvent::ReviseMask {
                session: 1,
                request: 8,
                mode: Mode::Remove,
                change: MaskChange::Polygon(vec![
                    Point { x: -20, y: -10 },
                    Point { x: 20, y: -10 },
                    Point { x: 20, y: 10 },
                    Point { x: -20, y: 10 },
                ]),
            })
        };
        let prepared = |request, result| {
            AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
                session: 1,
                request,
                result,
            })
        };
        assert!(matches!(
            app.reduce(change()).as_slice(),
            [AppCommand::Screenshot(
                ScreenshotCommand::PrepareMaskEditor { .. }
            )]
        ));
        assert_eq!(app.screenshot.masked_edit.as_ref().unwrap().mask, original);
        assert!(app.reduce(change()).is_empty());
        app.reduce(AppEvent::Screenshot(ScreenshotEvent::CancelMaskRevision(
            1, 9,
        )));
        app.reduce(prepared(9, Ok(())));
        assert_eq!(app.screenshot.masked_edit.as_ref().unwrap().request, 8);
        app.reduce(change());
        app.reduce(prepared(10, Err(crate::Error::new("test"))));
        assert_eq!(app.screenshot.masked_edit.as_ref().unwrap().mask, original);
        app.reduce(change());
        app.reduce(prepared(11, Ok(())));
        let masked = app.screenshot.masked_edit.as_ref().unwrap();
        assert_eq!(masked.request, 11);
        assert_eq!(masked.bounds, rect);
        assert_ne!(masked.mask, original);
        assert_eq!(app.screenshot.confirmed_mask(), Some(masked.mask.clone()));
        assert_eq!(app.screenshot.phase, ScreenshotPhase::Editing);
    }

    #[test]
    fn selection_switch_checks_version_content_and_frozen_window_evidence() {
        let mut state = begin();
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        let switch = |version, mode, discard| {
            AppEvent::Screenshot(ScreenshotEvent::SwitchMode {
                session: 1,
                version,
                mode,
                discard,
            })
        };
        state.reduce(switch(0, SelectionMode::Windows, false));
        assert_eq!(state.screenshot.mode_version, 0);
        state.reduce(switch(0, SelectionMode::Polygon, false));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::PolygonEdit(
            1,
            super::super::screenshot_polygon::Edit::Add(Point { x: 0, y: 0 }),
        )));
        state.reduce(switch(1, SelectionMode::Combine, false));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Polygon);
        state.reduce(switch(0, SelectionMode::Combine, true));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Polygon);
        state.reduce(switch(1, SelectionMode::Combine, true));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Combine);
        assert!(state.screenshot.polygon.is_none());
        assert_eq!(state.screenshot.session, 1);
        state.reduce(switch(2, SelectionMode::Rectangle, false));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Rectangle);
        assert_eq!(state.screenshot.layout, vec![bounds()]);
    }

    fn request(session: u64, operation: u64, bounds: Rect) -> ExportRequest {
        ExportRequest {
            session,
            request: operation,
            snapshot: Arc::new(ExportSnapshot {
                cursor: None,
                session: Arc::new(Session::new()),
                monitor: bounds,
                scale: 1.,
                monitors: vec![(bounds, 1.)],
                excluded: vec![],
                owner: None,
                name: String::new(),
                title: String::new(),
            }),
        }
    }
    fn bounds() -> Rect {
        Rect {
            left: -100,
            top: -50,
            right: 100,
            bottom: 100,
        }
    }
    fn begin() -> AppState {
        let mut s = AppState::new(Settings::default());
        s.reduce(AppEvent::AnnotationExport(ExportEvent::Opened {
            session: 42,
        }));
        let commands = s.reduce(AppEvent::Screenshot(ScreenshotEvent::Requested(request(
            42,
            1,
            bounds(),
        ))));
        assert!(matches!(
            &commands[0],
            AppCommand::Screenshot(ScreenshotCommand::Prepare { session: 1, .. })
        ));
        s
    }
    #[test]
    fn preset_rechecks_the_layout_of_the_actual_capture() {
        let mut state = begin();
        state.screenshot.preset_region = Some(LastRegion {
            bounds: bounds(),
            layout: vec![bounds()],
        });
        let mut different = bounds();
        different.right += 1;
        let commands = state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![different]),
        }));
        assert!(matches!(
            commands.as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Restore {
                session: 1
            })]
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert!(state.screenshot.preset_region.is_none());
        assert!(state.screenshot.last_region.is_none());
    }

    #[test]
    fn view_recognition_retires_editor_and_rejects_late_results() {
        use super::super::ocr::{Output, ResultText};
        let mut state = begin();
        state.screenshot.phase = ScreenshotPhase::Editing;
        state.screenshot.bounds = Some(bounds());
        assert!(matches!(
            state
                .reduce(AppEvent::Screenshot(ScreenshotEvent::ViewRecognition {
                    session: 1,
                    bounds: bounds(),
                }))
                .as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Recognize {
                output: Output::View,
                ..
            })]
        ));
        let event = ScreenshotEvent::RecognitionText {
            session: 1,
            operation: state.screenshot.operation,
            text: ResultText("第一行\nSecond line".into()),
        };
        assert!(matches!(
            state.reduce(AppEvent::Screenshot(event.clone())).as_slice(),
            [
                AppCommand::Screenshot(ScreenshotCommand::Restore { session: 1 }),
                AppCommand::Screenshot(ScreenshotCommand::PresentRecognition(_))
            ]
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert!(state.reduce(AppEvent::Screenshot(event)).is_empty());
    }
    #[test]
    fn custom_capture_uses_the_new_frame_after_a_fractional_delay() {
        let mut state = AppState::default();
        let custom = CustomCapture {
            size: Some((40, 30)),
            position: Some(Point { x: -50, y: -20 }),
            delay_ms: 500,
        };
        let reduce = |state: &mut AppState, event| state.reduce(AppEvent::Screenshot(event));
        assert!(matches!(
            reduce(
                &mut state,
                ScreenshotEvent::CustomRequested(ShortcutTrigger::default(), custom)
            )
            .as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::FreezeShortcut {
                id: 1,
                ..
            })]
        ));
        let frozen = request(90, 1, bounds());
        assert!(matches!(
            reduce(&mut state, ScreenshotEvent::ShortcutFrozen { id: 1, origin: CaptureOrigin::Background, request: frozen.clone() }).as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Countdown { session: 1, delay, .. })]
                if delay.as_millis() == 500
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::CountingDown);
        assert_eq!(state.screenshot.custom_capture, Some(custom));
        assert!(matches!(
            reduce(
                &mut state,
                ScreenshotEvent::DelayElapsed {
                    session: 1,
                    request: frozen
                }
            )
            .as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Prepare {
                session: 1,
                ..
            })]
        ));
        let display = Rect {
            left: -100,
            top: -100,
            right: 100,
            bottom: 100,
        };
        reduce(
            &mut state,
            ScreenshotEvent::Prepared {
                session: 1,
                result: Ok(vec![display]),
            },
        );
        assert_eq!(
            state
                .screenshot
                .custom_capture
                .and_then(|custom| custom.initial_bounds(&[display], Point::default())),
            Some(Rect {
                left: -50,
                top: -20,
                right: -10,
                bottom: 10
            })
        );
        reduce(
            &mut state,
            ScreenshotEvent::Selected {
                session: 1,
                bounds: Rect {
                    left: -50,
                    top: -20,
                    right: -10,
                    bottom: 10,
                },
            },
        );
        assert!(state.screenshot.custom_capture.is_none());
    }

    #[test]
    fn custom_capture_scales_oversized_dimensions_but_position_alone_stays_unconfirmed() {
        let display = Rect {
            left: -1600,
            top: 0,
            right: 0,
            bottom: 900,
        };
        let cursor = Point { x: -100, y: 100 };
        let custom = CustomCapture {
            size: Some((3200, 1800)),
            position: None,
            delay_ms: 0,
        };
        assert_eq!(custom.initial_bounds(&[display], cursor), Some(display));
        let custom = CustomCapture {
            size: None,
            position: Some(cursor),
            ..custom
        };
        assert!(custom.initial_bounds(&[display], cursor).is_none());
        assert!(
            !CustomCapture {
                delay_ms: 123,
                ..custom
            }
            .valid()
        );
    }

    #[test]
    fn windowless_shortcut_requires_its_current_freeze_and_deduplicates() {
        let mut s = AppState::default();
        let cmd = s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutRequested(
            ShortcutTrigger::default(),
        )));
        assert_eq!(
            cmd,
            vec![AppCommand::Screenshot(ScreenshotCommand::FreezeShortcut {
                id: 1,
                trigger: ShortcutTrigger::default()
            })]
        );
        assert!(s.screenshot.active());
        assert!(s.annotation_export.session.is_none());
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutRequested(
                ShortcutTrigger::default()
            )))
            .is_empty()
        );
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutFrozen {
                id: 2,
                origin: CaptureOrigin::Background,
                request: request(90, 1, bounds()),
            }))
            .is_empty()
        );
        let cmd = s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutFrozen {
            id: 1,
            origin: CaptureOrigin::Background,
            request: request(90, 1, bounds()),
        }));
        assert!(matches!(
            cmd.as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Prepare {
                session: 1,
                ..
            })]
        ));
        assert_eq!(s.screenshot.origin, CaptureOrigin::Background);
        assert!(
            s.annotation_export.session.is_none(),
            "no fake toolbar-opened event"
        );
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
            session: 1,
        }));
        assert!(!s.screenshot.active());
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutRequested(
            ShortcutTrigger::default(),
        )));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutUnavailable {
            id: 1,
        }));
        assert_eq!(s.screenshot.shortcut_pending, Some(2));
        s.reduce(AppEvent::ExitRequested);
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutFrozen {
                id: 2,
                origin: CaptureOrigin::Background,
                request: request(90, 2, bounds()),
            }))
            .is_empty()
        );
    }
    #[test]
    fn rejected_toolbar_freeze_releases_only_its_pending_shortcut() {
        let mut s = AppState::default();
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutRequested(
            Default::default(),
        )));
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutFrozen {
                id: 1,
                origin: CaptureOrigin::Toolbar,
                request: request(77, 1, bounds()),
            }))
            .is_empty()
        );
        assert!(!s.screenshot.active());
        assert!(
            !s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutRequested(
                Default::default()
            )))
            .is_empty()
        );
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutFrozen {
            id: 1,
            origin: CaptureOrigin::Toolbar,
            request: request(77, 1, bounds()),
        }));
        assert_eq!(s.screenshot.shortcut_pending, Some(2));
    }

    #[test]
    fn shortcut_never_cancels_an_existing_pin_editor_or_ocr() {
        let mut s = AppState::default();
        let pin = super::super::pinned_image::State {
            editing: Some(8),
            ..Default::default()
        };
        s.pinned_images.insert(1, pin);
        let old = s.clone();
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutRequested(
                ShortcutTrigger::default()
            )))
            .is_empty()
        );
        assert_eq!(s, old);
        s.pinned_images.clear();
        for phase in [
            super::super::ocr::OcrPhase::Capturing,
            super::super::ocr::OcrPhase::Recognizing,
        ] {
            s.ocr.phase = phase;
            let old = s.clone();
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::ShortcutRequested(
                    ShortcutTrigger::default()
                )))
                .is_empty()
            );
            assert_eq!(s, old);
        }
    }

    #[test]
    fn delay_starts_without_capture_and_only_current_deadline_can_prepare() {
        for seconds in [3, 5, 10] {
            let mut s = begin();
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
                session: 1,
            }));
            let r = request(42, 1, bounds());
            let commands = s.reduce(AppEvent::Screenshot(ScreenshotEvent::Delayed {
                request: r.clone(),
                seconds,
            }));
            assert!(
                matches!(&commands[..],[AppCommand::Screenshot(ScreenshotCommand::Countdown { session:2, delay,.. })] if *delay==std::time::Duration::from_secs(u64::from(seconds)))
            );
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Requested(r.clone())))
                    .is_empty()
            );
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Delayed {
                    request: r.clone(),
                    seconds: 5
                }))
                .is_empty()
            );
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::DelayElapsed {
                    session: 1,
                    request: r.clone()
                }))
                .is_empty()
            );
            assert_eq!(s.screenshot.phase, ScreenshotPhase::CountingDown);
            let commands = s.reduce(AppEvent::Screenshot(ScreenshotEvent::DelayElapsed {
                session: 2,
                request: r.clone(),
            }));
            assert!(matches!(
                &commands[..],
                [AppCommand::Screenshot(ScreenshotCommand::Prepare {
                    session: 2,
                    ..
                })]
            ));
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::DelayElapsed {
                    session: 2,
                    request: r
                }))
                .is_empty()
            );
        }
    }
    #[test]
    fn cancelled_delay_rejects_late_deadline_and_preserves_region_and_image_history() {
        let mut s = begin();
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
            session: 1,
        }));
        s.screenshot.last_region = Some(LastRegion {
            bounds: bounds(),
            layout: vec![bounds()],
        });
        let before = s.image_history.clone();
        let last = s.screenshot.last_region.clone();
        let r = request(42, 1, bounds());
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Delayed {
            request: r.clone(),
            seconds: 3,
        }));
        assert!(matches!(
            &s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
                session: 2
            }))[..],
            [AppCommand::Screenshot(ScreenshotCommand::Restore {
                session: 2
            })]
        ));
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::DelayElapsed {
                session: 2,
                request: r
            }))
            .is_empty()
        );
        assert_eq!(s.image_history, before);
        assert_eq!(s.screenshot.last_region, last);
    }
    #[test]
    fn delay_rejects_invalid_durations_and_busy_workflows() {
        let mut s = begin();
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
            session: 1,
        }));
        for seconds in [0, 1, 2, 4, 255] {
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Delayed {
                    request: request(42, 1, bounds()),
                    seconds
                }))
                .is_empty()
            );
        }
        s.image_history.window = Some(super::super::image_history::workflow::Window {
            id: 1,
            anchor: super::super::geometry::Point { x: 0, y: 0 },
            selected: None,
            operation: 1,
            busy: true,
            error: false,
        });
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Delayed {
                request: request(42, 1, bounds()),
                seconds: 3
            }))
            .is_empty()
        );
        s.image_history.window = None;
        s.ocr.phase = super::super::ocr::OcrPhase::Recognizing;
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Delayed {
                request: request(42, 1, bounds()),
                seconds: 3
            }))
            .is_empty()
        );
        s.ocr.phase = super::super::ocr::OcrPhase::Error;
        assert!(
            !s.reduce(AppEvent::Screenshot(ScreenshotEvent::Delayed {
                request: request(42, 1, bounds()),
                seconds: 3
            }))
            .is_empty()
        );
    }
    #[test]
    fn cropped_long_output_requires_valid_image_metadata_and_ignores_stale_results() {
        use super::super::long_capture::{
            Feedback,
            workflow::{Phase, State},
        };
        let full = Rect {
            left: 0,
            top: 0,
            right: 600,
            bottom: 2000,
        };
        let crop = Rect {
            left: 80,
            top: 200,
            right: 520,
            bottom: 1800,
        };
        for phase in [Phase::Editing, Phase::Capturing] {
            for metadata in [false, true] {
                let mut s = AppState::default();
                s.screenshot.session = 10;
                s.screenshot.phase = ScreenshotPhase::Editing;
                s.screenshot.bounds = Some(full);
                s.screenshot.long = Some(State {
                    operation: 1,
                    source: full,
                    phase,
                    sequence: 1,
                    width: 600,
                    height: 2000,
                    feedback: Feedback::Accepted,
                    target: None,
                    auto_scroll: Default::default(),
                    trim_pending: false,
                    axis: Default::default(),
                    axis_locked: false,
                    axis_pending: None,
                    axis_request: 0,
                });
                let mut req = request(10, 2, crop);
                if metadata {
                    Arc::make_mut(&mut Arc::make_mut(&mut req.snapshot).session)
                        .set_image_crop(crop, full);
                }
                let commands = s.reduce(AppEvent::Screenshot(ScreenshotEvent::Output {
                    session: 10,
                    operation: 2,
                    kind: ScreenshotOutput::Copy,
                    request: req,
                }));
                assert_eq!(!commands.is_empty(), phase == Phase::Editing && metadata);
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
                    session: 9,
                    operation: 2,
                    result: Ok(SaveOutcome::Saved),
                }));
                assert_eq!(s.screenshot.session, 10);
            }
        }
    }
    #[test]
    fn screenshot_auto_save_uses_the_accepted_copy_only_once() {
        for (enabled, masked, expected) in [
            (true, false, true),
            (false, false, false),
            (true, true, false),
        ] {
            let mut state = AppState::new(Settings {
                screenshot_auto_save: enabled,
                screenshot_save_prefix: super::super::screenshot_save_name::Prefix::parse(
                    "报表 1.0",
                )
                .unwrap(),
                quick_save_directory: Some("D:/screenshots".into()),
                ..Settings::default()
            });
            let b = bounds();
            state.screenshot.session = 1;
            state.screenshot.operation = 2;
            state.screenshot.phase = ScreenshotPhase::Output;
            state.screenshot.output_kind = Some(ScreenshotOutput::Copy);
            state.screenshot.bounds = Some(b);
            state.screenshot.layout = vec![b];
            if masked {
                state.screenshot.masked_edit = Some(MaskedEdit {
                    mask: Arc::new(vec![b]),
                    bounds: b,
                    request: 1,
                    preparing: false,
                });
                state.screenshot.combine = Some(Default::default());
            }
            let pixels = Arc::new(crate::ports::screen_capture::CapturedRegion {
                bounds: b,
                pixels: vec![0, 0, 0, 255],
            });
            let copied = AppEvent::Screenshot(ScreenshotEvent::ImageCopied {
                session: 1,
                operation: 2,
                name: "Lexift-20261122-143052.png".into(),
                image: CopiedImage(pixels.clone()),
            });
            let commands = state.reduce(copied.clone());
            let job = commands.iter().find_map(|command| match command {
                AppCommand::Screenshot(ScreenshotCommand::AutoSave {
                    name,
                    directory,
                    image,
                    ..
                }) => {
                    assert_eq!(name, "报表 1.0-20261122-143052.png");
                    assert_eq!(directory, "D:/screenshots");
                    assert!(Arc::ptr_eq(&image.0, &pixels));
                    Some(())
                }
                _ => None,
            });
            assert_eq!(job.is_some(), expected);
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
            assert_eq!(state.screenshot.last_region.is_some(), !masked);
            assert!(state.reduce(copied).is_empty());
        }
    }

    #[test]
    fn quick_save_freezes_the_confirmed_prefix_without_renaming_other_exports() {
        use super::super::screenshot_save_name::Prefix;
        for kind in [
            ScreenshotOutput::QuickSave,
            ScreenshotOutput::Save,
            ScreenshotOutput::Copy,
        ] {
            let mut state = begin();
            state.settings.screenshot_save_prefix = Prefix::parse("报表").unwrap();
            state.desired_settings.screenshot_save_prefix = Prefix::parse("尚未生效").unwrap();
            let bounds = bounds();
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
                session: 1,
                result: Ok(vec![bounds]),
            }));
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
                session: 1,
                bounds,
            }));
            let mut request = request(1, 1, bounds);
            Arc::make_mut(&mut request.snapshot).name = "Lexift-20261122-143052.png".into();
            let commands = state.reduce(AppEvent::Screenshot(ScreenshotEvent::Output {
                session: 1,
                operation: 1,
                kind,
                request,
            }));
            state.settings.screenshot_save_prefix = Prefix::parse("随后修改").unwrap();
            assert!(commands.iter().any(|command| match command {
                AppCommand::Screenshot(ScreenshotCommand::Output {
                    quick_save_name,
                    request,
                    ..
                }) => {
                    assert_eq!(request.snapshot.name, "Lexift-20261122-143052.png");
                    assert_eq!(
                        quick_save_name.as_deref(),
                        (kind == ScreenshotOutput::QuickSave).then_some("报表-20261122-143052.png")
                    );
                    true
                }
                _ => false,
            }));
        }
    }

    #[test]
    fn automatic_decoration_is_confirmed_only_after_a_successful_save() {
        use super::super::{screenshot_decoration::Preference, settings::SettingsChange};
        let mut state = AppState::default();
        state.screenshot.session = 2;
        state.screenshot.phase = ScreenshotPhase::Editing;
        let preference = Preference {
            automatic: true,
            enabled: true,
            strength: 27,
            ..Default::default()
        };
        let event = |session| {
            AppEvent::Screenshot(ScreenshotEvent::RememberDecoration {
                session,
                preference,
            })
        };
        assert!(state.reduce(event(1)).is_empty());
        let commands = state.reduce(event(2));
        let [AppCommand::PersistSettings { settings, change }] = commands.as_slice() else {
            panic!("could not save the selected screenshot style");
        };
        assert_eq!(settings.screenshot_decoration, preference);
        assert!(!state.screenshot.decoration.automatic);
        assert!(state.reduce(event(2)).is_empty());
        state.reduce(AppEvent::SettingsSaveFailed {
            change: change.clone(),
            error: "test settings failure".into(),
        });
        assert!(state.screenshot.decoration_pending.is_none());
        assert!(!state.screenshot.decoration.automatic);
        assert!(state.screenshot.error.is_some());
        assert!(!state.reduce(event(2)).is_empty());
        state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: settings.clone(),
            config: state.runtime_config.clone(),
            change: SettingsChange::ScreenshotDecoration(preference),
        });
        assert_eq!(state.screenshot.decoration, preference);
        assert_eq!(state.settings.screenshot_decoration, preference);
        assert!(state.screenshot.decoration_pending.is_none());
    }

    #[test]
    fn completed_shape_offers_a_mode_and_only_persisted_preferences_affect_the_next_capture() {
        use super::super::settings::SettingsChange;
        let mut state = AppState::default();
        state.screenshot.session = 8;
        state.screenshot.operation = 3;
        state.screenshot.phase = ScreenshotPhase::Output;
        state.screenshot.freehand = true;
        state.screenshot.polygon = Some(Default::default());
        let complete = |operation, result| {
            AppEvent::Screenshot(ScreenshotEvent::MaskedOutputFinished(8, operation, result))
        };
        state.reduce(complete(2, Ok(SaveOutcome::Saved)));
        assert!(state.screenshot.mode_offer.is_none());
        state.reduce(complete(3, Ok(SaveOutcome::Saved)));
        let offer = state.screenshot.mode_offer.unwrap();
        assert_eq!(offer.mode, SelectionMode::Freehand);
        let answer = |offer| {
            AppEvent::Screenshot(ScreenshotEvent::ResolveModeOffer {
                offer,
                keep: true,
                do_not_ask: true,
            })
        };
        assert!(
            state
                .reduce(answer(ModeOffer {
                    operation: 2,
                    ..offer
                }))
                .is_empty()
        );
        let commands = state.reduce(answer(offer));
        let [AppCommand::PersistSettings { settings, .. }] = commands.as_slice() else {
            panic!("requested mode was not persisted")
        };
        assert_eq!(state.settings.screenshot_mode, ModePreference::default());
        let preference = ModePreference {
            mode: SelectionMode::Freehand,
            ask: false,
        };
        assert_eq!(settings.screenshot_mode, preference);
        state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: settings.clone(),
            config: state.runtime_config.clone(),
            change: SettingsChange::ScreenshotMode(preference),
        });
        state.screenshot.session = 9;
        state.screenshot.phase = ScreenshotPhase::Preparing;
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 9,
            result: Ok(vec![]),
        }));
        assert!(state.screenshot.freehand);
        assert!(state.screenshot.mode_offer.is_none());

        state.screenshot = ScreenshotState {
            session: 10,
            phase: ScreenshotPhase::Preparing,
            ..Default::default()
        };
        state.settings.screenshot_mode.mode = SelectionMode::Windows;
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 10,
            result: Ok(vec![]),
        }));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Rectangle);
    }

    #[test]
    fn save_prefix_only_changes_after_successful_persistence() {
        use super::super::{screenshot_save_name::Prefix, settings::SettingsChange};
        let mut state = AppState::default();
        let prefix = Prefix::parse("测试 2.0").unwrap();
        let change = SettingsChange::ScreenshotSavePrefix(prefix.clone());
        let request = || AppEvent::SettingsChangeRequested {
            change: change.clone(),
        };
        let commands = state.reduce(request());
        assert!(
            matches!(&commands[..], [AppCommand::PersistSettings { settings, .. }]
            if settings.screenshot_save_prefix == prefix)
        );
        assert_eq!(state.settings.screenshot_save_prefix.as_str(), "Lexift");
        assert_eq!(
            state.desired_settings.screenshot_save_prefix.as_str(),
            "Lexift"
        );
        state.reduce(AppEvent::SettingsSaveFailed {
            change: change.clone(),
            error: "fixture failure".into(),
        });
        assert_eq!(state.settings.screenshot_save_prefix.as_str(), "Lexift");
        let commands = state.reduce(request());
        let [AppCommand::PersistSettings { settings, .. }] = commands.as_slice() else {
            panic!("prefix was not retried")
        };
        state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: settings.clone(),
            config: state.runtime_config.clone(),
            change,
        });
        assert_eq!(state.settings.screenshot_save_prefix, prefix);
        assert_eq!(state.desired_settings.screenshot_save_prefix, prefix);
    }

    #[test]
    fn save_directory_picker_cancels_and_commits_the_first_enable_atomically() {
        let mut state = AppState::default();
        let request = |request| {
            AppEvent::Screenshot(ScreenshotEvent::SaveDirectoryRequested {
                owner: None,
                request,
                enable: true,
            })
        };
        let chosen = |request| {
            AppEvent::Screenshot(ScreenshotEvent::SaveDirectorySelected {
                request,
                enable: true,
                directory: Ok(Some("D:/screenshots".into())),
            })
        };
        assert!(!state.reduce(request(1)).is_empty());
        assert!(state.reduce(request(2)).is_empty());
        assert!(
            state
                .reduce(AppEvent::Screenshot(ScreenshotEvent::SaveDirectoryClosed(
                    1
                )))
                .is_empty()
        );
        assert!(state.reduce(chosen(1)).is_empty());
        assert!(!state.reduce(request(2)).is_empty());
        let commands = state.reduce(chosen(2));
        assert!(
            matches!(&commands[..], [AppCommand::PersistSettings { settings, .. }]
            if settings.screenshot_auto_save && settings.quick_save_directory.as_deref() == Some("D:/screenshots"))
        );
        assert!(!state.settings.screenshot_auto_save);
        assert!(state.settings.quick_save_directory.is_none());
    }

    #[test]
    fn quick_directory_selection_is_session_owned_and_does_not_complete_an_output() {
        let mut state = AppState::default();
        state.screenshot.session = 7;
        state.screenshot.phase = ScreenshotPhase::Editing;
        let choose = || {
            AppEvent::Screenshot(ScreenshotEvent::ChooseQuickDirectory {
                session: 7,
                owner: None,
                title: String::new(),
            })
        };
        assert_eq!(state.reduce(choose()).len(), 1);
        assert!(state.screenshot.quick_directory_pending);
        assert!(state.reduce(choose()).is_empty());
        let operation = state.screenshot.operation;
        state.reduce(AppEvent::Screenshot(
            ScreenshotEvent::QuickDirectoryChosen {
                session: 7,
                operation: operation - 1,
                result: Ok(()),
            },
        ));
        assert!(state.screenshot.quick_directory_pending);
        state.reduce(AppEvent::Screenshot(
            ScreenshotEvent::QuickDirectoryChosen {
                session: 7,
                operation,
                result: Err(crate::Error::new("fixture failure")),
            },
        ));
        assert!(state.screenshot.editable());
        assert_eq!(state.screenshot.error.as_deref(), Some("fixture failure"));
        assert!(state.screenshot.last_region.is_none());
    }

    #[test]
    fn last_region_records_only_successful_image_outputs_and_uses_final_bounds() {
        for kind in [
            ScreenshotOutput::Copy,
            ScreenshotOutput::Save,
            ScreenshotOutput::QuickSave,
            ScreenshotOutput::Pin,
        ] {
            let mut s = begin();
            let previous = LastRegion {
                bounds: bounds(),
                layout: vec![bounds()],
            };
            s.screenshot.last_region = Some(previous.clone());
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
                session: 1,
                result: Ok(vec![bounds()]),
            }));
            let adjusted = Rect {
                left: -50,
                top: -20,
                right: 90,
                bottom: 80,
            };
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
                session: 1,
                bounds: adjusted,
            }));
            for (operation, result) in [
                (1, Err(crate::Error::new("fixture"))),
                (2, Ok(SaveOutcome::Cancelled)),
                (3, Ok(SaveOutcome::Saved)),
            ] {
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Output {
                    session: 1,
                    operation,
                    kind,
                    request: request(1, operation, adjusted),
                }));
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
                    session: 99,
                    operation,
                    result: Ok(SaveOutcome::Saved),
                }));
                assert_eq!(s.screenshot.last_region, Some(previous.clone()));
                // Geometry cannot change after the output snapshot was frozen.
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
                    session: 1,
                    bounds: bounds(),
                }));
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
                    session: 1,
                    operation,
                    result,
                }));
                assert_eq!(
                    s.screenshot.last_region.as_ref().unwrap().bounds,
                    if operation == 3 { adjusted } else { bounds() }
                );
            }
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Requested(request(
                42,
                1,
                bounds(),
            ))));
            assert_eq!(s.screenshot.session, 2);
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
                session: 2,
                result: Ok(vec![bounds()]),
            }));
            assert_eq!(s.screenshot.reusable_region(), Some(adjusted));
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
                session: 2,
            }));
            assert_eq!(s.screenshot.last_region.unwrap().bounds, adjusted);
        }
    }
    #[test]
    fn reuse_layout_is_physical_order_independent_and_requests_are_scoped() {
        let mut s = begin();
        let left = Rect {
            left: -300,
            top: -50,
            right: -100,
            bottom: 100,
        };
        let saved = LastRegion {
            bounds: bounds(),
            layout: vec![left, bounds()],
        };
        s.screenshot.last_region = Some(saved.clone());
        assert_eq!(s.screenshot.reusable_region(), None);
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds(), left]),
        }));
        assert_eq!(s.screenshot.reusable_region(), Some(bounds()));
        let event = ScreenshotEvent::ReuseRegion {
            session: 1,
            host: 12,
            request: 1,
        };
        assert!(
            matches!(s.reduce(AppEvent::Screenshot(event.clone())).as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::ReuseRegion { session: 1, host: 12, request: 1, bounds: Some(b) })] if *b == bounds())
        );
        assert!(s.reduce(AppEvent::Screenshot(event)).is_empty());
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ReuseRegion {
                session: 0,
                host: 12,
                request: 2
            }))
            .is_empty()
        );
        s.screenshot.layout = vec![bounds()];
        assert_eq!(s.screenshot.reusable_region(), None);
        assert!(matches!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ReuseRegion {
                session: 1,
                host: 12,
                request: 2
            }))
            .as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::ReuseRegion {
                bounds: None,
                ..
            })]
        ));
        s.screenshot.layout = vec![left, bounds()];
        assert_eq!(s.screenshot.reusable_region(), Some(bounds()));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        }));
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ReuseRegion {
                session: 1,
                host: 12,
                request: 3
            }))
            .is_empty()
        );
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::CopyColor {
            session: 1,
            point: Point { x: 0, y: 0 },
            value: PickerValue::Hex(Rgb(1, 2, 3)),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ColorCopied {
            session: 1,
            request: 1,
            result: Err(crate::Error::new("fixture")),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognize {
            session: 1,
            bounds: bounds(),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognized {
            session: 1,
            operation: s.screenshot.operation,
            outcome: OcrOutcome::Copied,
        }));
        assert_eq!(s.screenshot.last_region, Some(saved));
        assert_eq!(ScreenshotState::default().last_region, None);
    }
    #[test]
    fn point_queries_replace_pending_and_ignore_cancelled_or_late_results() {
        use super::super::{
            element_candidate::{ElementQuery, ElementQueryResult},
            window_candidate::WindowCandidate,
        };
        use crate::ports::magnifier::WindowToken;
        let mut state = begin();
        let query = |request| ElementQuery {
            session: 1,
            request,
            host: 9,
            point: Point { x: 0, y: 0 },
            window: WindowCandidate {
                process_id: 0,
                window: WindowToken(7),
                bounds: bounds(),
                order: 0,
            },
        };
        let result = |request| {
            AppEvent::Screenshot(ScreenshotEvent::ElementsPrepared(ElementQueryResult {
                query: query(request),
                elements: vec![],
                leaf: false,
            }))
        };
        assert!(
            state
                .reduce(AppEvent::Screenshot(ScreenshotEvent::QueryElements(query(
                    1
                ))))
                .is_empty()
        );
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        assert!(
            !state
                .reduce(AppEvent::Screenshot(ScreenshotEvent::QueryElements(query(
                    1
                ))))
                .is_empty()
        );
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::QueryElements(query(
            2,
        ))));
        assert!(state.reduce(result(1)).is_empty());
        assert!(matches!(
            &state.reduce(result(2))[0],
            AppCommand::Screenshot(ScreenshotCommand::UpdateElements(_))
        ));
        assert!(state.reduce(result(2)).is_empty());
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::QueryElements(query(
            3,
        ))));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::CancelElements {
            session: 1,
            request: 4,
        }));
        assert!(state.reduce(result(3)).is_empty());
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::QueryElements(query(
            5,
        ))));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        }));
        assert!(state.reduce(result(5)).is_empty());
    }

    #[test]
    fn ocr_freezes_strategy_rejects_duplicates_and_closes_for_every_outcome() {
        for outcome in [
            OcrOutcome::Copied,
            OcrOutcome::Empty,
            OcrOutcome::ResourcesUnavailable,
            OcrOutcome::RecognitionFailed,
            OcrOutcome::CopyFailed,
        ] {
            let mut s = begin();
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
                session: 1,
                result: Ok(vec![bounds()]),
            }));
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
                session: 1,
                bounds: bounds(),
            }));
            s.settings.ocr_language = Some("auto".into());
            s.settings.ocr_korean_auto = true;
            let event = ScreenshotEvent::Recognize {
                session: 1,
                bounds: bounds(),
            };
            let commands = s.reduce(AppEvent::Screenshot(event.clone()));
            assert!(matches!(
                &commands[..],
                [AppCommand::Screenshot(ScreenshotCommand::Recognize {
                    session: 1,
                    operation: 1,
                    strategy: super::super::ocr::OcrRecognitionStrategy::AutomaticKorean,
                    output: super::super::ocr::Output::Copy,
                    ..
                })]
            ));
            assert_eq!(s.screenshot.phase, ScreenshotPhase::Recognizing);
            assert!(s.reduce(AppEvent::Screenshot(event)).is_empty());
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
                    session: 1,
                    bounds: Rect {
                        right: 1,
                        ..bounds()
                    }
                }))
                .is_empty()
            );
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognized {
                    session: 1,
                    operation: 0,
                    outcome
                }))
                .is_empty()
            );
            let commands = s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognized {
                session: 1,
                operation: 1,
                outcome,
            }));
            assert!(matches!(
                &commands[..],
                [AppCommand::Screenshot(ScreenshotCommand::Restore {
                    session: 1
                })]
            ));
            assert_eq!(s.screenshot.phase, ScreenshotPhase::Idle);
            assert_eq!(s.screenshot.ocr_result, Some(outcome));
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognized {
                    session: 1,
                    operation: 1,
                    outcome
                }))
                .is_empty()
            );
        }
    }
    #[test]
    fn cancelled_ocr_cannot_finish_or_override_a_new_screenshot() {
        let mut s = begin();
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognize {
            session: 1,
            bounds: bounds(),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
            session: 1,
        }));
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognized {
                session: 1,
                operation: 1,
                outcome: OcrOutcome::Copied
            }))
            .is_empty()
        );
        assert_eq!(s.screenshot.ocr_result, None);
        s.screenshot.session = 2;
        s.screenshot.phase = ScreenshotPhase::Editing;
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Recognized {
                session: 1,
                operation: 1,
                outcome: OcrOutcome::Copied
            }))
            .is_empty()
        );
        assert_eq!(s.screenshot.phase, ScreenshotPhase::Editing);
    }
    #[test]
    fn color_copy_rejects_stale_results_and_restores_only_after_success() {
        let mut s = begin();
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        let event = ScreenshotEvent::CopyColor {
            session: 1,
            point: Point { x: -10, y: 20 },
            value: PickerValue::Coordinates(Point { x: 80, y: 90 }),
        };
        assert!(matches!(
            s.reduce(AppEvent::Screenshot(event.clone())).as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::CopyColor {
                request: ColorRequest { id: 1, .. },
                ..
            })]
        ));
        assert_eq!(s.screenshot.operation, 0);
        assert!(s.reduce(AppEvent::Screenshot(event.clone())).is_empty());
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ColorCopied {
            session: 1,
            request: 99,
            result: Ok(()),
        }));
        assert!(s.screenshot.color_pending.is_some());
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ColorCopied {
            session: 1,
            request: 1,
            result: Err(crate::Error::new("fixture")),
        }));
        assert_eq!(s.screenshot.phase, ScreenshotPhase::Editing);
        assert_eq!(s.screenshot.color_result.unwrap().id, 1);
        assert_eq!(s.screenshot.bounds, Some(bounds()));
        s.reduce(AppEvent::Screenshot(event.clone()));
        let mut success = s.clone();
        assert!(matches!(
            success
                .reduce(AppEvent::Screenshot(ScreenshotEvent::ColorCopied {
                    session: 1,
                    request: 2,
                    result: Ok(()),
                }))
                .as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Restore {
                session: 1
            })]
        ));
        assert_eq!(success.screenshot.phase, ScreenshotPhase::Idle);
        assert_eq!(success.screenshot.last_region, s.screenshot.last_region);
        s.reduce(AppEvent::Screenshot(event));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Output {
            session: 1,
            operation: 1,
            kind: ScreenshotOutput::Copy,
            request: request(1, 1, bounds()),
        }));
        assert!(s.screenshot.color_pending.is_none());
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::ColorCopied {
            session: 1,
            request: 3,
            result: Ok(()),
        }));
        assert!(s.screenshot.color_result.is_none());
        assert_eq!(s.screenshot.phase, ScreenshotPhase::Output);
    }
    #[test]
    fn screenshot_rejects_duplicates_old_source_and_late_results() {
        let mut s = begin();
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Requested(request(
                42,
                1,
                bounds()
            ))))
            .is_empty()
        );
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Cancelled {
            session: 1,
        }));
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
                session: 1,
                result: Ok(vec![bounds()])
            }))
            .is_empty()
        );
        s.reduce(AppEvent::AnnotationExport(ExportEvent::Opened {
            session: 44,
        }));
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Requested(request(
                42,
                1,
                bounds()
            ))))
            .is_empty()
        );
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Requested(request(
            44,
            1,
            bounds(),
        ))));
        assert_eq!(s.screenshot.session, 2);
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Failed {
                session: 1,
                error: "old".into()
            }))
            .is_empty()
        );
        assert!(s.screenshot.active());
    }
    #[test]
    fn output_failure_cancel_and_success_have_distinct_restoration() {
        let mut s = begin();
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        }));
        for (op, result, phase) in [
            (
                1,
                Err(crate::Error::new("fixture")),
                ScreenshotPhase::Editing,
            ),
            (2, Ok(SaveOutcome::Cancelled), ScreenshotPhase::Editing),
            (3, Ok(SaveOutcome::Saved), ScreenshotPhase::Idle),
        ] {
            let event = ScreenshotEvent::Output {
                session: 1,
                operation: op,
                kind: ScreenshotOutput::Copy,
                request: request(1, op, bounds()),
            };
            assert_eq!(s.reduce(AppEvent::Screenshot(event.clone())).len(), 1);
            assert!(s.reduce(AppEvent::Screenshot(event)).is_empty());
            assert!(
                s.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
                    session: 1,
                    operation: op + 1,
                    result: Ok(SaveOutcome::Saved)
                }))
                .is_empty()
            );
            let commands = s.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
                session: 1,
                operation: op,
                result,
            }));
            assert_eq!(s.screenshot.phase, phase);
            assert_eq!(!commands.is_empty(), phase == ScreenshotPhase::Idle);
        }
    }
    #[test]
    fn prepare_failure_restores_and_screen_entrypoints_are_suppressed() {
        let mut s = begin();
        assert!(s.reduce(AppEvent::SelectionInteractionStarted).is_empty());
        assert!(
            s.reduce(AppEvent::Ocr(crate::domain::ocr::OcrEvent::Requested {
                annotation_active: false
            }))
            .is_empty()
        );
        let commands = s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Err(crate::Error::new("fixture")),
        }));
        assert_eq!(s.screenshot.phase, ScreenshotPhase::Idle);
        assert!(matches!(
            commands.as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Restore {
                session: 1
            })]
        ));
    }
    #[test]
    fn settings_restores_before_opening_and_invalid_crop_output_is_rejected() {
        let mut s = begin();
        let commands = s.reduce(AppEvent::SettingsWindowRequested);
        assert!(matches!(
            commands.first(),
            Some(AppCommand::Screenshot(ScreenshotCommand::Restore {
                session: 1
            }))
        ));
        assert!(matches!(
            commands.get(1),
            Some(AppCommand::ShowSettingsWindow)
        ));
        let mut s = begin();
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        s.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        }));
        let mut bad = bounds();
        bad.right -= 10;
        assert!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::Output {
                session: 1,
                operation: 1,
                kind: ScreenshotOutput::Save,
                request: request(1, 1, bad)
            }))
            .is_empty()
        );
        assert_eq!(s.screenshot.phase, ScreenshotPhase::Editing);
    }
}

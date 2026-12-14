//! Screenshot workflow identities; image ownership and native resources stay in adapters.
use super::region_selection::RegionNudge;
use super::{annotation_export::ExportRequest, geometry::Rect, screenshot_mask::Mask};
use super::{geometry::Point, screen_snapshot::Rgb};
use crate::ports::annotation_save::SaveOutcome;
use crate::{AppCommand, AppState, Result};
use std::{collections::VecDeque, sync::Arc};

const MAX_REGION_HISTORY: usize = 100;
const MAX_REGION_HISTORY_BYTES: usize = 32 * 1024 * 1024;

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionHistoryEntry {
    region: LastRegion,
    shape: Option<(SelectionMode, Arc<Mask>)>,
}

impl RegionHistoryEntry {
    fn owned_bytes(&self) -> usize {
        size_of::<Self>()
            + self.region.layout.capacity() * size_of::<Rect>()
            + self
                .shape
                .as_ref()
                .map_or(0, |(_, mask)| mask.owned_bytes())
    }
}

/// Metadata for a frozen desktop whose pixels are retained by the application.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryFrame {
    pub id: Option<u64>,
    pub region: Option<RegionHistoryEntry>,
    pub cursor: Option<Arc<super::screenshot_cursor::Cursor>>,
    pub include_cursor: bool,
    pub layers: Option<Arc<Vec<super::screenshot_windows::Layer>>>,
}
/// Native input context captured before the request can wait in the UI queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShortcutTrigger {
    pub point: Option<Point>,
    pub foreground: Option<crate::ports::magnifier::WindowToken>,
}
/// Last parameters confirmed in the standalone capture panel, including disabled fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomPreferences {
    pub size: (u32, u32),
    pub position: Point,
    pub fixed_size: bool,
    pub fixed_position: bool,
    pub locked: bool,
    pub delay_ms: u32,
}

impl Default for CustomPreferences {
    fn default() -> Self {
        Self {
            size: (500, 500),
            position: Point::default(),
            fixed_size: false,
            fixed_position: false,
            locked: false,
            delay_ms: 0,
        }
    }
}

impl CustomPreferences {
    pub fn valid(self) -> bool {
        self.size.0 != 0 && self.size.1 != 0 && self.capture().valid()
    }

    pub fn capture(self) -> CustomCapture {
        CustomCapture {
            size: self.fixed_size.then_some(self.size),
            position: self.fixed_position.then_some(self.position),
            delay_ms: self.delay_ms,
        }
    }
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
    pub mask: std::sync::Arc<Mask>,
    pub bounds: Rect,
    pub request: u64,
    pub preparing: bool,
    pub freehand_presentation: FreehandPresentation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FreehandPresentation {
    #[default]
    Contour,
    Dismissed,
    Cleared,
}

impl FreehandPresentation {
    pub fn hidden(self) -> bool {
        self != Self::Contour
    }

    pub fn output_available(self) -> bool {
        self != Self::Cleared
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaskChange {
    Polygon {
        points: Vec<Point>,
        double_click: Option<Point>,
    },
    Freehand(super::screenshot_freehand::Stroke),
    Rectangle(Rect),
    Window(Point),
    DismissFreehand(Point),
    ResizeWindow {
        pressed: Point,
        released: Point,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskRevision {
    pub edit: MaskedEdit,
    windows: Option<super::screenshot_windows::Selection>,
    keyboard_target: Option<MaskKeyboardTarget>,
    pub history: Option<(SelectionMode, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MaskKeyboardTarget {
    bounds: Rect,
    resized: bool,
}

impl MaskKeyboardTarget {
    fn nudge(
        &mut self,
        action: RegionNudge,
        base: Rect,
        windows: Option<&super::screenshot_windows::Selection>,
        layout: &[Rect],
        desktop: Rect,
    ) {
        if let RegionNudge::Move { dx, dy } = action {
            self.bounds = super::region_selection::translated(self.bounds, dx, dy, desktop);
            return;
        }
        let offset = Point {
            x: self.bounds.left - base.left,
            y: self.bounds.top - base.top,
        };
        if let Some(bounds) = action.resize_edges(self.bounds, desktop)
            && bounds != self.bounds
            && (self.resized
                || windows.is_some_and(|w| w.covers_rectangle(self.bounds, layout, offset)))
        {
            self.bounds = bounds;
            self.resized = true;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinSizePrompt {
    pub bounds: Rect,
    output: Box<ScreenshotCommand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinSizeDecision {
    Continue { remember: bool },
    Cancel,
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenshotState {
    pub pin_size_prompt: Option<PinSizePrompt>,
    pub decoration: super::screenshot_decoration::Preference,
    pub decoration_pending: Option<u64>,
    pub cursor: Option<std::sync::Arc<super::screenshot_cursor::Cursor>>,
    pub include_cursor: bool,
    pub recording: Option<recording::Session>,
    pub frame_version: u64,
    pub mode_version: u64,
    pub mode_offer: Option<ModeOffer>,
    pub mode_offer_operation: Option<u64>,
    pub masked_edit: Option<MaskedEdit>,
    pub mask_revision: Option<MaskRevision>,
    pub frozen_layers: Option<std::sync::Arc<Vec<super::screenshot_windows::Layer>>>,
    pub quick_directory_pending: bool,
    pub save_directory_picker: Option<u64>,
    pub output_kind: Option<ScreenshotOutput>,
    pub initial_rectangle_output: Option<Rect>,
    pub history_output_mask: Option<Arc<Mask>>,
    pub published_capture: Option<HistoryFrame>,
    pub history_position: Option<u64>,
    pub history_live_mode: SelectionMode,
    pub history_sequence: u64,
    pub history_request: Option<u64>,
    pub history_presenting: Option<u64>,
    pub save_preview_presented: bool,
    pub refresh: Option<refresh::State>,
    pub shortcut_sequence: u64,
    pub combine: Option<super::screenshot_combine::Selection>,
    pub freehand: bool,
    /// The previous physical bounds remain available for keyboard output after dismissal.
    pub freehand_output_bounds: Option<Rect>,
    pub polygon: Option<super::screenshot_polygon::Polygon>,
    pub polygon_radius: super::screenshot_polygon::CornerRadius,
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
    pub region_history: Arc<VecDeque<RegionHistoryEntry>>,
    pub reuse_sequence: u64,
    pub reuse_history_index: Option<usize>,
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
    /// A presented save preview replaces the capture surfaces. A separate
    /// long-image editor can continue editing after cancelling the output.
    pub fn save_preview_takes_over_capture(&self) -> bool {
        self.long
            .as_ref()
            .is_none_or(|long| long.phase == super::long_capture::workflow::Phase::Frozen)
    }

    pub(super) fn recognize_long_capture(
        &mut self,
        image: Option<std::sync::Arc<crate::ports::screen_capture::CapturedRegion>>,
        strategy: super::ocr::OcrRecognitionStrategy,
    ) -> Option<ScreenshotCommand> {
        let bounds = self.bounds?;
        self.operation = self
            .operation
            .checked_add(1)
            .expect("screenshot operation exhausted");
        self.phase = ScreenshotPhase::Recognizing;
        self.error = None;
        self.ocr_result = None;
        self.ocr_output = super::ocr::Output::Copy;
        Some(ScreenshotCommand::Recognize {
            output: self.ocr_output,
            session: self.session,
            operation: self.operation,
            bounds,
            image,
            mask: None,
            raw: false,
            strategy,
        })
    }
    fn offer_mode(&mut self, preference: ModePreference) {
        let mode = self.selection_mode();
        if preference.ask
            && self.mode_offer_operation != Some(self.operation)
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
            self.mode_offer_operation = Some(self.operation);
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

    pub fn cursor_toggle_allowed(&self) -> bool {
        let Some(cursor) = &self.cursor else {
            return false;
        };
        self.long.is_none()
            && self.recording.is_none()
            && matches!(
                self.phase,
                ScreenshotPhase::Selecting | ScreenshotPhase::Editing
            )
            && self.masked_edit.as_ref().is_none_or(|edit| !edit.preparing)
            && self.multi.as_ref().is_none_or(|batch| {
                !batch.running
                    && !batch.sealed
                    && batch
                        .areas
                        .iter()
                        .any(|area| cursor.intersects(area.bounds))
            })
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
            || self
                .polygon
                .as_ref()
                .is_some_and(|p| p.mask.is_some() || !p.points.is_empty())
            || self
                .combine
                .as_ref()
                .is_some_and(|c| c.can_undo() || !c.mask.is_empty())
    }

    pub fn confirmed_mask(&self) -> Option<std::sync::Arc<Mask>> {
        self.polygon
            .as_ref()
            .and_then(|p| p.mask.clone())
            .or_else(|| {
                self.combine
                    .as_ref()
                    .map(|p| std::sync::Arc::new(p.mask.clone().into()))
            })
            .or_else(|| {
                self.windows
                    .as_ref()
                    .map(|p| std::sync::Arc::new(p.mask.clone().into()))
            })
            .filter(|mask| !mask.is_empty())
    }

    fn translate_confirmed_mask(&mut self, from: Rect, delta: Point) {
        let Some(desktop) = super::screenshot_polygon::bounds(&self.layout) else {
            return;
        };
        let to = super::region_selection::translated(from, delta.x, delta.y, desktop);
        let offset = Point {
            x: to.left - from.left,
            y: to.top - from.top,
        };
        if offset == Point::default() {
            return;
        }
        if let Some(windows) = self.windows.as_mut() {
            windows.selected.clear();
            for part in &mut windows.mask {
                *part = part.offset(offset);
            }
        } else if let Some(polygon) = self.polygon.as_mut()
            && let Some(mask) = polygon.mask.as_mut()
        {
            for point in &mut polygon.points {
                *point = point.offset(offset);
            }
            std::sync::Arc::make_mut(mask).offset(offset);
        }
        self.error = None;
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
            && self.history_request.is_none()
            && self.history_presenting.is_none()
            && !self.quick_directory_pending
            && self
                .long
                .as_ref()
                .is_none_or(|l| l.phase == super::long_capture::workflow::Phase::Editing)
    }
    fn retire_masked_editor(&mut self) {
        if self.masked_edit.take().is_some() {
            self.windows = None;
            self.polygon = None;
            self.shape_adjustment = None;
            self.freehand = false;
            self.combine = None;
            self.frozen_layers = None;
        }
    }
    /// Physical layout equality ignores enumeration order and logical DPI.
    pub fn reusable_region(&self) -> Option<Rect> {
        if !self.can_switch_mode() || self.layout.is_empty() {
            return None;
        }
        self.region_history_at(0).map(|entry| entry.region.bounds)
    }

    fn remember_region(&mut self, bounds: Rect) -> RegionHistoryEntry {
        let region = LastRegion {
            bounds,
            layout: self.layout.clone(),
        };
        self.last_region = Some(region.clone());
        let entry = RegionHistoryEntry {
            region,
            shape: None,
        };
        self.remember_history_entry(entry.clone());
        entry
    }

    fn remember_mask(&mut self, mask: Arc<Mask>) -> Option<RegionHistoryEntry> {
        let bounds = mask.bounds()?;
        let mode = match self.selection_mode() {
            SelectionMode::Windows => SelectionMode::Windows,
            SelectionMode::Freehand => SelectionMode::Freehand,
            _ => SelectionMode::Polygon,
        };
        let entry = RegionHistoryEntry {
            region: LastRegion {
                bounds,
                layout: self.layout.clone(),
            },
            shape: Some((mode, mask)),
        };
        self.remember_history_entry(entry.clone());
        Some(entry)
    }

    fn publish_capture(&mut self, region: RegionHistoryEntry) {
        if region.owned_bytes() <= MAX_REGION_HISTORY_BYTES {
            self.published_capture = Some(HistoryFrame {
                id: Some(self.session),
                region: Some(region),
                cursor: self.cursor.clone(),
                include_cursor: self.include_cursor,
                layers: self.frozen_layers.clone(),
            });
        }
    }

    fn reset_frame_history(&mut self) {
        self.published_capture = None;
        self.history_position = None;
        self.history_sequence = 0;
        self.history_request = None;
        self.history_presenting = None;
    }

    pub fn can_browse_frames(&self) -> bool {
        matches!(
            self.phase,
            ScreenshotPhase::Selecting | ScreenshotPhase::Editing
        ) && self.multi.is_none()
            && self.long.is_none()
            && self.refresh.is_none()
            && self.recording.is_none()
            && self.color_pending.is_none()
            && self.shape_adjustment.is_none()
            && self.mask_revision.is_none()
            && self
                .windows
                .as_ref()
                .is_none_or(|window| window.adjustment.is_none())
            && self.masked_edit.as_ref().is_none_or(|edit| !edit.preparing)
            && self.preset_region.is_none()
            && !self.quick_directory_pending
            && !self.layout.is_empty()
    }

    fn remember_history_entry(&mut self, entry: RegionHistoryEntry) {
        let matches = super::screenshot_presets::matches_layout;
        if entry.owned_bytes() > MAX_REGION_HISTORY_BYTES
            || self.region_history.front().is_some_and(|previous| {
                previous.region.bounds == entry.region.bounds
                    && matches(&previous.region.layout, &entry.region.layout)
                    && previous.shape == entry.shape
            })
        {
            return;
        }
        let history = Arc::make_mut(&mut self.region_history);
        history.push_front(entry);
        let mut used = 0usize;
        let keep = history
            .iter()
            .take(MAX_REGION_HISTORY)
            .take_while(|entry| {
                used += entry.owned_bytes();
                used <= MAX_REGION_HISTORY_BYTES
            })
            .count();
        history.truncate(keep);
    }

    fn region_history_at(&self, index: usize) -> Option<RegionHistoryEntry> {
        let matches = super::screenshot_presets::matches_layout;
        if self.region_history.is_empty() && index == 0 {
            let region = self
                .last_region
                .as_ref()
                .filter(|entry| matches(&entry.layout, &self.layout))?;
            return Some(RegionHistoryEntry {
                region: region.clone(),
                shape: None,
            });
        }
        self.region_history
            .iter()
            .filter(|entry| matches(&entry.region.layout, &self.layout))
            .nth(index)
            .cloned()
    }

    fn step_region_history(&self, newer: bool) -> Option<(usize, RegionHistoryEntry)> {
        let next = match (newer, self.reuse_history_index) {
            (false, None) => 0,
            (false, Some(index)) => index + 1,
            (true, Some(index)) => index.checked_sub(1)?,
            (true, None) => return None,
        };
        Some((next, self.region_history_at(next)?))
    }

    fn install_history_mode(&mut self, mode: SelectionMode, mask: Option<Arc<Mask>>) {
        let changed = self.selection_mode() != mode;
        self.windows =
            (mode == SelectionMode::Windows).then(|| super::screenshot_windows::Selection {
                layers: self
                    .frozen_layers
                    .as_ref()
                    .map_or_else(Vec::new, |layers| layers.as_ref().clone()),
                mask: mask
                    .as_ref()
                    .map_or_else(Vec::new, |mask| mask.as_slice().to_vec()),
                ..Default::default()
            });
        self.polygon =
            matches!(mode, SelectionMode::Polygon | SelectionMode::Freehand).then(|| {
                super::screenshot_polygon::Polygon {
                    mask,
                    ..Default::default()
                }
            });
        self.freehand = mode == SelectionMode::Freehand;
        self.combine = None;
        self.shape_adjustment = None;
        self.freehand_output_bounds = None;
        self.error = None;
        self.mode_version += u64::from(changed);
    }
    pub fn active(&self) -> bool {
        self.phase != ScreenshotPhase::Idle || self.shortcut_pending.is_some()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaskTarget {
    Copy,
    Pin,
    QuickSave {
        owner: Option<crate::ports::magnifier::WindowToken>,
    },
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
    PinSizeDecided {
        session: u64,
        operation: u64,
        decision: PinSizeDecision,
    },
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
    CustomRequested(ShortcutTrigger, CustomPreferences),
    MultiRequested(ShortcutTrigger),
    WindowsRequested(ShortcutTrigger),
    PolygonRequested(ShortcutTrigger),
    FreehandRequested(ShortcutTrigger),
    FreehandStroke(u64, super::screenshot_freehand::Stroke),
    CancelHeldFreehandAdjustment(u64),
    ClearConfirmedMask {
        session: u64,
        version: u64,
        point: Point,
    },
    DismissFreehandFromOutside {
        session: u64,
        version: u64,
        pressed: Point,
    },
    ResizeWindowMaskFromOutside {
        session: u64,
        version: u64,
        from: Rect,
        pressed: Point,
        released: Point,
        output: Option<MaskTarget>,
    },
    MoveConfirmedMask {
        session: u64,
        version: u64,
        from: Rect,
        delta: Point,
        output: Option<MaskTarget>,
    },
    NudgeConfirmedMask {
        session: u64,
        version: u64,
        action: RegionNudge,
    },
    CancelMaskMove {
        session: u64,
        version: u64,
    },
    ReselectRectangle(u64),
    CombineRequested(ShortcutTrigger),
    CombineEdit(u64, super::screenshot_combine::Edit),
    PolygonEdit(u64, super::screenshot_polygon::Edit),
    ResolveModeOffer {
        offer: ModeOffer,
        keep: bool,
        do_not_ask: bool,
    },
    DismissModeOffer(ModeOffer),
    SavePreviewShown {
        session: u64,
        operation: u64,
    },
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
    MoveEditedMask {
        session: u64,
        request: u64,
        from: Rect,
        delta: Point,
    },
    NudgeEditedMask {
        session: u64,
        action: RegionNudge,
    },
    ClearEditedMaskDuringMove {
        session: u64,
        request: u64,
    },
    ClearDismissedFreehand {
        session: u64,
        request: u64,
    },
    CancelEditedMaskMove {
        session: u64,
        request: u64,
    },
    CancelMaskRevision(u64, u64),
    OutputMask(u64, MaskTarget),
    OutputInitialRegion {
        session: u64,
        version: u64,
        bounds: Rect,
        target: MaskTarget,
    },
    OutputWindowAdjustment {
        session: u64,
        version: u64,
        target: super::screenshot_windows::DraftOutput,
        output: MaskTarget,
    },
    CursorFrozen(
        u64,
        Option<std::sync::Arc<super::screenshot_cursor::Cursor>>,
    ),
    ToggleCursor(u64),
    MaskedOutputFinished(u64, u64, Result<SaveOutcome>),
    SavePreviewDismissed {
        session: u64,
        operation: u64,
    },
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
        newer: bool,
    },
    StepEditedRegion {
        session: u64,
        newer: bool,
    },
    BrowseFrame {
        session: u64,
        newer: bool,
    },
    HistoryFramePrepared {
        session: u64,
        request: u64,
        frame: Option<HistoryFrame>,
    },
    HistoryFrameShown {
        session: u64,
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
    WindowDraftOutput {
        edit_request: u64,
        target: super::screenshot_windows::DraftOutput,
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
        mask: std::sync::Arc<Mask>,
        mode: SelectionMode,
        target: MaskTarget,
        quick_save_prefix: Option<super::screenshot_save_name::Prefix>,
        decoration: Option<super::screenshot_decoration::Decoration>,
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
    ApplyEditedRegion {
        session: u64,
        bounds: Rect,
    },
    PrepareHistoryFrame {
        session: u64,
        request: u64,
        newer: bool,
    },
    PresentHistoryFrame {
        session: u64,
        request: u64,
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
        image: Option<std::sync::Arc<crate::ports::screen_capture::CapturedRegion>>,
        mask: Option<std::sync::Arc<Mask>>,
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
    s.mode_offer_operation = None;
    s.save_preview_presented = false;
    s.initial_rectangle_output = None;
    s.history_output_mask = None;
    s.reset_frame_history();
    s.origin = origin;
    s.multi = None;
    s.windows = None;
    s.polygon = None;
    s.polygon_radius = state.settings.polygon_radius;
    s.shape_adjustment = None;
    s.freehand = false;
    s.freehand_output_bounds = None;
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
    s.reuse_history_index = None;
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
    use super::screenshot_polygon::{Edit, Polygon};
    let current = state.masked_edit.as_ref().unwrap();
    let mut windows = state.windows.clone();
    let freehand_hidden = matches!(change, MaskChange::DismissFreehand(_));
    let mask = match (change, windows.as_mut()) {
        (MaskChange::ResizeWindow { pressed, released }, Some(selection)) => {
            selection.adjustment = None;
            selection.finish_outside_drag(
                current.bounds,
                pressed,
                released,
                &state.layout,
                false,
            )?;
            Mask::from(selection.mask.clone())
        }
        (MaskChange::DismissFreehand(pressed), None)
            if state.freehand
                && !current.freehand_presentation.hidden()
                && !current.bounds.contains(pressed) =>
        {
            Mask::from(
                state
                    .layout
                    .iter()
                    .filter_map(|&screen| {
                        super::screenshot_windows::intersection(screen, current.bounds)
                    })
                    .collect::<Vec<_>>(),
            )
        }
        (MaskChange::Freehand(stroke), None)
            if state.freehand && current.freehand_presentation.hidden() =>
        {
            (*stroke.finish(&state.layout)?.mask.unwrap()).clone()
        }
        (MaskChange::Window(point), Some(selection)) => {
            selection.adjustment = Some(mode);
            if selection.candidate_at(point).is_none() {
                return Ok(None);
            }
            selection.pick(point, &state.layout)?;
            Mask::from(selection.mask.clone())
        }
        (change, _) => {
            let parts = match change {
                MaskChange::Rectangle(rect) => Mask::from(
                    state
                        .layout
                        .iter()
                        .filter_map(|&b| super::screenshot_windows::intersection(b, rect))
                        .collect::<Vec<_>>(),
                ),
                MaskChange::Polygon {
                    points,
                    double_click,
                } if state.polygon.is_some() && !state.freehand => {
                    let mut polygon = Polygon::default();
                    for point in points {
                        polygon.edit(Edit::Add(point), &state.layout)?;
                    }
                    polygon.edit_rounded(
                        double_click.map_or(Edit::Close, Edit::DoubleClick),
                        &state.layout,
                        state.polygon_radius.get(),
                    )?;
                    polygon.mask.map(|mask| (*mask).clone()).unwrap_or_default()
                }
                MaskChange::Freehand(stroke) if state.freehand => {
                    (*stroke.finish(&state.layout)?.mask.unwrap()).clone()
                }
                _ => return Ok(None),
            };
            current.mask.combine(&parts, mode)?
        }
    };
    if mask == *current.mask && freehand_hidden == current.freehand_presentation.hidden() {
        return Ok(None);
    }
    let bounds = mask
        .bounds()
        .ok_or_else(|| crate::Error::new("Polygon contains no screen pixels"))?;
    if let Some(selection) = windows.as_mut() {
        selection.mask = mask.as_slice().to_vec();
        selection.adjustment = None;
    }
    Ok(Some(MaskRevision {
        edit: MaskedEdit {
            mask: std::sync::Arc::new(mask),
            bounds,
            request: state.operation + 1,
            preparing: true,
            freehand_presentation: if freehand_hidden {
                FreehandPresentation::Dismissed
            } else {
                FreehandPresentation::Contour
            },
        },
        windows,
        keyboard_target: None,
        history: None,
    }))
}

fn stage_mask_revision(state: &mut ScreenshotState, revision: MaskRevision) -> ScreenshotCommand {
    let edit = revision.edit.clone();
    let mode = revision
        .history
        .map_or_else(|| state.selection_mode(), |(mode, _)| mode);
    state.operation = edit.request;
    state.mask_revision = Some(revision);
    state.error = None;
    ScreenshotCommand::PrepareMaskEditor {
        session: state.session,
        mode,
        edit,
    }
}

fn stage_edited_mask_target(
    state: &mut ScreenshotState,
    mut target: MaskKeyboardTarget,
    keyboard: bool,
) -> Vec<AppCommand> {
    let Some(current) = state.masked_edit.as_ref() else {
        return vec![];
    };
    if target.bounds == current.bounds {
        return vec![];
    }
    let mut windows = state.windows.clone();
    let mask = if target.resized {
        let Some(windows) = windows.as_mut() else {
            return vec![];
        };
        if let Err(error) = windows.replace_with_rectangle(target.bounds, &state.layout) {
            state.error = Some(error.to_string());
            return vec![];
        }
        let mask = Mask::from(windows.mask.clone());
        if mask == *current.mask {
            return vec![];
        }
        let Some(bounds) = mask.bounds() else {
            return vec![];
        };
        target.bounds = bounds;
        mask
    } else {
        let delta = Point {
            x: target.bounds.left - current.bounds.left,
            y: target.bounds.top - current.bounds.top,
        };
        let mask = current.mask.translated(delta);
        if let Some(windows) = &mut windows {
            windows.mask = mask.as_slice().to_vec();
            windows.selected.clear();
        }
        mask
    };
    let revision = MaskRevision {
        edit: MaskedEdit {
            mask: std::sync::Arc::new(mask),
            bounds: target.bounds,
            request: state.operation + 1,
            preparing: true,
            freehand_presentation: Default::default(),
        },
        windows,
        keyboard_target: keyboard.then_some(target),
        history: None,
    };
    vec![AppCommand::Screenshot(stage_mask_revision(state, revision))]
}

fn editable_mask(state: &ScreenshotState, session: u64, request: u64) -> Option<&MaskedEdit> {
    (state.session == session
        && state.phase == ScreenshotPhase::Editing
        && state.combine.is_none()
        && state.mask_revision.is_none())
    .then_some(state.masked_edit.as_ref())
    .flatten()
    .filter(|edit| !edit.preparing && edit.request == request)
}

fn begin_mask_output(
    s: &mut ScreenshotState,
    target: MaskTarget,
    mask: std::sync::Arc<Mask>,
    warn_pin_size: bool,
    quick_save_prefix: &super::screenshot_save_name::Prefix,
) -> Vec<AppCommand> {
    s.operation += 1;
    s.error = None;
    s.phase = ScreenshotPhase::Output;
    s.history_output_mask = Some(mask.clone());
    s.output_kind = match target {
        MaskTarget::Save { .. } => Some(ScreenshotOutput::Save),
        MaskTarget::QuickSave { .. } => Some(ScreenshotOutput::QuickSave),
        _ => None,
    };
    let warning = (warn_pin_size && target == MaskTarget::Pin)
        .then(|| mask.bounds())
        .flatten();
    let command = ScreenshotCommand::OutputMask {
        session: s.session,
        operation: s.operation,
        mask,
        mode: s.selection_mode(),
        quick_save_prefix: matches!(target, MaskTarget::QuickSave { .. })
            .then(|| quick_save_prefix.clone()),
        target,
        decoration: s
            .initial_rectangle_output
            .and(s.decoration.initial_effect()),
        cursor: s.output_cursor(),
    };
    confirm_pin_size(s, command, warning)
}

/// The request stays frozen while a physical side shorter than 24 pixels is confirmed.
fn confirm_pin_size(
    state: &mut ScreenshotState,
    output: ScreenshotCommand,
    bounds: Option<Rect>,
) -> Vec<AppCommand> {
    if let Some(bounds) =
        bounds.filter(|rect| (rect.right - rect.left).min(rect.bottom - rect.top) < 24)
    {
        state.pin_size_prompt = Some(PinSizePrompt {
            bounds,
            output: Box::new(output),
        });
        return vec![];
    }
    vec![AppCommand::Screenshot(output)]
}

fn begin_image_output(
    state: &mut AppState,
    kind: ScreenshotOutput,
    mut request: ExportRequest,
) -> Vec<AppCommand> {
    let s = &mut state.screenshot;
    s.operation = request.request;
    s.phase = ScreenshotPhase::Output;
    s.output_kind = Some(kind);
    s.color_pending = None;
    s.color_result = None;
    s.error = None;
    let cursor = s.output_cursor();
    if cursor.is_some() || request.snapshot.cursor.is_some() {
        std::sync::Arc::make_mut(&mut request.snapshot).cursor = cursor;
    }
    let warning = (kind == ScreenshotOutput::Pin
        && s.long.is_none()
        && !state.settings.skip_small_screenshot_pin_confirmation)
        .then_some(request.snapshot.monitor);
    let command = ScreenshotCommand::Output {
        session: request.session,
        operation: request.request,
        kind,
        quick_save_name: (kind == ScreenshotOutput::QuickSave).then(|| {
            state
                .settings
                .screenshot_save_prefix
                .for_snapshot(&request.snapshot.name)
        }),
        request,
    };
    confirm_pin_size(s, command, warning)
}

pub(crate) fn reduce(state: &mut AppState, event: ScreenshotEvent) -> Vec<AppCommand> {
    if (state.screenshot.history_request.is_some() || state.screenshot.history_presenting.is_some())
        && !matches!(
            event,
            ScreenshotEvent::HistoryFramePrepared { .. }
                | ScreenshotEvent::HistoryFrameShown { .. }
                | ScreenshotEvent::CancelElements { .. }
                | ScreenshotEvent::Cancelled { .. }
                | ScreenshotEvent::Failed { .. }
        )
    {
        return vec![];
    }
    let command = |command| vec![AppCommand::Screenshot(command)];
    let event = match event {
        ScreenshotEvent::PinSizeDecided {
            session,
            operation,
            decision,
        } if state.screenshot.session == session
            && state.screenshot.operation == operation
            && state.screenshot.phase == ScreenshotPhase::Output =>
        {
            let Some(prompt) = state.screenshot.pin_size_prompt.take() else {
                return vec![];
            };
            return match decision {
                PinSizeDecision::Continue { remember } => {
                    let mut commands = command(*prompt.output);
                    if remember {
                        commands.extend(state.request_settings_change(
                            super::settings::SettingsChange::SkipSmallScreenshotPinConfirmation(
                                true,
                            ),
                        ));
                    }
                    commands
                }
                PinSizeDecision::Cancel => reduce(state, ScreenshotEvent::Cancelled { session }),
                PinSizeDecision::Unavailable => {
                    let result = Err(crate::Error::new(
                        "Could not open the screenshot size warning.",
                    ));
                    let event = if matches!(*prompt.output, ScreenshotCommand::OutputMask { .. }) {
                        ScreenshotEvent::MaskedOutputFinished(session, operation, result)
                    } else {
                        ScreenshotEvent::Completed {
                            session,
                            operation,
                            result,
                        }
                    };
                    reduce(state, event)
                }
            };
        }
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
        } if state.screenshot.mode_offer == Some(offer)
            && (!state.screenshot.active()
                || (state.screenshot.phase == ScreenshotPhase::Output
                    && state.screenshot.output_kind == Some(ScreenshotOutput::Save))) =>
        {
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
    let warn_pin_size = !state.settings.skip_small_screenshot_pin_confirmation;
    let quick_save_prefix = &state.settings.screenshot_save_prefix;
    let s = &mut state.screenshot;
    let event = match event {
        ScreenshotEvent::SavePreviewDismissed { session, operation }
            if s.session == session
                && s.operation == operation
                && s.phase == ScreenshotPhase::Output
                && s.output_kind == Some(ScreenshotOutput::Save) =>
        {
            if !s.save_preview_takes_over_capture() {
                s.output_kind = None;
                s.save_preview_presented = false;
                s.phase = ScreenshotPhase::Editing;
                return vec![];
            }
            ScreenshotEvent::Cancelled { session }
        }
        ScreenshotEvent::Completed {
            session,
            operation,
            result,
        } if s.masked_edit.is_none()
            && (s.windows.is_some()
                || s.polygon.is_some()
                || s.combine.is_some()
                || (s.freehand && s.freehand_output_bounds.is_some())) =>
        {
            ScreenshotEvent::MaskedOutputFinished(session, operation, result)
        }
        event => event,
    };
    let event = match event {
        ScreenshotEvent::Completed {
            session,
            operation,
            result,
        }
        | ScreenshotEvent::MaskedOutputFinished(session, operation, result)
            if s.session == session
                && s.operation == operation
                && s.phase == ScreenshotPhase::Output
                && s.save_preview_presented
                && s.save_preview_takes_over_capture()
                && !matches!(result, Ok(SaveOutcome::Saved)) =>
        {
            // The capture has handed its result to the preview. A
            // terminal worker failure cannot reopen the retired canvas.
            if let Err(error) = result {
                ScreenshotEvent::Failed {
                    session,
                    error: error.to_string(),
                }
            } else {
                ScreenshotEvent::Cancelled { session }
            }
        }
        event => event,
    };
    match event {
        ScreenshotEvent::DismissModeOffer(offer) if s.mode_offer == Some(offer) => {
            s.mode_offer = None;
            vec![]
        }
        ScreenshotEvent::SavePreviewShown { session, operation }
            if s.session == session
                && s.operation == operation
                && s.phase == ScreenshotPhase::Output
                && s.output_kind == Some(ScreenshotOutput::Save) =>
        {
            s.save_preview_presented = true;
            if s.long.is_none() {
                s.offer_mode(preference);
            }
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
            s.freehand_output_bounds = None;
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
                            s.freehand_output_bounds = None;
                            None
                        }
                    };
                }
                Err(error) => s.error = Some(error.to_string()),
            }
            vec![]
        }
        ScreenshotEvent::CancelHeldFreehandAdjustment(session)
            if s.session == session
                && s.freehand
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none()
                && s.shape_adjustment.is_some() =>
        {
            s.shape_adjustment = None;
            s.polygon = None;
            s.error = None;
            vec![]
        }
        ScreenshotEvent::MoveConfirmedMask {
            session,
            version,
            from,
            delta,
            output,
        } if session == s.session
            && version == s.mode_version
            && s.can_switch_mode()
            && s.combine.is_none()
            && s.confirmed_mask().and_then(|mask| mask.bounds()) == Some(from) =>
        {
            s.translate_confirmed_mask(from, delta);
            if let Some((target, mask)) = output.zip(s.confirmed_mask()) {
                begin_mask_output(s, target, mask, warn_pin_size, quick_save_prefix)
            } else {
                vec![]
            }
        }
        ScreenshotEvent::NudgeConfirmedMask {
            session,
            version,
            action,
        } if session == s.session
            && version == s.mode_version
            && s.can_switch_mode()
            && s.combine.is_none() =>
        {
            // Resolve the origin at reduction time so queued key repeats don't reuse stale geometry.
            let Some(from) = s.confirmed_mask().and_then(|mask| mask.bounds()) else {
                return vec![];
            };
            match action {
                RegionNudge::Move { dx, dy } => {
                    s.translate_confirmed_mask(from, Point { x: dx, y: dy })
                }
                RegionNudge::Expand { .. }
                | RegionNudge::Contract { .. }
                | RegionNudge::Scroll { .. } => {
                    if let Some(windows) = &mut s.windows {
                        s.error = windows
                            .nudge_rectangle(from, action, &s.layout)
                            .err()
                            .map(|error| error.to_string());
                    }
                }
                RegionNudge::Resize { .. } => {}
            }
            vec![]
        }
        ScreenshotEvent::DismissFreehandFromOutside {
            session,
            version,
            pressed,
        } if session == s.session
            && version == s.mode_version
            && s.can_switch_mode()
            && s.freehand
            && s.confirmed_mask()
                .and_then(|mask| mask.bounds())
                .is_some_and(|bounds| !bounds.contains(pressed)) =>
        {
            s.freehand_output_bounds = s
                .polygon
                .as_ref()
                .and_then(|polygon| polygon.mask.as_ref())
                .and_then(|mask| mask.bounds());
            s.polygon = None;
            s.error = None;
            vec![]
        }
        ScreenshotEvent::ResizeWindowMaskFromOutside {
            session,
            version,
            from,
            pressed,
            released,
            output,
        } if session == s.session && version == s.mode_version && s.can_switch_mode() => {
            let Some(windows) = &mut s.windows else {
                return vec![];
            };
            let accepted = match windows.finish_outside_drag(
                from,
                pressed,
                released,
                &s.layout,
                output.is_some(),
            ) {
                Ok(accepted) => {
                    s.error = None;
                    accepted
                }
                Err(error) => {
                    s.error = Some(error.to_string());
                    false
                }
            };
            if accepted && let Some((target, mask)) = output.zip(s.confirmed_mask()) {
                return begin_mask_output(s, target, mask, warn_pin_size, quick_save_prefix);
            }
            vec![]
        }
        ScreenshotEvent::ClearConfirmedMask {
            session,
            version,
            point,
        } if session == s.session
            && version == s.mode_version
            && s.can_switch_mode()
            && s.combine.is_none()
            && s.confirmed_mask()
                .and_then(|mask| mask.bounds())
                .is_some_and(|bounds| bounds.contains(point)) =>
        {
            if let Some(windows) = s.windows.as_mut() {
                windows.selected.clear();
                windows.mask.clear();
            } else {
                s.polygon = (!s.freehand).then(Default::default);
            }
            s.error = None;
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
                    .edit_rounded(edit, &s.layout, s.polygon_radius.get())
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
                    .edit_rounded(edit, &s.layout, s.polygon_radius.get())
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
            let Some(bounds) = mask.bounds() else {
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
                freehand_presentation: Default::default(),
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
                Ok(Some(revision)) => command(stage_mask_revision(s, revision)),
                Ok(None) => vec![],
                Err(error) => {
                    s.error = Some(error.to_string());
                    vec![]
                }
            }
        }
        ScreenshotEvent::MoveEditedMask {
            session,
            request,
            from,
            delta,
        } => {
            if !editable_mask(s, session, request)
                .is_some_and(|edit| edit.bounds == from && !edit.freehand_presentation.hidden())
            {
                return vec![];
            }
            let Some(desktop) = super::screenshot_polygon::bounds(&s.layout) else {
                return vec![];
            };
            let bounds = super::region_selection::translated(from, delta.x, delta.y, desktop);
            stage_edited_mask_target(
                s,
                MaskKeyboardTarget {
                    bounds,
                    resized: false,
                },
                false,
            )
        }
        ScreenshotEvent::NudgeEditedMask { session, action }
            if s.session == session
                && s.phase == ScreenshotPhase::Editing
                && s.combine.is_none()
                && !s.quick_directory_pending =>
        {
            let Some(desktop) = super::screenshot_polygon::bounds(&s.layout) else {
                return vec![];
            };
            if let Some(revision) = &mut s.mask_revision {
                // Keep one target while the previous geometry is being prepared.
                if let Some(target) = &mut revision.keyboard_target {
                    target.nudge(
                        action,
                        revision.edit.bounds,
                        revision.windows.as_ref(),
                        &s.layout,
                        desktop,
                    );
                }
                return vec![];
            }
            let Some(current) = s
                .masked_edit
                .as_ref()
                .filter(|e| !e.preparing && !e.freehand_presentation.hidden())
            else {
                return vec![];
            };
            let mut target = MaskKeyboardTarget {
                bounds: current.bounds,
                resized: false,
            };
            target.nudge(
                action,
                current.bounds,
                s.windows.as_ref(),
                &s.layout,
                desktop,
            );
            stage_edited_mask_target(s, target, true)
        }
        ScreenshotEvent::ClearDismissedFreehand { session, request }
            if editable_mask(s, session, request).is_some_and(|edit| {
                edit.freehand_presentation == FreehandPresentation::Dismissed
            }) =>
        {
            s.masked_edit.as_mut().unwrap().freehand_presentation = FreehandPresentation::Cleared;
            vec![]
        }
        ScreenshotEvent::ClearEditedMaskDuringMove { session, request }
            if editable_mask(s, session, request).is_some() =>
        {
            if let Some(windows) = &mut s.windows {
                windows.mask.clear();
                windows.selected.clear();
            }
            s.polygon = (s.polygon.is_some() && !s.freehand).then(Default::default);
            s.masked_edit = None;
            s.bounds = None;
            s.error = None;
            s.phase = ScreenshotPhase::Selecting;
            command(ScreenshotCommand::Show { session })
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
                    if let Some((mode, index)) = revision.history {
                        s.install_history_mode(mode, Some(mask.clone()));
                        s.reuse_history_index = Some(index);
                        s.bounds = Some(revision.edit.bounds);
                        s.masked_edit = (mode != SelectionMode::Rectangle).then_some(revision.edit);
                        return vec![];
                    }
                    if let Some(window) = revision.windows {
                        s.windows = Some(window);
                    }
                    if let Some(polygon) = s.polygon.as_mut() {
                        polygon.points.clear();
                        polygon.mask = Some(mask.clone());
                    }
                    if let Some(combine) = s.combine.as_mut() {
                        combine.mask = mask.parts_arc();
                    }
                    s.bounds = Some(revision.edit.bounds);
                    s.masked_edit = Some(revision.edit);
                    if let Some(target) = revision.keyboard_target {
                        return stage_edited_mask_target(s, target, true);
                    }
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
        ScreenshotEvent::ReselectRectangle(session)
            if s.session == session
                && s.editable()
                && s.selection_mode() == SelectionMode::Rectangle
                && s.long.is_none()
                && s.recording.is_none()
                && s.color_pending.is_none() =>
        {
            s.bounds = None;
            s.preset_region = None;
            s.custom_capture = None;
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
        ScreenshotEvent::OutputWindowAdjustment {
            session,
            version,
            target,
            output,
        } if s.session == session
            && s.mode_version == version
            && s.phase == ScreenshotPhase::Selecting
            && s.masked_edit.is_none()
            && s.color_pending.is_none() =>
        {
            let Some(selection) = s.windows.as_mut().filter(|w| w.adjustment.is_some()) else {
                return vec![];
            };
            match selection.output_target(target, &s.layout) {
                Ok(parts) if !parts.is_empty() => {
                    selection.adjustment = None;
                    begin_mask_output(
                        s,
                        output,
                        std::sync::Arc::new(Mask::from(parts)),
                        warn_pin_size,
                        quick_save_prefix,
                    )
                }
                Ok(_) => vec![],
                Err(error) => {
                    s.error = Some(error.to_string());
                    vec![]
                }
            }
        }
        ScreenshotEvent::OutputInitialRegion {
            session,
            version,
            bounds,
            target,
        } if session == s.session
            && version == s.mode_version
            && s.can_switch_mode()
            && s.combine.is_none()
            && s.polygon.is_none()
            && !s.freehand
            && matches!(target, MaskTarget::Copy | MaskTarget::QuickSave { .. })
            && s.windows
                .as_ref()
                .is_none_or(|windows| windows.mask.is_empty()) =>
        {
            let parts: Vec<_> = s
                .layout
                .iter()
                .filter_map(|&display| super::screenshot_windows::intersection(display, bounds))
                .collect();
            if parts.is_empty() {
                return vec![];
            }
            s.initial_rectangle_output = s.windows.is_none().then_some(bounds);
            begin_mask_output(
                s,
                target,
                std::sync::Arc::new(parts.into()),
                false,
                quick_save_prefix,
            )
        }
        ScreenshotEvent::OutputMask(session, target)
            if s.session == session
                && s.phase == ScreenshotPhase::Selecting
                && s.masked_edit.is_none()
                && s.shape_adjustment.is_none()
                && s.windows.as_ref().is_none_or(|w| w.adjustment.is_none()) =>
        {
            let mask = s.confirmed_mask().or_else(|| {
                let bounds = s.freehand_output_bounds.filter(|_| s.freehand)?;
                let mask: Vec<_> = s
                    .layout
                    .iter()
                    .filter_map(|&display| super::screenshot_windows::intersection(display, bounds))
                    .collect();
                (!mask.is_empty()).then(|| std::sync::Arc::new(Mask::from(mask)))
            });
            let Some(mask) = mask else {
                return vec![];
            };
            begin_mask_output(s, target, mask, warn_pin_size, quick_save_prefix)
        }
        ScreenshotEvent::MaskedOutputFinished(session, operation, result)
            if s.session == session
                && s.operation == operation
                && s.pin_size_prompt.is_none()
                && (s.initial_rectangle_output.is_some()
                    || s.windows.is_some()
                    || s.polygon.is_some()
                    || s.combine.is_some()
                    || (s.freehand && s.freehand_output_bounds.is_some()))
                && s.phase == ScreenshotPhase::Output =>
        {
            s.output_kind = None;
            s.save_preview_presented = false;
            let initial_rectangle = s.initial_rectangle_output.take();
            let history_mask = s.history_output_mask.take();
            match result {
                Ok(SaveOutcome::Saved) => {
                    s.offer_mode(preference);
                    if let Some(bounds) = initial_rectangle {
                        let region = s.remember_region(bounds);
                        s.publish_capture(region);
                    } else if let Some(region) = history_mask.and_then(|mask| s.remember_mask(mask))
                    {
                        s.publish_capture(region);
                    }
                    s.windows = None;
                    s.frozen_layers = None;
                    s.polygon = None;
                    s.shape_adjustment = None;
                    s.freehand = false;
                    s.freehand_output_bounds = None;
                    s.combine = None;
                    s.phase = ScreenshotPhase::Idle;
                    command(ScreenshotCommand::Restore { session })
                }
                result => {
                    s.mode_offer = None;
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
        ScreenshotEvent::Recording(_) if s.history_position.is_some() => vec![],
        ScreenshotEvent::Recording(event) => recording::reduce(s, event),
        ScreenshotEvent::Refresh(_)
            if s.history_position.is_some() || s.history_request.is_some() =>
        {
            vec![]
        }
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
            let custom = match &event {
                ScreenshotEvent::CustomRequested(_, preferences) if preferences.valid() => {
                    Some(*preferences)
                }
                ScreenshotEvent::CustomRequested(..) => return vec![],
                _ => None,
            };
            s.custom_capture = custom.map(CustomPreferences::capture);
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
            let mut commands = command(ScreenshotCommand::FreezeShortcut { id, trigger });
            if let Some(preferences) = custom {
                commands.extend(state.request_settings_change(
                    super::settings::SettingsChange::CustomScreenshot(preferences),
                ));
            }
            commands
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
            s.reset_frame_history();
            s.reuse_sequence = 0;
            s.reuse_history_index = None;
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
        ScreenshotEvent::Long(super::long_capture::workflow::Event::SetAutoTrim {
            session,
            operation,
            enabled,
        }) => {
            if s.session == session
                && s.phase == ScreenshotPhase::Editing
                && !s.quick_directory_pending
                && s.long.as_ref().is_some_and(|long| {
                    use super::long_capture::workflow::Phase;
                    long.operation == operation
                        && long.phase == Phase::Capturing
                        && !long.trim_pending
                        && long.axis_pending.is_none()
                        && long.auto_scroll.mode == super::long_capture::auto_scroll::Mode::Manual
                })
            {
                state.request_settings_change(super::settings::SettingsChange::LongCaptureAutoTrim(
                    enabled,
                ))
            } else {
                vec![]
            }
        }
        ScreenshotEvent::Long(_) if s.history_position.is_some() => vec![],
        ScreenshotEvent::Long(event) => {
            use super::long_capture::workflow::{self, Event, Phase};
            let skip = state.settings.skip_long_capture_clear_confirmation;
            let starting = matches!(event, Event::Start { .. }) && s.long.is_none();
            let remember = matches!(
                event,
                Event::ClearDecision {
                    do_not_ask: true,
                    ..
                }
            );
            let confirming = |s: &ScreenshotState| {
                s.long
                    .as_ref()
                    .is_some_and(|capture| matches!(capture.phase, Phase::ConfirmingClear { .. }))
            };
            let was_confirming = remember && confirming(s);
            let commands = workflow::reduce(s, event, skip, || {
                super::ocr::copy_strategy(&state.settings)
            });
            if starting && let Some(long) = &mut s.long {
                long.auto_trim = state.settings.long_capture_auto_trim;
                long.shortcuts = state.settings.long_capture_shortcuts;
                long.entry_mode = state.settings.long_capture_entry_mode;
                long.axis = long.entry_mode.initial_axis();
            }
            let resolved = was_confirming && !confirming(s);
            let mut effects: Vec<_> = commands.into_iter().map(AppCommand::Screenshot).collect();
            if resolved && !skip {
                effects.extend(state.request_settings_change(
                    super::settings::SettingsChange::SkipLongCaptureClearConfirmation(true),
                ));
            }
            effects
        }
        ScreenshotEvent::ReuseRegion {
            session,
            host,
            request,
            newer,
        } if s.session == session
            && s.phase == ScreenshotPhase::Selecting
            && request > s.reuse_sequence =>
        {
            s.reuse_sequence = request;
            let bounds = if let Some((index, entry)) = s
                .reusable_region()
                .and_then(|_| s.step_region_history(newer))
            {
                s.reuse_history_index = Some(index);
                if let Some((mode, mask)) = entry.shape {
                    s.install_history_mode(mode, Some(mask));
                    None
                } else {
                    s.install_history_mode(SelectionMode::Rectangle, None);
                    Some(entry.region.bounds)
                }
            } else {
                None
            };
            command(ScreenshotCommand::ReuseRegion {
                session,
                host,
                request,
                bounds,
            })
        }
        ScreenshotEvent::StepEditedRegion { session, newer }
            if s.session == session
                && s.phase == ScreenshotPhase::Editing
                && !s.quick_directory_pending
                && s.long.is_none()
                && s.mask_revision.is_none()
                && s.masked_edit.as_ref().is_none_or(|edit| !edit.preparing)
                && s.recording.is_none()
                && s.color_pending.is_none() =>
        {
            let Some((index, entry)) = s.step_region_history(newer) else {
                return vec![];
            };
            let bounds = entry.region.bounds;
            if entry.shape.is_none() && s.masked_edit.is_none() {
                s.reuse_history_index = Some(index);
                return command(ScreenshotCommand::ApplyEditedRegion { session, bounds });
            }
            let (mode, mask) = entry
                .shape
                .unwrap_or_else(|| (SelectionMode::Rectangle, Arc::new(Mask::from(vec![bounds]))));
            let revision = MaskRevision {
                edit: MaskedEdit {
                    mask,
                    bounds,
                    request: s.operation + 1,
                    preparing: true,
                    freehand_presentation: Default::default(),
                },
                windows: None,
                keyboard_target: None,
                history: Some((mode, index)),
            };
            command(stage_mask_revision(s, revision))
        }
        ScreenshotEvent::BrowseFrame { session, newer }
            if session == s.session
                && s.history_request.is_none()
                && s.history_presenting.is_none()
                && s.can_browse_frames() =>
        {
            if newer && s.history_position.is_none() {
                return vec![];
            }
            if s.history_position.is_none() {
                s.history_live_mode = s.selection_mode();
            }
            s.history_sequence += 1;
            let request = s.history_sequence;
            s.history_request = Some(request);
            command(ScreenshotCommand::PrepareHistoryFrame {
                session,
                request,
                newer,
            })
        }
        ScreenshotEvent::HistoryFramePrepared {
            session,
            request,
            frame,
        } if session == s.session && s.history_request == Some(request) => {
            s.history_request = None;
            let Some(frame) = frame.filter(|_| s.can_browse_frames()) else {
                return vec![];
            };
            s.history_position = frame.id;
            s.history_presenting = Some(request);
            s.cursor = frame.cursor;
            s.include_cursor = frame.include_cursor;
            s.frozen_layers = frame.layers;
            s.reuse_history_index = None;
            s.bounds = None;
            s.masked_edit = None;
            s.mask_revision = None;
            s.element_pending = None;
            s.preset_region = None;
            s.custom_capture = None;
            s.phase = ScreenshotPhase::Selecting;
            if let Some(region) = frame.region {
                if let Some((mode, mask)) = region.shape {
                    s.install_history_mode(mode, Some(mask));
                } else {
                    s.install_history_mode(SelectionMode::Rectangle, None);
                    s.preset_region = Some(region.region);
                }
            } else {
                s.install_history_mode(s.history_live_mode, None);
            }
            command(ScreenshotCommand::PresentHistoryFrame { session, request })
        }
        ScreenshotEvent::HistoryFrameShown { session, request }
            if session == s.session && s.history_presenting == Some(request) =>
        {
            s.history_presenting = None;
            vec![]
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
            let Some(bounds) = mask.bounds() else {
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
                image: None,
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
                image: None,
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
                && s.history_position.is_none()
                && s.history_request.is_none()
                && s.history_presenting.is_none()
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
        ScreenshotEvent::WindowDraftOutput {
            edit_request,
            target,
            kind,
            mut request,
        } if editable_mask(s, request.session, edit_request).is_some_and(|edit| {
            request.snapshot.session.image_mask.as_ref() == Some(&edit.mask)
        }) && !s.quick_directory_pending
            && request.request > s.operation =>
        {
            let Some(selection) = s.windows.as_ref() else {
                return vec![];
            };
            let parts = match selection.output_target(target, &s.layout) {
                Ok(parts) => parts,
                Err(error) => {
                    s.error = Some(error.to_string());
                    return vec![];
                }
            };
            let Some(bounds) = super::screenshot_polygon::bounds(&parts) else {
                return vec![];
            };
            let snapshot = std::sync::Arc::make_mut(&mut request.snapshot);
            snapshot.monitor = bounds;
            std::sync::Arc::make_mut(&mut snapshot.session).image_mask =
                Some(std::sync::Arc::new(Mask::from(parts)));
            begin_image_output(state, kind, request)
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
            && (s.long.as_ref().is_some_and(|long| {
                matches!(
                    long.phase,
                    super::long_capture::workflow::Phase::Frozen
                        | super::long_capture::workflow::Phase::Editing
                )
            }) || s.masked_edit.as_ref().is_none_or(|edit| {
                edit.freehand_presentation.output_available()
                    && request.snapshot.session.image_mask.as_ref() == Some(&edit.mask)
            }))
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
            begin_image_output(state, kind, request)
        }
        ScreenshotEvent::Completed {
            session,
            operation,
            result,
        } if s.session == session
            && s.operation == operation
            && s.pin_size_prompt.is_none()
            && s.phase == ScreenshotPhase::Output =>
        {
            s.output_kind = None;
            s.save_preview_presented = false;
            match result {
                Ok(SaveOutcome::Saved) => {
                    s.offer_mode(preference);
                    if let Some(bounds) = s.bounds.filter(|_| {
                        !s.layout.is_empty() && s.long.is_none() && s.masked_edit.is_none()
                    }) {
                        let region = s.remember_region(bounds);
                        s.publish_capture(region);
                    } else if s.long.is_none()
                        && let Some(mask) = s.masked_edit.as_ref().map(|edit| edit.mask.clone())
                        && let Some(region) = s.remember_mask(mask)
                    {
                        s.publish_capture(region);
                    }
                    s.retire_masked_editor();
                    s.phase = ScreenshotPhase::Idle;
                    s.long = None;
                    command(ScreenshotCommand::Restore { session })
                }
                Ok(SaveOutcome::Cancelled) => {
                    s.mode_offer = None;
                    s.phase = ScreenshotPhase::Editing;
                    vec![]
                }
                Err(error) => {
                    s.mode_offer = None;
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
        ScreenshotEvent::Cancelled { session }
        | ScreenshotEvent::Failed { session, .. }
        | ScreenshotEvent::CancelMaskMove { session, .. }
        | ScreenshotEvent::CancelEditedMaskMove { session, .. }
            if s.session == session && s.active() =>
        {
            if let ScreenshotEvent::CancelEditedMaskMove { request, .. } = &event
                && editable_mask(s, session, *request).is_none()
            {
                return vec![];
            }
            if let ScreenshotEvent::CancelMaskMove { version, .. } = &event
                && (*version != s.mode_version
                    || !s.can_switch_mode()
                    || s.confirmed_mask().is_none())
            {
                return vec![];
            }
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
            s.output_kind = None;
            s.pin_size_prompt = None;
            s.save_preview_presented = false;
            s.mode_offer = None;
            if matches!(
                event,
                ScreenshotEvent::CancelMaskMove { .. }
                    | ScreenshotEvent::CancelEditedMaskMove { .. }
            ) {
                s.offer_mode(preference);
            }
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
            s.frozen_layers = None;
            s.windows = None;
            s.polygon = None;
            s.shape_adjustment = None;
            s.freehand = false;
            s.combine = None;
            s.refresh = None;
            s.phase = ScreenshotPhase::Idle;
            s.element_pending = None;
            s.freehand_output_bounds = None;
            s.initial_rectangle_output = None;
            s.history_output_mask = None;
            s.history_request = None;
            s.history_presenting = None;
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
    fn frozen_cursor_can_be_toggled_before_selection_and_outside_confirmed_bounds() {
        use crate::domain::screenshot_cursor::{Cursor, Pixels};

        let hotspot = Point { x: 120, y: 20 };
        let cursor = Arc::new(Cursor {
            bounds: Rect {
                left: 120,
                top: 20,
                right: 121,
                bottom: 21,
            },
            hotspot,
            pixels: Pixels::Alpha(vec![255; 4]),
        });
        for mode in [
            SelectionMode::Rectangle,
            SelectionMode::Freehand,
            SelectionMode::Polygon,
            SelectionMode::Windows,
        ] {
            let mut state = begin();
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::CursorFrozen(
                1,
                Some(cursor.clone()),
            )));
            state.screenshot.frozen_layers = Some(Arc::new(Vec::new()));
            state.screenshot.apply_preferred_mode(mode);
            assert_eq!(state.screenshot.selection_mode(), mode);
            state.screenshot.phase = ScreenshotPhase::Selecting;
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::ToggleCursor(1)));
            assert_eq!(state.screenshot.output_cursor(), Some(cursor.clone()));

            state.screenshot.bounds = Some(bounds());
            state.screenshot.phase = ScreenshotPhase::Editing;
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::ToggleCursor(2)));
            assert_eq!(state.screenshot.output_cursor(), Some(cursor.clone()));
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::ToggleCursor(1)));
            assert!(state.screenshot.output_cursor().is_none());

            state.screenshot.phase = ScreenshotPhase::Output;
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::ToggleCursor(1)));
            assert!(state.screenshot.output_cursor().is_none());
        }
    }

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
            mask: Arc::new(vec![bounds()].into()),
            request: 9,
            preparing: false,
            freehand_presentation: Default::default(),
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
        let mask = Arc::new(Mask::from(vec![bounds()]));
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
    fn edited_mask_move_waits_for_preparation_without_shifting_document_geometry() {
        let mut state = begin();
        let from = Rect {
            left: -8,
            top: -6,
            right: 8,
            bottom: 6,
        };
        let desktop = Rect {
            left: -20,
            top: -20,
            right: 20,
            bottom: 20,
        };
        let mask = Arc::new(Mask::from(vec![from]));
        let s = &mut state.screenshot;
        s.layout = vec![desktop];
        s.phase = ScreenshotPhase::Editing;
        s.bounds = Some(from);
        s.operation = 3;
        s.freehand = true;
        s.masked_edit = Some(MaskedEdit {
            mask,
            bounds: from,
            request: 3,
            preparing: false,
            freehand_presentation: Default::default(),
        });
        let move_event = |request| {
            AppEvent::Screenshot(ScreenshotEvent::MoveEditedMask {
                session: 1,
                request,
                from,
                delta: Point { x: 100, y: -4 },
            })
        };
        assert!(state.reduce(move_event(2)).is_empty());
        assert_eq!(state.reduce(move_event(3)).len(), 1);
        assert_eq!(state.screenshot.bounds, Some(from));
        assert!(state.reduce(move_event(3)).is_empty());
        let result = |request, result| {
            AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
                session: 1,
                request,
                result,
            })
        };
        state.reduce(result(3, Ok(())));
        assert_eq!(state.screenshot.bounds, Some(from));
        state.reduce(result(4, Err(crate::Error::new("test"))));
        assert_eq!(state.screenshot.bounds, Some(from));
        state.reduce(move_event(3));
        state.reduce(result(5, Ok(())));
        let actual = state.screenshot.masked_edit.as_ref().unwrap();
        let expected = from.offset(Point { x: 12, y: -4 });
        assert_eq!(actual.bounds, expected);
        assert_eq!(actual.mask.as_slice(), &[expected]);
        assert_eq!(actual.request, 5);
        assert!(
            state
                .reduce(AppEvent::Screenshot(
                    ScreenshotEvent::ClearEditedMaskDuringMove {
                        session: 1,
                        request: 3,
                    }
                ))
                .is_empty()
        );
        state.reduce(AppEvent::Screenshot(
            ScreenshotEvent::ClearEditedMaskDuringMove {
                session: 1,
                request: 5,
            },
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert!(state.screenshot.masked_edit.is_none());
        assert!(state.screenshot.bounds.is_none());
    }

    #[test]
    fn edited_mask_keyboard_moves_keep_one_target_and_discard_it_on_failure() {
        let mut app = begin();
        let from = Rect {
            left: -8,
            top: -6,
            right: 8,
            bottom: 6,
        };
        let s = &mut app.screenshot;
        s.phase = ScreenshotPhase::Editing;
        s.layout = vec![bounds()];
        s.bounds = Some(from);
        s.operation = 3;
        s.masked_edit = Some(MaskedEdit {
            mask: Arc::new(Mask::from(vec![from])),
            bounds: from,
            request: 3,
            preparing: false,
            freehand_presentation: Default::default(),
        });
        let nudge = |session, x, y| {
            AppEvent::Screenshot(ScreenshotEvent::NudgeEditedMask {
                session,
                action: RegionNudge::Move { dx: x, dy: y },
            })
        };
        let prepared = |request, result| {
            AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
                session: 1,
                request,
                result,
            })
        };
        assert!(app.reduce(nudge(2, 1, 0)).is_empty());
        assert_eq!(app.reduce(nudge(1, 1, 0)).len(), 1);
        assert!(app.reduce(nudge(1, 1, 0)).is_empty());
        assert!(app.reduce(nudge(1, 0, -1)).is_empty());
        assert_eq!(app.screenshot.bounds, Some(from));
        assert_eq!(app.reduce(prepared(4, Ok(()))).len(), 1);
        let first = from.offset(Point { x: 1, y: 0 });
        let queued = from.offset(Point { x: 2, y: -1 });
        assert_eq!(app.screenshot.bounds, Some(first));
        assert_eq!(
            app.screenshot.mask_revision.as_ref().unwrap().edit.bounds,
            queued
        );
        assert!(app.reduce(prepared(4, Ok(()))).is_empty());
        assert!(app.reduce(nudge(1, 0, 1)).is_empty());
        assert!(
            app.reduce(prepared(5, Err(crate::Error::new("test"))))
                .is_empty()
        );
        assert!(app.screenshot.mask_revision.is_none());
        assert_eq!(app.screenshot.bounds, Some(first));
        assert_eq!(app.reduce(nudge(1, -1, 0)).len(), 1);
        assert!(app.reduce(prepared(6, Ok(()))).is_empty());
        assert_eq!(
            app.screenshot.masked_edit.as_ref().unwrap().mask.as_slice(),
            &[from]
        );
    }

    #[test]
    fn edited_window_keyboard_resize_and_move_keep_display_gaps_and_other_masks() {
        let mut app = begin();
        let from = Rect {
            left: -8,
            top: -6,
            right: 8,
            bottom: 6,
        };
        let left_display = Rect {
            right: -1,
            ..bounds()
        };
        let right_display = Rect {
            left: 1,
            ..bounds()
        };
        let parts = vec![Rect { right: -1, ..from }, Rect { left: 1, ..from }];
        let s = &mut app.screenshot;
        s.phase = ScreenshotPhase::Editing;
        s.layout = vec![left_display, right_display];
        s.bounds = Some(from);
        s.operation = 3;
        s.windows = Some(super::super::screenshot_windows::Selection {
            mask: parts.clone(),
            ..Default::default()
        });
        s.masked_edit = Some(MaskedEdit {
            mask: Arc::new(Mask::from(parts)),
            bounds: from,
            request: 3,
            preparing: false,
            freehand_presentation: Default::default(),
        });
        let nudge =
            |action| AppEvent::Screenshot(ScreenshotEvent::NudgeEditedMask { session: 1, action });
        let accept = |request| {
            AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
                session: 1,
                request,
                result: Ok(()),
            })
        };
        let expand = RegionNudge::Expand { dx: 1, dy: 0 };
        assert_eq!(app.reduce(nudge(expand)).len(), 1);
        assert!(
            app.reduce(nudge(RegionNudge::Move { dx: -2, dy: 0 }))
                .is_empty()
        );
        assert!(
            app.reduce(nudge(RegionNudge::Contract { dx: -1, dy: 0 }))
                .is_empty()
        );
        let scroll = RegionNudge::Scroll { steps: 1 };
        assert!(app.reduce(nudge(scroll)).is_empty());
        assert_eq!(app.screenshot.bounds, Some(from));
        assert_eq!(app.reduce(accept(4)).len(), 1);
        assert_eq!(app.screenshot.bounds, Some(Rect { right: 9, ..from }));
        assert!(app.reduce(accept(5)).is_empty());
        let result = Rect {
            left: -10,
            top: -7,
            right: 8,
            bottom: 7,
        };
        assert_eq!(app.screenshot.bounds, Some(result));
        let edit = app.screenshot.masked_edit.as_ref().unwrap();
        assert_eq!(
            edit.mask.as_slice(),
            &[
                Rect {
                    right: -1,
                    ..result
                },
                Rect { left: 1, ..result }
            ],
        );

        // A separate hole inside a monitor makes this an irregular selection.
        let s = &mut app.screenshot;
        let parts = vec![
            Rect {
                right: -3,
                ..result
            },
            Rect { left: 1, ..result },
        ];
        s.windows.as_mut().unwrap().mask.clone_from(&parts);
        s.masked_edit.as_mut().unwrap().mask = Arc::new(Mask::from(parts));
        assert!(app.reduce(nudge(expand)).is_empty());
        assert!(app.reduce(nudge(scroll)).is_empty());
        assert!(app.screenshot.mask_revision.is_none());

        // A contour cannot become a rectangle even if its bounds happen to match one.
        app.screenshot.windows = None;
        app.screenshot.freehand = true;
        assert!(app.reduce(nudge(expand)).is_empty());
        assert!(app.reduce(nudge(scroll)).is_empty());
        assert_eq!(app.screenshot.bounds, Some(result));
    }

    #[test]
    fn annotated_mask_revision_commits_only_the_current_prepared_selection() {
        use super::super::{screenshot_combine::Mode, screenshot_polygon::Polygon};
        let mut app = begin();
        let s = &mut app.screenshot;
        let rect = bounds();
        let original = Arc::new(Mask::from(vec![rect]));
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
            freehand_presentation: Default::default(),
        });
        let change = || {
            AppEvent::Screenshot(ScreenshotEvent::ReviseMask {
                session: 1,
                request: 8,
                mode: Mode::Remove,
                change: MaskChange::Polygon {
                    points: vec![
                        Point { x: -20, y: -10 },
                        Point { x: 20, y: -10 },
                        Point { x: 20, y: 10 },
                        Point { x: -20, y: 10 },
                    ],
                    double_click: None,
                },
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
    fn window_adjustment_shortcut_outputs_only_the_draft_in_both_hosts() {
        use super::super::{screenshot_combine::Mode, screenshot_windows::DraftOutput};
        let current = Rect {
            left: -70,
            top: -20,
            right: 40,
            bottom: 80,
        };
        let draft = Rect {
            left: 0,
            top: 10,
            right: 60,
            bottom: 50,
        };
        let target = DraftOutput::Rectangle(draft);
        for editing in [false, true] {
            let mut app = begin();
            let s = &mut app.screenshot;
            s.phase = if editing {
                ScreenshotPhase::Editing
            } else {
                ScreenshotPhase::Selecting
            };
            s.layout = vec![bounds()];
            s.operation = 7;
            s.mode_version = 5;
            s.windows = Some(super::super::screenshot_windows::Selection {
                mask: vec![current],
                adjustment: (!editing).then_some(Mode::Remove),
                ..Default::default()
            });
            let mask = Arc::new(Mask::from(vec![current]));
            if editing {
                s.bounds = Some(current);
                s.masked_edit = Some(MaskedEdit {
                    mask: mask.clone(),
                    bounds: current,
                    request: 7,
                    preparing: false,
                    freehand_presentation: Default::default(),
                });
            }
            let event = |version| {
                if editing {
                    let mut output = request(1, 8, current);
                    Arc::make_mut(&mut Arc::make_mut(&mut output.snapshot).session).image_mask =
                        Some(mask.clone());
                    ScreenshotEvent::WindowDraftOutput {
                        edit_request: version,
                        target,
                        kind: ScreenshotOutput::Copy,
                        request: output,
                    }
                } else {
                    ScreenshotEvent::OutputWindowAdjustment {
                        session: 1,
                        version,
                        target,
                        output: MaskTarget::Copy,
                    }
                }
            };
            let version = if editing { 7 } else { 5 };
            assert!(
                app.reduce(AppEvent::Screenshot(event(version - 1)))
                    .is_empty()
            );
            let commands = app.reduce(AppEvent::Screenshot(event(version)));
            match commands.as_slice() {
                [AppCommand::Screenshot(ScreenshotCommand::Output { request, .. })] if editing => {
                    assert_eq!(request.snapshot.monitor, draft);
                    assert_eq!(
                        request
                            .snapshot
                            .session
                            .image_mask
                            .as_ref()
                            .unwrap()
                            .as_slice(),
                        &[draft]
                    );
                    assert_eq!(app.screenshot.masked_edit.as_ref().unwrap().bounds, current);
                }
                [AppCommand::Screenshot(ScreenshotCommand::OutputMask { mask, .. })]
                    if !editing =>
                {
                    assert_eq!(mask.as_slice(), &[draft]);
                }
                _ => panic!("expected an output for the adjustment target"),
            }
            assert_eq!(app.screenshot.windows.as_ref().unwrap().mask, vec![current]);
            assert!(app.reduce(AppEvent::Screenshot(event(version))).is_empty());
        }
    }

    #[test]
    fn edited_window_exterior_resize_waits_for_the_same_candidate_as_output() {
        use super::super::screenshot_combine::Mode;
        let mut app = begin();
        let original = Rect {
            left: 0,
            top: 0,
            right: 40,
            bottom: 40,
        };
        let s = &mut app.screenshot;
        s.phase = ScreenshotPhase::Editing;
        s.operation = 4;
        s.layout = vec![bounds()];
        s.bounds = Some(original);
        s.windows = Some(super::super::screenshot_windows::Selection {
            mask: vec![original],
            ..Default::default()
        });
        s.masked_edit = Some(MaskedEdit {
            mask: Arc::new(Mask::from(vec![original])),
            bounds: original,
            request: 4,
            preparing: false,
            freehand_presentation: Default::default(),
        });
        let resize = |request| {
            AppEvent::Screenshot(ScreenshotEvent::ReviseMask {
                session: 1,
                request,
                mode: Mode::Add,
                change: MaskChange::ResizeWindow {
                    pressed: Point { x: 70, y: 60 },
                    released: Point { x: -15, y: 22 },
                },
            })
        };
        assert!(app.reduce(resize(3)).is_empty());
        assert_eq!(app.reduce(resize(4)).len(), 1);
        assert_eq!(app.screenshot.bounds, Some(original));
        assert!(app.reduce(resize(4)).is_empty());
        app.reduce(AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
            session: 1,
            request: 5,
            result: Ok(()),
        }));
        let expected = Rect {
            left: -15,
            top: 0,
            right: 0,
            bottom: 23,
        };
        assert_eq!(app.screenshot.bounds, Some(expected));
        assert_eq!(
            app.screenshot.confirmed_mask().unwrap().as_slice(),
            &[expected]
        );
        assert_eq!(app.screenshot.windows.unwrap().mask, vec![expected]);
    }

    #[test]
    fn dismissed_annotated_freehand_keeps_rectangular_output_and_replaces_it_on_redraw() {
        use super::super::{screenshot_combine::Mode, screenshot_freehand::Stroke};
        let mut app = begin();
        let rect = bounds();
        let old = Arc::new(Mask::from(vec![rect]));
        let s = &mut app.screenshot;
        s.phase = ScreenshotPhase::Editing;
        s.operation = 8;
        s.layout = vec![rect];
        s.bounds = Some(rect);
        s.freehand = true;
        s.polygon = Some(Default::default());
        s.masked_edit = Some(MaskedEdit {
            mask: old,
            bounds: rect,
            request: 8,
            preparing: false,
            freehand_presentation: Default::default(),
        });
        let revise = |request, change| {
            AppEvent::Screenshot(ScreenshotEvent::ReviseMask {
                session: 1,
                request,
                mode: Mode::Add,
                change,
            })
        };
        let ready = |request| {
            AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
                session: 1,
                request,
                result: Ok(()),
            })
        };
        assert!(
            app.reduce(revise(8, MaskChange::DismissFreehand(Point::default())))
                .is_empty()
        );
        assert_eq!(
            app.reduce(revise(
                8,
                MaskChange::DismissFreehand(Point {
                    x: rect.right,
                    y: rect.top,
                })
            ))
            .len(),
            1
        );
        assert!(
            !app.screenshot
                .masked_edit
                .as_ref()
                .unwrap()
                .freehand_presentation
                .hidden()
        );
        app.reduce(ready(9));
        let hidden = app.screenshot.masked_edit.as_ref().unwrap();
        assert!(hidden.freehand_presentation.hidden());
        assert_eq!(hidden.mask.as_slice(), &[rect]);
        app.reduce(AppEvent::Screenshot(
            ScreenshotEvent::ClearDismissedFreehand {
                session: 1,
                request: 9,
            },
        ));
        assert!(
            !app.screenshot
                .masked_edit
                .as_ref()
                .unwrap()
                .freehand_presentation
                .output_available()
        );
        let mut stroke = Stroke::default();
        for p in [
            Point { x: -10, y: -10 },
            Point { x: 10, y: -10 },
            Point { x: 10, y: 10 },
        ] {
            stroke.push(p);
        }
        let expected = stroke.clone().finish(&[rect]).unwrap().mask.unwrap();
        assert_eq!(app.reduce(revise(9, MaskChange::Freehand(stroke))).len(), 1);
        app.reduce(ready(10));
        let redraw = app.screenshot.masked_edit.as_ref().unwrap();
        assert!(!redraw.freehand_presentation.hidden());
        assert_eq!(redraw.mask, expected);
    }

    #[test]
    fn rectangle_reselection_reuses_the_frozen_session_without_changing_last_region() {
        let mut state = begin();
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::WindowLayers(
            1,
            Vec::new(),
        )));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        }));
        let last_region = state.screenshot.last_region.clone();
        let stale = state.reduce(AppEvent::Screenshot(ScreenshotEvent::ReselectRectangle(2)));
        assert!(stale.is_empty());
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Editing);
        let commands = state.reduce(AppEvent::Screenshot(ScreenshotEvent::ReselectRectangle(1)));
        assert!(matches!(
            commands.as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Show {
                session: 1
            })]
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert_eq!(state.screenshot.layout, vec![bounds()]);
        assert!(state.screenshot.bounds.is_none());
        assert!(state.screenshot.frozen_layers.is_some());
        assert_eq!(state.screenshot.last_region, last_region);
    }

    #[test]
    fn confirmed_window_nudges_apply_in_order_and_do_not_flatten_holes() {
        let mut state = begin();
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.layout = vec![bounds()];
        state.screenshot.mode_version = 3;
        let original = Rect {
            left: 10,
            top: 10,
            right: 30,
            bottom: 30,
        };
        state.screenshot.windows = Some(super::super::screenshot_windows::Selection {
            mask: vec![original],
            ..Default::default()
        });
        let nudge = |version, action| {
            AppEvent::Screenshot(ScreenshotEvent::NudgeConfirmedMask {
                session: 1,
                version,
                action,
            })
        };
        let right = RegionNudge::Move { dx: 1, dy: 0 };
        state.reduce(nudge(2, right));
        for _ in 0..2 {
            state.reduce(nudge(3, right));
        }
        state.reduce(nudge(3, RegionNudge::Expand { dx: 0, dy: -1 }));
        state.reduce(nudge(3, RegionNudge::Contract { dx: 1, dy: 0 }));
        let scroll = RegionNudge::Scroll { steps: 1 };
        state.reduce(nudge(3, scroll));
        assert_eq!(
            state.screenshot.windows.as_ref().unwrap().mask,
            vec![Rect {
                left: 11,
                top: 8,
                right: 32,
                bottom: 31
            }]
        );
        state.reduce(nudge(3, RegionNudge::Scroll { steps: -1 }));
        assert_eq!(
            state.screenshot.windows.as_ref().unwrap().mask,
            vec![Rect {
                left: 12,
                top: 9,
                right: 31,
                bottom: 30,
            }]
        );

        let hole = Rect {
            left: 16,
            top: 12,
            right: 21,
            bottom: 19,
        };
        let mut parts = Vec::new();
        super::super::screenshot_windows::subtract(original, hole, &mut parts);
        state
            .screenshot
            .windows
            .as_mut()
            .unwrap()
            .mask
            .clone_from(&parts);
        state.reduce(nudge(3, RegionNudge::Expand { dx: 1, dy: 0 }));
        state.reduce(nudge(3, scroll));
        assert_eq!(state.screenshot.windows.as_ref().unwrap().mask, parts);
        state.reduce(nudge(3, right));
        assert_eq!(
            state.screenshot.windows.as_ref().unwrap().mask,
            parts
                .into_iter()
                .map(|r| r.offset(Point { x: 1, y: 0 }))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn moving_a_confirmed_outline_keeps_coverage_and_rejects_stale_moves() {
        use super::super::screenshot_polygon::{Edit, Polygon, bounds};
        let desktop = Rect {
            left: -20,
            top: -20,
            right: 40,
            bottom: 40,
        };
        let points = [
            Point { x: -14, y: -12 },
            Point { x: -4, y: -10 },
            Point { x: -10, y: 0 },
        ];
        let mut polygon = Polygon::default();
        for point in points {
            polygon.edit(Edit::Add(point), &[desktop]).unwrap();
        }
        polygon.edit(Edit::Close, &[desktop]).unwrap();
        let original = polygon.mask.as_ref().unwrap().clone();
        let from = bounds(&original).unwrap();
        let mut state = begin();
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.layout = vec![desktop];
        state.screenshot.polygon = Some(polygon);
        state.screenshot.mode_version = 4;
        let movement = |version, output| {
            AppEvent::Screenshot(ScreenshotEvent::MoveConfirmedMask {
                session: 1,
                version,
                from,
                delta: Point { x: 500, y: -500 },
                output,
            })
        };
        state.reduce(movement(3, None));
        assert_eq!(state.screenshot.confirmed_mask(), Some(original.clone()));
        let mut saving = state.clone();
        let save = Some(MaskTarget::Save {
            owner: None,
            title: "Save image".into(),
        });
        assert!(saving.reduce(movement(3, save.clone())).is_empty());
        let commands = saving.reduce(movement(4, save.clone()));
        assert_eq!(saving.screenshot.phase, ScreenshotPhase::Output);
        assert!(saving.reduce(movement(4, save)).is_empty());
        state.reduce(movement(4, None));
        let moved = state.screenshot.confirmed_mask().unwrap();
        assert!(
            matches!(commands.as_slice(), [AppCommand::Screenshot(ScreenshotCommand::OutputMask {
            mask, target: MaskTarget::Save { .. }, ..
        })] if mask == &moved)
        );
        let offset = Point {
            x: desktop.right - from.right,
            y: desktop.top - from.top,
        };
        assert_eq!(bounds(&moved), Some(from.offset(offset)));
        assert_eq!(
            state.screenshot.polygon.as_ref().unwrap().points,
            points.map(|point| point.offset(offset)),
        );
        assert_eq!(
            moved.partial_coverage().collect::<Vec<_>>(),
            original
                .partial_coverage()
                .map(|(rect, alpha)| (rect.offset(offset), alpha))
                .collect::<Vec<_>>(),
        );
        let mut rebuilt = Polygon::default();
        for vertex in points.map(|point| point.offset(offset)) {
            rebuilt.edit(Edit::Add(vertex), &[desktop]).unwrap();
        }
        rebuilt.edit(Edit::Close, &[desktop]).unwrap();
        let target = from.offset(offset);
        let mut cut = Polygon::default();
        for (x, y) in [(3, 3), (6, 3), (6, 6), (3, 6)] {
            cut.edit(
                Edit::Add(Point {
                    x: target.left + x,
                    y: target.top + y,
                }),
                &[desktop],
            )
            .unwrap();
        }
        cut.edit(Edit::Close, &[desktop]).unwrap();
        let cut = cut.mask.unwrap();
        let remove = super::super::screenshot_combine::Mode::Remove;
        let revised = moved.combine(&cut, remove).unwrap();
        let expected = rebuilt.mask.unwrap().combine(&cut, remove).unwrap();
        assert_eq!(&*revised, &*expected);
        assert_eq!(
            revised.partial_coverage().collect::<Vec<_>>(),
            expected.partial_coverage().collect::<Vec<_>>(),
        );
        state.reduce(movement(4, None));
        assert_eq!(state.screenshot.confirmed_mask(), Some(moved));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::CancelMaskMove {
            session: 1,
            version: 4,
        }));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
        assert_eq!(
            state.screenshot.mode_offer.unwrap().mode,
            SelectionMode::Polygon
        );
    }

    #[test]
    fn right_click_inside_clears_only_the_confirmed_mask_in_the_active_mode() {
        use super::super::{screenshot_polygon::Polygon, screenshot_windows::Selection};
        let inside = Point { x: 1, y: 1 };
        let outside = Point { x: 1000, y: 1000 };
        let event = |version, point| {
            AppEvent::Screenshot(ScreenshotEvent::ClearConfirmedMask {
                session: 1,
                version,
                point,
            })
        };
        for mode in [
            SelectionMode::Polygon,
            SelectionMode::Freehand,
            SelectionMode::Windows,
        ] {
            let mut state = begin();
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
                session: 1,
                result: Ok(vec![bounds()]),
            }));
            let s = &mut state.screenshot;
            s.mode_version = 4;
            s.freehand = mode == SelectionMode::Freehand;
            if mode == SelectionMode::Windows {
                s.windows = Some(Selection {
                    selected: vec![1],
                    mask: vec![bounds()],
                    ..Default::default()
                });
            } else {
                s.polygon = Some(Polygon {
                    points: vec![inside],
                    mask: Some(std::sync::Arc::new(Mask::from(vec![bounds()]))),
                });
            }
            state.reduce(event(3, inside));
            state.reduce(event(4, outside));
            assert!(state.screenshot.confirmed_mask().is_some());
            state.reduce(event(4, inside));
            assert!(state.screenshot.confirmed_mask().is_none());
            assert!(!state.screenshot.has_selection_to_discard());
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
            assert_eq!(state.screenshot.selection_mode(), mode);
            assert_eq!(state.screenshot.layout, vec![bounds()]);
        }
    }

    #[test]
    fn outside_window_resize_verifies_current_selection_and_clips_to_physical_layout() {
        let mut state = begin();
        let area = |left, top, right, bottom| Rect {
            left,
            top,
            right,
            bottom,
        };
        let left = area(-30, -20, 0, 20);
        let right = area(3, -20, 35, 20);
        let original = area(-10, -5, 10, 11);
        let mask = vec![area(-10, -5, 0, 11), area(3, -5, 10, 11)];
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.mode_version = 4;
        state.screenshot.layout = vec![left, right];
        state.screenshot.windows = Some(super::super::screenshot_windows::Selection {
            mask: mask.clone(),
            ..Default::default()
        });
        let resize = |version, from, pressed, released, output| {
            AppEvent::Screenshot(ScreenshotEvent::ResizeWindowMaskFromOutside {
                session: 1,
                version,
                from,
                pressed,
                released,
                output,
            })
        };
        let press = Point { x: 20, y: -12 };
        let release = Point { x: 21, y: -13 };
        let mut saving = state.clone();
        let save = Some(MaskTarget::Save {
            owner: None,
            title: "Save image".into(),
        });
        assert!(
            saving
                .reduce(resize(3, original, press, release, save.clone()))
                .is_empty()
        );
        assert!(
            saving
                .reduce(resize(
                    4,
                    area(-10, -5, 9, 11),
                    press,
                    release,
                    save.clone()
                ))
                .is_empty()
        );
        let command = saving.reduce(resize(4, original, press, release, save));
        assert_eq!(saving.screenshot.phase, ScreenshotPhase::Output);
        assert!(
            matches!(command.as_slice(), [AppCommand::Screenshot(ScreenshotCommand::OutputMask {
            mask, target: MaskTarget::Save { .. }, ..
        })] if mask.as_slice() == [area(-10, -13, 0, 11), area(3, -13, 22, 11)])
        );
        assert!(
            saving
                .reduce(resize(4, original, press, Point { x: 30, y: -18 }, None))
                .is_empty()
        );
        assert_eq!(
            saving.screenshot.windows.as_ref().unwrap().mask,
            vec![area(-10, -13, 0, 11), area(3, -13, 22, 11)]
        );
        state.reduce(resize(3, original, press, release, None));
        state.reduce(resize(4, area(-10, -5, 9, 11), press, release, None));
        assert_eq!(state.screenshot.windows.as_ref().unwrap().mask, mask);
        state.reduce(resize(4, original, press, release, None));
        let resized = area(-10, -13, 22, 11);
        let next = state.screenshot.windows.as_mut().unwrap();
        assert_eq!(next.mask, vec![area(-10, -13, 0, 11), area(3, -13, 22, 11)]);
        // The same outside gesture first resolves an irregular selection to its own box.
        next.mask = vec![area(-10, -13, -1, 11), area(7, -13, 22, 11)];
        let outside = Point { x: -17, y: 5 };
        let mut saving = state.clone();
        let shaped = saving.screenshot.confirmed_mask().unwrap();
        let commands = saving.reduce(resize(
            4,
            resized,
            outside,
            Point { x: -25, y: 8 },
            Some(MaskTarget::Save {
                owner: None,
                title: "Save image".into(),
            }),
        ));
        assert!(
            matches!(commands.as_slice(), [AppCommand::Screenshot(ScreenshotCommand::OutputMask {
            mask, target: MaskTarget::Save { .. }, ..
        })] if mask == &shaped)
        );
        state.reduce(resize(4, resized, outside, Point { x: -25, y: 8 }, None));
        assert_eq!(
            state.screenshot.windows.as_ref().unwrap().mask,
            vec![area(-10, -13, 0, 11), area(3, -13, 22, 11)]
        );
        // A press along the left side adjusts x alone, even after crossing the fixed edge.
        state.reduce(resize(4, resized, outside, Point { x: 29, y: 17 }, None));
        assert_eq!(
            state.screenshot.windows.as_ref().unwrap().mask,
            vec![area(22, -13, 30, 11)]
        );
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
    }

    #[test]
    fn outside_release_dismisses_only_current_confirmed_freehand() {
        use super::super::screenshot_polygon::Polygon;

        let mut state = begin();
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Prepared {
            session: 1,
            result: Ok(vec![bounds()]),
        }));
        let inside = Point { x: 1, y: 1 };
        let outside = Point { x: 1000, y: 1000 };
        state.screenshot.mode_version = 4;
        state.screenshot.polygon = Some(Polygon {
            points: vec![inside],
            mask: Some(Arc::new(Mask::from(vec![
                Rect {
                    right: 3,
                    ..bounds()
                },
                Rect {
                    left: 6,
                    ..bounds()
                },
            ]))),
        });
        let release = |session, version, pressed| {
            AppEvent::Screenshot(ScreenshotEvent::DismissFreehandFromOutside {
                session,
                version,
                pressed,
            })
        };
        state.reduce(release(1, 4, outside));
        assert!(state.screenshot.confirmed_mask().is_some());
        state.screenshot.freehand = true;
        for event in [
            release(2, 4, outside),
            release(1, 3, outside),
            release(1, 4, inside),
            release(1, 4, Point { x: 4, y: 1 }),
        ] {
            state.reduce(event);
            assert!(state.screenshot.confirmed_mask().is_some());
        }
        state.reduce(release(1, 4, outside));
        assert!(state.screenshot.confirmed_mask().is_none());
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Freehand);
        assert_eq!(state.screenshot.layout, vec![bounds()]);
        assert_eq!(state.screenshot.freehand_output_bounds, Some(bounds()));
        for target in [
            MaskTarget::Copy,
            MaskTarget::Pin,
            MaskTarget::Save {
                owner: None,
                title: String::new(),
            },
        ] {
            let commands = state.reduce(AppEvent::Screenshot(ScreenshotEvent::OutputMask(
                1,
                target.clone(),
            )));
            assert!(commands.iter().any(|command| matches!(
                command,
                AppCommand::Screenshot(ScreenshotCommand::OutputMask { mask, target: actual, .. })
                    if mask.as_slice() == [bounds()] && *actual == target
            )));
            let operation = state.screenshot.operation;
            state.reduce(AppEvent::Screenshot(ScreenshotEvent::Completed {
                session: 1,
                operation,
                result: Ok(SaveOutcome::Cancelled),
            }));
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        }
        let mut stroke = super::super::screenshot_freehand::Stroke::default();
        for (x, y) in [(2, 2), (7, 2), (7, 7), (2, 7), (2, 2)] {
            stroke.push(Point { x, y });
        }
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::FreehandStroke(
            1, stroke,
        )));
        assert!(state.screenshot.confirmed_mask().is_some());
        assert!(state.screenshot.freehand_output_bounds.is_none());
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
    fn initial_region_copy_retries_and_only_rectangle_success_updates_last_region() {
        for mode in [SelectionMode::Rectangle, SelectionMode::Windows] {
            let mut state = begin();
            let screen = bounds();
            let area = Rect {
                left: -20,
                ..screen
            };
            let previous = LastRegion {
                bounds: screen,
                layout: vec![screen],
            };
            let s = &mut state.screenshot;
            s.phase = ScreenshotPhase::Selecting;
            s.layout = vec![screen];
            s.last_region = Some(previous.clone());
            if mode == SelectionMode::Windows {
                s.windows = Some(Default::default());
            }
            let event = ScreenshotEvent::OutputInitialRegion {
                session: 1,
                version: 0,
                bounds: area,
                target: MaskTarget::Copy,
            };
            let dispatch = |state: &mut AppState, event| state.reduce(AppEvent::Screenshot(event));
            let start = |state: &mut AppState| {
                let commands = dispatch(state, event.clone());
                let [
                    AppCommand::Screenshot(ScreenshotCommand::OutputMask {
                        operation,
                        target: MaskTarget::Copy,
                        mode: actual,
                        mask,
                        ..
                    }),
                ] = commands.as_slice()
                else {
                    panic!("expected one copy command");
                };
                assert_eq!(*actual, mode);
                assert_eq!(mask.as_slice(), &[area]);
                *operation
            };
            let first = start(&mut state);
            assert!(dispatch(&mut state, event.clone()).is_empty());
            dispatch(
                &mut state,
                ScreenshotEvent::MaskedOutputFinished(
                    1,
                    first,
                    Err(crate::Error::new("clipboard unavailable")),
                ),
            );
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
            assert_eq!(state.screenshot.last_region.as_ref(), Some(&previous));
            let retry = start(&mut state);
            assert_ne!(first, retry);
            let success = |operation| {
                ScreenshotEvent::MaskedOutputFinished(1, operation, Ok(SaveOutcome::Saved))
            };
            assert!(dispatch(&mut state, success(first)).is_empty());
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Output);
            dispatch(&mut state, success(retry));
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
            let expected = if mode == SelectionMode::Rectangle {
                area
            } else {
                screen
            };
            assert_eq!(state.screenshot.last_region.unwrap().bounds, expected);
        }
    }

    #[test]
    fn small_pin_waits_for_its_own_confirmation_and_preserves_the_frozen_request() {
        let bounds = Rect {
            right: -77,
            ..bounds()
        };
        let mut state = begin();
        state.screenshot.phase = ScreenshotPhase::Editing;
        state.screenshot.bounds = Some(bounds);
        let request = request(1, 1, bounds);
        let output = ScreenshotEvent::Output {
            session: 1,
            operation: 1,
            kind: ScreenshotOutput::Pin,
            request: request.clone(),
        };
        let dispatch = |state: &mut AppState, event| state.reduce(AppEvent::Screenshot(event));
        assert!(dispatch(&mut state, output.clone()).is_empty());
        assert_eq!(
            state.screenshot.pin_size_prompt.as_ref().unwrap().bounds,
            bounds
        );
        assert!(dispatch(&mut state, output).is_empty());
        let decision = |operation| ScreenshotEvent::PinSizeDecided {
            session: 1,
            operation,
            decision: PinSizeDecision::Continue { remember: false },
        };
        assert!(dispatch(&mut state, decision(2)).is_empty());
        assert!(matches!(
            dispatch(&mut state, decision(1)).as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Output { request: actual, .. })]
                if actual == &request
        ));
        assert!(dispatch(&mut state, decision(1)).is_empty());
        assert!(state.screenshot.pin_size_prompt.is_none());
    }

    #[test]
    fn pin_size_boundary_and_confirmed_preference_apply_to_masked_output() {
        for (width, skip, should_prompt) in
            [(23, false, true), (24, false, false), (23, true, false)]
        {
            let mut state = begin();
            state.settings.skip_small_screenshot_pin_confirmation = skip;
            state.screenshot.phase = ScreenshotPhase::Selecting;
            state.screenshot.combine = Some(Default::default());
            state.screenshot.combine.as_mut().unwrap().mask = Arc::new(vec![Rect {
                right: bounds().left + width,
                ..bounds()
            }]);
            let commands = state.reduce(AppEvent::Screenshot(ScreenshotEvent::OutputMask(
                1,
                MaskTarget::Pin,
            )));
            assert_eq!(state.screenshot.pin_size_prompt.is_some(), should_prompt);
            assert_eq!(commands.is_empty(), should_prompt);
            if should_prompt {
                let operation = state.screenshot.operation;
                assert!(matches!(
                    state
                        .reduce(AppEvent::Screenshot(ScreenshotEvent::PinSizeDecided {
                            session: 1,
                            operation,
                            decision: PinSizeDecision::Cancel,
                        }))
                        .as_slice(),
                    [AppCommand::Screenshot(ScreenshotCommand::Restore {
                        session: 1
                    })]
                ));
                assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
                assert!(state.screenshot.pin_size_prompt.is_none());
            }
        }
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
        let custom = CustomPreferences {
            size: (40, 30),
            position: Point { x: -50, y: -20 },
            fixed_size: true,
            fixed_position: true,
            locked: true,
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
            }), AppCommand::PersistSettings { settings, .. }]
            if settings.custom_screenshot == custom
        ));
        assert!(
            reduce(
                &mut state,
                ScreenshotEvent::CustomRequested(
                    ShortcutTrigger::default(),
                    CustomPreferences::default()
                )
            )
            .is_empty()
        );
        state.reduce(AppEvent::SettingsSaveFailed {
            change: super::super::settings::SettingsChange::CustomScreenshot(custom),
            error: "fixture failure".into(),
        });
        assert_eq!(
            state.settings.custom_screenshot,
            CustomPreferences::default()
        );
        let frozen = request(90, 1, bounds());
        assert!(matches!(
            reduce(&mut state, ScreenshotEvent::ShortcutFrozen { id: 1, origin: CaptureOrigin::Background, request: frozen.clone() }).as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::Countdown { session: 1, delay, .. })]
                if delay.as_millis() == 500
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::CountingDown);
        assert_eq!(state.screenshot.custom_capture, Some(custom.capture()));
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
                    auto_trim: false,
                    shortcuts: true,
                    entry_mode: Default::default(),
                    pending_capture: None,
                    moved_source: None,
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
                    mask: Arc::new(vec![b].into()),
                    bounds: b,
                    request: 1,
                    preparing: false,
                    freehand_presentation: Default::default(),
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
    fn masked_quick_save_freezes_prefix_and_keeps_the_selection_on_failure() {
        use super::super::screenshot_save_name::Prefix;
        let mut state = begin();
        state.settings.screenshot_save_prefix = Prefix::parse("异形").unwrap();
        state.screenshot.phase = ScreenshotPhase::Selecting;
        state.screenshot.combine = Some(Default::default());
        state.screenshot.combine.as_mut().unwrap().mask = Arc::new(vec![bounds()]);
        let mask = state.screenshot.confirmed_mask().unwrap();
        let request = ScreenshotEvent::OutputMask(1, MaskTarget::QuickSave { owner: None });
        let commands = state.reduce(AppEvent::Screenshot(request.clone()));
        let [
            AppCommand::Screenshot(ScreenshotCommand::OutputMask {
                operation,
                mask: frozen,
                quick_save_prefix: Some(prefix),
                ..
            }),
        ] = commands.as_slice()
        else {
            panic!("expected one quick-save request");
        };
        let operation = *operation;
        assert_eq!(frozen, &mask);
        assert_eq!(prefix, &Prefix::parse("异形").unwrap());
        assert_eq!(
            state.screenshot.output_kind,
            Some(ScreenshotOutput::QuickSave)
        );
        assert!(state.reduce(AppEvent::Screenshot(request)).is_empty());
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::MaskedOutputFinished(
            1,
            operation,
            Err(crate::Error::new("directory unavailable")),
        )));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        assert_eq!(state.screenshot.confirmed_mask(), Some(mask));
        assert!(state.screenshot.last_region.is_none());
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
    fn static_save_handoff_keeps_native_fallback_retryable_and_retires_a_closed_preview() {
        for masked in [false, true] {
            for presented in [false, true] {
                for failed in [false, true] {
                    let mut state = begin();
                    let capture = &mut state.screenshot;
                    capture.phase = ScreenshotPhase::Output;
                    capture.operation = 2;
                    capture.output_kind = Some(ScreenshotOutput::Save);
                    if masked {
                        capture.polygon = Some(Default::default());
                    }
                    let shown = |op| {
                        AppEvent::Screenshot(ScreenshotEvent::SavePreviewShown {
                            session: 1,
                            operation: op,
                        })
                    };
                    state.reduce(shown(1));
                    assert!(!state.screenshot.save_preview_presented);
                    if presented {
                        state.reduce(shown(2));
                        state.reduce(shown(2));
                        assert!(state.screenshot.save_preview_presented);
                    }
                    let finish = |operation| {
                        AppEvent::Screenshot(ScreenshotEvent::Completed {
                            session: 1,
                            operation,
                            result: if failed {
                                Err(crate::Error::new("save worker retired"))
                            } else {
                                Ok(SaveOutcome::Cancelled)
                            },
                        })
                    };
                    assert!(state.reduce(finish(1)).is_empty());
                    assert_eq!(state.screenshot.phase, ScreenshotPhase::Output);
                    let commands = state.reduce(finish(2));
                    assert_eq!(
                        state.screenshot.phase,
                        if presented {
                            ScreenshotPhase::Idle
                        } else if masked {
                            ScreenshotPhase::Selecting
                        } else {
                            ScreenshotPhase::Editing
                        }
                    );
                    assert_eq!(commands.len(), usize::from(presented));
                    assert!(!state.screenshot.save_preview_presented);
                    assert!(state.image_history.cache.entries().is_empty());
                }
            }
        }
    }

    #[test]
    fn long_save_preview_retires_a_capture_but_preserves_the_separate_editor() {
        use super::super::long_capture::{Feedback, workflow};

        for (phase, presented, dismiss, restore) in [
            (workflow::Phase::Frozen, true, true, true),
            (workflow::Phase::Frozen, true, false, true),
            (workflow::Phase::Frozen, false, false, false),
            (workflow::Phase::Editing, true, true, false),
            (workflow::Phase::Editing, true, false, false),
        ] {
            let mut app = AppState::default();
            let capture = &mut app.screenshot;
            capture.session = 10;
            capture.operation = 3;
            capture.phase = ScreenshotPhase::Output;
            capture.output_kind = Some(ScreenshotOutput::Save);
            capture.long = Some(workflow::State {
                operation: 2,
                source: bounds(),
                phase,
                sequence: 2,
                width: 400,
                height: 600,
                feedback: Feedback::Accepted,
                target: None,
                auto_scroll: Default::default(),
                trim_pending: false,
                axis: Default::default(),
                axis_locked: true,
                auto_trim: false,
                shortcuts: true,
                entry_mode: Default::default(),
                pending_capture: None,
                moved_source: None,
                axis_pending: None,
                axis_request: 0,
            });
            let shown = |operation| {
                AppEvent::Screenshot(ScreenshotEvent::SavePreviewShown {
                    session: 10,
                    operation,
                })
            };
            assert!(app.reduce(shown(2)).is_empty());
            assert!(!app.screenshot.save_preview_presented);
            if presented {
                assert!(app.reduce(shown(3)).is_empty());
                assert!(app.screenshot.save_preview_presented);
            }
            assert!(app.screenshot.mode_offer.is_none());

            let event = if dismiss {
                ScreenshotEvent::SavePreviewDismissed {
                    session: 10,
                    operation: 3,
                }
            } else {
                ScreenshotEvent::Completed {
                    session: 10,
                    operation: 3,
                    result: Err(crate::Error::new("Save failed")),
                }
            };
            let commands = app.reduce(AppEvent::Screenshot(event));
            assert!(!app.screenshot.save_preview_presented);
            if restore {
                assert!(matches!(
                    commands.as_slice(),
                    [AppCommand::Screenshot(ScreenshotCommand::Restore {
                        session: 10
                    })]
                ));
                assert_eq!(app.screenshot.phase, ScreenshotPhase::Idle);
                assert!(app.screenshot.long.is_none());
            } else {
                assert!(commands.is_empty());
                assert_eq!(app.screenshot.phase, ScreenshotPhase::Editing);
                assert_eq!(app.screenshot.long.unwrap().phase, phase);
            }
        }
    }

    #[test]
    fn shown_shape_save_preview_offers_mode_once_and_can_resolve_during_output() {
        use super::super::settings::SettingsChange;
        let mut state = AppState::default();
        state.screenshot.session = 8;
        state.screenshot.operation = 3;
        state.screenshot.phase = ScreenshotPhase::Output;
        state.screenshot.output_kind = Some(ScreenshotOutput::Save);
        state.screenshot.polygon = Some(Default::default());
        let shown = |session, operation| {
            AppEvent::Screenshot(ScreenshotEvent::SavePreviewShown { session, operation })
        };
        state.reduce(shown(7, 3));
        state.reduce(shown(8, 2));
        assert!(state.screenshot.mode_offer.is_none());
        state.reduce(shown(8, 3));
        let offer = state.screenshot.mode_offer.unwrap();
        assert_eq!(offer.mode, SelectionMode::Polygon);
        assert!(
            state
                .reduce(AppEvent::Screenshot(ScreenshotEvent::DismissModeOffer(
                    offer
                )))
                .is_empty()
        );
        state.reduce(shown(8, 3));
        assert!(state.screenshot.mode_offer.is_none());
        assert_eq!(state.settings.screenshot_mode, ModePreference::default());

        state.screenshot.operation = 4;
        state.reduce(shown(8, 4));
        let offer = state.screenshot.mode_offer.unwrap();
        assert!(matches!(
            state
                .reduce(AppEvent::Screenshot(ScreenshotEvent::ResolveModeOffer {
                    offer,
                    keep: true,
                    do_not_ask: false,
                }))
                .as_slice(),
            [AppCommand::PersistSettings {
                change: SettingsChange::ScreenshotMode(_),
                ..
            }]
        ));
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Output);
        state.reduce(shown(8, 4));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::MaskedOutputFinished(
            8,
            4,
            Ok(SaveOutcome::Saved),
        )));
        assert!(state.screenshot.mode_offer.is_none());
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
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
    fn long_capture_shortcuts_inherit_and_follow_confirmed_settings() {
        use super::super::{
            long_capture::workflow::Event,
            settings::{Settings, SettingsChange},
        };

        let bounds = Rect {
            left: 0,
            top: 0,
            right: 300,
            bottom: 200,
        };
        let mut state = AppState::new(Settings {
            long_capture_shortcuts: false,
            ..Settings::default()
        });
        state.screenshot.session = 9;
        state.screenshot.phase = ScreenshotPhase::Editing;
        state.screenshot.bounds = Some(bounds);
        state.screenshot.layout = vec![bounds];
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Long(Event::Start {
            session: 9,
            bounds,
        })));
        assert!(!state.screenshot.long.as_ref().unwrap().shortcuts);

        let change = SettingsChange::LongCaptureShortcuts(true);
        let commands = state.reduce(AppEvent::SettingsChangeRequested {
            change: change.clone(),
        });
        let [AppCommand::PersistSettings { settings, .. }] = commands.as_slice() else {
            panic!("long capture shortcut preference should be persisted");
        };
        assert!(!state.screenshot.long.as_ref().unwrap().shortcuts);
        state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: settings.clone(),
            config: state.runtime_config.clone(),
            change,
        });
        assert!(state.screenshot.long.as_ref().unwrap().shortcuts);
    }

    #[test]
    fn long_capture_auto_trim_uses_only_persisted_settings_and_current_session() {
        use super::super::long_capture::workflow::{Event, Phase};
        use super::super::settings::SettingsChange;

        let bounds = Rect {
            left: 0,
            top: 0,
            right: 300,
            bottom: 200,
        };
        let mut state = AppState::default();
        state.screenshot.session = 9;
        state.screenshot.phase = ScreenshotPhase::Editing;
        state.screenshot.bounds = Some(bounds);
        state.screenshot.layout = vec![bounds];
        let long = |event| AppEvent::Screenshot(ScreenshotEvent::Long(event));
        state.reduce(long(Event::Start { session: 9, bounds }));
        let capture = state.screenshot.long.as_mut().unwrap();
        capture.phase = Phase::Capturing;
        let operation = capture.operation;
        let toggle = |session, operation| {
            long(Event::SetAutoTrim {
                session,
                operation,
                enabled: true,
            })
        };
        assert!(state.reduce(toggle(8, operation)).is_empty());
        assert!(state.reduce(toggle(9, operation + 1)).is_empty());
        let commands = state.reduce(toggle(9, operation));
        assert!(matches!(
            commands.as_slice(),
            [AppCommand::PersistSettings { settings, .. }] if settings.long_capture_auto_trim
        ));
        assert!(!state.screenshot.long.as_ref().unwrap().auto_trim);
        let change = SettingsChange::LongCaptureAutoTrim(true);
        state.reduce(AppEvent::SettingsSaveFailed {
            change: change.clone(),
            error: "fixture failure".into(),
        });
        assert!(!state.screenshot.long.as_ref().unwrap().auto_trim);
        let commands = state.reduce(toggle(9, operation));
        let [AppCommand::PersistSettings { settings, .. }] = commands.as_slice() else {
            panic!("auto trim should be retryable");
        };
        state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: settings.clone(),
            config: state.runtime_config.clone(),
            change,
        });
        assert!(state.screenshot.long.as_ref().unwrap().auto_trim);
    }

    #[test]
    fn long_capture_clear_uses_only_the_confirmed_preference() {
        use super::super::{
            long_capture::workflow::{Command, Event, Phase},
            settings::SettingsChange,
        };
        let mut state = AppState::default();
        let bounds = Rect {
            left: 0,
            top: 0,
            right: 300,
            bottom: 200,
        };
        state.screenshot.session = 9;
        state.screenshot.phase = ScreenshotPhase::Editing;
        state.screenshot.bounds = Some(bounds);
        state.screenshot.layout = vec![bounds];
        let long = |event| AppEvent::Screenshot(ScreenshotEvent::Long(event));
        state.reduce(long(Event::Start { session: 9, bounds }));
        let capture = state.screenshot.long.as_mut().unwrap();
        let operation = capture.operation;
        capture.phase = Phase::Capturing;
        let toggle = || {
            long(Event::ToggleCapture {
                session: 9,
                operation,
            })
        };
        let decide = |session, confirmed, do_not_ask| {
            long(Event::ClearDecision {
                session,
                operation,
                confirmed,
                do_not_ask,
            })
        };

        state.reduce(toggle());
        assert!(state.reduce(decide(8, true, true)).is_empty());
        assert!(matches!(
            &state.reduce(decide(9, false, false))[..],
            [AppCommand::Screenshot(ScreenshotCommand::Long(
                Command::Pause { paused: false, .. }
            ))]
        ));
        state.reduce(toggle());
        let commands = state.reduce(decide(9, false, true));
        assert!(matches!(commands.as_slice(), [
            AppCommand::Screenshot(ScreenshotCommand::Long(Command::Pause { paused: false, .. })),
            AppCommand::PersistSettings { settings, .. },
        ] if settings.skip_long_capture_clear_confirmation));
        assert_eq!(
            state.screenshot.long.as_ref().unwrap().phase,
            Phase::Capturing
        );
        assert!(!state.settings.skip_long_capture_clear_confirmation);
        assert!(state.reduce(decide(9, true, true)).is_empty());

        let change = SettingsChange::SkipLongCaptureClearConfirmation(true);
        state.reduce(AppEvent::SettingsSaveFailed {
            change: change.clone(),
            error: "fixture failure".into(),
        });
        assert!(matches!(
            &state.reduce(toggle())[..],
            [
                _,
                AppCommand::Screenshot(ScreenshotCommand::Long(Command::ConfirmClear { .. }))
            ]
        ));
        let commands = state.reduce(decide(9, true, true));
        let [
            AppCommand::Screenshot(ScreenshotCommand::Long(Command::Clear { .. })),
            AppCommand::PersistSettings { settings, .. },
        ] = commands.as_slice()
        else {
            panic!("confirmation setting should be retried");
        };
        state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: settings.clone(),
            config: state.runtime_config.clone(),
            change,
        });
        state.screenshot.long.as_mut().unwrap().phase = Phase::Capturing;
        assert!(matches!(
            &state.reduce(toggle())[..],
            [AppCommand::Screenshot(ScreenshotCommand::Long(
                Command::Clear { .. }
            ))]
        ));
    }

    #[test]
    fn pin_copy_uses_the_confirmed_setting() {
        use super::super::settings::{SettingsChange, SettingsField};
        let mut state = AppState::default();
        let change = SettingsChange::ScreenshotPinCopy(true);
        let request = || AppEvent::SettingsChangeRequested {
            change: change.clone(),
        };
        let commands = state.reduce(request());
        assert!(matches!(
            commands.as_slice(),
            [AppCommand::PersistSettings { settings, .. }] if settings.screenshot_pin_copy
        ));
        assert!(!state.settings.screenshot_pin_copy);
        state.reduce(AppEvent::SettingsSaveFailed {
            change: change.clone(),
            error: "fixture failure".into(),
        });
        assert!(!state.settings.screenshot_pin_copy);
        let commands = state.reduce(request());
        let [AppCommand::PersistSettings { settings, .. }] = commands.as_slice() else {
            panic!("pin copy setting was not retried");
        };
        state.reduce(AppEvent::RuntimeConfigUpdated {
            settings: settings.clone(),
            config: state.runtime_config.clone(),
            change: SettingsChange::ScreenshotPinCopy(true),
        });
        assert!(state.settings.screenshot_pin_copy);
        assert!(state.desired_settings.screenshot_pin_copy);
        assert_eq!(change.field(), SettingsField::ScreenshotPinCopy);
        assert!(state.reduce(request()).is_empty());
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
    fn screenshot_frame_history_admits_one_transition_and_restores_the_unselected_live_frame() {
        let mut state = begin();
        let s = &mut state.screenshot;
        s.layout = vec![bounds()];
        s.phase = ScreenshotPhase::Selecting;
        let region = s.remember_region(bounds());
        let step = |newer| AppEvent::Screenshot(ScreenshotEvent::BrowseFrame { session: 1, newer });
        let prepared = |request, frame| {
            AppEvent::Screenshot(ScreenshotEvent::HistoryFramePrepared {
                session: 1,
                request,
                frame: Some(frame),
            })
        };
        let shown = |request| {
            AppEvent::Screenshot(ScreenshotEvent::HistoryFrameShown {
                session: 1,
                request,
            })
        };
        assert!(state.reduce(step(true)).is_empty());
        assert!(matches!(
            state.reduce(step(false)).as_slice(),
            [AppCommand::Screenshot(
                ScreenshotCommand::PrepareHistoryFrame { request: 1, .. }
            )]
        ));
        assert!(state.reduce(step(false)).is_empty());
        assert!(
            state
                .reduce(prepared(2, HistoryFrame::default()))
                .is_empty()
        );
        assert!(matches!(
            state
                .reduce(prepared(
                    1,
                    HistoryFrame {
                        id: Some(9),
                        region: Some(region),
                        ..Default::default()
                    }
                ))
                .as_slice(),
            [AppCommand::Screenshot(
                ScreenshotCommand::PresentHistoryFrame { request: 1, .. }
            )]
        ));
        assert_eq!(state.screenshot.history_position, Some(9));
        let select = AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: bounds(),
        });
        assert!(state.reduce(select.clone()).is_empty());
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
        state.reduce(shown(1));
        state.reduce(select);
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Editing);
        assert!(!state.reduce(step(true)).is_empty());
        state.reduce(prepared(2, HistoryFrame::default()));
        state.reduce(shown(2));
        assert_eq!(state.screenshot.history_position, None);
        assert_eq!(state.screenshot.bounds, None);
        assert_eq!(state.screenshot.phase, ScreenshotPhase::Selecting);
    }

    #[test]
    fn screenshot_history_carries_the_successful_mask_across_modes_and_atomic_editor_changes() {
        let mut state = begin();
        let screen = bounds();
        let first = Rect {
            right: screen.right - 30,
            ..screen
        };
        let second = Rect {
            left: screen.left + 20,
            top: screen.top + 30,
            ..screen
        };
        let outline = Arc::new(Mask::from(vec![first, second]));
        let s = &mut state.screenshot;
        s.layout = vec![screen];
        s.remember_region(screen);
        s.freehand = true;
        s.polygon = Some(super::super::screenshot_polygon::Polygon {
            mask: Some(outline.clone()),
            ..Default::default()
        });
        s.phase = ScreenshotPhase::Selecting;
        let output = AppEvent::Screenshot(ScreenshotEvent::OutputMask(1, MaskTarget::Copy));
        state.reduce(output.clone());
        let operation = state.screenshot.operation;
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::MaskedOutputFinished(
            1,
            operation,
            Ok(SaveOutcome::Cancelled),
        )));
        assert_eq!(state.screenshot.region_history.len(), 1);
        state.reduce(output);
        let operation = state.screenshot.operation;
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::MaskedOutputFinished(
            1,
            operation,
            Ok(SaveOutcome::Saved),
        )));
        assert_eq!(state.screenshot.region_history.len(), 2);
        assert_eq!(
            state.screenshot.last_region.as_ref().unwrap().bounds,
            screen
        );

        state.screenshot.phase = ScreenshotPhase::Selecting;
        let reuse = |request, newer| {
            AppEvent::Screenshot(ScreenshotEvent::ReuseRegion {
                session: 1,
                host: 1,
                request,
                newer,
            })
        };
        state.reduce(reuse(1, false));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Freehand);
        assert!(state.screenshot.has_selection_to_discard());
        assert!(Arc::ptr_eq(
            &state.screenshot.confirmed_mask().unwrap(),
            &outline
        ));
        state.reduce(reuse(2, false));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Rectangle);
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: screen,
        }));
        let step =
            |newer| AppEvent::Screenshot(ScreenshotEvent::StepEditedRegion { session: 1, newer });
        let prepared = |request, result| {
            AppEvent::Screenshot(ScreenshotEvent::MaskEditorPrepared {
                session: 1,
                request,
                result,
            })
        };
        let result = state.reduce(step(true));
        let [AppCommand::Screenshot(ScreenshotCommand::PrepareMaskEditor { edit, mode, .. })] =
            result.as_slice()
        else {
            panic!("expected mask staging");
        };
        assert_eq!(*mode, SelectionMode::Freehand);
        assert!(Arc::ptr_eq(&edit.mask, &outline));
        assert_eq!(state.screenshot.selection_mode(), SelectionMode::Rectangle);
        state.reduce(prepared(edit.request, Err(crate::Error::new("failed"))));
        assert_eq!(state.screenshot.reuse_history_index, Some(1));
        state.reduce(step(true));
        state.reduce(prepared(edit.request, Ok(())));
        assert!(state.screenshot.masked_edit.is_none());
        let request = state.screenshot.operation;
        state.reduce(prepared(request, Ok(())));
        assert!(Arc::ptr_eq(
            &state.screenshot.masked_edit.as_ref().unwrap().mask,
            &outline
        ));
        state.reduce(step(false));
        let request = state.screenshot.operation;
        state.reduce(prepared(request, Ok(())));
        assert!(state.screenshot.masked_edit.is_none());
        assert_eq!(state.screenshot.bounds, Some(screen));
    }

    #[test]
    fn region_history_steps_in_both_directions_and_preserves_physical_layout() {
        let mut state = begin();
        let screen = bounds();
        let older = Rect {
            right: screen.right - 10,
            ..screen
        };
        let newer = Rect {
            bottom: screen.bottom - 10,
            ..screen
        };
        let unrelated = Rect {
            left: screen.left - 200,
            ..screen
        };
        let s = &mut state.screenshot;
        s.layout = vec![screen];
        s.remember_region(older);
        s.layout = vec![unrelated];
        s.remember_region(unrelated);
        s.layout = vec![screen];
        s.remember_region(newer);
        s.remember_region(newer);
        s.phase = ScreenshotPhase::Selecting;
        assert_eq!(s.reusable_region(), Some(newer));
        let reuse = ScreenshotEvent::ReuseRegion {
            session: 1,
            host: 9,
            request: 1,
            newer: false,
        };
        assert!(matches!(
            state.reduce(AppEvent::Screenshot(reuse)).as_slice(),
            [AppCommand::Screenshot(ScreenshotCommand::ReuseRegion { bounds: Some(b), .. })] if *b == newer
        ));
        state.reduce(AppEvent::Screenshot(ScreenshotEvent::Selected {
            session: 1,
            bounds: newer,
        }));
        let step = |session, newer| {
            AppEvent::Screenshot(ScreenshotEvent::StepEditedRegion { session, newer })
        };
        assert!(state.reduce(step(2, false)).is_empty());
        assert!(state.reduce(step(1, true)).is_empty());
        assert_eq!(state.reduce(step(1, false)), command_for_region(older));
        assert!(state.reduce(step(1, false)).is_empty());
        assert_eq!(state.reduce(step(1, true)), command_for_region(newer));
        assert!(state.reduce(step(1, true)).is_empty());

        fn command_for_region(bounds: Rect) -> Vec<AppCommand> {
            vec![AppCommand::Screenshot(
                ScreenshotCommand::ApplyEditedRegion { session: 1, bounds },
            )]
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
            newer: false,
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
                request: 2,
                newer: false,
            }))
            .is_empty()
        );
        s.screenshot.layout = vec![bounds()];
        assert_eq!(s.screenshot.reusable_region(), None);
        assert!(matches!(
            s.reduce(AppEvent::Screenshot(ScreenshotEvent::ReuseRegion {
                session: 1,
                host: 12,
                request: 2,
                newer: false,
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
                request: 3,
                newer: false,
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
    fn dismissing_owned_static_save_preview_retires_capture_without_updating_last_region() {
        for masked in [false, true] {
            let mut state = begin();
            state.screenshot.phase = if masked {
                ScreenshotPhase::Selecting
            } else {
                ScreenshotPhase::Editing
            };
            state.screenshot.layout = vec![bounds()];
            state.screenshot.bounds = Some(bounds());
            state.screenshot.last_region = Some(LastRegion {
                bounds: Rect {
                    right: bounds().right - 1,
                    ..bounds()
                },
                layout: vec![bounds()],
            });
            let previous_region = state.screenshot.last_region.clone();
            let output = if masked {
                let mut selection = super::super::screenshot_combine::Selection::default();
                selection.mask = Arc::new(vec![bounds()]);
                state.screenshot.combine = Some(selection);
                ScreenshotEvent::OutputMask(
                    1,
                    MaskTarget::Save {
                        owner: None,
                        title: String::new(),
                    },
                )
            } else {
                ScreenshotEvent::Output {
                    session: 1,
                    operation: 1,
                    kind: ScreenshotOutput::Save,
                    request: request(1, 1, bounds()),
                }
            };
            assert!(!state.reduce(AppEvent::Screenshot(output)).is_empty());
            let operation = state.screenshot.operation;
            let dismiss = |session, operation| {
                AppEvent::Screenshot(ScreenshotEvent::SavePreviewDismissed { session, operation })
            };
            assert!(state.reduce(dismiss(2, operation)).is_empty());
            assert!(state.reduce(dismiss(1, operation + 1)).is_empty());
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Output);
            assert!(matches!(
                state.reduce(dismiss(1, operation)).as_slice(),
                [AppCommand::Screenshot(ScreenshotCommand::Restore {
                    session: 1
                })]
            ));
            assert!(state.reduce(dismiss(1, operation)).is_empty());
            assert_eq!(state.screenshot.phase, ScreenshotPhase::Idle);
            assert_eq!(state.screenshot.last_region, previous_region);
            assert!(state.image_history.cache.entries().is_empty());
            assert!(
                state
                    .image_history
                    .ticket(
                        super::super::image_history::workflow::OutputKey::Screenshot {
                            session: 1,
                            operation,
                        }
                    )
                    .is_none()
            );
        }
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

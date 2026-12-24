//! Recent selection geometry and frozen desktops are independent, in-memory
//! histories. Their cursors use stable identities, never a mutable list index.
use lexift_capture::{
    Cursor, Frozen, Layer, Mask, Mode, Rect, cursor::Pixels, window_candidate::WindowCandidate,
};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

pub const MAX_ITEMS: usize = 100;
pub const MAX_REGION_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_FRAME_BYTES: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct SelectionId(u64);

#[derive(Clone, Eq, PartialEq)]
pub struct Region {
    pub bounds: Rect,
    pub mask: Option<Arc<Mask>>,
    pub mode: Mode,
}
impl Region {
    pub fn rectangle(bounds: Rect) -> Self {
        Self {
            bounds,
            mask: None,
            mode: Mode::Rectangle,
        }
    }
    fn valid(&self, source: &Frozen) -> bool {
        self.bounds.pixel_bytes().is_ok()
            && source.bounds().contains_rect(self.bounds)
            && source
                .frames()
                .iter()
                .any(|f| f.bounds().intersection(self.bounds).is_some())
            && self
                .mask
                .as_ref()
                .is_none_or(|m| m.bounds() == Some(self.bounds))
    }
}

#[derive(Clone)]
pub struct Capture {
    source: Frozen,
    raw: Option<Frozen>,
    region: Region,
    windows: Arc<[WindowCandidate]>,
    layers: Arc<[Layer]>,
    cursor: Option<Arc<Cursor>>,
    include_cursor: bool,
}

impl Capture {
    pub fn new(source: Frozen, region: Region) -> Self {
        Self {
            source,
            raw: None,
            region,
            windows: Arc::from([]),
            layers: Arc::from([]),
            cursor: None,
            include_cursor: false,
        }
    }
    pub fn with_raw(mut self, raw: Frozen) -> Self {
        self.raw = Some(raw);
        self
    }
    pub fn with_windows(mut self, windows: Vec<WindowCandidate>) -> Self {
        self.windows = windows.into();
        self
    }
    pub fn with_layers(mut self, layers: Vec<Layer>) -> Self {
        self.layers = layers.into();
        self
    }
    pub fn with_cursor(mut self, cursor: Cursor, include: bool) -> Self {
        self.cursor = Some(Arc::new(cursor));
        self.include_cursor = include;
        self
    }
    pub fn source(&self) -> &Frozen {
        &self.source
    }
    pub fn raw(&self) -> Option<&Frozen> {
        self.raw.as_ref()
    }
    pub fn region(&self) -> &Region {
        &self.region
    }
    pub fn windows(&self) -> &[WindowCandidate] {
        &self.windows
    }
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }
    pub fn cursor(&self) -> Option<&Cursor> {
        self.cursor.as_deref()
    }
    pub fn include_cursor(&self) -> bool {
        self.include_cursor
    }
}

fn canonical(mut layout: Vec<Rect>) -> Vec<Rect> {
    layout.sort_unstable_by_key(|r| (r.left, r.top, r.right, r.bottom));
    layout
}

struct Record<T> {
    id: SelectionId,
    layout: Arc<[Rect]>,
    item: T,
}

#[derive(Default)]
struct Charges<'a> {
    mask_storage: lexift_capture::mask::MaskStorage<'a>,
    pixels: HashSet<*const Vec<u8>>,
    masks: HashSet<*const Mask>,
    cursors: HashSet<*const Cursor>,
    layers: HashSet<*const [Layer]>,
    windows: HashSet<*const [WindowCandidate]>,
    bytes: usize,
}
impl<'a> Charges<'a> {
    fn add(&mut self, n: usize) {
        self.bytes = self.bytes.saturating_add(n)
    }
    fn geometry(&mut self, item: &'a Region, layout: &[Rect]) {
        self.add(size_of_val(layout));
        if let Some(mask) = &item.mask
            && self.masks.insert(Arc::as_ptr(mask))
        {
            let bytes = self.mask_storage.charge(mask);
            self.add(bytes);
        }
    }
    fn capture(&mut self, item: &'a Capture, layout: &[Rect]) {
        self.geometry(&item.region, layout);
        if self.windows.insert(Arc::as_ptr(&item.windows)) {
            self.add(size_of_val(item.windows.as_ref()));
        }
        if self.layers.insert(Arc::as_ptr(&item.layers)) {
            self.add(size_of_val(item.layers.as_ref()));
            for layer in item.layers.iter() {
                self.add(layer.coverage.capacity() * size_of::<Rect>())
            }
        }
        if let Some(cursor) = &item.cursor
            && self.cursors.insert(Arc::as_ptr(cursor))
        {
            self.add(size_of::<Cursor>());
            match &cursor.pixels {
                Pixels::Alpha(data) => self.add(data.capacity()),
                Pixels::Raster { and, xor } => {
                    self.add(and.capacity());
                    self.add(xor.capacity())
                }
            }
        }
        for image in std::iter::once(&item.source).chain(item.raw.iter()) {
            for frame in image.frames() {
                let data = frame.shared_rgba();
                if self.pixels.insert(Arc::as_ptr(&data)) {
                    self.add(data.capacity());
                }
            }
        }
    }
}

/// The admission decisions are independent. Repeated geometry at the front
/// reuses its existing identity but a later desktop still gets a new frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Recorded {
    pub region: Option<SelectionId>,
    pub frame: Option<SelectionId>,
}

pub enum Step<'a> {
    Frame(SelectionId, &'a Capture),
    /// The next newer result is the unselected live desktop retained by
    /// the active capture session. No live pixels are taken by the history.
    Live,
    Boundary,
}

#[derive(Default)]
pub struct History {
    regions: VecDeque<Record<Region>>,
    frames: VecDeque<Record<Capture>>,
    next: u64,
    region_bytes: usize,
    frame_bytes: usize,
}

fn append<T>(
    records: &mut VecDeque<Record<T>>,
    value: Record<T>,
    charge: for<'a> fn(&mut Charges<'a>, &'a T, &[Rect]),
    limit: usize,
) -> Option<usize> {
    let mut ledger = Charges::default();
    charge(&mut ledger, &value.item, &value.layout);
    if ledger.bytes > limit {
        return None;
    }
    let mut retained = ledger.bytes;
    let count = records
        .iter()
        .take(MAX_ITEMS - 1)
        .take_while(|entry| {
            charge(&mut ledger, &entry.item, &entry.layout);
            if ledger.bytes > limit {
                return false;
            }
            retained = ledger.bytes;
            true
        })
        .count();
    records.truncate(count);
    records.push_front(value);
    Some(retained)
}

enum Relative<'a, T> {
    Hit(&'a Record<T>),
    Live,
    Boundary,
}
fn step<'a, T>(
    items: &'a VecDeque<Record<T>>,
    current: Option<SelectionId>,
    newer: bool,
    layout: &[Rect],
) -> Relative<'a, T> {
    if layout.is_empty() || layout.len() > 64 {
        return Relative::Boundary;
    }
    let layout = canonical(layout.to_vec());
    let mut matching = items.iter().filter(|v| v.layout.as_ref() == layout);
    let Some(current) = current else {
        if newer {
            return Relative::Boundary;
        }
        return matching.next().map_or(Relative::Boundary, Relative::Hit);
    };
    let mut previous = None;
    while let Some(entry) = matching.next() {
        if entry.id == current {
            return if newer {
                previous.map_or(Relative::Live, Relative::Hit)
            } else {
                matching.next().map_or(Relative::Boundary, Relative::Hit)
            };
        }
        previous = Some(entry);
    }
    // A cursor whose record was evicted can never select a replacement.
    Relative::Boundary
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn region_count(&self) -> usize {
        self.regions.len()
    }
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }
    pub fn region_bytes(&self) -> usize {
        self.region_bytes
    }
    pub fn frame_bytes(&self) -> usize {
        self.frame_bytes
    }
    pub fn clear(&mut self) {
        self.regions.clear();
        self.frames.clear();
        self.region_bytes = 0;
        self.frame_bytes = 0;
    }

    /// Call only after a successful static screenshot output. Reopening an
    /// editable image and emitting it again must not touch this history.
    pub fn record(&mut self, capture: Capture) -> Recorded {
        self.admit(capture, MAX_REGION_BYTES, MAX_FRAME_BYTES)
    }

    fn admit(&mut self, capture: Capture, region_limit: usize, frame_limit: usize) -> Recorded {
        if !capture.region.valid(&capture.source) {
            return Recorded::default();
        }
        let layout: Arc<[Rect]> = canonical(capture.source.layout()).into();
        let Some(next) = self.next.checked_add(1) else {
            return Recorded::default();
        };
        self.next = next;
        let id = SelectionId(next);
        let mut recorded = Recorded::default();
        if let Some(front) = self.regions.front()
            && front.layout == layout
            && front.item == capture.region
        {
            recorded.region = Some(front.id);
        } else if let Some(bytes) = append(
            &mut self.regions,
            Record {
                id,
                layout: layout.clone(),
                item: capture.region.clone(),
            },
            |ledger, item, layout| ledger.geometry(item, layout),
            region_limit,
        ) {
            self.region_bytes = bytes;
            recorded.region = Some(id);
        }
        if capture
            .raw
            .as_ref()
            .is_some_and(|raw| canonical(raw.layout()) != layout.as_ref())
        {
            return recorded;
        }
        if let Some(bytes) = append(
            &mut self.frames,
            Record {
                id,
                layout,
                item: capture,
            },
            |ledger, item, layout| ledger.capture(item, layout),
            frame_limit,
        ) {
            self.frame_bytes = bytes;
            recorded.frame = Some(id);
        }
        recorded
    }

    /// R steps toward older geometry. Shift+R stops at the most recent.
    pub fn region(
        &self,
        current: Option<SelectionId>,
        newer: bool,
        layout: &[Rect],
    ) -> Option<(SelectionId, &Region)> {
        match step(&self.regions, current, newer, layout) {
            Relative::Hit(record) => Some((record.id, &record.item)),
            _ => None,
        }
    }
    /// Comma and period step by physical layout, ignoring display order and DPI.
    pub fn frame(&self, current: Option<SelectionId>, newer: bool, layout: &[Rect]) -> Step<'_> {
        match step(&self.frames, current, newer, layout) {
            Relative::Hit(record) => Step::Frame(record.id, &record.item),
            Relative::Live => Step::Live,
            Relative::Boundary => Step::Boundary,
        }
    }
}

#[cfg(test)]
mod tests;

//! A frozen source, one reversible annotation/image chronology and versioned exports.
use crate::{
    Error, Frame, Frozen, Image, ImageScale, Orientation, PreparedSave, Projection, Rect, Result,
    SaveTarget, Session, check, files, image_color, image_crop::Crop, image_transform,
};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    File,
    Clipboard,
    Screenshot,
    LongCapture,
    History,
    Pin,
    LiveFrame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Rotate(image_transform::Action),
    Color(image_color::Action),
    Crop(Rect),
    Resize(ImageScale),
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Width,
    Height,
}

#[derive(Clone)]
pub struct Document {
    source: Frozen,
    origin: Origin,
    session: Session,
    target: Option<SaveTarget>,
    pub(crate) published: Option<Published>,
    ticket: Arc<()>,
    revision: u64,
}

/// History can contain an independently resized output. Keep its exact
/// published pixels until the first edit without resampling the source.
#[derive(Clone)]
pub(crate) struct Published {
    pub(crate) frame: Arc<Image>,
    hidden: bool,
}

/// A version can be invalidated by a no-longer-owned editor without changing
/// source data retained for history, OCR or another independently opened pin.
#[derive(Clone)]
pub struct Snapshot {
    source: Frozen,
    origin: Origin,
    session: Arc<Session>,
    ticket: Arc<()>,
    revision: u64,
}

fn validate(source: &Frozen, session: &Session) -> Result<Rect> {
    let full = session.image_source.unwrap_or(source.bounds());
    let crop = session.image_crop.unwrap_or(full);
    if !source.bounds().contains_rect(full)
        || !full.contains_rect(crop)
        || !source
            .frames()
            .iter()
            .any(|frame| frame.bounds().intersection(crop).is_some())
    {
        return Err(Error::InvalidSource);
    }
    full.pixel_bytes().map_err(|_| Error::TooLarge)?;
    session
        .image_scale
        .validate(full, crop, session.image_orientation)
        .map_err(|_| Error::OutOfMemory)?;
    if session.objects.len() > lexift_annotation::MAX_OBJECTS
        || session.image_snapshot_bytes() > lexift_annotation::MAX_DOCUMENT_BYTES
    {
        return Err(Error::TooLarge);
    }
    Ok(full)
}
fn projection(session: &Session) -> Result<Projection> {
    let full = session.image_source.ok_or(Error::InvalidSource)?;
    Projection::new(
        full,
        session.image_crop.unwrap_or(full),
        session.image_orientation,
        session.image_scale,
    )
    .map_err(|_| Error::InvalidSize)
}
fn visible(session: &Session) -> Rect {
    session
        .image_crop
        .or(session.image_source)
        .expect("validated image document")
}
impl Document {
    pub fn open(path: &Path, cancel: &AtomicBool) -> Result<Self> {
        let (image, target) = files::load(path, cancel)?;
        let mut doc = Self::from_image(image, Origin::File)?;
        doc.target = target;
        check(cancel)?;
        Ok(doc)
    }
    pub fn from_image(image: Image, origin: Origin) -> Result<Self> {
        image.validate().map_err(|_| Error::InvalidSource)?;
        let frame = Frame::new(image.bounds, 96, Arc::new(image.pixels))
            .map_err(|_| Error::InvalidSource)?;
        let source = Frozen::new(vec![frame]).map_err(|_| Error::InvalidSource)?;
        Self::from_session(source, Session::new(), origin)
    }
    pub fn from_session(source: Frozen, mut session: Session, origin: Origin) -> Result<Self> {
        let full = validate(&source, &session)?;
        if session.screenshot_decoration.is_some()
            && matches!(origin, Origin::History | Origin::Pin)
        {
            // A shadow or border extends outside the editable rectangle. Make
            // the published padded image the new baseline, exactly once.
            let image = lexift_annotation::render(
                &session,
                &source,
                session.image_crop.unwrap_or(full),
                &AtomicBool::new(false),
            )
            .map_err(|_| Error::Render)?;
            return Self::from_image(image, origin);
        }
        if origin == Origin::History {
            session = session.restored_image()
        }
        session.image_source = Some(full);
        session.image_pixel_parameters = true;
        if session.displays.is_empty() {
            session.displays = vec![full];
        }
        Ok(Self {
            source,
            origin,
            session,
            target: None,
            published: None,
            ticket: Arc::new(()),
            revision: 1,
        })
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn frozen(&self) -> &Frozen {
        &self.source
    }
    pub fn session(&self) -> &Session {
        &self.session
    }
    pub fn full(&self) -> Rect {
        self.session.image_source.expect("validated image document")
    }
    pub fn visible(&self) -> Rect {
        visible(&self.session)
    }
    pub fn projection(&self) -> Result<Projection> {
        projection(&self.session)
    }
    pub fn size(&self) -> [u32; 2] {
        self.projection().expect("validated image dimensions").size
    }
    /// Preserve the snapshot's original geometry, objects and undo history.
    /// Only a passive history pin uses the already published raster.
    pub fn with_published_image(mut self, frame: Arc<Image>, hidden: bool) -> Result<Self> {
        if self.origin != Origin::History {
            return Err(Error::InvalidSource);
        }
        frame.validate().map_err(|_| Error::InvalidSource)?;
        self.published = Some(Published { frame, hidden });
        Ok(self)
    }
    pub fn published_image(&self, hidden: bool) -> Option<&Arc<Image>> {
        self.published
            .as_ref()
            .filter(|p| p.hidden == hidden)
            .map(|p| &p.frame)
    }
    pub fn pin_size(&self) -> [u32; 2] {
        self.published
            .as_ref()
            .map_or_else(|| self.size(), |p| [p.frame.width(), p.frame.height()])
    }
    pub fn pin_projection(&self, hidden: bool) -> Result<Projection> {
        let Some(pixels) = self.published_image(hidden) else {
            return self.projection();
        };
        Projection::new(
            pixels.bounds,
            pixels.bounds,
            Orientation::default(),
            ImageScale::default(),
        )
        .map_err(|_| Error::InvalidSize)
    }
    pub fn target(&self) -> Option<&SaveTarget> {
        self.target.as_ref()
    }
    pub fn crop_draft(&self) -> Crop {
        Crop::new(self.full(), self.session.image_crop)
    }
    pub fn resize_draft(&self) -> ResizeDraft {
        ResizeDraft::new(self)
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut frozen = self.session.restored_image();
        frozen.screenshot_decoration = self.session.screenshot_decoration;
        Snapshot {
            source: self.source.clone(),
            session: Arc::new(frozen),
            ticket: self.ticket.clone(),
            revision: self.revision,
            origin: self.origin,
        }
    }
    pub fn current(&self, snapshot: &Snapshot) -> bool {
        Arc::ptr_eq(&self.ticket, &snapshot.ticket)
    }
    pub fn accept_save(&mut self, snapshot: &Snapshot, target: SaveTarget) -> bool {
        if !self.current(snapshot) {
            return false;
        }
        self.target = Some(target);
        true
    }
    /// A new window has independent callbacks even when pixels are shared.
    pub fn fork(&self, origin: Origin) -> Self {
        Self {
            source: self.source.clone(),
            origin,
            session: self.session.clone(),
            target: None,
            published: None,
            ticket: Arc::new(()),
            revision: 1,
        }
    }
    pub(crate) fn bind_pin(&mut self) {
        self.origin = Origin::Pin;
        self.ticket = Arc::new(());
        self.target = None;
    }
    fn changed(&mut self) {
        self.published = None;
        self.revision = self.revision.wrapping_add(1);
        self.ticket = Arc::new(());
    }
    /// Adopt an externally edited session only if it belongs to the current
    /// source. The Canvas and editor pass physical source coordinates throughout.
    pub fn accept_annotations(&mut self, baseline: &Snapshot, session: Session) -> Result<()> {
        if !self.current(baseline) {
            return Err(Error::Stale);
        }
        if session.image_source != Some(self.full()) {
            return Err(Error::InvalidSource);
        }
        validate(&self.source, &session)?;
        self.session = session;
        self.changed();
        Ok(())
    }
    pub fn rotate(&mut self, action: image_transform::Action) -> bool {
        self.modify(Change::Rotate(action)).unwrap_or(false)
    }
    pub fn color(&mut self, action: image_color::Action) -> bool {
        self.modify(Change::Color(action)).unwrap_or(false)
    }
    pub fn crop(&mut self, bounds: Rect) -> Result<bool> {
        self.modify(Change::Crop(bounds))
    }
    pub fn resize(&mut self, scale: ImageScale) -> Result<bool> {
        self.modify(Change::Resize(scale))
    }
    pub fn undo(&mut self) -> bool {
        self.modify(Change::Undo).unwrap_or(false)
    }
    pub fn redo(&mut self) -> bool {
        self.modify(Change::Redo).unwrap_or(false)
    }
    pub fn changes_geometry(&self, action: Change) -> bool {
        match action {
            Change::Color(_) => false,
            Change::Undo | Change::Redo => {
                let forward = action == Change::Redo;
                self.session.history_changes_image_orientation(forward)
                    || self
                        .session
                        .history_changes_image_extent(forward, self.full())
            }
            _ => true,
        }
    }
    pub fn modify(&mut self, action: Change) -> Result<bool> {
        let full = self.full();
        let session = &mut self.session;
        let changed = match action {
            Change::Rotate(op) => {
                let next = session.image_orientation.action(op);
                next.rect(full, full).map_err(|_| Error::InvalidSize)?;
                session.orient_image(next)
            }
            Change::Color(op) => session.color_image(session.image_color.action(op)),
            Change::Crop(bounds) => {
                if !full.contains_rect(bounds)
                    || !self
                        .source
                        .frames()
                        .iter()
                        .any(|frame| frame.bounds().intersection(bounds).is_some())
                {
                    return Err(Error::InvalidSize);
                }
                session
                    .image_scale
                    .validate(full, bounds, session.image_orientation)
                    .map_err(|_| Error::OutOfMemory)?;
                session.set_image_crop(bounds, full)
            }
            Change::Resize(scale) => session
                .resize_image(scale)
                .map_err(|_| Error::OutOfMemory)?,
            Change::Undo => session.undo(),
            Change::Redo => session.redo(),
        };
        if changed {
            self.changed()
        }
        Ok(changed)
    }
    /// For asynchronous previews the old history remains installed until an
    /// independently rendered candidate for the same base actually succeeds.
    pub fn propose(&self, change: Change) -> Result<Option<Candidate>> {
        let mut next = self.clone();
        if !next.modify(change)? {
            return Ok(None);
        }
        validate(&next.source, &next.session)?;
        Ok(Some(Candidate {
            baseline: self.ticket.clone(),
            next,
        }))
    }
    pub fn commit(&mut self, ready: Ready) -> Result<Arc<Image>> {
        if !Arc::ptr_eq(&ready.candidate.baseline, &self.ticket) {
            return Err(Error::Stale);
        }
        self.published = ready.candidate.next.published;
        self.session = ready.candidate.next.session;
        self.ticket = ready.candidate.next.ticket;
        self.revision = ready.candidate.next.revision;
        Ok(ready.pixels)
    }
}

impl Snapshot {
    pub fn from_session(source: Frozen, session: Session, origin: Origin) -> Result<Self> {
        Document::from_session(source, session, origin).map(|document| document.snapshot())
    }
    pub fn resident_bytes(&self) -> usize {
        Self::unique_bytes(std::iter::once(self))
    }
    /// Count retained bytes once for each immutable frame, session allocation
    /// and shared contour. Addresses are transient and never persisted.
    pub fn unique_bytes<'a>(items: impl IntoIterator<Item = &'a Snapshot>) -> usize {
        let mut ledger = MemoryLedger::default();
        for item in items {
            if ledger.sessions.insert(Arc::as_ptr(&item.session)) {
                ledger.add(&item.source, &item.session);
            }
        }
        ledger.bytes
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn frozen(&self) -> &Frozen {
        &self.source
    }
    pub fn session(&self) -> &Session {
        &self.session
    }
    pub fn visible(&self) -> Rect {
        visible(&self.session)
    }
    pub fn projection(&self) -> Result<Projection> {
        projection(&self.session)
    }
    pub(crate) fn ticket(&self) -> Arc<()> {
        self.ticket.clone()
    }
    pub fn render(&self, cancel: &AtomicBool) -> Result<Image> {
        self.render_session(&self.session, cancel)
    }
    pub fn ocr(&self, cancel: &AtomicBool) -> Result<Image> {
        let mut clean = self.without_marks(cancel)?;
        // A pin's rounded outline is presentation. Keep the confirmed selection
        // mask, cursor, edits and any transparency baked into the source itself.
        clean.image_corner_radius = 0;
        self.render_session(&clean, cancel)
    }
    pub fn render_visible(&self, ink: bool, cancel: &AtomicBool) -> Result<Image> {
        if ink {
            self.render(cancel)
        } else {
            self.render_session(&self.without_marks(cancel)?, cancel)
        }
    }
    fn without_marks(&self, cancel: &AtomicBool) -> Result<Session> {
        check(cancel)?;
        let mut clean = self.session.restored_image();
        clean.reset_annotations();
        clean.screenshot_decoration = None;
        Ok(clean)
    }
    fn render_session(&self, session: &Session, cancel: &AtomicBool) -> Result<Image> {
        check(cancel)?;
        let rendered = lexift_annotation::render(session, &self.source, self.visible(), cancel);
        check(cancel)?;
        rendered.map_err(|_| Error::Render)
    }
    pub fn prepare_save(&self, target: &SaveTarget, cancel: &AtomicBool) -> Result<PreparedSave> {
        target.prepare(&self.render(cancel)?, cancel)
    }
    pub fn save(&self, target: &SaveTarget, cancel: &AtomicBool) -> Result<SaveTarget> {
        self.prepare_save(target, cancel)?.publish(cancel)
    }
    pub fn reopen(&self, origin: Origin) -> Result<Document> {
        let mut session = self.session.restored_image();
        session.screenshot_decoration = self.session.screenshot_decoration;
        Document::from_session(self.source.clone(), session, origin)
    }
}

#[derive(Default)]
pub(crate) struct MemoryLedger {
    sessions: std::collections::HashSet<*const Session>,
    frames: std::collections::HashSet<*const Vec<u8>>,
    masks: std::collections::HashSet<*const lexift_capture::Mask>,
    published: std::collections::HashSet<*const Image>,
    pub(crate) bytes: usize,
}
impl MemoryLedger {
    pub(crate) fn add_published(&mut self, published: Option<&Published>) {
        if let Some(value) = published
            && self.published.insert(Arc::as_ptr(&value.frame))
        {
            self.bytes = self.bytes.saturating_add(value.frame.pixels.capacity());
        }
    }
    pub(crate) fn add(&mut self, source: &Frozen, session: &Session) {
        let mut size = session
            .image_snapshot_bytes()
            .saturating_add(session.history_bytes()) as usize;
        if let Some(mask) = &session.image_mask
            && !self.masks.insert(Arc::as_ptr(mask))
        {
            size = size.saturating_sub(mask.owned_bytes());
        }
        for frame in source.frames() {
            let pixels = frame.shared_rgba();
            if self.frames.insert(Arc::as_ptr(&pixels)) {
                size = size.saturating_add(pixels.capacity());
            }
        }
        self.bytes = self.bytes.saturating_add(size);
    }
}

pub struct Candidate {
    baseline: Arc<()>,
    next: Document,
}
impl Candidate {
    pub fn snapshot(&self) -> Snapshot {
        self.next.snapshot()
    }
    pub fn render(self, cancel: &AtomicBool) -> Result<Ready> {
        self.render_visible(true, cancel)
    }
    /// Hiding marks changes only the preview. The committed history keeps
    /// each original object and can reveal it again without another edit.
    pub fn render_visible(self, include_marks: bool, cancel: &AtomicBool) -> Result<Ready> {
        let pixels = Arc::new(self.next.snapshot().render_visible(include_marks, cancel)?);
        check(cancel)?;
        Ok(Ready {
            candidate: self,
            pixels,
        })
    }
}
pub struct Ready {
    candidate: Candidate,
    pixels: Arc<Image>,
}
impl Ready {
    pub fn image(&self) -> &Arc<Image> {
        &self.pixels
    }
}

fn dimension(text: &str) -> Result<u32> {
    // Decode each digit without stripping punctuation or separators. In
    // particular, compiling a string of only the digits turns "1.5" into 15.
    if text.len() > 64 || text.chars().any(char::is_control) {
        return Err(Error::InvalidSize);
    }
    let mut value = 0u32;
    for c in text.trim().chars() {
        let digit = match c {
            '0'..='9' => u32::from(c) - u32::from('0'),
            '０'..='９' => u32::from(c) - u32::from('０'),
            _ => return Err(Error::InvalidSize),
        };
        value = value
            .checked_mul(10)
            .and_then(|n| n.checked_add(digit))
            .ok_or(Error::TooLarge)?;
    }
    if value == 0 {
        return Err(Error::InvalidSize);
    }
    Ok(value)
}

pub struct ResizeDraft {
    baseline: Arc<()>,
    source: Rect,
    bounds: Rect,
    orientation: Orientation,
    scale: ImageScale,
}
impl ResizeDraft {
    fn new(document: &Document) -> Self {
        Self {
            baseline: document.ticket.clone(),
            source: document.full(),
            bounds: document.visible(),
            orientation: document.session.image_orientation,
            scale: document.session.image_scale,
        }
    }
    pub fn scale(&self) -> ImageScale {
        self.scale
    }
    pub fn size(&self) -> Result<[u32; 2]> {
        self.scale
            .bounds_size(self.bounds, self.orientation)
            .map_err(|_| Error::InvalidSize)
    }
    /// A delayed input event must not apply a previous valid ratio.
    pub fn matches_fields(&self, width: &str, height: &str) -> bool {
        self.size()
            .is_ok_and(|[w, h]| dimension(width) == Ok(w) && dimension(height) == Ok(h))
    }
    pub fn input(&mut self, axis: Axis, text: &str) -> Result<[u32; 2]> {
        let n = dimension(text)?;
        let field = usize::from(axis == Axis::Height);
        // Reconfirming an already rounded field preserves its exact ratio.
        if self.size()?[field] == n {
            return self.size();
        }
        let dimensions = ImageScale::default()
            .bounds_size(self.bounds, self.orientation)
            .map_err(|_| Error::InvalidSize)?;
        let next = ImageScale::new(n, dimensions[field]).map_err(|_| Error::TooLarge)?;
        let size = next
            .validate(self.source, self.bounds, self.orientation)
            .map_err(|_| Error::OutOfMemory)?;
        self.scale = next;
        Ok(size)
    }
    pub fn reset(&mut self) {
        self.scale = ImageScale::default();
    }
    pub fn apply(self, document: &mut Document) -> Result<bool> {
        if !Arc::ptr_eq(&self.baseline, &document.ticket) {
            return Err(Error::Stale);
        }
        document.resize(self.scale)
    }
}

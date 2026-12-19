//! Process-local editable image history. A pending ticket owns no pixels.
//! Only an explicit successful output and a prepared asset can publish a row.
use image::RgbaImage;
use lexift_capture::Image;
use lexift_picture::{Document, Origin as Source, Snapshot as DocumentSnapshot};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::SystemTime,
};

mod compact;
mod preview;
#[cfg(test)]
mod tests;

pub const MAX_ENTRIES: usize = 20;
pub const MAX_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_PENDING: usize = 32;

#[derive(Clone, Copy, Eq, PartialEq, Debug, Hash)]
pub struct Origin {
    store: u64,
    id: u64,
}
impl Origin {
    pub fn value(self) -> u64 {
        self.id
    }
}
#[derive(Clone, Copy, Eq, PartialEq, Debug, Hash)]
pub struct Ticket {
    origin: Origin,
    version: u64,
    started: crate::EventOrder,
}
impl Ticket {
    pub fn origin(self) -> Origin {
        self.origin
    }
    pub fn version(self) -> u64 {
        self.version
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Kind {
    Screenshot,
    LongImage,
    Imported,
}
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Error {
    Cancelled,
    Invalid,
    TooLarge,
}
type Result<T> = std::result::Result<T, Error>;

pub struct Preview {
    // GPUI consumes BGRA. Convert off the UI thread, at bounded sizes.
    thumb: RgbaImage,
    large: RgbaImage,
    has_transparency: bool,
}
impl Preview {
    pub fn thumbnail_bgra(&self) -> &RgbaImage {
        &self.thumb
    }
    pub fn large_bgra(&self) -> &RgbaImage {
        &self.large
    }
    /// Reflects actual pixels in the large preview after downsampling.
    pub fn has_transparency(&self) -> bool {
        self.has_transparency
    }
    fn charge(&self) -> usize {
        // Reserve CPU storage and a UI copy for both resolutions.
        (self.thumb.as_raw().capacity() + self.large.as_raw().capacity()).saturating_mul(2)
    }
}

#[derive(Clone)]
pub struct Prepared {
    kind: Kind,
    document: DocumentSnapshot,
    output: Arc<Image>,
    preview: Arc<Preview>,
    hidden: bool,
}
impl Prepared {
    /// CPU, cropping and preview work belongs on the export executor. Pass
    /// the straight-alpha final image *before* any JPEG conversion.
    pub fn new(
        kind: Kind,
        document: DocumentSnapshot,
        output: Arc<Image>,
        hidden: bool,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        check(cancel)?;
        output.validate().map_err(|_| Error::Invalid)?;
        let (document, hidden) = if document.session().screenshot_decoration.is_some() {
            // The padded shadow/border output is the new editable baseline.
            let doc = Document::from_image((*output).clone(), Source::History)
                .map_err(|_| Error::Invalid)?;
            (doc.snapshot(), false)
        } else if kind == Kind::Screenshot && document.origin() == Source::Screenshot {
            (compact::capture(&document, cancel)?, hidden)
        } else {
            (document, hidden)
        };
        check(cancel)?;
        let preview = Arc::new(preview::prepare(&output, cancel)?);
        Ok(Self {
            kind,
            document,
            output,
            preview,
            hidden,
        })
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn hidden(&self) -> bool {
        self.hidden
    }
    pub fn output(&self) -> &Arc<Image> {
        &self.output
    }
    pub fn document(&self) -> &DocumentSnapshot {
        &self.document
    }
    pub fn reopen(&self) -> lexift_picture::Result<Document> {
        self.document.reopen(Source::History)
    }
}

pub struct Entry {
    ticket: Ticket,
    asset: Prepared,
    updated: SystemTime,
}
impl Entry {
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }
    pub fn asset(&self) -> &Prepared {
        &self.asset
    }
    pub fn updated(&self) -> SystemTime {
        self.updated
    }
    fn row(&self) -> Row {
        Row {
            ticket: self.ticket,
            kind: self.asset.kind,
            updated: self.updated,
            width: self.asset.output.width(),
            height: self.asset.output.height(),
            preview: self.asset.preview.clone(),
        }
    }
}

/// Small display projection. Does not keep the editor document or full-size
/// output alive after removal, and contains no source or destination paths.
#[derive(Clone)]
pub struct Row {
    pub ticket: Ticket,
    pub kind: Kind,
    pub updated: SystemTime,
    pub width: u32,
    pub height: u32,
    pub preview: Arc<Preview>,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    rows: Arc<[Row]>,
    revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfirmedClear {
    owner: u64,
    revision: u64,
    at: crate::EventOrder,
}
impl Snapshot {
    /// A confirmation belongs to the list the user saw and to that instant.
    pub fn confirm_clear(&self) -> Option<ConfirmedClear> {
        Some(ConfirmedClear {
            owner: self.rows.first()?.ticket.origin.store,
            revision: self.revision,
            at: crate::EventOrder::mark(),
        })
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn get(&self, ticket: Ticket) -> Option<&Row> {
        self.rows.iter().find(|row| row.ticket == ticket)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Admission {
    Accepted,
    TooLarge,
    Stale,
}

pub struct History {
    owner: u64,
    last_origin: u64,
    last_ticket: u64,
    revision: u64,
    pending: HashSet<Ticket>,
    entries: Vec<Entry>,
    bytes: usize,
}
impl Default for History {
    fn default() -> Self {
        static OWNER: AtomicU64 = AtomicU64::new(1);
        let owner = OWNER
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .unwrap_or_default();
        Self {
            owner,
            last_origin: 0,
            last_ticket: 0,
            revision: 0,
            pending: HashSet::new(),
            entries: Vec::new(),
            bytes: 0,
        }
    }
}
impl History {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn origin(&mut self) -> Option<Origin> {
        if self.owner == 0 {
            return None;
        }
        self.last_origin = self.last_origin.checked_add(1)?;
        Some(Origin {
            store: self.owner,
            id: self.last_origin,
        })
    }
    pub fn begin(&mut self, origin: Origin) -> Option<Ticket> {
        if self.pending.len() >= MAX_PENDING
            || origin.store != self.owner
            || !(1..=self.last_origin).contains(&origin.id)
        {
            return None;
        }
        self.last_ticket = self.last_ticket.checked_add(1)?;
        let ticket = Ticket {
            origin,
            version: self.last_ticket,
            started: crate::EventOrder::mark(),
        };
        self.pending.insert(ticket);
        Some(ticket)
    }
    pub fn cancel(&mut self, ticket: Ticket) {
        self.pending.remove(&ticket);
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn retained_bytes(&self) -> usize {
        self.bytes
    }
    pub fn get(&self, ticket: Ticket) -> Option<&Entry> {
        self.entries.iter().find(|e| e.ticket == ticket)
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            rows: self.entries.iter().map(Entry::row).collect(),
        }
    }
    pub fn complete(&mut self, ticket: Ticket, prepared: Prepared) -> Admission {
        self.admit(ticket, prepared, MAX_BYTES)
    }
    /// Exercise the production accounting and rejection paths on a small
    /// synthetic image. Even the isolated host cannot raise the real quota.
    #[cfg(feature = "native-tests")]
    pub fn complete_with_test_limit(
        &mut self,
        ticket: Ticket,
        prepared: Prepared,
        bytes: usize,
    ) -> Admission {
        self.admit(ticket, prepared, bytes.min(MAX_BYTES))
    }
    fn admit(&mut self, ticket: Ticket, prepared: Prepared, limit: usize) -> Admission {
        if !self.pending.remove(&ticket) {
            return Admission::Stale;
        }
        if charge(std::iter::once(&prepared)) > limit {
            return Admission::TooLarge;
        }
        // A later success invalidates earlier attempts. A later failure must
        // not invalidate them or remove the last known good image.
        self.pending
            .retain(|t| t.origin != ticket.origin || t.version > ticket.version);
        self.entries.retain(|e| e.ticket.origin != ticket.origin);
        self.entries.insert(
            0,
            Entry {
                ticket,
                asset: prepared,
                updated: SystemTime::now(),
            },
        );
        loop {
            self.bytes = charge(self.entries.iter().map(Entry::asset));
            if self.entries.len() <= MAX_ENTRIES && self.bytes <= limit {
                break;
            }
            let Some(evicted) = self.entries.pop() else {
                break;
            };
            self.pending.retain(|t| t.origin != evicted.ticket.origin);
        }
        self.revision = self.revision.wrapping_add(1);
        Admission::Accepted
    }
    pub fn delete(&mut self, ticket: Ticket) -> bool {
        let Some(index) = self.entries.iter().position(|e| e.ticket == ticket) else {
            return false;
        };
        self.pending.retain(|t| t.origin != ticket.origin);
        self.entries.remove(index);
        self.bytes = charge(self.entries.iter().map(Entry::asset));
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn clear(&mut self) {
        self.pending.clear();
        self.clear_entries();
    }
    /// An accepted command can wait while other windows publish. A newer
    /// completed row requires a fresh decision. Jobs started after the click
    /// remain eligible even while the old approved list is being removed.
    pub fn clear_confirmed(&mut self, request: ConfirmedClear) -> bool {
        if self.owner != request.owner || self.revision != request.revision {
            return false;
        }
        self.pending.retain(|ticket| ticket.started >= request.at);
        self.clear_entries();
        true
    }
    fn clear_entries(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.revision = self.revision.wrapping_add(1);
    }
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

fn charge<'a>(assets: impl Iterator<Item = &'a Prepared> + Clone) -> usize {
    let mut count = DocumentSnapshot::unique_bytes(assets.clone().map(Prepared::document));
    let mut pixels = HashSet::new();
    let mut previews = HashSet::new();
    for a in assets {
        if pixels.insert(Arc::as_ptr(&a.output)) {
            count = count.saturating_add(size_of::<Image>() + a.output.pixels.capacity());
        }
        if previews.insert(Arc::as_ptr(&a.preview)) {
            count = count.saturating_add(a.preview.charge());
        }
    }
    count
}

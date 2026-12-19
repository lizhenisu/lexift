//! Only consent and the item count are public configuration. The encrypted
//! record codec lives in the native service and never uses ordinary TOML.
use serde::{Deserialize, Serialize};

pub const MIN_LIMIT: u16 = 10;
pub const MAX_LIMIT: u16 = 200;
pub const MAX_ENTRY_BYTES: usize = 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub enabled: bool,
    pub limit: u16,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            limit: 50,
        }
    }
}
impl Preferences {
    pub fn valid(self) -> bool {
        (MIN_LIMIT..=MAX_LIMIT).contains(&self.limit)
    }
}

use std::{collections::HashSet, fmt, sync::Arc};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct EntryId(u64);
impl EntryId {
    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone)]
pub struct Entry {
    id: EntryId,
    text: Arc<Zeroizing<String>>,
}
impl Entry {
    pub fn id(&self) -> EntryId {
        self.id
    }
    pub fn text(&self) -> &str {
        self.text.as_str()
    }
}
impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("bytes", &self.text.len())
            .finish()
    }
}

#[derive(Clone, Default)]
pub struct Snapshot {
    entries: Arc<[Entry]>,
    revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfirmedClear {
    pub revision: u64,
    pub at: crate::EventOrder,
}
impl Snapshot {
    /// Capture the decision on the interaction turn, before dispatch.
    pub fn confirm_clear(&self) -> ConfirmedClear {
        ConfirmedClear {
            revision: self.revision,
            at: crate::EventOrder::mark(),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn get(&self, id: EntryId) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

#[derive(Clone, Default)]
pub struct History {
    entries: Vec<Entry>,
    next: u64,
    revision: u64,
    bytes: usize,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum Rejection {
    Invalid,
    TooLarge,
    Exhausted,
}

fn valid(text: &str) -> Result<(), Rejection> {
    if text.len() > MAX_ENTRY_BYTES {
        return Err(Rejection::TooLarge);
    }
    if text.is_empty() || text.contains('\0') {
        return Err(Rejection::Invalid);
    }
    Ok(())
}

impl History {
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            entries: Arc::from(self.entries.as_slice()),
            revision: self.revision,
        }
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn get(&self, id: EntryId) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }
    /// Validate every record before accepting a decoded encrypted container.
    /// Never silently shorten a damaged file or merge repeated entries.
    pub fn restore<'a>(rows: impl IntoIterator<Item = (u64, &'a str)>) -> Result<Self, Rejection> {
        let mut ids = HashSet::new();
        let mut texts = HashSet::new();
        let mut result = Self::default();
        for (id, text) in rows {
            valid(text)?;
            if id == 0 || id == u64::MAX || !ids.insert(id) || !texts.insert(text) {
                return Err(Rejection::Invalid);
            }
            result.bytes += text.len();
            if result.bytes > MAX_TOTAL_BYTES || result.entries.len() >= usize::from(MAX_LIMIT) {
                return Err(Rejection::TooLarge);
            }
            result.next = result.next.max(id);
            result.entries.push(Entry {
                id: EntryId(id),
                text: Arc::new(Zeroizing::new(text.to_owned())),
            });
        }
        Ok(result)
    }
    fn enforce(&mut self, limit: u16) {
        let count = usize::from(limit.clamp(MIN_LIMIT, MAX_LIMIT));
        while self.entries.len() > count || self.bytes > MAX_TOTAL_BYTES {
            if let Some(entry) = self.entries.pop() {
                self.bytes -= entry.text.len()
            } else {
                break;
            }
        }
    }
    pub fn trim(&mut self, limit: u16) -> bool {
        let before = self.entries.len();
        self.enforce(limit);
        if self.entries.len() == before {
            return false;
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }
    /// Consume one authorized sample. Content equality is byte-exact. Leading
    /// and trailing spaces, CRLF and composed Unicode are never normalized.
    pub fn record(&mut self, sample: String, limit: u16) -> Result<EntryId, Rejection> {
        self.insert(sample, limit, None)
    }
    /// Apply one oldest-to-newest batch as an atomic update. The writer
    /// coalesces pending duplicates into their last position. Match against
    /// the previous committed snapshot even if an earlier insertion in this
    /// batch would temporarily have evicted the corresponding row.
    pub fn record_batch(
        &mut self,
        samples: impl IntoIterator<Item = String>,
        limit: u16,
    ) -> Result<(), Rejection> {
        if !(MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
            return Err(Rejection::Invalid);
        }
        let mut batch = self.clone();
        for sample in samples {
            batch.insert(sample, limit, Some(self))?;
        }
        *self = batch;
        Ok(())
    }
    fn insert(
        &mut self,
        sample: String,
        limit: u16,
        before: Option<&Self>,
    ) -> Result<EntryId, Rejection> {
        let sample = Zeroizing::new(sample);
        valid(&sample)?;
        if !(MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
            return Err(Rejection::Invalid);
        }
        let entry = if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.text() == sample.as_str())
        {
            if pos == 0 {
                let id = self.entries[0].id;
                self.trim(limit);
                return Ok(id);
            }
            self.entries.remove(pos)
        } else if let Some(prior) = before.and_then(|history| {
            history
                .entries
                .iter()
                .find(|entry| entry.text() == sample.as_str())
        }) {
            self.bytes += sample.len();
            prior.clone()
        } else {
            self.next = self
                .next
                .checked_add(1)
                .filter(|n| *n < u64::MAX)
                .ok_or(Rejection::Exhausted)?;
            self.bytes += sample.len();
            // Do not retain a multi-megabyte caller capacity for a short value.
            let text = Arc::new(Zeroizing::new(sample.as_str().to_owned()));
            Entry {
                id: EntryId(self.next),
                text,
            }
        };
        let id = entry.id;
        self.entries.insert(0, entry);
        self.enforce(limit);
        self.revision = self.revision.wrapping_add(1);
        Ok(id)
    }
    pub fn delete(&mut self, id: EntryId) -> bool {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        self.bytes -= self.entries.remove(pos).text.len();
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.revision = self.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests;

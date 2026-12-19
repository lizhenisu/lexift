//! Bounded shared font metadata, loaded only on the first request from a rendering worker.
use crate::{Extra, Session};
use fontdb::Database;
use std::sync::{Arc, Mutex, OnceLock, Weak};
mod defaults;
use defaults::Defaults;
static CATALOG: OnceLock<Catalog> = OnceLock::new();

pub(crate) struct Directory {
    pub db: Arc<Database>,
    names: Vec<String>,
    defaults: Defaults,
}

fn enumerate() -> Directory {
    let mut db = Database::new();
    db.load_system_fonts();
    let mut names = db
        .faces()
        .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
        .collect();
    super::annotation_text::normalize_family_names(&mut names);
    let defaults = Defaults::resolve(&db, &names);
    Directory {
        db: Arc::new(db),
        names,
        defaults,
    }
}

#[derive(Default)]
struct Catalog {
    ready: OnceLock<Directory>,
    // Only callers participating in the same scan keep it alive. If the
    // scan fails, all of them see one failure instead of serially rescanning
    // the filesystem. The next explicit request can start a new attempt.
    current: Mutex<Weak<OnceLock<()>>>,
}

impl Catalog {
    fn attempt(&self) -> Arc<OnceLock<()>> {
        let mut current = self
            .current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(running) = current.upgrade() {
            return running;
        }
        let next = Arc::new(OnceLock::new());
        *current = Arc::downgrade(&next);
        next
    }

    fn load(&self, scan: impl FnOnce() -> Directory) -> Option<&Directory> {
        if let Some(directory) = self.ready.get() {
            return Some(directory);
        }
        let attempt = self.attempt();
        attempt.get_or_init(|| {
            if self.ready.get().is_none() {
                let directory = scan();
                if !directory.names.is_empty() {
                    self.ready.get_or_init(|| directory);
                }
            }
        });
        self.ready.get()
    }
}

pub(crate) fn snapshot() -> &'static Directory {
    static EMPTY: OnceLock<Directory> = OnceLock::new();
    CATALOG
        .get_or_init(Catalog::default)
        .load(enumerate)
        .unwrap_or_else(|| {
            EMPTY.get_or_init(|| Directory {
                db: Arc::new(Database::new()),
                names: Vec::new(),
                defaults: Defaults::default(),
            })
        })
}
pub fn font_families() -> &'static [String] {
    &snapshot().names
}

/// Reads only the prepared metadata. Never starts or waits for a scan.
pub fn default_font_family(locale: &str) -> Option<&'static str> {
    let directory = CATALOG.get()?.ready.get()?;
    directory.defaults.family(locale)
}
pub(crate) fn ready() -> bool {
    !font_families().is_empty()
}
pub(crate) fn document_needs_fonts(session: &Session) -> bool {
    session.watermark.is_some()
        || session
            .objects
            .iter()
            .any(|item| matches!(item.extra, Extra::Text(_) | Extra::Sequence(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn concurrent_failure_is_one_attempt_and_retry_is_durable() {
        let catalog = Catalog::default();
        let scans = AtomicUsize::new(0);
        let barrier = Barrier::new(8);
        // Pin this attempt until every caller has received its result,
        // including on a single-core test machine.
        let attempt = catalog.attempt();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    barrier.wait();
                    assert!(
                        catalog
                            .load(|| {
                                scans.fetch_add(1, Ordering::Relaxed);
                                Directory {
                                    db: Arc::new(Database::new()),
                                    names: vec![],
                                    defaults: Defaults::default(),
                                }
                            })
                            .is_none()
                    );
                });
            }
        });
        assert_eq!(scans.load(Ordering::Relaxed), 1);
        drop(attempt);
        let directory = catalog
            .load(|| Directory {
                db: Arc::new(Database::new()),
                names: vec!["Example".into()],
                defaults: Defaults::default(),
            })
            .unwrap();
        let next = catalog
            .load(|| panic!("successful catalog was scanned twice"))
            .unwrap();
        assert!(std::ptr::eq(directory, next));
        assert!(catalog.current.lock().unwrap().upgrade().is_none());
    }
}

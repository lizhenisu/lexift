//! Bounded shared font metadata, loaded only on the first request from a rendering worker.
use crate::{Extra, Session};
use fontdb::Database;
use std::sync::{Arc, Mutex, OnceLock};
pub(crate) struct Directory {
    pub db: Arc<Database>,
    names: Vec<String>,
}
pub(crate) fn snapshot() -> &'static Directory {
    static METADATA: OnceLock<Directory> = OnceLock::new();
    static LOADING: Mutex<()> = Mutex::new(());
    static EMPTY: OnceLock<Directory> = OnceLock::new();
    if let Some(snapshot) = METADATA.get() {
        return snapshot;
    }
    let _loading = LOADING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(snapshot) = METADATA.get() {
        return snapshot;
    }
    let result = {
        let mut db = Database::new();
        db.load_system_fonts();
        let mut names = db
            .faces()
            .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
            .collect();
        super::annotation_text::normalize_family_names(&mut names);
        Directory {
            db: Arc::new(db),
            names,
        }
    };
    // A temporary enumeration failure must not permanently poison future requests.
    if result.names.is_empty() {
        EMPTY.get_or_init(|| result)
    } else {
        METADATA.get_or_init(|| result)
    }
}
pub fn font_families() -> &'static [String] {
    &snapshot().names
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

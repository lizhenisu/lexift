//! Keep parsed outlines' source fonts only for the current rendering owner.
//! A collection can hold several faces. Charge each separately to the byte
//! budget since each FontVec owns its source.
use ab_glyph::FontVec;
use fontdb::{Database, Family, ID, Query, Source, Style, Weight};
use std::{collections::HashMap, fs::File, io::Read};

const BYTE_LIMIT: usize = 64 * 1024 * 1024;
const FACE_LIMIT: usize = 24;
const FAMILY_LIMIT: usize = 1024;

#[derive(Default)]
pub(super) struct Faces {
    loaded: HashMap<ID, FontVec>,
    bytes: usize,
    primary: Option<Choice>,
}

struct Choice {
    family: String,
    bold: bool,
    italic: bool,
    id: Option<ID>,
}

impl Faces {
    // The catalog is immutable. A family/style query is independent of the
    // character. Keep the last choice only and check glyph coverage separately.
    pub(super) fn primary(
        &mut self,
        db: &Database,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<ID> {
        if let Some(last) = &self.primary
            && last.family == family
            && last.bold == bold
            && last.italic == italic
        {
            return last.id;
        }
        let id = db.query(&Query {
            families: &[Family::Name(family), Family::SansSerif],
            weight: if bold { Weight::BOLD } else { Weight::NORMAL },
            style: if italic { Style::Italic } else { Style::Normal },
            ..Query::default()
        });
        if family.len() <= FAMILY_LIMIT {
            self.primary = Some(Choice {
                family: family.to_owned(),
                bold,
                italic,
                id,
            });
        }
        id
    }

    pub(super) fn get(&mut self, db: &Database, id: ID) -> Option<&FontVec> {
        if !self.loaded.contains_key(&id) {
            let face = load(db, id)?;
            let size = face.as_slice().len();
            if self.loaded.len() >= FACE_LIMIT || self.bytes + size > BYTE_LIMIT {
                self.loaded.clear();
                self.bytes = 0;
            }
            self.loaded.insert(id, face);
            self.bytes += size;
        }
        self.loaded.get(&id)
    }
}

fn load(db: &Database, id: ID) -> Option<FontVec> {
    let face = db.face(id)?;
    // With fontdb's fs backend, with_face_data reads the entire file before
    // invoking the closure. Bound the read itself and move its one allocation
    // into the parser, including when a system font changed since enumeration.
    let data = if let Source::File(path) = &face.source {
        let mut file = File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || !(1..=BYTE_LIMIT as u64).contains(&meta.len()) {
            return None;
        }
        let mut bytes = vec![0; meta.len() as usize];
        file.read_exact(&mut bytes).ok()?;
        if file.read(&mut [0]).ok()? != 0 {
            return None;
        }
        bytes
    } else {
        db.with_face_data(id, |data, _| {
            (data.len() <= BYTE_LIMIT).then(|| data.to_vec())
        })??
    };
    FontVec::try_from_vec_and_index(data, face.index).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_tracks_every_style_and_parsed_faces_stay_bounded() {
        let db = &crate::font_service::snapshot().db;
        let mut faces = Faces::default();
        for name in ["Arial", "Microsoft YaHei", "Arial", ""] {
            for (bold, italic) in [(false, false), (true, false), (true, true), (false, true)] {
                let expected = db.query(&Query {
                    families: &[Family::Name(name), Family::SansSerif],
                    weight: if bold { Weight::BOLD } else { Weight::NORMAL },
                    style: if italic { Style::Italic } else { Style::Normal },
                    ..Query::default()
                });
                assert_eq!(faces.primary(db, name, bold, italic), expected);
                assert_eq!(faces.primary(db, name, bold, italic), expected);
            }
        }
        let huge = "a".repeat(FAMILY_LIMIT + 1);
        let _ = faces.primary(db, &huge, false, false);
        assert!(faces.primary.as_ref().unwrap().family.len() <= FAMILY_LIMIT);
        for id in db.faces().take(FACE_LIMIT + 2).map(|face| face.id) {
            if let Some(ptr) = faces.get(db, id).map(|f| f.as_slice().as_ptr()) {
                assert_eq!(faces.get(db, id).unwrap().as_slice().as_ptr(), ptr);
            }
            assert_eq!(
                faces.bytes,
                faces
                    .loaded
                    .values()
                    .map(|v| v.as_slice().len())
                    .sum::<usize>()
            );
            assert!(faces.loaded.len() <= FACE_LIMIT && faces.bytes <= BYTE_LIMIT);
        }
    }
}

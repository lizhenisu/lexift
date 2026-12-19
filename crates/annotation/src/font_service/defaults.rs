//! Resolve actual installed aliases while enumerating on the font worker.
//! Keep explicit choices verbatim, including a non-localized alias.
use fontdb::{Database, Family, Language, Query};

const PREFERENCES: [(Language, &[&str]); 5] = [
    (
        Language::Chinese_PeoplesRepublicOfChina,
        &["Microsoft YaHei", "Noto Sans CJK SC"],
    ),
    (
        Language::Chinese_Taiwan,
        &["Microsoft JhengHei", "Noto Sans CJK TC"],
    ),
    (
        Language::Japanese_Japan,
        &["Yu Gothic", "Meiryo", "Noto Sans CJK JP"],
    ),
    (
        Language::Korean_Korea,
        &["Malgun Gothic", "Noto Sans CJK KR"],
    ),
    (
        Language::English_UnitedStates,
        &["Segoe UI", "Noto Sans", "Arial"],
    ),
];

#[derive(Default)]
pub(super) struct Defaults([Option<String>; PREFERENCES.len()]);

fn label<'a>(
    aliases: &'a [(String, Language)],
    language: Language,
    requested: &'a str,
    names: &'a [String],
) -> Option<&'a str> {
    aliases
        .iter()
        .find(|(name, tag)| *tag == language && names.contains(name))
        .map(|(name, _)| name.as_str())
        .or_else(|| {
            names
                .iter()
                .find(|name| name.as_str() == requested)
                .map(String::as_str)
        })
        .or_else(|| {
            aliases
                .iter()
                .find(|(name, _)| names.contains(name))
                .map(|(name, _)| name.as_str())
        })
}

impl Defaults {
    pub(super) fn resolve(db: &Database, names: &[String]) -> Self {
        Self(PREFERENCES.map(|(language, candidates)| {
            candidates
                .iter()
                .copied()
                .map(Family::Name)
                .chain([Family::SansSerif])
                .find_map(|family| {
                    let id = db.query(&Query {
                        families: &[family],
                        ..Query::default()
                    })?;
                    label(
                        &db.face(id)?.families,
                        language,
                        db.family_name(&family),
                        names,
                    )
                    .map(str::to_owned)
                })
                .or_else(|| names.first().cloned())
        }))
    }

    pub(super) fn family(&self, tag: &str) -> Option<&str> {
        let index = match tag {
            "zh-CN" | "zh-SG" | "zh-Hans" | "zh" => 0,
            "zh-TW" | "zh-HK" | "zh-MO" | "zh-Hant" => 1,
            "ja" | "ja-JP" => 2,
            "ko" | "ko-KR" => 3,
            _ => 4,
        };
        self.0[index].as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_labels_are_only_chosen_from_retained_names() {
        let zh = Language::Chinese_PeoplesRepublicOfChina;
        let en = Language::English_UnitedStates;
        let aliases = [("Example".into(), en), ("示例".into(), zh)];
        let names = ["Example".into(), "示例".into()];
        assert_eq!(label(&aliases, zh, "Example", &names), Some("示例"));
        assert_eq!(label(&aliases, zh, "Example", &names[..1]), Some("Example"));
        assert_eq!(label(&aliases, en, "Example", &names), Some("Example"));
        assert_eq!(label(&aliases, en, "missing", &names[1..]), Some("示例"));
        assert_eq!(label(&aliases, en, "missing", &[]), None);
    }

    #[test]
    fn absent_sans_and_candidates_fall_back_to_a_selectable_name() {
        let db = Database::new();
        let defaults = Defaults::resolve(&db, &["Local family".into()]);
        for language in ["zh-CN", "zh-TW", "ja", "ko", "en", "pt-PT"] {
            assert_eq!(defaults.family(language), Some("Local family"));
            assert!(Defaults::resolve(&db, &[]).family(language).is_none());
        }
    }

    #[test]
    fn actual_default_names_have_selectable_glyph_sources() {
        let directory = super::super::snapshot();
        for lang in ["zh-CN", "zh-TW", "ja", "ko", "en-GB"] {
            let family = directory.defaults.family(lang).unwrap();
            assert!(directory.names.iter().any(|name| name == family));
            assert!(
                directory
                    .db
                    .query(&Query {
                        families: &[Family::Name(family)],
                        ..Query::default()
                    })
                    .is_some()
            );
        }
    }
}

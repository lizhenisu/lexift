//! Bridge validated storage values to presentation types without coupling either crate.
use gpui_kit::{AppContext, AsyncApp};
use lexift_commands::CommandId;
use lexift_platform::Startup;
use lexift_storage::{self as data, Change, Settings, Store};
use lexift_ui::{Accent, Appearance, Language, Mode};
use std::time::{SystemTime, UNIX_EPOCH};

macro_rules! bridge {
    ($fn_name:ident, $inverse:ident, $ui:ident, $stored:ident, $($value:ident),+) => {
        fn $fn_name(value: data::$stored) -> $ui {
            match value { $(data::$stored::$value => $ui::$value),+ }
        }
        pub(super) fn $inverse(value: $ui) -> data::$stored {
            match value { $($ui::$value => data::$stored::$value),+ }
        }
    };
}
bridge!(
    language,
    store_language,
    Language,
    Language,
    SimplifiedChinese,
    English
);
bridge!(theme, store_theme, Mode, Theme, Light, Dark, System);
bridge!(
    accent,
    store_accent,
    Accent,
    Accent,
    Lavender,
    Lake,
    Teal,
    Amber,
    Rose,
    Graphite
);

pub(super) fn appearance(values: Settings) -> Appearance {
    Appearance::default()
        .with_language(language(values.language()))
        .with_mode(theme(values.theme()))
        .with_accent(accent(values.accent()))
}

/// Each control emits one field. Capture the delta before the optimistic repaint.
pub(super) fn edit(old: Appearance, new: Appearance) -> Option<Change> {
    if old.language() != new.language() {
        Some(Change::Language(store_language(new.language())))
    } else if old.mode() != new.mode() {
        Some(Change::Theme(store_theme(new.mode())))
    } else if old.accent() != new.accent() {
        Some(Change::Accent(store_accent(new.accent())))
    } else {
        None
    }
}

/// Identity belongs to the preference field, so A → B → A cannot confuse
/// the failure of the first A with the latest preview of the same value.
#[derive(Clone, Copy, Debug)]
pub(super) struct Edit {
    pub change: Change,
    field: usize,
    next: u64,
}

#[derive(Default)]
pub(super) struct Pending([u64; 3]);
impl gpui_kit::Global for Pending {}

impl Pending {
    pub fn prepare(&self, change: Change) -> Edit {
        let field = match change {
            Change::Language(_) => 0,
            Change::Theme(_) => 1,
            Change::Accent(_) => 2,
            _ => unreachable!("only appearance fields are previewed"),
        };
        Edit {
            change,
            field,
            next: self.0[field].wrapping_add(1),
        }
    }

    pub fn accept(&mut self, edit: Edit) {
        self.0[edit.field] = edit.next;
    }

    pub fn current(&self, edit: Edit) -> bool {
        self.0[edit.field] == edit.next
    }
}

pub(super) fn rollback(current: Appearance, confirmed: Settings, failed: Change) -> Appearance {
    match failed {
        Change::Language(v) if language(v) == current.language() => {
            current.with_language(language(confirmed.language()))
        }
        Change::Theme(v) if theme(v) == current.mode() => {
            current.with_mode(theme(confirmed.theme()))
        }
        Change::Accent(v) if accent(v) == current.accent() => {
            current.with_accent(accent(confirmed.accent()))
        }
        _ => current,
    }
}

/// Only the bounded desktop dispatcher owns this profile. Transfer ownership to
/// a worker for each disk operation. No mutex, UI-thread database or work backlog.
pub(super) struct Profile {
    store: Option<Store>,
    system: data::Language,
    pub(super) saved: Settings,
    pub(super) capture: lexift_capture::preferences::Preferences,
    pub(super) clipboard: lexift_history::clipboard::Preferences,
    pub(super) history_root: std::path::PathBuf,
    pub(super) translations: lexift_translation::Store,
    pub(super) ocr: lexift_ocr::LocalOcr,
    #[cfg(feature = "native-tests")]
    pub(super) ocr_archives: Option<std::path::PathBuf>,
    pub(super) read_error: Option<data::Error>,
    pub(super) startup: Option<Startup>,
    pub(super) startup_enabled: Option<bool>,
    // The outer option is database availability. A retired command still
    // counts toward retention and can be cleared, but cannot be executed.
    pub(super) recent: Option<Vec<Option<CommandId>>>,
    #[cfg(feature = "native-tests")]
    pub(super) fail_link: bool,
    #[cfg(feature = "native-tests")]
    pub(super) live_clipboard: bool,
    #[cfg(feature = "native-tests")]
    pub(super) test_selection: bool,
    #[cfg(feature = "native-tests")]
    pub(super) evidence: Option<std::path::PathBuf>,
}

impl Profile {
    pub(super) fn preference_store(&self) -> Option<Store> {
        self.store.clone()
    }

    pub(super) fn load(
        mut store: Option<Store>,
        system: data::Language,
        startup: Option<Startup>,
        translations: lexift_translation::Store,
        ocr: lexift_ocr::LocalOcr,
    ) -> Self {
        let recent = match &mut store {
            None => Some(Vec::new()),
            Some(store) => store.recent(Store::MAX_HISTORY).ok().map(|rows| {
                let catalog = crate::entry::catalog();
                rows.iter().map(|row| catalog.resolve(row.id())).collect()
            }),
        };
        let startup_enabled = startup.as_ref().and_then(|service| service.enabled().ok());
        let capture = store
            .as_ref()
            .map(|db| {
                db.preferences::<lexift_capture::preferences::Preferences>(
                    data::PreferenceFile::Capture,
                )
            })
            .transpose()
            .map(Option::unwrap_or_default)
            .and_then(|p| p.valid().then_some(p).ok_or(data::Error::InvalidConfig));
        // An invalid or future configuration never enables background reading.
        let clipboard = store
            .as_ref()
            .map(|db| {
                db.preferences::<lexift_history::clipboard::Preferences>(
                    data::PreferenceFile::Clipboard,
                )
            })
            .transpose()
            .map(Option::unwrap_or_default)
            .and_then(|p| p.valid().then_some(p).ok_or(data::Error::InvalidConfig));
        let loaded = store.as_ref().map(Store::load).transpose();
        let saved = loaded
            .unwrap_or_default()
            .unwrap_or_else(|| Settings::defaults(system));
        Self {
            store,
            system,
            saved,
            translations,
            ocr,
            #[cfg(feature = "native-tests")]
            ocr_archives: None,
            read_error: loaded
                .err()
                .or_else(|| capture.as_ref().err().copied())
                .or_else(|| clipboard.err()),
            clipboard: clipboard.unwrap_or_default(),
            history_root: Default::default(),
            capture: capture.unwrap_or_default(),
            recent,
            startup,
            startup_enabled,
            #[cfg(feature = "native-tests")]
            fail_link: false,
            #[cfg(feature = "native-tests")]
            live_clipboard: false,
            #[cfg(feature = "native-tests")]
            test_selection: false,
            #[cfg(feature = "native-tests")]
            evidence: None,
        }
    }

    #[cfg(feature = "native-tests")]
    pub(super) async fn mark(&self, name: &'static str, cx: &mut AsyncApp) {
        if let Some(directory) = self.evidence.clone() {
            cx.background_spawn(async move {
                if std::fs::create_dir_all(&directory).is_ok() {
                    // Publish only closed files. Windows readers requesting
                    // read-only sharing must never race the in-progress write.
                    let pid = std::process::id();
                    let staged = directory.join(format!(".{name}-{pid}.tmp"));
                    if std::fs::write(&staged, pid.to_string()).is_ok() {
                        let _ = std::fs::rename(staged, directory.join(name));
                    }
                }
            })
            .await;
        }
    }

    pub(super) async fn apply(&mut self, change: Change, cx: &mut AsyncApp) -> data::Result<()> {
        let proposed = self.saved.changed(change, self.system)?;
        if let Some(mut store) = self.store.take() {
            let (store, saved) = cx
                .background_spawn(async move {
                    let saved = store.apply(change);
                    (store, saved)
                })
                .await;
            self.store = Some(store);
            saved?;
        }
        self.saved = proposed;
        self.read_error = None;
        Ok(())
    }

    pub(super) async fn save_clipboard(
        &mut self,
        next: lexift_history::clipboard::Preferences,
        cx: &mut AsyncApp,
    ) -> data::Result<()> {
        if !next.valid() || self.history_root.as_os_str().is_empty() {
            return Err(data::Error::InvalidChange);
        }
        let mut store = self.store.take().ok_or(data::Error::ConfigIo)?;
        let previous = self.clipboard;
        let (store, result) = cx
            .background_spawn(async move {
                let result =
                    store.replace_preferences(data::PreferenceFile::Clipboard, &previous, &next);
                (store, result)
            })
            .await;
        self.store = Some(store);
        result?;
        self.clipboard = next;
        Ok(())
    }

    pub(super) async fn save_capture(
        &mut self,
        next: lexift_capture::preferences::Preferences,
        cx: &mut AsyncApp,
    ) -> data::Result<()> {
        if !next.valid() {
            return Err(data::Error::InvalidChange);
        }
        if let Some(mut store) = self.store.take() {
            let previous = self.capture.clone();
            let (store, result) = cx
                .background_spawn(async move {
                    let updated =
                        store.replace_preferences(data::PreferenceFile::Capture, &previous, &next);
                    (store, updated.map(|()| next))
                })
                .await;
            self.store = Some(store);
            self.capture = result?;
        } else {
            self.capture = next;
        }
        Ok(())
    }

    pub(super) fn visible_recents(&self) -> Vec<CommandId> {
        if !self.saved.show_recent() {
            return vec![];
        }
        self.recent
            .as_deref()
            .unwrap_or_default()
            .iter()
            .flatten()
            .copied()
            .take(usize::from(self.saved.recent_limit()))
            .collect()
    }

    pub(super) async fn clear_recent(&mut self, cx: &mut AsyncApp) -> data::Result<()> {
        if let Some(mut store) = self.store.take() {
            let (store, result) = cx
                .background_spawn(async move {
                    let result = store.clear_recent();
                    (store, result)
                })
                .await;
            self.store = Some(store);
            result?;
        }
        self.recent = Some(Vec::new());
        Ok(())
    }

    pub(super) async fn record(&mut self, id: CommandId, cx: &mut AsyncApp) -> data::Result<()> {
        if let Some(mut store) = self.store.take() {
            let (store, result) = cx
                .background_spawn(async move {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default();
                    let result = store.record_success(id, now.as_millis() as i64);
                    (store, result)
                })
                .await;
            self.store = Some(store);
            result?;
            if let Some(items) = &mut self.recent {
                items.retain(|old| *old != Some(id));
                items.insert(0, Some(id));
                items.truncate(Store::MAX_HISTORY);
            } else {
                self.reload_recent(cx).await?;
            }
        }
        Ok(())
    }

    async fn reload_recent(&mut self, cx: &mut AsyncApp) -> data::Result<()> {
        let Some(mut store) = self.store.take() else {
            return Ok(());
        };
        let (store, loaded) = cx
            .background_spawn(async move {
                let loaded = store.recent(Store::MAX_HISTORY);
                (store, loaded)
            })
            .await;
        self.store = Some(store);
        let catalog = crate::entry::catalog();
        self.recent = Some(
            loaded?
                .iter()
                .map(|row| catalog.resolve(row.id()))
                .collect(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_entries_count_for_privacy_but_do_not_consume_visible_slots() {
        let mut profile = Profile::load(
            None,
            data::Language::English,
            None,
            lexift_translation::Store::isolated(Default::default()),
            lexift_ocr::LocalOcr::new(Default::default()),
        );
        let id = lexift_commands::OPEN_GUIDE;
        profile.recent = Some(vec![None, Some(id), None]);
        profile.saved = profile
            .saved
            .changed(Change::RecentLimit(1), data::Language::English)
            .unwrap();
        assert_eq!(profile.recent.as_ref().map(Vec::len), Some(3));
        assert_eq!(profile.visible_recents(), vec![id]);
    }

    #[test]
    fn a_late_failure_is_stale_even_if_the_visible_value_matches() {
        let mut pending = Pending::default();
        let old = pending.prepare(Change::Accent(data::Accent::Lake));
        pending.accept(old);
        let theme = pending.prepare(Change::Theme(data::Theme::Light));
        pending.accept(theme);
        assert!(pending.current(old));
        pending.accept(pending.prepare(Change::Accent(data::Accent::Rose)));
        let new = pending.prepare(old.change);
        pending.accept(new);
        assert!(!pending.current(old));
        assert!(pending.current(new));
        assert!(pending.current(theme));
        let rejected = pending.prepare(old.change);
        assert!(!pending.current(rejected));
        assert!(pending.current(new));
    }

    #[test]
    fn rollback_never_discards_another_field_or_newer_intent() {
        let saved = Settings::defaults(data::Language::English);
        let start = appearance(saved);
        for color in Accent::ALL {
            let candidate = start.with_accent(color);
            if color == start.accent() {
                assert!(edit(start, candidate).is_none());
                continue;
            }
            let change = edit(start, candidate).unwrap();
            let next = candidate.with_mode(Mode::Light);
            assert_eq!(rollback(next, saved, change), start.with_mode(Mode::Light));
            let later = candidate.with_accent(if color == Accent::Rose {
                Accent::Lake
            } else {
                Accent::Rose
            });
            assert_eq!(rollback(later, saved, change), later);
        }
        for mode in Mode::ALL {
            assert_eq!(theme(store_theme(mode)), mode);
        }
        for lang in [Language::English, Language::SimplifiedChinese] {
            assert_eq!(language(store_language(lang)), lang);
        }
    }
}

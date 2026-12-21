use crate::{Error, Result, Store};
use lexift_commands::{Feature, Hotkey};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::Path,
    sync::Mutex,
};
use tempfile::NamedTempFile;

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 64 * 1024;

/// Display language, independent of the user's translation target.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "zh-CN")]
    SimplifiedChinese,
    #[serde(rename = "en")]
    English,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Lavender,
    Lake,
    Teal,
    Amber,
    Rose,
    Graphite,
}

mod shortcut {
    use lexift_commands::Hotkey;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Hotkey, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Hotkey, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

fn default_translation(value: &Hotkey) -> bool {
    *value == Hotkey::translation()
}

fn default_pause(v: &Hotkey) -> bool {
    *v == Hotkey::record_pause()
}
fn default_stop(v: &Hotkey) -> bool {
    *v == Hotkey::record_stop()
}
fn default_annotate(value: &Hotkey) -> bool {
    *value == Hotkey::annotate()
}
fn default_capture(value: &Hotkey) -> bool {
    *value == Hotkey::capture()
}
fn default_ocr(value: &Hotkey) -> bool {
    *value == Hotkey::ocr()
}
fn enabled() -> bool {
    true
}
fn is_enabled(value: &bool) -> bool {
    *value
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
struct OcrLanguage(Option<&'static str>);
impl OcrLanguage {
    fn parse(code: &str) -> Option<Self> {
        let canonical = [
            "interface",
            "auto",
            "zh-CN",
            "zh-TW",
            "en-US",
            "en-GB",
            "ja",
            "ko",
            "de",
            "fr",
            "es",
            "it",
            "pt-BR",
            "pt-PT",
        ]
        .into_iter()
        .find(|lang| lang.eq_ignore_ascii_case(code))?;
        Some(Self((canonical != "interface").then_some(canonical)))
    }
    fn auto() -> Self {
        Self(Some("auto"))
    }
    fn is_auto(&self) -> bool {
        *self == Self::auto()
    }
}
impl Serialize for OcrLanguage {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.0.unwrap_or("interface"))
    }
}
impl<'de> Deserialize<'de> for OcrLanguage {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Self::parse(&String::deserialize(d)?)
            .ok_or_else(|| serde::de::Error::custom("invalid recognition language"))
    }
}

// Even an older binary seeing newer fields with the same version must not erase them.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    version: u32,
    language: Language,
    theme: Theme,
    accent: Accent,
    #[serde(with = "shortcut")]
    hotkey: Hotkey,
    #[serde(
        default = "Hotkey::translation",
        with = "shortcut",
        skip_serializing_if = "default_translation"
    )]
    translation_hotkey: Hotkey,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    selection_toolbar: bool,
    #[serde(
        default = "Hotkey::ocr",
        with = "shortcut",
        skip_serializing_if = "default_ocr"
    )]
    ocr_hotkey: Hotkey,
    #[serde(
        default = "Hotkey::capture",
        with = "shortcut",
        skip_serializing_if = "default_capture"
    )]
    capture_hotkey: Hotkey,
    #[serde(
        default = "Hotkey::annotate",
        with = "shortcut",
        skip_serializing_if = "default_annotate"
    )]
    annotation_hotkey: Hotkey,
    #[serde(
        default = "Hotkey::record_pause",
        with = "shortcut",
        skip_serializing_if = "default_pause"
    )]
    record_pause_hotkey: Hotkey,
    #[serde(
        default = "Hotkey::record_stop",
        with = "shortcut",
        skip_serializing_if = "default_stop"
    )]
    record_stop_hotkey: Hotkey,
    #[serde(default = "enabled", skip_serializing_if = "is_enabled")]
    ocr_enabled: bool,
    #[serde(
        default = "OcrLanguage::auto",
        skip_serializing_if = "OcrLanguage::is_auto"
    )]
    ocr_language: OcrLanguage,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ocr_korean_auto: bool,
    first_tip_shown: bool,
    show_recent: bool,
    recent_limit: u8,
}

/// Validated, non-sensitive application preferences.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Settings(Fields);

/// Each queued write carries only the field the user changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Language(Language),
    Theme(Theme),
    Accent(Accent),
    Hotkey(Hotkey),
    FeatureHotkey(Feature, Hotkey),
    OcrEnabled(bool),
    OcrLanguage(Option<&'static str>),
    OcrKoreanAuto(bool),
    SelectionToolbar(bool),
    FirstTipShown(bool),
    ShowRecent(bool),
    RecentLimit(u8),
    /// Reset preferences without replaying the first-use tip or clearing history.
    Reset,
}

impl Settings {
    pub const MIN_RECENT: u8 = 1;
    pub const MAX_RECENT: u8 = 20;

    pub fn defaults(language: Language) -> Self {
        Self(Fields {
            version: VERSION,
            language,
            theme: Theme::System,
            accent: Accent::Lavender,
            hotkey: Hotkey::default(),
            translation_hotkey: Hotkey::translation(),
            selection_toolbar: false,
            ocr_hotkey: Hotkey::ocr(),
            capture_hotkey: Hotkey::capture(),
            annotation_hotkey: Hotkey::annotate(),
            record_pause_hotkey: Hotkey::record_pause(),
            record_stop_hotkey: Hotkey::record_stop(),
            ocr_enabled: true,
            ocr_language: OcrLanguage::auto(),
            ocr_korean_auto: false,
            first_tip_shown: false,
            show_recent: true,
            recent_limit: 5,
        })
    }

    pub const fn version(self) -> u32 {
        self.0.version
    }
    pub const fn language(self) -> Language {
        self.0.language
    }
    pub const fn theme(self) -> Theme {
        self.0.theme
    }
    pub const fn accent(self) -> Accent {
        self.0.accent
    }
    pub const fn hotkey(self) -> Hotkey {
        self.0.hotkey
    }
    pub const fn translation_hotkey(self) -> Hotkey {
        self.0.translation_hotkey
    }
    pub const fn feature_hotkey(self, feature: Feature) -> Hotkey {
        match feature {
            Feature::Translation => self.0.translation_hotkey,
            Feature::Ocr => self.0.ocr_hotkey,
            Feature::Capture => self.0.capture_hotkey,
            Feature::Annotate => self.0.annotation_hotkey,
            Feature::CustomCapture => Hotkey::custom_capture(),
            Feature::RecordPause => self.0.record_pause_hotkey,
            Feature::RecordStop => self.0.record_stop_hotkey,
        }
    }
    pub const fn ocr_enabled(self) -> bool {
        self.0.ocr_enabled
    }
    pub const fn ocr_language(self) -> Option<&'static str> {
        self.0.ocr_language.0
    }
    pub const fn ocr_korean_auto(self) -> bool {
        self.0.ocr_korean_auto
    }
    pub const fn selection_toolbar(self) -> bool {
        self.0.selection_toolbar
    }
    pub const fn first_tip_shown(self) -> bool {
        self.0.first_tip_shown
    }
    pub const fn show_recent(self) -> bool {
        self.0.show_recent
    }
    pub const fn recent_limit(self) -> u8 {
        self.0.recent_limit
    }

    /// Preview a change without performing I/O. A reset uses the system language.
    pub fn changed(mut self, change: Change, system_language: Language) -> Result<Self> {
        match change {
            Change::Language(value) => self.0.language = value,
            Change::Theme(value) => self.0.theme = value,
            Change::Accent(value) => self.0.accent = value,
            Change::Hotkey(value) => self.0.hotkey = value,
            Change::FeatureHotkey(Feature::Translation, value) => self.0.translation_hotkey = value,
            Change::FeatureHotkey(Feature::Ocr, value) => self.0.ocr_hotkey = value,
            Change::FeatureHotkey(Feature::CustomCapture, _) => return Err(Error::InvalidChange),
            Change::FeatureHotkey(Feature::Annotate, value) => self.0.annotation_hotkey = value,
            Change::FeatureHotkey(Feature::Capture, value) => self.0.capture_hotkey = value,
            Change::FeatureHotkey(Feature::RecordPause, value) => {
                self.0.record_pause_hotkey = value
            }
            Change::FeatureHotkey(Feature::RecordStop, value) => self.0.record_stop_hotkey = value,
            Change::OcrEnabled(value) => self.0.ocr_enabled = value,
            Change::OcrKoreanAuto(value) => self.0.ocr_korean_auto = value,
            Change::OcrLanguage(code) => {
                self.0.ocr_language =
                    OcrLanguage::parse(code.unwrap_or("interface")).ok_or(Error::InvalidChange)?
            }
            Change::SelectionToolbar(value) => self.0.selection_toolbar = value,
            Change::FirstTipShown(value) => self.0.first_tip_shown = value,
            Change::ShowRecent(value) => self.0.show_recent = value,
            Change::RecentLimit(value) => self.0.recent_limit = value,
            Change::Reset => {
                let mut defaults = Self::defaults(system_language);
                defaults.0.first_tip_shown = self.0.first_tip_shown;
                return Ok(defaults);
            }
        }
        if !(Self::MIN_RECENT..=Self::MAX_RECENT).contains(&self.recent_limit()) {
            return Err(Error::InvalidChange);
        }
        Ok(self)
    }

    pub fn recognizes(bytes: &[u8]) -> bool {
        bytes.len() as u64 <= MAX_BYTES && Self::decode(bytes).is_ok()
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let table: toml::Table = toml::from_slice(bytes).map_err(|_| Error::InvalidConfig)?;
        let version = table
            .get("version")
            .and_then(toml::Value::as_integer)
            .ok_or(Error::InvalidConfig)?;
        if version != i64::from(VERSION) {
            return Err(Error::UnsupportedVersion);
        }
        let fields: Fields = table.try_into().map_err(|_| Error::InvalidConfig)?;
        if !(Self::MIN_RECENT..=Self::MAX_RECENT).contains(&fields.recent_limit) {
            return Err(Error::InvalidConfig);
        }
        Ok(Self(fields))
    }
}

pub(super) fn file_limit(path: &Path) -> u64 {
    use crate::PreferenceFile::{CapturePresets, CustomPresets, SavePaths};
    // 100 localized titles and descriptions with up to 64 monitor bounds
    // per physical preset. Ordinary preferences keep their tighter limit.
    if [CustomPresets, CapturePresets, SavePaths]
        .iter()
        .any(|key| path.file_name().is_some_and(|n| n == key.filename()))
    {
        1024 * 1024
    } else {
        MAX_BYTES
    }
}

pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.is_file() => (),
        _ => return Err(Error::ConfigIo),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(file_limit(path) + 1).read_to_end(&mut bytes))
        .map_err(|_| Error::ConfigIo)?;
    if bytes.len() as u64 > file_limit(path) {
        return Err(Error::InvalidConfig);
    }
    Ok(Some(bytes))
}

fn publish(path: &Path, expected: Option<&[u8]>, value: Settings) -> Result<()> {
    let content = toml::to_string(&value.0).map_err(|_| Error::InvalidChange)?;
    publish_text(path, expected, &content)
}

pub(super) fn publish_text(path: &Path, expected: Option<&[u8]>, content: &str) -> Result<()> {
    if content.len() as u64 > file_limit(path) {
        return Err(Error::InvalidChange);
    }
    let directory = path.parent().ok_or(Error::ConfigIo)?;
    fs::create_dir_all(directory).map_err(|_| Error::ConfigIo)?;
    let mut pending = NamedTempFile::new_in(directory).map_err(|_| Error::ConfigIo)?;
    pending
        .write_all(content.as_bytes())
        .and_then(|()| pending.as_file().sync_all())
        .map_err(|_| Error::ConfigIo)?;
    // An editor may have replaced the settings while we serialized the snapshot.
    if read(path)?.as_deref() != expected {
        return Err(Error::ConfigChanged);
    }
    if expected.is_none() {
        pending.persist_noclobber(path).map_err(|e| {
            if e.error.kind() == ErrorKind::AlreadyExists {
                Error::ConfigChanged
            } else {
                Error::ConfigIo
            }
        })?;
    } else {
        replace_checked(pending, path, expected)?;
    }
    Ok(())
}

// A short-lived Windows reader (e.g. a settings editor or a file monitor)
// may allow reads yet temporarily disallow an atomic rename. Keep the same
// fsynced temp file and recheck the destination before each bounded retry.
fn replace_checked(mut pending: NamedTempFile, path: &Path, expected: Option<&[u8]>) -> Result<()> {
    let mut backoff = [8_u64, 20, 45].into_iter();
    loop {
        let failure = match pending.persist(path) {
            Ok(_) => return Ok(()),
            Err(error) => error,
        };
        if !cfg!(windows) || !matches!(failure.error.raw_os_error(), Some(5 | 32 | 33)) {
            return Err(Error::ConfigIo);
        }
        let delay = backoff.next().ok_or(Error::ConfigIo)?;
        pending = failure.file;
        std::thread::sleep(std::time::Duration::from_millis(delay));
        if read(path)?.as_deref() != expected {
            return Err(Error::ConfigChanged);
        }
    }
}

impl Store {
    fn config(&self) -> Result<(Option<Vec<u8>>, Settings)> {
        if self.directory.as_os_str().is_empty() {
            return Err(Error::ConfigIo);
        }
        let bytes = read(&self.directory.join(Self::CONFIG_FILE))?;
        let settings = match &bytes {
            Some(content) => Settings::decode(content)?,
            None => Settings::defaults(self.system_language),
        };
        Ok((bytes, settings))
    }

    /// Only a missing configuration uses defaults. Reading never creates files.
    pub fn load(&self) -> Result<Settings> {
        self.config().map(|(_, settings)| settings)
    }

    /// Merge into the latest validated settings and return only the committed snapshot.
    pub fn apply(&mut self, change: Change) -> Result<Settings> {
        // Single-instance ownership is enforced by the app. Serialize any additional
        // in-process writers so two independently queued fields cannot clobber each other.
        static WRITER: Mutex<()> = Mutex::new(());
        let _guard = WRITER
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (bytes, current) = self.config()?;
        let next = current.changed(change, self.system_language)?;
        if next != current || bytes.is_none() {
            publish(
                &self.directory.join(Self::CONFIG_FILE),
                bytes.as_deref(),
                next,
            )?;
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_translation_fields_round_trip_and_reset_to_legacy_safe_defaults() {
        let base = Settings::defaults(Language::English);
        let initial = toml::to_string(&base.0).unwrap();
        assert!(!initial.contains("selection_toolbar") && !initial.contains("translation_hotkey"));
        let key = "Ctrl+F8".parse().unwrap();
        let enabled = Settings::decode(initial.as_bytes())
            .unwrap()
            .changed(Change::SelectionToolbar(true), Language::English)
            .unwrap()
            .changed(
                Change::FeatureHotkey(Feature::Translation, key),
                Language::English,
            )
            .unwrap();
        let updated = toml::to_string(&enabled.0).unwrap();
        let loaded = Settings::decode(updated.as_bytes()).unwrap();
        assert!(loaded.selection_toolbar());
        assert_eq!(loaded.translation_hotkey(), key);
        assert_eq!(
            loaded.changed(Change::Reset, Language::English).unwrap(),
            base
        );
        assert_eq!(base.translation_hotkey().to_string(), "Alt+X");
        assert!(!base.selection_toolbar());
    }

    #[test]
    fn desktop_annotation_is_optional_in_existing_files_and_round_trips_independently() {
        let language = Language::SimplifiedChinese;
        let initial = Settings::defaults(language);
        let old = toml::to_string(&initial.0).unwrap();
        assert!(!old.contains("annotation_hotkey"));
        let value = Settings::decode(old.as_bytes()).unwrap();
        assert_eq!(value.feature_hotkey(Feature::Annotate).to_string(), "Alt+A");
        let key = "Ctrl+Shift+F3".parse().unwrap();
        let changed = value
            .changed(Change::FeatureHotkey(Feature::Annotate, key), language)
            .unwrap();
        let bytes = toml::to_string(&changed.0).unwrap();
        let restored = Settings::decode(bytes.as_bytes()).unwrap();
        assert_eq!(restored.feature_hotkey(Feature::Annotate), key);
        assert_eq!(restored.feature_hotkey(Feature::Capture), Hotkey::capture());
        assert_eq!(restored.changed(Change::Reset, language).unwrap(), initial);
    }

    #[test]
    fn changing_the_display_language_preserves_the_recognition_choice() {
        let initial = Language::English;
        for code in [
            "auto",
            "interface",
            "zh-CN",
            "zh-TW",
            "en-US",
            "en-GB",
            "ja",
            "ko",
            "de",
            "fr",
            "es",
            "it",
            "pt-PT",
            "pt-BR",
        ] {
            let choice = (code != "interface").then_some(code);
            let mut prefs = Settings::defaults(initial)
                .changed(Change::OcrLanguage(choice), initial)
                .unwrap();
            for display in [Language::SimplifiedChinese, Language::English] {
                prefs = prefs.changed(Change::Language(display), initial).unwrap();
                let file = toml::to_string(&prefs.0).unwrap();
                prefs = Settings::decode(file.as_bytes()).unwrap();
                assert_eq!(prefs.language(), display);
                assert_eq!(prefs.ocr_language(), choice);
            }
        }
    }

    #[test]
    fn ocr_distinguishes_new_auto_and_explicit_interface_and_rejects_unknown_locales() {
        let system = Language::SimplifiedChinese;
        let defaults = Settings::defaults(system);
        assert_eq!(defaults.ocr_language(), Some("auto"));
        assert!(defaults.ocr_enabled() && !defaults.ocr_korean_auto());
        let raw = toml::to_string(&defaults.0).unwrap();
        assert!(!raw.contains("ocr_"));
        assert_eq!(
            Settings::decode(raw.as_bytes()).unwrap().ocr_language(),
            Some("auto")
        );
        for code in [None, Some("ko"), Some("pt-BR"), Some("zh-TW"), Some("auto")] {
            let settings = defaults
                .changed(Change::OcrLanguage(code), system)
                .unwrap()
                .changed(Change::OcrKoreanAuto(true), system)
                .unwrap()
                .changed(Change::OcrEnabled(false), system)
                .unwrap();
            let bytes = toml::to_string(&settings.0).unwrap();
            let current = Settings::decode(bytes.as_bytes()).unwrap();
            assert!(!current.ocr_enabled() && current.ocr_korean_auto());
            assert_eq!(current.ocr_language(), code);
            assert_eq!(current.changed(Change::Reset, system).unwrap(), defaults);
        }
        assert_eq!(
            defaults.changed(Change::OcrLanguage(Some("other")), system),
            Err(Error::InvalidChange)
        );
        assert_eq!(defaults.feature_hotkey(Feature::Ocr).to_string(), "Alt+T");
        assert_eq!(
            defaults.feature_hotkey(Feature::CustomCapture).to_string(),
            "Alt+1"
        );
        assert!(matches!(
            defaults.changed(
                Change::FeatureHotkey(Feature::CustomCapture, Hotkey::capture()),
                system
            ),
            Err(Error::InvalidChange)
        ));
    }

    #[test]
    fn publication_detects_external_replacement_before_rename() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(Store::CONFIG_FILE);
        let value = Settings::defaults(Language::English);
        publish(&path, None, value).unwrap();
        let expected = fs::read(&path).unwrap();
        let replacement = b"version = 2\n";
        fs::write(&path, replacement).unwrap();
        assert_eq!(
            publish(&path, Some(&expected), value),
            Err(Error::ConfigChanged)
        );
        assert_eq!(publish(&path, None, value), Err(Error::ConfigChanged));
        assert_eq!(fs::read(&path).unwrap(), replacement);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}

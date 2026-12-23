//! Files are namespaced by the host, not provided by external input. The
//! data model stays in its feature crate and the store owns atomic publication.
use crate::{Error, Result, Store, settings};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::Mutex;

#[derive(Clone, Copy)]
pub enum PreferenceFile {
    Capture,
    Clipboard,
    SavePaths,
    CustomPresets,
    CapturePresets,
    CustomCapture,
}

impl PreferenceFile {
    pub const ALL: [Self; 6] = [
        Self::Capture,
        Self::Clipboard,
        Self::SavePaths,
        Self::CustomPresets,
        Self::CapturePresets,
        Self::CustomCapture,
    ];

    /// Verify a non-empty existing document using the feature's strict schema
    /// and validation rules. An envelope alone cannot prove file ownership.
    /// The validator must not open paths contained in the document.
    pub fn recognizes<T: DeserializeOwned>(
        self,
        bytes: &[u8],
        valid: impl FnOnce(T) -> bool,
    ) -> bool {
        if bytes.len() as u64 > settings::file_limit(std::path::Path::new(self.filename())) {
            return false;
        }
        let Ok(fields) = envelope(bytes) else {
            return false;
        };
        !fields.is_empty() && fields.try_into().is_ok_and(valid)
    }

    pub const fn filename(self) -> &'static str {
        match self {
            Self::Capture => "capture.toml",
            Self::Clipboard => "clipboard.toml",
            Self::SavePaths => "save-paths.toml",
            Self::CustomPresets => "capture-parameters.toml",
            Self::CapturePresets => "capture-regions.toml",
            Self::CustomCapture => "custom-capture.toml",
        }
    }
}

fn envelope(bytes: &[u8]) -> Result<toml::Table> {
    let mut fields: toml::Table = toml::from_slice(bytes).map_err(|_| Error::InvalidConfig)?;
    match fields
        .remove("version")
        .as_ref()
        .and_then(toml::Value::as_integer)
    {
        None => return Err(Error::InvalidConfig),
        Some(1) => {}
        Some(_) => return Err(Error::UnsupportedVersion),
    }
    Ok(fields)
}

fn decode<T: DeserializeOwned + Default>(bytes: Option<&[u8]>) -> Result<T> {
    let Some(bytes) = bytes else {
        return Ok(T::default());
    };
    envelope(bytes)?
        .try_into()
        .map_err(|_| Error::InvalidConfig)
}

impl Store {
    pub fn preferences<T: DeserializeOwned + Default>(&self, key: PreferenceFile) -> Result<T> {
        if self.directory.as_os_str().is_empty() {
            return Err(Error::ConfigIo);
        }
        decode(settings::read(&self.directory.join(key.filename()))?.as_deref())
    }

    pub fn replace_preferences<T: DeserializeOwned + Serialize + Default + Eq>(
        &mut self,
        key: PreferenceFile,
        expected: &T,
        next: &T,
    ) -> Result<()> {
        static WRITER: Mutex<()> = Mutex::new(());
        let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if self.directory.as_os_str().is_empty() {
            return Err(Error::ConfigIo);
        }
        let path = self.directory.join(key.filename());
        let existing = settings::read(&path)?;
        if &decode::<T>(existing.as_deref())? != expected {
            return Err(Error::ConfigChanged);
        }
        if expected == next {
            return Ok(());
        }
        let mut fields = toml::Table::try_from(next).map_err(|_| Error::InvalidChange)?;
        if fields.insert("version".into(), 1.into()).is_some() {
            return Err(Error::InvalidChange);
        }
        let text = toml::to_string(&fields).map_err(|_| Error::InvalidChange)?;
        if &decode::<T>(Some(text.as_bytes())).map_err(|_| Error::InvalidChange)? != next {
            return Err(Error::InvalidChange);
        }
        settings::publish_text(&path, existing.as_deref(), &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Language;
    use serde::Deserialize;

    #[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    struct Data {
        value: String,
    }
    const FILE: PreferenceFile = PreferenceFile::Capture;

    #[test]
    fn recognition_requires_the_whole_typed_document_and_a_valid_value() {
        let accepts = |text: &str| FILE.recognizes(text.as_bytes(), |row: Data| row.value == "ok");
        assert!(accepts("version = 1\nvalue = 'ok'\n"));
        for invalid in [
            "",
            "version = 1",
            "version = 2\nvalue = 'ok'",
            "version = 1\nvalue = 4",
            "version = 1\nvalue = 'rejected'",
            "version = 1\nvalue = 'ok'\nfuture = true",
            "version = 1\nenabled = false",
        ] {
            assert!(!accepts(invalid));
        }
        assert!(!accepts(&format!(
            "version=1\nvalue='ok'\n#{}",
            "a".repeat(65_536)
        )));
    }

    #[test]
    fn creates_only_after_edit_and_rejects_competing_or_incompatible_snapshots() {
        let base = tempfile::tempdir().unwrap();
        let mut store = Store::new(base.path().to_owned(), Language::English);
        let path = base.path().join(FILE.filename());
        let empty = store.preferences::<Data>(FILE).unwrap();
        assert!(!path.exists());
        let first = Data {
            value: "测试".into(),
        };
        store.replace_preferences(FILE, &empty, &first).unwrap();
        assert_eq!(store.preferences::<Data>(FILE).unwrap(), first);
        assert_eq!(
            store.replace_preferences(FILE, &empty, &first),
            Err(Error::ConfigChanged)
        );
        assert!(!base.path().join(Store::CONFIG_FILE).exists());
        for input in [
            "version=2",
            "version=1\nvalue='ok'\nnew=true",
            "value='old'",
            "version=1\nvalue=42",
        ] {
            std::fs::write(&path, input).unwrap();
            assert!(store.replace_preferences(FILE, &first, &empty).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), input);
        }
    }

    #[test]
    fn extended_documents_have_their_own_budget_and_guard_cloned_writers() {
        let base = tempfile::tempdir().unwrap();
        let mut first = Store::new(base.path().to_owned(), Language::English);
        let mut other = first.clone();
        for key in [
            PreferenceFile::CustomPresets,
            PreferenceFile::CapturePresets,
            PreferenceFile::SavePaths,
        ] {
            let previous = Data::default();
            let many = Data {
                value: "截图".repeat(30_000),
            };
            first.replace_preferences(key, &previous, &many).unwrap();
            assert_eq!(
                other.replace_preferences(key, &previous, &many),
                Err(Error::ConfigChanged)
            );
            let huge = Data {
                value: "x".repeat(1024 * 1024),
            };
            assert_eq!(
                other.replace_preferences(key, &many, &huge),
                Err(Error::InvalidChange)
            );
            assert_eq!(other.preferences::<Data>(key).unwrap(), many);
        }
    }

    #[test]
    fn invalid_or_oversized_values_do_not_break_the_existing_file() {
        let base = tempfile::tempdir().unwrap();
        let mut store = Store::new(base.path().to_owned(), Language::English);
        let existing = Data { value: "ok".into() };
        store
            .replace_preferences(FILE, &Data::default(), &existing)
            .unwrap();
        let over = Data {
            value: "x".repeat(70_000),
        };
        assert_eq!(
            store.replace_preferences(FILE, &existing, &over),
            Err(Error::InvalidChange)
        );
        assert_eq!(store.preferences::<Data>(FILE).unwrap(), existing);
        assert_eq!(base.path().read_dir().unwrap().count(), 1);
    }
}

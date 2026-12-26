//! Blocking persistence for one Lexift Next data directory.
//!
//! The application supplies the location and system language, then owns the store
//! on its worker. Neither credentials nor clipboard contents belong in this API.
use std::{fmt, path::PathBuf};

pub mod diagnostics;
mod document;
pub use document::PreferenceFile;
mod history;
mod settings;

pub use history::{Recent, RecentDatabase};
pub use settings::{Accent, Change, Language, Settings, Theme};

/// The caller must supply a dedicated Next directory. Construction performs no I/O.
#[derive(Clone)]
pub struct Store {
    directory: PathBuf,
    system_language: Language,
}

impl Store {
    pub const CONFIG_FILE: &str = "config.toml";
    pub const HISTORY_FILE: &str = "recent.sqlite3";
    pub const MAX_HISTORY: usize = 100;

    pub fn new(directory: PathBuf, system_language: Language) -> Self {
        Self {
            directory,
            system_language,
        }
    }
}

/// Public errors intentionally discard parser text, database messages and file paths.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidConfig,
    UnsupportedVersion,
    ConfigIo,
    ConfigChanged,
    InvalidChange,
    HistoryBusy,
    InvalidHistory,
    HistoryIo,
    InvalidRecord,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidConfig => "invalid settings",
            Self::UnsupportedVersion => "unsupported settings version",
            Self::ConfigIo => "settings unavailable",
            Self::ConfigChanged => "settings changed during save",
            Self::InvalidChange => "invalid settings change",
            Self::HistoryBusy => "recent commands are busy",
            Self::InvalidHistory => "invalid recent commands database",
            Self::HistoryIo => "recent commands unavailable",
            Self::InvalidRecord => "invalid command record",
        })
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

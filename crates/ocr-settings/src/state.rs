use super::*;
use std::path::PathBuf;

#[derive(Clone, Eq, PartialEq)]
pub(super) enum Source {
    Remote,
    Offline,
    Archives { base: PathBuf, korean: PathBuf },
}

/// A single, targeted TOML update. None follows the application's language.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OcrChange {
    Enabled(bool),
    Language(Option<&'static str>),
    KoreanAuto(bool),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OcrEvent {
    Change(OcrChange),
    Resources(Option<Resources>),
    ResourceBusy(bool),
}

/// The host owns persistence and shares one LocalOcr instance with capture.
#[derive(Clone)]
pub struct OcrStatus {
    pub(super) engine: LocalOcr,
    pub(super) source: Source,
    pub(super) enabled: bool,
    pub(super) language: Option<&'static str>,
    pub(super) korean_auto: bool,
    pub(super) busy: Option<OcrChange>,
    pub(super) error: Option<OcrChange>,
    pub(super) capture_busy: bool,
}

impl Global for OcrStatus {}

impl OcrStatus {
    pub fn new(engine: LocalOcr, enabled: bool, language: Option<&str>, korean_auto: bool) -> Self {
        let language = language.map(|code| {
            code.parse::<lexift_ocr::Language>()
                .map(lexift_ocr::Language::code)
                .unwrap_or("auto")
        });
        Self {
            engine,
            enabled,
            language,
            korean_auto,
            busy: None,
            error: None,
            capture_busy: false,
            source: Source::Remote,
        }
    }

    pub fn with_busy(mut self, busy: Option<OcrChange>) -> Self {
        self.busy = busy;
        self
    }

    pub fn with_error(mut self, error: Option<OcrChange>) -> Self {
        self.error = error;
        self
    }

    pub fn with_capture_busy(mut self, busy: bool) -> Self {
        self.capture_busy = busy;
        self
    }

    /// A test profile without approved archives cannot access the network.
    pub fn offline(mut self) -> Self {
        self.source = Source::Offline;
        self
    }

    /// Only for native test profiles. Use the same authenticated installation
    /// pipeline, with a cancellable 1.2 s pause at the initial transfer event
    /// to make cancellation reproducible even on a warm filesystem.
    pub fn with_archives(mut self, base: PathBuf, korean: PathBuf) -> Self {
        self.source = Source::Archives { base, korean };
        self
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn language(&self) -> Option<&'static str> {
        self.language
    }
    pub fn korean_auto(&self) -> bool {
        self.korean_auto
    }
    pub fn busy(&self) -> Option<OcrChange> {
        self.busy
    }
    pub fn error(&self) -> Option<OcrChange> {
        self.error
    }
    pub fn capture_busy(&self) -> bool {
        self.capture_busy
    }

    pub(super) fn accepts(
        &self,
        change: OcrChange,
        resources: Option<Resources>,
        active: bool,
    ) -> bool {
        if self.busy.is_some() {
            return false;
        }
        match change {
            OcrChange::Enabled(enabled) => self.enabled != enabled,
            OcrChange::Language(code) => {
                self.language != code
                    && code.is_none_or(|v| v == "auto" || lexift_ocr::LANGUAGES.contains(&v))
            }
            OcrChange::KoreanAuto(yes) => {
                !active
                    && yes != self.korean_auto
                    && (!yes || resources.is_some_and(|r| r.base.ready() && r.korean.ready()))
            }
        }
    }
}

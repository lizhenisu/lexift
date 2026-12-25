//! Built-in UI messages. Each locale has an exhaustive match on the same
//! semantic keys and typed functions for variable messages. Adding a language
//! requires no runtime loader or fallback on individual keys.

mod en;
#[cfg(test)]
mod tests;
mod zh_cn;

use crate::Language;

macro_rules! keys {
    ($($id:ident),+ $(,)?) => {
        /// Intent of a fixed UI message, independent of its wording or location.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Msg { $($id),+ }

        #[cfg(test)]
        const ALL_MESSAGES: &[Msg] = &[$(Msg::$id),+];
    };
}

keys! {
    // Appearance
    ModeLight,
    ModeDark,
    ModeSystem,
    AccentLavender,
    AccentLake,
    AccentTeal,
    AccentAmber,
    AccentRose,
    AccentGraphite,
    Theme,
    AccentColor,

    // First launch
    TipReady,
    TipShortcutConflict,
    TipShortcutUnavailable,
    TipOpenPanel,
    TipTraySettings,
    TipChangeShortcut,

    // Settings navigation
    PageGeneral,
    PageAppearance,
    CommandPanel,
    PagePrivacy,
    PageGuide,
    PageAbout,
    PageShortcuts,
    SettingsWindowTitle,
    PagePanelShort,
    PagePrivacyShort,
    OpenPanel,
    SettingsTitle,
    DisplayLanguage,
    RestoringDefaults,
    OpenPanelButton,

    // About and confirmations
    ProjectWebsite,
    ReportIssue,
    License,
    Cancel,
    KeepEditing,
    ConfirmClearHistoryTitle,
    ConfirmClearHistoryMessage,
    ConfirmClearHistory,
    ConfirmResetTitle,
    ConfirmResetMessage,
    ConfirmReset,
    ConfirmCloseTitle,
    ConfirmCloseMessage,
    ConfirmClose,
    ConfirmQuitTitle,
    ConfirmQuitMessage,
    ConfirmQuit,

    // Startup, privacy and user guide
    HistoryUnavailable,
    HistoryEmpty,
    StartupLabel,
    StartupDescription,
    StartupUnavailable,
    Retry,
    HistoryDescription,
    ResetDescription,
    RecentCommands,
    ClearHistory,
    ResetPreferences,
    ResetPreferencesAction,
    GuideBothEntries,
    GuideShortcutOnly,
    GuideTrayOnly,
    GuideNoEntries,
    GuideSearch,
    GuideSelect,
    GuideSelectDescription,
    GuideRun,
    GuideRunDescription,
    GuideEscape,
    GuideEscapeDescription,
    GuideOpenPanel,
    GuideManageShortcuts,
    GuideCommands,
    GuideTrayMenu,

    // Command panel preferences
    RecentLimit,
    RecentLimitHint,
    ShowRecent,
    ShowRecentHint,
    ShowRecentSaveFailed,
    RecentLimitHidden,
    RecentLimitInvalid,
    RecentLimitSaveFailed,

    // Keyboard shortcuts
    ShortcutCancelRecording,
    ShortcutRecordAgain,
    ShortcutRecord,
    ShortcutCurrent,
    ShortcutInactive,
    ShortcutCandidate,
    Apply,
    QuitApp,
    ShortcutRecovery,
    ShortcutListening,
    SystemTray,
    ShortcutConflict,
    ShortcutRegistrationFailed,
    TrayRegistrationFailed,
    ShortcutSaveFailed,
    ShortcutUnavailable,
    ShortcutReserved,
    ShortcutMissingModifier,
    ShortcutUnsupported,

    // Application feedback
    ActionFailed,
    HistorySaveFailed,
    ImageHistoryFull,
    ImageHistoryFailed,
    SettingsNewer,
    SettingsInvalid,
    SettingsChanged,
    SettingsSaveFailed,
    StartupReadFailed,
    ResetHostLost,
    StartupChangeFailed,
    ResetShortcutOccupied,
    ResetShortcutUnavailable,
    ResetWriteFailed,
    HistoryClearFailed,
    OpenLinkFailed,
    StartupRollbackFailed,
    HistoryCleared,
    DefaultsRestored,
    QueueFull,
    TranslationExitTimedOut,
    TranslationExitSaveFailed,
    SettingsReadFailed,

    // Language
    LanguageChanged,
    LanguageName,

    // Command panel
    PanelRecentDescription,
    PanelRecent,
    PanelCommands,
    PanelNoResultsHint,
    PanelNoResults,
    PanelClose,
    PanelClearSearch,
    PanelSelect,
    PanelRun,
    PanelSearchPlaceholder,
    PanelSearch,
    AnnotateScreen,
    CaptureScreen,
    CustomCapture,
    PauseRecording,
    StopRecording,
    FinishRecordingFirst,
    CaptureWindow,
    PageOcr,
    TranslateRegion,
    SelectToTranslate,
    ExitSelection,
    OcrUnavailable,
    CaptureFailed,
    CaptureChanged,
    OcrWorking,
    OcrNoText,
    PictureNoText,
    PictureOcrResources,
    OcrFailed,
    OcrBusy,
    OcrRegionWindow,
    PageTranslation,
    TranslateSelection,
    SelectionToolbar,
    SelectionToolbarHelp,
    SelectionToolbarFailed,
    SelectionToolbarSaveFailed,
    GuideTranslation,
    GuideOcrDisabled,
    TranslationSettings,
    TranslationFailed,
    TranslationWindow,
    CopySucceeded,
    ImageCopySucceeded,
    TrimSucceeded,
    SaveSucceeded,
    CopyFailed,
    TrimEmpty,
    SavingPng,
    WritingText,
    SaveFailed,
    AutoSaveFailed,
    AutoSaveBusy,
    PinAutoSaveBusy,
    AutoSaveInterrupted,
    PinCopyFailed,
    TextPinLimit,
    TextPinTooLarge,
    PinThroughEnabled,
    PinRecoveryPartial,
    PinAutoSaveFailed,
    SaveChanged,
    SaveLocked,
    PngOnly,
    CountTitle,
    CountWords,
    CountCharacters,
    CountNonspace,
    CountLines,
    CountPending,
    CountHint,
    QueryTooLong,
    CopyUnconfirmed,
    ClipboardTooLarge,
    ClipboardUnavailable,
    SourceSelection,
    SourceClipboard,
    SourceApp,
    PreviewAction,
    CollapsePreview,
    LoadingPreview,
    LoadingSources,
    ImageTooLarge,
    ClipboardNoImage,
    ImageOpenFailed,
    ImageBusy,
    PreviewFailed,
    SourceChanged,
    CopyManually,
    SelectAgain,
    ClipboardBusy,
    ClipboardRestoreFailed,
    ReadSelection,
    SelectionProtected,
    ExpandText,
    ExpandImage,
    PreviewClipped,
    SourceActions,
    PreviewLabel,
}

impl Language {
    /// Resolve an embedded static message without allocating.
    pub const fn label(self, message: Msg) -> &'static str {
        match self {
            Self::SimplifiedChinese => zh_cn::label(message),
            Self::English => en::label(message),
        }
    }

    /// Use the actual sidebar caption at this window width.
    pub fn ocr_instructions(self, page: &str) -> String {
        match self {
            Self::SimplifiedChinese => zh_cn::ocr_instructions(page),
            Self::English => en::ocr_instructions(page),
        }
    }

    /// Count only confirmed history rows. An unavailable database is not empty.
    pub fn recent_count(self, count: Option<usize>) -> String {
        match count {
            None => self.label(Msg::HistoryUnavailable).into(),
            Some(0) => self.label(Msg::HistoryEmpty).into(),
            Some(count) => match self {
                Self::SimplifiedChinese => zh_cn::recent_count(count),
                Self::English => en::recent_count(count),
            },
        }
    }
}

use super::Msg;

pub(super) const fn label(message: Msg) -> &'static str {
    match message {
        // Appearance
        Msg::ModeLight => "Light",
        Msg::ModeDark => "Dark",
        Msg::ModeSystem => "System",
        Msg::AccentLavender => "Lavender",
        Msg::AccentLake => "Lake",
        Msg::AccentTeal => "Teal",
        Msg::AccentAmber => "Amber",
        Msg::AccentRose => "Rose",
        Msg::AccentGraphite => "Graphite",
        Msg::Theme => "Theme",
        Msg::AccentColor => "Accent color",

        // First launch
        Msg::TipReady => "Lexift Next is ready",
        Msg::TipShortcutConflict => "Panel shortcut already in use",
        Msg::TipShortcutUnavailable => "Panel shortcut unavailable",
        Msg::TipOpenPanel => "Open the command panel",
        Msg::TipTraySettings => "Right-click the tray icon for settings.",
        Msg::TipChangeShortcut => {
            "Right-click the Lexift Next tray icon and open settings to change the shortcut."
        }

        // Settings navigation
        Msg::PageGeneral => "General",
        Msg::PageAppearance => "Appearance",
        Msg::CommandPanel => "Command panel",
        Msg::PagePrivacy => "Privacy & data",
        Msg::PageGuide => "User guide",
        Msg::PageAbout => "About",
        Msg::PageShortcuts => "Shortcuts",
        Msg::SettingsWindowTitle => "Lexift Next · Settings",
        Msg::PagePanelShort => "Panel",
        Msg::PagePrivacyShort => "Privacy",
        Msg::OpenPanel => "Open command panel",
        Msg::SettingsTitle => "Settings",
        Msg::DisplayLanguage => "Display language",
        Msg::RestoringDefaults => "Restoring defaults…",
        Msg::OpenPanelButton => "Open panel",

        // About and confirmations
        Msg::ProjectWebsite => "Project website",
        Msg::ReportIssue => "Report an issue",
        Msg::License => "License",
        Msg::Cancel => "Cancel",
        Msg::KeepEditing => "Keep editing",
        Msg::ConfirmClearHistoryTitle => "Clear recent commands?",
        Msg::ConfirmClearHistoryMessage => {
            "All recorded commands and their timestamps will be deleted. Your settings will stay the same."
        }
        Msg::ConfirmClearHistory => "Clear history",
        Msg::ConfirmResetTitle => "Restore default settings?",
        Msg::ConfirmResetMessage => {
            "Language, appearance, startup, panel and shortcut settings will reset. Unsaved edits will be lost. Recent commands will be kept."
        }
        Msg::ConfirmReset => "Restore defaults",
        Msg::ConfirmCloseTitle => "Discard unsaved changes?",
        Msg::ConfirmCloseMessage => "Your pending edits will be lost if you close settings.",
        Msg::ConfirmClose => "Discard changes",
        Msg::ConfirmQuitTitle => "Discard edits and quit?",
        Msg::ConfirmQuitMessage => {
            "You have unsaved settings. Quitting Lexift Next will discard those edits."
        }
        Msg::ConfirmQuit => "Discard and quit",

        // Startup, privacy and user guide
        Msg::HistoryUnavailable => "Recent commands unavailable",
        Msg::HistoryEmpty => "No recent commands",
        Msg::StartupLabel => "Start Lexift Next at sign-in",
        Msg::StartupDescription => "Runs in the background, ready from the shortcut or tray.",
        Msg::StartupUnavailable => {
            "Can’t read the Windows startup entry. Check permissions and retry."
        }
        Msg::Retry => "Retry",
        Msg::HistoryDescription => {
            "Keeps up to 100 successful commands and their timestamps on this device. Search queries, text and images stay out of this history."
        }
        Msg::ResetDescription => {
            "Reset language, appearance, startup, panel and shortcut preferences. Recent commands are kept."
        }
        Msg::RecentCommands => "Recent commands",
        Msg::ClearHistory => "Clear history…",
        Msg::ResetPreferences => "Reset preferences",
        Msg::ResetPreferencesAction => "Reset preferences…",
        Msg::GuideBothEntries => "Press the shortcut or click the tray icon.",
        Msg::GuideShortcutOnly => "Press the current shortcut to open it.",
        Msg::GuideTrayOnly => "Click the tray icon. The shortcut is unavailable.",
        Msg::GuideNoEntries => "Restore access on the Shortcuts page.",
        Msg::GuideSearch => "Search by name, pinyin or initials.",
        Msg::GuideSelect => "Select a command",
        Msg::GuideSelectDescription => "Press Up or Down to select a command.",
        Msg::GuideRun => "Run the selected command",
        Msg::GuideRunDescription => "Press Enter to run the selected command.",
        Msg::GuideEscape => "Clear the search, then close the panel",
        Msg::GuideEscapeDescription => {
            "Press Esc to clear the search. If the search is empty, Esc closes the panel."
        }
        Msg::GuideOpenPanel => "Open the command panel",
        Msg::GuideManageShortcuts => "Manage shortcuts",
        Msg::GuideCommands => "Find and run commands",
        Msg::GuideTrayMenu => "Right-click the tray icon to open settings or quit.",

        // Command panel preferences
        Msg::RecentLimit => "Number of commands",
        Msg::RecentLimitHint => "1–20, default 5",
        Msg::ShowRecent => "Show recently used commands",
        Msg::ShowRecentHint => "Command history is still saved when hidden.",
        Msg::ShowRecentSaveFailed => "Couldn’t save visibility. The previous setting was restored.",
        Msg::RecentLimitHidden => "Show recent commands to finish editing the unsaved count.",
        Msg::RecentLimitInvalid => "Enter a whole number from 1 to 20.",
        Msg::RecentLimitSaveFailed => "Couldn’t save the number of commands.",

        // Keyboard shortcuts
        Msg::ShortcutCancelRecording => "Cancel recording",
        Msg::ShortcutRecordAgain => "Record again",
        Msg::ShortcutRecord => "Record shortcut",
        Msg::ShortcutCurrent => "Current shortcut",
        Msg::ShortcutInactive => "Inactive",
        Msg::ShortcutCandidate => "New shortcut",
        Msg::Apply => "Apply",
        Msg::QuitApp => "Quit Lexift Next",
        Msg::ShortcutRecovery => "Restore a shortcut or the tray icon before closing settings.",
        Msg::ShortcutListening => "Press a new shortcut, or Esc to cancel.",
        Msg::SystemTray => "System tray",
        Msg::ShortcutConflict => "Shortcut in use. Record another one or free it and try again.",
        Msg::ShortcutRegistrationFailed => {
            "Couldn’t register the shortcut. Try again or record another one."
        }
        Msg::TrayRegistrationFailed => "Couldn’t add the tray icon. Try again.",
        Msg::ShortcutSaveFailed => {
            "Couldn’t save the shortcut. Check write permissions and try again."
        }
        Msg::ShortcutUnavailable => "This option is unavailable. Try again later.",
        Msg::ShortcutReserved => "This shortcut is reserved. Try another one.",
        Msg::ShortcutMissingModifier => "Include Ctrl or Alt in the shortcut.",
        Msg::ShortcutUnsupported => "Use a letter, number, Space, arrow or function key.",

        // Application feedback
        Msg::ActionFailed => "Couldn’t finish the action. Try again.",
        Msg::HistorySaveFailed => "Action completed. Couldn’t save recent activity.",
        Msg::ImageHistoryFull => "Image ready. It’s too large for image history.",
        Msg::ImageHistoryFailed => "Image ready. Couldn’t update image history.",
        Msg::SettingsNewer => "Newer settings detected. Update Lexift Next to edit them.",
        Msg::SettingsInvalid => "The settings file is invalid and has been left unchanged.",
        Msg::SettingsChanged => "Settings changed on disk. Try again.",
        Msg::SettingsSaveFailed => {
            "Couldn’t save this setting. Check file permissions and try again."
        }
        Msg::StartupReadFailed => "Couldn’t read startup. Check permissions and try again.",
        Msg::ResetHostLost => "Settings were reset. Restore access on the Shortcuts page.",
        Msg::StartupChangeFailed => "Couldn’t change startup. Check permissions and try again.",
        Msg::ResetShortcutOccupied => "Alt+Space is in use. Your settings were kept.",
        Msg::ResetShortcutUnavailable => {
            "The default shortcut is unavailable. Your settings were kept."
        }
        Msg::ResetWriteFailed => "Couldn’t reset settings. Check write permissions and retry.",
        Msg::HistoryClearFailed => "Couldn’t clear recent commands. Try again shortly.",
        Msg::OpenLinkFailed => "Couldn’t open the link. Check your default browser and retry.",
        Msg::StartupRollbackFailed => "Couldn’t restore startup. Check the General page.",
        Msg::HistoryCleared => "Recent commands cleared.",
        Msg::DefaultsRestored => "Default settings restored.",
        Msg::QueueFull => "Too many requests. Try again shortly.",
        Msg::TranslationExitTimedOut => "Quit canceled. Timed out saving translation settings.",
        Msg::TranslationExitSaveFailed => "Quit canceled. Translation settings couldn’t be saved.",
        Msg::SettingsReadFailed => {
            "Couldn’t read settings. Using defaults and keeping the original file."
        }

        // Language
        Msg::LanguageChanged => "Language changed",
        Msg::LanguageName => "English",

        // Command panel
        Msg::PanelRecentDescription => "Recently used",
        Msg::PanelRecent => "Recent",
        Msg::PanelCommands => "Available commands",
        Msg::PanelNoResultsHint => "No matching commands. Try another keyword.",
        Msg::PanelNoResults => "No matching commands",
        Msg::PanelClose => "Close",
        Msg::PanelClearSearch => "Clear search",
        Msg::PanelSelect => "Select",
        Msg::PanelRun => "Run",
        Msg::PanelSearchPlaceholder => "Search commands…",
        Msg::PanelSearch => "Search commands",
        Msg::CustomCapture => "Custom screenshot",
        Msg::AnnotateScreen => "Annotate screen",
        Msg::CaptureScreen => "Take screenshot",
        Msg::PauseRecording => "Pause or resume recording",
        Msg::StopRecording => "Finish recording",
        Msg::FinishRecordingFirst => "Finish or cancel the recording before quitting.",
        Msg::CaptureWindow => "Lexift Next · Screenshot",
        Msg::PageOcr => "Text recognition",
        Msg::TranslateRegion => "Translate screen region",
        Msg::SelectToTranslate => "Drag over text to translate",
        Msg::ExitSelection => "Cancel",
        Msg::OcrUnavailable => "Turn on text recognition in Settings.",
        Msg::CaptureFailed => "Couldn’t capture the screen. Try again.",
        Msg::CaptureChanged => "Display layout changed. Select the region again.",
        Msg::OcrWorking => "Recognizing text",
        Msg::OcrNoText => "No text found. Select another region.",
        Msg::PictureNoText => "No text found in this image.",
        Msg::PictureOcrResources => "Install or repair OCR resources in Settings.",
        Msg::OcrFailed => "Recognition failed. Check the OCR resources and try again.",
        Msg::OcrBusy => "Text recognition is busy. Try again shortly.",
        Msg::OcrRegionWindow => "Lexift Next · Screen translation",
        Msg::PageTranslation => "Translation",
        Msg::TranslateSelection => "Translate selection",
        Msg::SelectionToolbar => "Selection toolbar",
        Msg::SelectionToolbarHelp => "Show Translate and Copy when you select text in another app.",
        Msg::SelectionToolbarFailed => {
            "The selection toolbar is unavailable. Turn it off and on to retry."
        }
        Msg::SelectionToolbarSaveFailed => {
            "Couldn’t update the selection toolbar. Your previous setting was kept."
        }
        Msg::GuideOcrDisabled => "Enable text recognition first",
        Msg::GuideTranslation => {
            "Choose a service in Translation. Use the shortcut on selected text. If no text appears, type or paste it and press Ctrl+Enter."
        }
        Msg::TranslationSettings => "Translation settings",
        Msg::TranslationFailed => "Couldn’t open the translator. Try again.",
        Msg::TranslationWindow => "Lexift Next · Translation",
        Msg::CopySucceeded => "Plain text copied",
        Msg::ImageCopySucceeded => "Image copied",
        Msg::TrimSucceeded => "Trimmed text copied",
        Msg::SaveSucceeded => "PNG image saved",
        Msg::CopyFailed => "Couldn’t write to the clipboard. Try again.",
        Msg::TrimEmpty => "Only whitespace was found. Nothing was copied.",
        Msg::SavingPng => "Saving PNG image…",
        Msg::WritingText => "Copying…",
        Msg::SaveFailed => "Couldn’t save the image. Check the location and permissions.",
        Msg::AutoSaveFailed => "Image copied. Auto-save failed. Check the save folder.",
        Msg::AutoSaveBusy => "Image copied. The auto-save queue is full.",
        Msg::PinAutoSaveBusy => "Image pinned and copied. The auto-save queue is full.",
        Msg::AutoSaveInterrupted => "Auto-save timed out. Check the save folder.",
        Msg::PinCopyFailed => "Image pinned. Copy failed. Right-click the pin to retry.",
        Msg::TextPinLimit => "Close one of the 20 text pins first.",
        Msg::TextPinTooLarge => "Text pins support up to 64 KiB.",
        Msg::PinThroughEnabled => "Click-through is on. Restore input in Manage pins.",
        Msg::PinRecoveryPartial => "Some pins still use click-through.",
        Msg::PinAutoSaveFailed => {
            "Image pinned and copied. Auto-save failed. Check the save folder."
        }
        Msg::SaveChanged => "The file changed. Choose the location again.",
        Msg::SaveLocked => "The file is in use. Close it and try again.",
        Msg::PngOnly => "Use the .png extension.",
        Msg::CountTitle => "Word count",
        Msg::CountWords => "Words",
        Msg::CountCharacters => "Characters",
        Msg::CountNonspace => "No spaces",
        Msg::CountLines => "Lines",
        Msg::CountPending => "Counting words…",
        Msg::CountHint => {
            "Uses Unicode word and character boundaries. Line breaks count as characters."
        }
        Msg::QueryTooLong => "Search is too long. Try a shorter query.",
        Msg::CopyUnconfirmed => "Copy was not confirmed. Check the clipboard before retrying.",
        Msg::ClipboardTooLarge => "Clipboard content is too large to load.",
        Msg::ClipboardUnavailable => "Couldn’t read the clipboard. Reopen the panel.",
        Msg::SourceSelection => "Selection",
        Msg::SourceClipboard => "Clipboard",
        Msg::SourceApp => "App",
        Msg::PreviewAction => "Preview",
        Msg::CollapsePreview => "Hide preview",
        Msg::LoadingPreview => "Preparing preview…",
        Msg::LoadingSources => "Checking sources…",
        Msg::ImageTooLarge => "The image is too large to preview.",
        Msg::ClipboardNoImage => "No image in the clipboard.",
        Msg::ImageOpenFailed => "Couldn’t open the image. Check the file and format.",
        Msg::ImageBusy => "Finish the current edit or operation first.",
        Msg::PreviewFailed => "Couldn’t display the preview. Try again.",
        Msg::SourceChanged => "Content changed. Choose an action again.",
        Msg::CopyManually => "Unable to get the selection safely. Please copy manually.",
        Msg::SelectAgain => "The original selection changed. Select the text again.",
        Msg::ClipboardBusy => "The clipboard is busy. Try again shortly.",
        Msg::ClipboardRestoreFailed => {
            "Clipboard restoration failed. Check the clipboard contents."
        }
        Msg::ReadSelection => "Getting your selection…",
        Msg::SelectionProtected => "This selection can’t be read safely.",
        Msg::ExpandText => "Text preview",
        Msg::ExpandImage => "Image preview",
        Msg::PreviewClipped => "Showing the beginning only",
        Msg::SourceActions => "Actions",
        Msg::PreviewLabel => "Preview content",
    }
}

pub(super) fn ocr_instructions(page: &str) -> String {
    format!("Install the base package in {page}.\nSelect an area to copy or translate its text.")
}

pub(super) fn recent_count(count: usize) -> String {
    if count == 1 {
        format!("{count} recorded command", count = count)
    } else {
        format!("{count} recorded commands", count = count)
    }
}

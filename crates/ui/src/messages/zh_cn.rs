use super::Msg;

pub(super) const fn label(message: Msg) -> &'static str {
    match message {
        // Appearance
        Msg::ModeLight => "浅色",
        Msg::ModeDark => "深色",
        Msg::ModeSystem => "跟随系统",
        Msg::AccentLavender => "柔紫",
        Msg::AccentLake => "湖蓝",
        Msg::AccentTeal => "青绿",
        Msg::AccentAmber => "暖橙",
        Msg::AccentRose => "玫粉",
        Msg::AccentGraphite => "石墨",
        Msg::Theme => "主题",
        Msg::AccentColor => "强调色",

        // First launch
        Msg::TipReady => "Lexift Next 已就绪",
        Msg::TipShortcutConflict => "面板快捷键已被占用",
        Msg::TipShortcutUnavailable => "面板快捷键暂不可用",
        Msg::TipOpenPanel => "打开快捷面板",
        Msg::TipTraySettings => "右键单击托盘图标可打开设置。",
        Msg::TipChangeShortcut => "右键单击 Lexift Next 托盘图标，打开设置更改快捷键。",

        // Settings navigation
        Msg::PageGeneral => "通用",
        Msg::PageAppearance => "外观",
        Msg::CommandPanel => "快捷面板",
        Msg::PagePrivacy => "隐私与数据",
        Msg::PageGuide => "使用指南",
        Msg::PageAbout => "关于",
        Msg::PageShortcuts => "快捷键",
        Msg::SettingsWindowTitle => "Lexift Next · 设置",
        Msg::PagePanelShort => "快捷面板",
        Msg::PagePrivacyShort => "隐私与数据",
        Msg::OpenPanel => "打开快捷面板",
        Msg::SettingsTitle => "设置",
        Msg::DisplayLanguage => "显示语言",
        Msg::RestoringDefaults => "正在恢复默认设置…",
        Msg::OpenPanelShort => "面板",
        Msg::OpenPanelButton => "快捷面板",

        // About and confirmations
        Msg::ProjectWebsite => "项目主页",
        Msg::ReportIssue => "问题反馈",
        Msg::License => "开源许可",
        Msg::Cancel => "取消",
        Msg::KeepEditing => "继续编辑",
        Msg::ConfirmClearHistoryTitle => "清空最近使用记录？",
        Msg::ConfirmClearHistoryMessage => "这会删除所有已记录的命令和使用时间。设置将保持不变。",
        Msg::ConfirmClearHistory => "清空记录",
        Msg::ConfirmResetTitle => "恢复默认设置？",
        Msg::ConfirmResetMessage => {
            "语言、外观、启动选项、面板和快捷键将恢复默认值。未保存的更改会被丢弃，最近记录会保留。"
        }
        Msg::ConfirmReset => "恢复默认",
        Msg::ConfirmCloseTitle => "放弃未保存的更改？",
        Msg::ConfirmCloseMessage => "关闭设置后，未提交的内容将丢失。",
        Msg::ConfirmClose => "放弃更改",
        Msg::ConfirmQuitTitle => "放弃更改并退出？",
        Msg::ConfirmQuitMessage => "设置中还有未保存的内容。退出 Lexift Next 后，这些更改将丢失。",
        Msg::ConfirmQuit => "放弃并退出",

        // Startup, privacy and user guide
        Msg::HistoryUnavailable => "暂时无法读取记录",
        Msg::HistoryEmpty => "暂无记录",
        Msg::StartupLabel => "登录时启动 Lexift Next",
        Msg::StartupDescription => "在后台运行，通过快捷键或托盘打开面板。",
        Msg::StartupUnavailable => "无法读取 Windows 启动项，请检查权限后重试。",
        Msg::Retry => "重试",
        Msg::HistoryDescription => {
            "本机仅记录执行成功的命令及时间，最多保留 100 条。搜索词、文本和图片不会写入这份记录。"
        }
        Msg::ResetDescription => "重置语言、外观、启动选项、面板偏好和快捷键，保留最近使用记录。",
        Msg::RecentCommands => "最近使用的命令",
        Msg::ClearHistory => "清空记录…",
        Msg::ResetPreferences => "恢复默认设置",
        Msg::ResetPreferencesAction => "恢复默认设置…",
        Msg::GuideBothEntries => "按下快捷键或单击托盘图标。",
        Msg::GuideShortcutOnly => "按下当前快捷键即可打开。",
        Msg::GuideTrayOnly => "单击托盘图标。当前快捷键不可用。",
        Msg::GuideNoEntries => "请先在快捷键页恢复入口。",
        Msg::GuideSearch => "输入命令名称、拼音或首字母搜索。",
        Msg::GuideSelect => "选择命令",
        Msg::GuideSelectDescription => "按向上或向下方向键选择命令。",
        Msg::GuideRun => "执行所选命令",
        Msg::GuideRunDescription => "按 Enter 执行所选命令。",
        Msg::GuideEscape => "清空搜索，再按一次关闭面板",
        Msg::GuideEscapeDescription => "按 Esc 清空搜索。搜索框为空时，按 Esc 关闭面板。",
        Msg::GuideOpenPanel => "打开快捷面板",
        Msg::GuideManageShortcuts => "管理快捷键",
        Msg::GuideCommands => "搜索与执行",
        Msg::GuideTrayMenu => "右键单击托盘图标可打开设置或退出应用。",

        // Command panel preferences
        Msg::RecentLimit => "显示条数",
        Msg::RecentLimitHint => "1–20 条，默认 5 条",
        Msg::ShowRecent => "显示最近使用的命令",
        Msg::ShowRecentHint => "关闭后仍会记录命令使用情况。",
        Msg::ShowRecentSaveFailed => "未能保存显示偏好，已恢复原设置。",
        Msg::RecentLimitHidden => "显示条数尚未保存。重新开启列表即可继续编辑。",
        Msg::RecentLimitInvalid => "请输入 1 到 20 之间的整数。",
        Msg::RecentLimitSaveFailed => "未能保存条数，请重试。",

        // Keyboard shortcuts
        Msg::ShortcutCancelRecording => "取消录制",
        Msg::ShortcutRecordAgain => "重新录制",
        Msg::ShortcutRecord => "录制快捷键",
        Msg::ShortcutCurrent => "当前快捷键",
        Msg::ShortcutInactive => "未启用",
        Msg::ShortcutCandidate => "新快捷键",
        Msg::Apply => "应用",
        Msg::QuitApp => "退出 Lexift Next",
        Msg::ShortcutRecovery => "请恢复至少一个入口，再关闭设置。",
        Msg::ShortcutListening => "按下新的组合键，按 Esc 取消。",
        Msg::SystemTray => "系统托盘",
        Msg::ShortcutConflict => "快捷键已被占用。请录制其他组合，或释放后重试。",
        Msg::ShortcutRegistrationFailed => "无法注册快捷键。请重试或录制其他组合。",
        Msg::TrayRegistrationFailed => "无法添加托盘图标。请重试。",
        Msg::ShortcutSaveFailed => "无法保存快捷键。请检查设置文件的写入权限后重试。",
        Msg::ShortcutUnavailable => "此入口暂时不可用，请稍后重试。",
        Msg::ShortcutReserved => "此组合已被系统保留，请换一个。",
        Msg::ShortcutMissingModifier => "请同时按住 Ctrl 或 Alt。",
        Msg::ShortcutUnsupported => "请使用字母、数字、空格、方向键或功能键。",

        // Application feedback
        Msg::ActionFailed => "无法完成操作，请重试。",
        Msg::HistorySaveFailed => "操作已完成，最近使用记录未保存。",
        Msg::SettingsNewer => "设置文件来自更新版本，已保留原文件。请升级 Lexift Next。",
        Msg::SettingsInvalid => "设置文件格式有误，已保留原文件。",
        Msg::SettingsChanged => "设置文件已更改。请重试。",
        Msg::SettingsSaveFailed => "设置未能保存。请检查文件权限后重试。",
        Msg::StartupReadFailed => "无法读取登录启动项，请检查权限后重试。",
        Msg::ResetHostLost => "设置已重置，请在快捷键页恢复后台入口。",
        Msg::StartupChangeFailed => "无法更改登录启动项，请检查权限后重试。",
        Msg::ResetShortcutOccupied => "Alt+Space 已被占用，原设置已保留。",
        Msg::ResetShortcutUnavailable => "无法注册默认快捷键，原设置已保留。",
        Msg::ResetWriteFailed => "设置未能重置。请检查写入权限后重试。",
        Msg::HistoryClearFailed => "无法清空最近记录，请稍后重试。",
        Msg::OpenLinkFailed => "无法打开链接，请检查默认浏览器后重试。",
        Msg::StartupRollbackFailed => "未能完整恢复登录启动项，请在通用页检查。",
        Msg::HistoryCleared => "最近记录已清空。",
        Msg::DefaultsRestored => "已恢复默认设置。",
        Msg::QueueFull => "请求过多，请稍后再试。",
        Msg::SettingsReadFailed => "无法读取设置，当前使用默认值。原文件已保留。",

        // Language
        Msg::LanguageChanged => "已切换语言",
        Msg::LanguageName => "简体中文",

        // Command panel
        Msg::PanelRecentDescription => "最近使用",
        Msg::PanelRecent => "最近",
        Msg::PanelCommands => "可用命令",
        Msg::PanelNoResultsHint => "没有匹配的命令，试试其他关键词。",
        Msg::PanelNoResults => "没有匹配的命令",
        Msg::PanelClose => "关闭",
        Msg::PanelClearSearch => "清空搜索",
        Msg::PanelSelect => "选择",
        Msg::PanelRun => "执行",
        Msg::PanelSearchPlaceholder => "搜索命令…",
        Msg::PanelSearch => "搜索命令",
    }
}

pub(super) fn recent_count(count: usize) -> String {
    format!("已记录 {count} 条命令", count = count)
}

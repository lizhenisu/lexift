use crate::{CommandId, Intent, OPEN_GUIDE, OPEN_SETTINGS, QUIT, Source, TOGGLE_THEME};
use std::fmt;

/// Static feature metadata. A command applies to the app by default.
/// Use `when` to bind it to one or more content types.
#[derive(Clone, Debug)]
pub struct Command {
    id: CommandId,
    zh: &'static str,
    en: &'static str,
    icon: &'static str,
    aliases: &'static [&'static str],
    shortcut: Option<&'static str>,
    available: fn(Source) -> bool,
    intent: Intent,
}

impl Command {
    pub const fn new(
        id: CommandId,
        zh: &'static str,
        en: &'static str,
        icon: &'static str,
        intent: Intent,
    ) -> Self {
        Self {
            id,
            zh,
            en,
            icon,
            aliases: &[],
            shortcut: None,
            available: |source| source == Source::App,
            intent,
        }
    }

    pub const fn with_aliases(mut self, aliases: &'static [&'static str]) -> Self {
        self.aliases = aliases;
        self
    }

    pub const fn with_shortcut(mut self, shortcut: &'static str) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// A pure capability predicate, checked both for discovery and for execution.
    pub const fn when(mut self, available: fn(Source) -> bool) -> Self {
        self.available = available;
        self
    }

    pub const fn id(&self) -> CommandId {
        self.id
    }
    pub const fn zh(&self) -> &'static str {
        self.zh
    }
    pub const fn en(&self) -> &'static str {
        self.en
    }
    /// Lucide asset name, without the directory or extension.
    pub const fn icon(&self) -> &'static str {
        self.icon
    }
    pub const fn aliases(&self) -> &'static [&'static str] {
        self.aliases
    }
    /// The declared default, independent of actual system registration.
    pub const fn shortcut(&self) -> Option<&'static str> {
        self.shortcut
    }
    pub const fn intent(&self) -> Intent {
        self.intent
    }
    pub fn is_available(&self, source: Source) -> bool {
        (self.available)(source)
    }
}

/// A malformed or duplicate entry cannot shadow an existing handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationError {
    InvalidId,
    IncompleteMetadata,
    DuplicateId,
}

impl fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidId => "invalid command ID",
            Self::IncompleteMetadata => "missing command metadata",
            Self::DuplicateId => "command ID already registered",
        })
    }
}

impl std::error::Error for RegistrationError {}

/// A registry assembled once by the app. Insertion order determines ties in search.
#[derive(Clone, Default, Debug)]
pub struct Catalog {
    entries: Vec<Command>,
}

impl Catalog {
    /// The initial catalog contains only operations wired to the application.
    pub fn builtins() -> Self {
        let mut catalog = Self::default();
        for command in [
            Command::new(
                OPEN_SETTINGS,
                "打开设置…",
                "Open settings…",
                "settings",
                Intent::OpenWindow,
            )
            .with_aliases(&[
                "设置",
                "偏好设置",
                "settings",
                "preferences",
                "options",
                "config",
                "shezhi",
                "sz",
                "pianhaoshezhi",
                "phsz",
                "dakaishezhi",
                "dksz",
            ]),
            Command::new(
                TOGGLE_THEME,
                "切换明暗主题",
                "Toggle light and dark mode",
                "sun-moon",
                Intent::KeepPanel,
            )
            .with_aliases(&[
                "主题",
                "切换主题",
                "外观",
                "深色",
                "浅色",
                "theme",
                "dark",
                "light",
                "zhuti",
                "zt",
                "waiguan",
                "wg",
                "shense",
                "ss",
                "qianse",
                "qs",
                "minganzhuti",
                "mazt",
                "qiehuanzhuti",
                "qhzt",
                "qiehuanminganzhuti",
                "qhmazt",
            ]),
            Command::new(
                OPEN_GUIDE,
                "打开使用指南…",
                "Open user guide…",
                "book-open",
                Intent::OpenWindow,
            )
            .with_aliases(&[
                "使用指南",
                "指南",
                "帮助",
                "用户手册",
                "user guide",
                "guide",
                "help",
                "manual",
                "shiyongzhinan",
                "syzn",
                "dakaishiyongzhinan",
                "dksyzn",
                "zhinan",
                "zn",
                "bangzhu",
                "bz",
                "yonghushouce",
                "yhsc",
            ]),
            Command::new(
                QUIT,
                "退出 Lexift Next",
                "Quit Lexift Next",
                "power",
                Intent::Quit,
            )
            .with_aliases(&[
                "退出",
                "退出应用",
                "quit",
                "exit",
                "tuichu",
                "tc",
                "tuichuyingyong",
                "tcyy",
                "tuichulexiftnext",
                "tcln",
            ]),
        ] {
            catalog.register(command).expect("valid built-in command");
        }
        catalog
    }

    pub fn register(&mut self, entry: Command) -> Result<(), RegistrationError> {
        if !CommandId::is_valid_key(entry.id().as_str()) {
            return Err(RegistrationError::InvalidId);
        }
        if [entry.zh(), entry.en(), entry.icon()]
            .into_iter()
            .chain(entry.aliases().iter().copied())
            .chain(entry.shortcut())
            .any(|s| s.trim().is_empty())
        {
            return Err(RegistrationError::IncompleteMetadata);
        }
        if self.get(entry.id()).is_some() {
            return Err(RegistrationError::DuplicateId);
        }
        self.entries.push(entry);
        Ok(())
    }

    /// Omit unavailable window-scoped commands from one presentation snapshot.
    /// Their stable IDs remain in the original catalog used to load history.
    pub fn filtered(&self, include: impl Fn(CommandId) -> bool) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .filter(|c| include(c.id()))
                .cloned()
                .collect(),
        }
    }

    pub fn get(&self, id: CommandId) -> Option<&Command> {
        self.entries.iter().find(|entry| entry.id() == id)
    }

    /// Resolve a stored key to the registered identity. Removed commands,
    /// aliases and unrecognized strings never become executable commands.
    pub fn resolve(&self, key: &str) -> Option<CommandId> {
        self.entries
            .iter()
            .map(Command::id)
            .find(|id| id.as_str() == key)
    }

    pub fn entries(&self) -> &[Command] {
        &self.entries
    }
}

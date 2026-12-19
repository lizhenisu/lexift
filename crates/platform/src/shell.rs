//! Platform-neutral desktop entry events. The OS implementation owns native
//! handles and samples the input target before any application window opens.

use crate::{Foreground, Monitor, selection::SelectionTarget};

/// The keyboard source and pointer display may belong to different monitors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Invocation {
    source: Option<Foreground>,
    cursor: Option<(i32, i32)>,
    monitor: Option<Monitor>,
    selection: Option<SelectionTarget>,
}

impl Invocation {
    pub fn capture() -> Self {
        let source = Foreground::capture();
        let cursor = Monitor::cursor_position().ok();
        Self {
            source,
            cursor,
            monitor: cursor.and_then(|(x, y)| Monitor::at_point(x, y).ok()),
            selection: source.and_then(SelectionTarget::capture),
        }
    }

    pub fn source(self) -> Option<Foreground> {
        self.source
    }
    /// One physical pointer sample shared with the monitor lookup.
    pub fn cursor(self) -> Option<(i32, i32)> {
        self.cursor
    }
    pub fn monitor(self) -> Option<Monitor> {
        self.monitor
    }
    pub fn selection(self) -> Option<SelectionTarget> {
        self.selection
    }
}

/// One Explorer request. Stale identities may neither run an action nor
/// restore focus after a later notification supersedes this request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrayMenuRequest {
    pub(crate) ticket: u64,
    pub(crate) anchor: (i32, i32),
    pub(crate) keyboard: bool,
    pub(crate) invocation: Invocation,
}

impl TrayMenuRequest {
    pub fn anchor(self) -> (i32, i32) {
        self.anchor
    }
    pub fn keyboard(self) -> bool {
        self.keyboard
    }
    pub fn invocation(self) -> Invocation {
        let (x, y) = self.anchor;
        Invocation {
            cursor: Some((x, y)),
            monitor: Monitor::at_point(x, y).ok().or(self.invocation.monitor),
            ..self.invocation
        }
    }
}

/// The shell sends intent, leaving command execution and history to the app.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShellEvent {
    TogglePanel(Invocation),
    OpenPanel(Invocation),
    TrayMenu(TrayMenuRequest),
    OpenSettings,
    OpenGuide,
    Command(&'static str),
    Quit,
    StatusChanged(ShellStatus),
}

/// Independent entry points. None means the corresponding registration is live.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShellStatus {
    pub(crate) tray: Option<u32>,
    pub(crate) hotkey: Option<u32>,
}

impl ShellStatus {
    pub fn tray_error(self) -> Option<u32> {
        self.tray
    }
    pub fn hotkey_error(self) -> Option<u32> {
        self.hotkey
    }
    pub fn hotkey_conflict(self) -> bool {
        self.hotkey == Some(1409)
    }
}

/// The app supplies localized labels from the same catalog as the panel.
/// Omit the guide until it has a destination.
#[derive(Clone)]
pub struct TrayLabels {
    pub(crate) app_menu: bool,
    pub(crate) panel: String,
    pub(crate) settings: String,
    pub(crate) guide: Option<String>,
    pub(crate) actions: Vec<(&'static str, String)>,
    pub(crate) quit: String,
}

impl TrayLabels {
    pub fn new(panel: &str, settings: &str, quit: &str) -> Self {
        Self {
            app_menu: false,
            panel: panel.to_owned(),
            settings: settings.to_owned(),
            guide: None,
            actions: Vec::new(),
            quit: quit.to_owned(),
        }
    }

    pub fn with_action(mut self, key: &'static str, label: &str) -> Self {
        if !key.is_empty()
            && !label.trim().is_empty()
            && !label.contains('\0')
            && self.actions.len() < 32
            && !self.actions.iter().any(|(id, _)| *id == key)
        {
            self.actions.push((key, label.replace('&', "&&")));
        }
        self
    }

    /// Route context menus through the application after it is ready.
    /// The standalone shell retains its native recovery path.
    pub fn with_app_menu(mut self) -> Self {
        self.app_menu = true;
        self
    }

    pub fn with_guide(mut self, guide: &str) -> Self {
        self.guide = Some(guide.to_owned());
        self
    }
}

/// An embedded application resource. The shell retains one native icon while
/// registered. Its input data is never written to a temporary file.
pub struct TrayIcon(pub(crate) Image);

pub(crate) enum Image {
    Ico(&'static [u8]),
    Rgba { size: u32, pixels: Vec<u8> },
}

impl TrayIcon {
    /// A trusted multi-resolution .ico bundled with the executable.
    pub const fn ico(bytes: &'static [u8]) -> Self {
        Self(Image::Ico(bytes))
    }

    /// An unpremultiplied square RGBA bitmap, rows ordered top to bottom.
    pub fn rgba(size: u32, pixels: Vec<u8>) -> Self {
        Self(Image::Rgba { size, pixels })
    }
}

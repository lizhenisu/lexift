//! Keep capability failures explicit until a native adapter exists.

use std::{
    convert::Infallible,
    io::{Error, ErrorKind, Result},
    marker::PhantomData,
    path::PathBuf,
};

use raw_window_handle::HasWindowHandle;

use crate::{Monitor, Rect, ShellEvent, ShellStatus, TrayIcon, TrayLabels, WindowRole};

pub mod pictures {
    use super::*;
    pub struct RecordingPin(Infallible);
    impl RecordingPin {
        pub fn inspect(_: &NativeWindow<'_>, _: bool) -> Result<Self> {
            unsupported()
        }
        pub fn reveal(&self, _: &NativeWindow<'_>) -> Result<()> {
            match self.0 {}
        }
        pub fn verify(&self, _: &NativeWindow<'_>) -> Result<()> {
            match self.0 {}
        }
        pub fn retire(&self, _: &NativeWindow<'_>) -> Result<()> {
            match self.0 {}
        }
    }
    pub fn apply(
        _: &NativeWindow<'_>,
        _: Rect,
        _: bool,
        _: bool,
        _: bool,
        _: bool,
        _: bool,
    ) -> Result<()> {
        Err(ErrorKind::Unsupported.into())
    }
}

pub fn flush_compositor() -> Result<()> {
    Err(ErrorKind::Unsupported.into())
}
pub fn retire_accessibility() {}

pub(crate) fn open_link(_: crate::ProjectLink) -> Result<()> {
    Err(ErrorKind::Unsupported.into())
}

#[derive(Clone)]
pub struct Startup(Infallible);

impl Startup {
    pub fn current() -> Result<Self> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn enabled(&self) -> Result<bool> {
        match self.0 {}
    }

    pub fn set_enabled(&self, _: bool) -> Result<()> {
        match self.0 {}
    }

    #[cfg(feature = "native-tests")]
    pub fn for_test(_: &str) -> Result<Self> {
        Err(ErrorKind::Unsupported.into())
    }

    #[cfg(feature = "native-tests")]
    pub fn cleanup_test(&self) -> Result<()> {
        match self.0 {}
    }

    #[cfg(feature = "native-tests")]
    pub fn with_write_failure_for_test(self) -> Self {
        match self.0 {}
    }
}

pub fn release_idle_pages() -> Result<()> {
    Err(ErrorKind::Unsupported.into())
}

pub(crate) mod credentials {
    use crate::{CredentialError, Secret, ServiceKey};

    pub(crate) fn read(_: &ServiceKey) -> Result<Option<Secret>, CredentialError> {
        Err(CredentialError::Unavailable)
    }

    pub(crate) fn write(_: &ServiceKey, _: &Secret) -> Result<(), CredentialError> {
        Err(CredentialError::Unavailable)
    }

    pub(crate) fn delete(_: &ServiceKey) -> Result<bool, CredentialError> {
        Err(CredentialError::Unavailable)
    }
}

fn unsupported<T>() -> Result<T> {
    Err(Error::new(
        ErrorKind::Unsupported,
        "native windows unavailable",
    ))
}

pub fn enable_per_monitor_dpi() -> Result<()> {
    unsupported()
}

pub fn data_directory() -> Result<PathBuf> {
    unsupported()
}

pub struct Instance(Infallible);

impl Instance {
    pub fn acquire() -> Result<Option<Self>> {
        unsupported()
    }
    #[cfg(feature = "native-tests")]
    pub fn for_test(_: &str) -> Result<Option<Self>> {
        unsupported()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shortcut(Infallible);

impl Shortcut {
    pub fn new(_: bool, _: bool, _: bool, _: bool, _: &str) -> Result<Self> {
        unsupported()
    }
}

#[derive(Clone)]
pub struct NativeShell(Infallible);

impl NativeShell {
    pub fn start(_: Shortcut, _: TrayLabels, _: TrayIcon) -> Result<Self> {
        unsupported()
    }
    #[cfg(feature = "native-tests")]
    pub fn start_for_test(_: Shortcut, _: TrayLabels, _: TrayIcon, _: bool) -> Result<Self> {
        unsupported()
    }
    pub fn status(&self) -> ShellStatus {
        match self.0 {}
    }
    pub fn events(&self) -> async_channel::Receiver<ShellEvent> {
        match self.0 {}
    }
    pub async fn retry(&self) -> Result<ShellStatus> {
        match self.0 {}
    }
    pub fn menu_is_current(&self, _: crate::TrayMenuRequest) -> bool {
        match self.0 {}
    }
    pub async fn return_menu_focus(&self, _: crate::TrayMenuRequest, _: Foreground) -> Result<()> {
        match self.0 {}
    }
    pub async fn fallback_menu(&self, _: crate::TrayMenuRequest) -> Result<()> {
        match self.0 {}
    }
    pub async fn set_labels(&self, _: TrayLabels) -> Result<ShellStatus> {
        match self.0 {}
    }
    pub async fn begin_rebind(&self, _: Shortcut) -> Result<PendingHotkey> {
        match self.0 {}
    }
    pub fn shutdown(&self) {
        match self.0 {}
    }
}

pub struct PendingHotkey(Infallible);
impl PendingHotkey {
    pub async fn commit(self) -> Result<ShellStatus> {
        match self.0 {}
    }
    pub async fn rollback(self) -> Result<ShellStatus> {
        match self.0 {}
    }
}

impl Monitor {
    pub(crate) fn cursor_position() -> Result<(i32, i32)> {
        unsupported()
    }
    pub fn at_point(_: i32, _: i32) -> Result<Self> {
        unsupported()
    }
    pub fn at_cursor() -> Result<Self> {
        unsupported()
    }
    pub fn all() -> Result<Vec<Self>> {
        unsupported()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Foreground(Infallible);

pub struct SourceFocus(Infallible);
impl SourceFocus {
    pub fn watch(_: isize) -> Result<Self> {
        unsupported()
    }
    pub fn events(&self) -> async_channel::Receiver<()> {
        match self.0 {}
    }
    pub fn returned_topmost(&self) -> bool {
        match self.0 {}
    }
}

impl Foreground {
    pub fn covered_pins(self, _: &[Self]) -> Vec<usize> {
        match self.0 {}
    }
    pub fn of_window(_: &NativeWindow<'_>) -> Option<Self> {
        None
    }
    pub fn capture() -> Option<Self> {
        None
    }
    pub fn restore_if_owned(self, _: &NativeWindow<'_>) -> Result<bool> {
        match self.0 {}
    }
}

pub struct NativeWindow<'a>(Infallible, PhantomData<&'a ()>);
pub struct DismissWatcher(Infallible);
impl DismissWatcher {
    pub fn opacity(&self) -> async_channel::Receiver<u8> {
        match self.0 {}
    }
    pub fn events(&self) -> async_channel::Receiver<crate::DismissReason> {
        match self.0 {}
    }
}

impl<'a> NativeWindow<'a> {
    pub fn watch_dismissal(&self) -> Result<DismissWatcher> {
        match self.0 {}
    }
    pub fn from_window(_: &'a (impl HasWindowHandle + ?Sized)) -> Result<Self> {
        unsupported()
    }
    pub fn prepare(_: &'a (impl HasWindowHandle + ?Sized), _: WindowRole) -> Result<Self> {
        unsupported()
    }
    pub fn drag_cancelled(&self) -> bool {
        match self.0 {}
    }
    pub fn begin_recording_drag(&self) -> Result<()> {
        match self.0 {}
    }
    pub fn recording_token(&self) -> isize {
        match self.0 {}
    }
    pub fn hide_auxiliary(&self) -> Result<()> {
        Err(ErrorKind::Unsupported.into())
    }
    pub fn reveal_passive(&self) -> Result<()> {
        match self.0 {}
    }
    pub fn show(&self) -> Result<()> {
        match self.0 {}
    }
    pub fn configure_translation(&self, _: u32, _: u32) -> Result<()> {
        match self.0 {}
    }
    pub fn configure_history(&self, _: u32, _: u32) -> Result<()> {
        match self.0 {}
    }
    pub fn set_history_pinned(&self, _: bool) -> Result<()> {
        match self.0 {}
    }
    pub fn set_topmost(&self, _: bool) -> Result<()> {
        match self.0 {}
    }
    pub fn activate_for_edit(&self) -> Result<()> {
        match self.0 {}
    }
    pub fn start_drag(&self) -> Result<()> {
        match self.0 {}
    }
    pub fn place(&self, _: Rect) -> Result<()> {
        match self.0 {}
    }
    pub fn bounds(&self) -> Result<Rect> {
        match self.0 {}
    }
    pub fn dpi(&self) -> Result<u32> {
        match self.0 {}
    }
    pub fn step_pointer(&self, _: i32, _: i32) -> Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn is_foreground(&self) -> bool {
        match self.0 {}
    }
    pub fn excluded_from_capture(&self) -> bool {
        match self.0 {}
    }
    pub fn holding_primary(&self) -> bool {
        match self.0 {}
    }
    pub fn set_capture_exclusion(&self, _: bool) -> Result<()> {
        match self.0 {}
    }
    pub fn set_passthrough(&self, _: bool) -> Result<()> {
        match self.0 {}
    }
}

//! Keep capability failures explicit until a native adapter exists.

use std::{
    convert::Infallible,
    io::{Error, ErrorKind, Result},
    marker::PhantomData,
    path::PathBuf,
};

use raw_window_handle::HasWindowHandle;

use crate::{Monitor, Rect, ShellEvent, ShellStatus, TrayIcon, TrayLabels, WindowRole};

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
    pub fn at_cursor() -> Result<Self> {
        unsupported()
    }
    pub fn all() -> Result<Vec<Self>> {
        unsupported()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Foreground(Infallible);

impl Foreground {
    pub fn capture() -> Option<Self> {
        None
    }
    pub fn restore_if_owned(self, _: &NativeWindow<'_>) -> Result<bool> {
        match self.0 {}
    }
}

pub struct NativeWindow<'a>(Infallible, PhantomData<&'a ()>);

impl<'a> NativeWindow<'a> {
    pub fn from_window(_: &'a (impl HasWindowHandle + ?Sized)) -> Result<Self> {
        unsupported()
    }
    pub fn prepare(_: &'a (impl HasWindowHandle + ?Sized), _: WindowRole) -> Result<Self> {
        unsupported()
    }
    pub fn show(&self) -> Result<()> {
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
    pub fn is_foreground(&self) -> bool {
        match self.0 {}
    }
    pub fn set_capture_exclusion(&self, _: bool) -> Result<()> {
        match self.0 {}
    }
    pub fn set_passthrough(&self, _: bool) -> Result<()> {
        match self.0 {}
    }
}

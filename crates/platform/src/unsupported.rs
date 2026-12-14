//! Keep capability failures explicit until a native adapter exists.

use std::{
    convert::Infallible,
    io::{Error, ErrorKind, Result},
    marker::PhantomData,
};

use raw_window_handle::HasWindowHandle;

use crate::{Monitor, Rect, WindowRole};

fn unsupported<T>() -> Result<T> {
    Err(Error::new(
        ErrorKind::Unsupported,
        "native windows unavailable",
    ))
}

pub fn enable_per_monitor_dpi() -> Result<()> {
    unsupported()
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

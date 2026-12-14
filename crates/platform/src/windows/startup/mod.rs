//! Per-user login startup for the current executable. No write is performed
//! during construction or state queries. The registry is the source of truth.

mod registry;
#[cfg(test)]
mod tests;

use std::{
    io::{Error, ErrorKind, Result},
    os::windows::ffi::OsStrExt,
    path::Path,
};

use registry::{Key, Registration, transact};

const USER_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const MAX_COMMAND: usize = 260;

#[derive(Clone)]
enum Scope {
    CurrentUser,
    #[cfg(any(test, feature = "native-tests"))]
    Test(String),
}

/// Only an exact match for the quoted current executable and background
/// argument is owned. Migrations need the installer's known previous path.
#[derive(Clone)]
pub struct Startup {
    scope: Scope,
    command: Vec<u16>,
    #[cfg(feature = "native-tests")]
    deny_write: bool,
}

impl Startup {
    pub fn current() -> Result<Self> {
        Self::new(Scope::CurrentUser)
    }

    fn new(scope: Scope) -> Result<Self> {
        Ok(Self {
            scope,
            command: command(&std::env::current_exe()?)?,
            #[cfg(feature = "native-tests")]
            deny_write: false,
        })
    }

    fn path(&self) -> Vec<u16> {
        match &self.scope {
            Scope::CurrentUser => wide(USER_RUN),
            #[cfg(any(test, feature = "native-tests"))]
            Scope::Test(id) => wide(&format!(r"Software\LexiftNext\Tests\{id}\Run")),
        }
    }

    /// A same-named registration owned by another command is not enabled.
    pub fn enabled(&self) -> Result<bool> {
        let Some(key) = Key::read_only(&self.path())? else {
            return Ok(false);
        };
        Ok(key.registration(&self.command)? == Registration::Ours)
    }

    /// Compare and mutate the one value in the same Windows transaction.
    /// An unexpected type, malformed string or different command is preserved.
    pub fn set_enabled(&self, enabled: bool) -> Result<()> {
        #[cfg(feature = "native-tests")]
        if self.deny_write && matches!(self.scope, Scope::CurrentUser) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let path = self.path();
        transact(|tx| {
            let Some(key) = tx.open(&path, enabled)? else {
                return Ok(());
            };
            match (key.registration(&self.command)?, enabled) {
                (Registration::Other, _) => return Err(ErrorKind::AlreadyExists.into()),
                (Registration::Ours, false) => key.delete()?,
                (Registration::Missing, true) => key.write(&self.command)?,
                _ => return Ok(()),
            }
            // On an isolated test path, fail *after* staging a real change
            // to exercise the same rollback path as a failed OS operation.
            #[cfg(feature = "native-tests")]
            if self.deny_write {
                return Err(ErrorKind::PermissionDenied.into());
            }
            Ok(())
        })
    }

    #[cfg(any(test, feature = "native-tests"))]
    pub fn for_test(id: &str) -> Result<Self> {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        Self::new(Scope::Test(id.to_owned()))
    }

    #[cfg(feature = "native-tests")]
    pub fn with_write_failure_for_test(mut self) -> Self {
        self.deny_write = true;
        self
    }

    /// Retire only the matching test registration and empty fixture keys.
    /// Never remove shared ancestors or recurse into unknown data.
    #[cfg(feature = "native-tests")]
    pub fn cleanup_test(&self) -> Result<()> {
        let Scope::Test(id) = &self.scope else {
            return Err(ErrorKind::PermissionDenied.into());
        };
        let path = self.path();
        let parent = wide(&format!(r"Software\LexiftNext\Tests\{id}"));
        transact(|tx| {
            if let Some(key) = tx.open(&path, false)? {
                match key.registration(&self.command)? {
                    Registration::Ours => key.delete()?,
                    Registration::Other => return Err(ErrorKind::AlreadyExists.into()),
                    Registration::Missing => {}
                }
                drop(key);
                tx.delete_empty(&path)?;
            }
            tx.delete_empty(&parent)
        })
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn command(executable: &Path) -> Result<Vec<u16>> {
    if !executable.is_absolute() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut value = Vec::with_capacity(MAX_COMMAND + 1);
    value.push(b'"' as u16);
    for unit in executable.as_os_str().encode_wide() {
        if unit == 0 || unit == b'"' as u16 || value.len() >= MAX_COMMAND {
            return Err(ErrorKind::InvalidInput.into());
        }
        value.push(unit);
    }
    value.extend("\" --background".encode_utf16());
    if value.len() > MAX_COMMAND {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "login command exceeds Windows Run limit",
        ));
    }
    value.push(0);
    Ok(value)
}

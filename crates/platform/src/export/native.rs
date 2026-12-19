use super::{Destination, Error, SaveOwner};
#[cfg(feature = "native-tests")]
use std::path::Path;
use std::{
    fs::File,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
mod dialog;
mod file;
pub(super) use dialog::Dialog;
pub use file::{Commit, FileIdentity, Staging, update_document};

pub(super) struct Selection {
    owner: SaveOwner,
    target: file::Target,
    _scope: Scope,
}
impl Selection {
    pub(super) fn write(self, bytes: &[u8]) -> Result<(), Error> {
        self.target
            .publish(bytes, &self.owner.cancel, || alive(&self.owner))
    }
}

fn alive(owner: &SaveOwner) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };
    let (window, process, thread) = owner.panel.identity();
    let mut pid = 0;
    // SAFETY: The borrowed original handle is checked at each use.
    unsafe {
        GetWindowThreadProcessId(window as _, &mut pid) == thread
            && pid == process
            && process == std::process::id()
            && IsWindowVisible(window as _) != 0
            && IsIconic(window as _) == 0
    }
}

#[cfg(feature = "native-tests")]
pub(super) fn restricted(mut owner: SaveOwner, id: &str) -> Result<SaveOwner, Error> {
    if id.len() < 32
        || id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        || !id.bytes().rev().take(32).all(|c| c.is_ascii_hexdigit())
    {
        return Err(Error::Permission);
    }
    owner.directory = Some(PathBuf::from(id));
    Ok(owner)
}

struct Scope {
    directory: Option<PathBuf>,
    _guards: Vec<File>,
}

impl Scope {
    fn new(_owner: &SaveOwner) -> Result<Self, Error> {
        #[cfg(feature = "native-tests")]
        if let Some(id) = &_owner.directory {
            let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(Path::parent)
                .ok_or(Error::Permission)?;
            let mut path = workspace.to_path_buf();
            let mut guards = Vec::new();
            for component in [
                Path::new("target"),
                Path::new("m6"),
                Path::new("export"),
                id,
            ] {
                path.push(component);
                if let Err(error) = std::fs::create_dir(&path)
                    && error.kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(Error::Permission);
                }
                guards.push(file::pin_directory(&path)?);
            }
            return Ok(Self {
                directory: Some(path),
                _guards: guards,
            });
        }
        Ok(Self {
            directory: None,
            _guards: Vec::new(),
        })
    }
}

struct Running;
static ACTIVE: AtomicBool = AtomicBool::new(false);
impl Drop for Running {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
    }
}

pub(super) fn choose(owner: SaveOwner, chinese: bool) -> Result<Option<Destination>, Error> {
    if ACTIVE.swap(true, Ordering::AcqRel) {
        return Err(Error::Unavailable);
    }
    let _active = Running;
    // GPUI's worker pool can already be MTA. Only this short-lived thread
    // owns the STA dialog. No apartment-bound interface crosses the join.
    std::thread::Builder::new()
        .name("lexift-save".into())
        .spawn(move || dialog::choose(owner, chinese))
        .map_err(|_| Error::Unavailable)?
        .join()
        .map_err(|_| Error::Unavailable)?
}

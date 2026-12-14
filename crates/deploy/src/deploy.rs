//! The installer extracts the payload and this helper into one private temp
//! directory. No deployment path, command or user data is printed.
use crate::{
    files::{self, Changes},
    registry::{self, Key, Tx},
    shell::{self, Folders},
};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const PRODUCT: &str = "com.lexift.next";
const EXE: &str = "lexift-next.exe";
const REMOVE: &str = "Uninstall.exe";
const PROGRAM: [(&str, &str); 4] = [
    (EXE, "BinarySHA256"),
    (REMOVE, "UninstallerSHA256"),
    ("LICENSE.txt", "LicenseSHA256"),
    ("THIRD-PARTY-NOTICES.txt", "NoticesSHA256"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Failure {
    Busy = 10,
    Location,
    Foreign,
    Downgrade,
    Write,
    Registry,
    Link,
    Invalid,
}

pub(super) type Result<T> = std::result::Result<T, Failure>;

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Write
    }
}

fn check_directory(root: &Path, folders: &Folders) -> Result<()> {
    if !files::valid_root(root)
        || root.components().any(|c| {
            c.as_os_str().eq_ignore_ascii_case("Lexift")
                || c.as_os_str().eq_ignore_ascii_case("LexiftNext")
        })
        || root.starts_with(folders.local.join("LexiftNext"))
    {
        return Err(Failure::Location);
    }
    Ok(())
}

struct Previous {
    root: PathBuf,
    keys: Key,
    version: String,
}

impl Previous {
    fn read(tx: &Tx, folders: &Folders) -> Result<Option<Self>> {
        let Some(keys) = tx.open(registry::PRODUCT, false)? else {
            return Ok(None);
        };
        if keys.required("InstallId")? != PRODUCT || keys.required("DisplayName")? != "Lexift Next"
        {
            return Err(Failure::Foreign);
        }
        let root = PathBuf::from(keys.required("InstallLocation")?);
        check_directory(&root, folders)?;
        if keys.required("UninstallString")? != quoted(&root.join(REMOVE))? {
            return Err(Failure::Foreign);
        }
        let version = keys.required("DisplayVersion")?;
        Ok(Some(Self {
            root,
            keys,
            version,
        }))
    }
}

fn quoted(value: &Path) -> Result<String> {
    Ok(format!("\"{}\"", value.to_str().ok_or(Failure::Location)?))
}

fn command(root: &Path) -> Result<String> {
    Ok(format!("{} --background", quoted(&root.join(EXE))?))
}

fn update_link(
    changes: &mut Changes,
    previous: Option<&Previous>,
    field: &str,
    target: Option<&Path>,
    path: &Path,
    choice: &str,
) -> Result<String> {
    let old = previous
        .map(|p| p.keys.required(field))
        .transpose()?
        .filter(|h| !h.is_empty());
    let exists = files::exists(path)?;
    let desired = target.is_some()
        && match choice {
            "yes" => true,
            "no" => false,
            "keep" => old.is_some() && exists,
            _ => return Err(Failure::Invalid),
        };
    if desired && let Some(executable) = target {
        return changes.stage(path, old.filter(|_| exists), |out| {
            shell::link(executable, out)
        });
    }
    if exists && let Some(old) = old {
        changes.retire(path, old)?;
    }
    Ok(String::new())
}

struct NewFolder(Option<PathBuf>);
impl Drop for NewFolder {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = fs::remove_dir(dir);
        }
    }
}

fn install(root: &Path, desktop: &str, source: &Path, folders: &Folders) -> Result<()> {
    check_directory(root, folders)?;
    let tx = Tx::new()?;
    let previous = Previous::read(&tx, folders)?;
    if let Some(old) = &previous
        && !crate::permits(&old.version, VERSION)
    {
        return Err(Failure::Downgrade);
    }
    let same = previous
        .as_ref()
        .is_some_and(|p| p.root.as_os_str().eq_ignore_ascii_case(root.as_os_str()));
    let parent = root.parent().ok_or(Failure::Location)?;
    if parent == folders.local.join("Programs") && !files::exists(parent)? {
        fs::create_dir(parent)?;
    }
    let _parents = files::pin(parent)?;
    let mut created = NewFolder(None);
    if !same {
        if files::exists(root)? {
            if fs::read_dir(root)?.next().is_some() {
                return Err(Failure::Foreign);
            }
        } else {
            fs::create_dir(root)?;
            created.0 = Some(root.to_owned());
        }
    }
    let _payload = files::pin(source)?;
    let _root = files::pin(root)?;
    let mut changes = Changes::default();
    let mut hashes = Vec::new();
    let mut size = 0u64;
    for (name, field) in PROGRAM {
        let from = source.join(name);
        let src = files::digest(&from)?;
        let len = fs::metadata(&from)?.len();
        if len == 0 {
            return Err(Failure::Invalid);
        }
        size += len;
        let old = previous
            .as_ref()
            .map(|p| p.keys.required(field))
            .transpose()?;
        let saved = changes.stage(&root.join(name), old.clone().filter(|_| same), |out| {
            files::copy(&from, out)
        })?;
        if saved != src {
            return Err(Failure::Write);
        }
        if !same && let (Some(prior), Some(sha)) = (&previous, old) {
            changes.retire(&prior.root.join(name), sha)?;
        }
        hashes.push((field, saved));
    }
    let app = root.join(EXE);
    for (field, path, choice) in [
        ("MenuSHA256", &folders.menu, "yes"),
        ("DesktopSHA256", &folders.desktop, desktop),
    ] {
        let hash = update_link(
            &mut changes,
            previous.as_ref(),
            field,
            Some(&app),
            path,
            choice,
        )?;
        hashes.push((field, hash));
    }
    if let Some(prior) = &previous {
        tx.migrate_run(&command(&prior.root)?, Some(&command(root)?))?;
    }
    let prior = previous.map(|p| p.root);
    {
        let key = tx.open(registry::PRODUCT, true)?.ok_or(Failure::Registry)?;
        let remove = quoted(&root.join(REMOVE))?;
        for (field, value) in [
            ("InstallId", PRODUCT),
            ("DisplayName", "Lexift Next"),
            ("Publisher", "Lexift"),
            ("DisplayVersion", VERSION),
            ("InstallLocation", root.to_str().ok_or(Failure::Location)?),
            ("DisplayIcon", app.to_str().ok_or(Failure::Location)?),
            ("UninstallString", &remove),
            ("QuietUninstallString", &format!("{remove} /S")),
            ("URLInfoAbout", "https://github.com/lizhenisu/lexift"),
        ] {
            key.text(field, value)?;
        }
        for (name, value) in hashes {
            key.text(name, &value)?;
        }
        key.number("NoModify", 1)?;
        key.number("NoRepair", 1)?;
        key.number("EstimatedSize", size.div_ceil(1024) as u32)?;
    }
    changes.commit(|| tx.commit())?;
    created.0 = None;
    if !same && let Some(old) = prior {
        let _ = fs::remove_dir(old);
    }
    Ok(())
}

fn remove(root: &Path, purge: bool, folders: &Folders) -> Result<()> {
    let tx = Tx::new()?;
    let old = Previous::read(&tx, folders)?.ok_or(Failure::Foreign)?;
    if old.version != VERSION || old.root != root {
        return Err(Failure::Foreign);
    }
    let mut changes = Changes::default();
    for (name, field) in PROGRAM {
        let path = root.join(name);
        if files::exists(&path)? {
            changes.retire(&path, old.keys.required(field)?)?;
        }
    }
    for (field, path) in [
        ("MenuSHA256", &folders.menu),
        ("DesktopSHA256", &folders.desktop),
    ] {
        update_link(&mut changes, Some(&old), field, None, path, "no")?;
    }
    // Explicit opt-in only. Unknown files, subdirectories and all legacy
    // paths survive even a full removal request.
    let data = folders.local.join("LexiftNext");
    if purge && files::exists(&data)? {
        let _data = files::pin(&data)?;
        for name in [
            "config.toml",
            "recent.sqlite3",
            "recent.sqlite3-wal",
            "recent.sqlite3-shm",
        ] {
            let path = data.join(name);
            if files::exists(&path)? {
                changes.retire(&path, files::digest(&path)?)?;
            }
        }
    }
    drop(old);
    tx.migrate_run(&command(root)?, None)?;
    tx.delete(registry::PRODUCT)?;
    changes.commit(|| tx.commit())?;
    let _ = fs::remove_dir(root);
    if purge {
        let _ = fs::remove_dir(data);
    }
    Ok(())
}

pub(super) fn run() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let [operation, root, choice] = args.as_slice() else {
        return Err(Failure::Invalid);
    };
    let _exclusive = shell::exclusive()?;
    let _com = shell::Apartment::enter()?;
    let folders = Folders::current()?;
    let root = Path::new(root);
    match (operation.to_str(), choice.to_str()) {
        (Some("install"), Some(option @ ("yes" | "no" | "keep"))) => {
            let here = env::current_exe()?;
            let payload = here.parent().ok_or(Failure::Invalid)?.join("payload");
            install(root, option, &payload, &folders)
        }
        (Some("remove"), Some(option @ ("purge" | "keep"))) => {
            remove(root, option == "purge", &folders)
        }
        _ => Err(Failure::Invalid),
    }
}

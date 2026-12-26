use super::*;

mod contention;
mod recovery;

fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    File::create_new(path)?.write_all(bytes)?;
    Ok(())
}

fn write(staged: &Staging<'_>, bytes: &[u8]) -> Result<()> {
    staged.writer()?.write_all(bytes)?;
    Ok(())
}

fn fixture() -> Result<tempfile::TempDir> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or(Failure::Location)?
        .join("target");
    let _pins = pin(&target)?;
    Ok(tempfile::Builder::new()
        .prefix("deploy-case-")
        .tempdir_in(target)?)
}

#[test]
fn install_uses_an_unambiguous_local_leaf() {
    assert!(valid_root(Path::new(r"C:\应用程序\Lexift Next")));
    for path in [
        r"\\server\share\Lexift Next",
        r"\\?\C:\apps\Lexift Next",
        r"C:\Lexift",
        r"C:\",
        r"Lexift Next",
        r"C:\x\..\Lexift Next",
        r"C:\x.\Lexift Next",
        r"C:\x:ads\Lexift Next",
        r"C:\Lexift Next\data",
    ] {
        assert!(!valid_root(Path::new(path)), "{path}");
    }
}

#[test]
fn registry_failure_rolls_back_removal_and_multiple_replacements() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let app = folder.path().join("app.exe");
    let newer = folder.path().join("extra.txt");
    let shortcut = folder.path().join("app.lnk");
    put(&app, b"prior")?;
    put(&shortcut, b"previous link")?;
    let mut changes = Changes::default();
    changes.stage(&app, Some(digest(&app)?), |p| write(p, b"new"))?;
    changes.stage(&newer, None, |p| write(p, b"extra"))?;
    changes.retire(&shortcut, digest(&shortcut)?)?;
    assert_eq!(
        changes.commit(|| {
            assert_eq!(fs::read(&app)?, b"new");
            assert_eq!(fs::read(&newer)?, b"extra");
            assert!(!exists(&shortcut)?);
            Err(Failure::Registry)
        }),
        Err(Failure::Registry)
    );
    assert_eq!(fs::read(&app)?, b"prior");
    assert_eq!(fs::read(&shortcut)?, b"previous link");
    assert_eq!(fs::read_dir(folder.path())?.count(), 2);
    Ok(())
}

#[test]
fn replacement_does_not_clobber_changes_since_preflight() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let app = folder.path().join("app.exe");
    let existing = folder.path().join("other.txt");
    put(&existing, b"user")?;
    let mut changes = Changes::default();
    changes.stage(&app, None, |p| write(p, b"new"))?;
    changes.stage(&existing, Some(digest(&existing)?), |p| {
        write(p, b"upgraded")
    })?;
    fs::write(&existing, b"changed after last check")?;
    assert_eq!(
        changes.commit(|| panic!("must not register")),
        Err(Failure::Foreign)
    );
    assert!(!exists(&app)?);
    assert_eq!(fs::read(&existing)?, b"changed after last check");
    assert_eq!(fs::read_dir(folder.path())?.count(), 1);
    Ok(())
}

#[test]
fn simultaneous_file_creation_preserves_newer_owner() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("first.lnk");
    let mut changes = Changes::default();
    changes.stage(&path, None, |p| write(p, b"intended"))?;
    put(&path, b"intervening owner")?;
    assert!(
        changes
            .commit(|| panic!("no registration on collision"))
            .is_err()
    );
    assert_eq!(fs::read(&path)?, b"intervening owner");
    assert_eq!(fs::read_dir(folder.path())?.count(), 1);
    Ok(())
}

#[test]
fn locked_upgrade_keeps_the_installed_program_usable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let app = dir.path().join("program.exe");
    put(&app, b"prior")?;
    let mut changes = Changes::default();
    changes.stage(&app, Some(digest(&app)?), |p| write(p, b"attempt"))?;
    let held = open(&app)?;
    assert!(changes.commit(|| panic!("locked")).is_err());
    drop(held);
    assert_eq!(fs::read(&app)?, b"prior");
    let mut changes = Changes::default();
    changes.stage(&app, Some(digest(&app)?), |p| write(p, b"upgrade"))?;
    changes.commit(|| Ok(()))?;
    assert_eq!(fs::read(&app)?, b"upgrade");
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

#[test]
fn unknown_files_survive_and_mismatched_hashes_stop_removal() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let mine = folder.path().join("program.exe");
    let unknown = folder.path().join("note");
    put(&mine, b"ours")?;
    put(&unknown, b"keep")?;
    let mut changes = Changes::default();
    assert_eq!(
        changes.retire(&mine, digest(&unknown)?),
        Err(Failure::Foreign)
    );
    assert_eq!(
        changes.stage(&unknown, None, |_| panic!("foreign file")),
        Err(Failure::Foreign)
    );
    changes.retire(&mine, digest(&mine)?)?;
    changes.commit(|| Ok(()))?;
    assert_eq!(fs::read(&unknown)?, b"keep");
    assert_eq!(fs::read_dir(folder.path())?.count(), 1);
    Ok(())
}

#[test]
fn directory_lease_keeps_the_exact_installation_and_its_parent_in_place() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let parent = temp.path().join("programs");
    let live = parent.join("Lexift Next");
    let moved = temp.path().join("moved");
    fs::create_dir_all(&live)?;
    let guard = pin(&live)?;
    assert!(fs::rename(&live, &moved).is_err(), "installation moved");
    assert!(fs::rename(&parent, &moved).is_err(), "parent moved");
    drop(guard);
    fs::rename(&live, &moved)?;
    Ok(())
}

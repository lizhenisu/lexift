use super::*;

#[test]
fn partial_write_never_blocks_fresh_install_or_retry() -> Result<()> {
    let dir = fixture()?;
    let app = dir.path().join("program.bin");
    let data = dir.path().join("sample.txt");
    let mut changes = Changes::default();
    changes.stage(&app, None, |out| write(out, b"program"))?;
    assert_eq!(
        changes.stage(&data, None, |out| {
            write(out, b"partial")?;
            Err(Failure::Write)
        }),
        Err(Failure::Write)
    );
    drop(changes);
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    put(&data, b"complete")?;
    let mut retry = Changes::default();
    retry.stage(&app, None, |out| copy(&data, out))?;
    retry.commit(|| Ok(()))?;
    assert_eq!(fs::read(&app)?, b"complete");
    assert_eq!(fs::read(&data)?, b"complete");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
fn failed_path_writer_never_retires_a_same_content_replacement() -> Result<()> {
    let dir = fixture()?;
    let data = dir.path().join("sample.txt");
    let moved = dir.path().join("moved.txt");
    put(&data, b"prior")?;
    let mut replacement = None;
    let mut changes = Changes::default();
    assert_eq!(
        changes.stage(&data, Some(digest(&data)?), |out| {
            write(out, b"partial")?;
            fs::rename(out.path, &moved)?;
            put(out.path, b"partial")?;
            replacement = Some(out.path.to_owned());
            Err(Failure::Link)
        }),
        Err(Failure::Link)
    );
    drop(changes);
    assert_eq!(fs::read(&data)?, b"prior");
    assert_eq!(fs::read(replacement.unwrap())?, b"partial");
    assert_eq!(fs::read(&moved)?, b"partial");
    Ok(())
}

#[test]
fn a_read_only_original_aborts_before_registration_and_restores_prior_files() -> Result<()> {
    let dir = fixture()?;
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.txt");
    put(&first, b"one")?;
    put(&second, b"two")?;
    let mut changes = Changes::default();
    changes.retire(&first, digest(&first)?)?;
    changes.retire(&second, digest(&second)?)?;
    let previous = fs::metadata(&second)?.permissions();
    let mut locked = previous.clone();
    locked.set_readonly(true);
    fs::set_permissions(&second, locked)?;
    let result = changes.commit(|| panic!("must stop before registration"));
    fs::set_permissions(&second, previous)?;
    assert_eq!(result, Err(Failure::Write));
    assert_eq!(fs::read(&first)?, b"one");
    assert_eq!(fs::read(&second)?, b"two");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
fn a_hard_link_created_after_staging_preserves_both_names() -> Result<()> {
    let dir = fixture()?;
    let data = dir.path().join("data.txt");
    let other = dir.path().join("other.txt");
    put(&data, b"original")?;
    let mut changes = Changes::default();
    changes.retire(&data, digest(&data)?)?;
    fs::hard_link(&data, &other)?;
    assert_eq!(
        changes.commit(|| panic!("unknown reference")),
        Err(Failure::Foreign)
    );
    assert_eq!(fs::read(&data)?, b"original");
    assert_eq!(fs::read(&other)?, b"original");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
fn identical_bytes_do_not_authorize_replacing_a_new_owner() -> Result<()> {
    let dir = fixture()?;
    let app = dir.path().join("app.bin");
    let moved = dir.path().join("moved.bin");
    put(&app, b"prior")?;
    let mut changes = Changes::default();
    changes.stage(&app, Some(digest(&app)?), |out| write(out, b"new"))?;
    fs::rename(&app, &moved)?;
    put(&app, b"prior")?;
    assert_eq!(
        changes.commit(|| panic!("replacement cannot be registered")),
        Err(Failure::Foreign)
    );
    assert_eq!(fs::read(&app)?, b"prior");
    assert_eq!(fs::read(&moved)?, b"prior");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
fn committed_cleanup_fault_keeps_the_upgrade_and_disposes_other_backups() -> Result<()> {
    let dir = fixture()?;
    let app = dir.path().join("app.bin");
    let data = dir.path().join("sample.txt");
    put(&app, b"prior")?;
    put(&data, b"retire")?;
    let mut changes = Changes::default();
    changes.stage(&app, Some(digest(&app)?), |out| write(out, b"new"))?;
    changes.retire(&data, digest(&data)?)?;
    let first = changes.entries[0].saved.clone();
    let second = changes.entries[1].saved.clone();
    let mut committed = false;
    let mut calls = 0;
    assert_eq!(
        changes.commit_with(
            || {
                // Both sides of an upgrade stay protected during registration.
                assert!(OpenOptions::new().write(true).open(&first).is_err());
                assert!(OpenOptions::new().write(true).open(&app).is_err());
                committed = true;
                Ok(())
            },
            |file| {
                calls += 1;
                if calls == 1 {
                    Err(Failure::Write)
                } else {
                    profile::dispose(file)
                }
            }
        ),
        Err(Failure::Cleanup)
    );
    assert!(committed);
    assert_eq!(calls, 2);
    assert_eq!(fs::read(&app)?, b"new");
    assert_eq!(fs::read(first)?, b"prior");
    assert!(!data.exists());
    assert!(!second.parent().unwrap().exists());
    Ok(())
}

#[test]
fn persist_file_saves_the_reserved_shortcut_in_the_isolated_fixture() -> Result<()> {
    // Use only a local plain-text target and an unregistered destination.
    // No known folders, shell execution, installation or registry operations.
    let dir = fixture()?;
    let target = dir.path().join("sample 目标.txt");
    let shortcut = dir.path().join("sample.lnk");
    put(&target, b"plain text")?;
    let _com = crate::shell::Apartment::enter()?;
    let mut changes = Changes::default();
    changes.stage(&shortcut, None, |out| {
        assert_eq!(fs::metadata(out.path)?.len(), 0);
        crate::shell::link(&target, out.path)
    })?;
    changes.commit(|| Ok(()))?;
    assert!(fs::metadata(shortcut)?.len() > 76);
    assert_eq!(fs::read(target)?, b"plain text");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

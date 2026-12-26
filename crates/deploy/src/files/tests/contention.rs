//! Real Windows sharing violations on files created under this test root.
use super::*;

#[test]
fn reader_can_deny_rename_without_changing_existing_data() -> Result<()> {
    let root = fixture()?;
    let path = root.path().join("occupied.bin");
    let next = root.path().join("never-written.bin");
    put(&path, b"initial")?;
    let reader = open(&path)?;
    let from = crate::shell::wide(path.as_os_str());
    let to = crate::shell::wide(next.as_os_str());
    // SAFETY: two live, NUL-terminated paths in this private test directory.
    assert_eq!(
        unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) },
        0
    );
    let code = io::Error::last_os_error().raw_os_error();
    assert_eq!(code, Some(32), "expected ERROR_SHARING_VIOLATION");
    drop(reader);
    assert_eq!(fs::read(&path)?, b"initial");
    assert!(!exists(&next)?);
    Ok(())
}

#[test]
fn uninstall_survives_a_brief_reader_of_the_second_file() -> Result<()> {
    let root = fixture()?;
    let first = root.path().join("first.bin");
    let next = root.path().join("second.bin");
    put(&first, b"controlled app")?;
    put(&next, b"controlled shortcut")?;
    let mut changes = Changes::default();
    for live in [&first, &next] {
        changes.retire(live, digest(live)?)?;
    }
    let holder = open(&next)?;
    // Hold a non-delete-sharing reader while the transaction moves the
    // first file. Only the synthetic second file is locked.
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(90));
        drop(holder);
    });
    let result = changes.commit(|| Ok(()));
    release.join().expect("controlled reader");
    result?;
    assert!(!exists(&first)? && !exists(&next)?);
    assert_eq!(fs::read_dir(root.path())?.count(), 0);
    Ok(())
}

#[test]
fn sustained_reader_restores_prior_moves_and_never_registers_changes() -> Result<()> {
    let root = fixture()?;
    let first = root.path().join("app.bin");
    let second = root.path().join("shortcut.bin");
    put(&first, b"prior program")?;
    put(&second, b"prior target")?;
    let mut changes = Changes::default();
    for path in [&first, &second] {
        changes.retire(path, digest(path)?)?;
    }
    let _block = open(&second)?;
    assert_eq!(
        changes.commit(|| panic!("unresolved sharing conflict")),
        Err(Failure::Write)
    );
    assert_eq!(fs::read(&first)?, b"prior program");
    assert_eq!(fs::read(&second)?, b"prior target");
    assert_eq!(fs::read_dir(root.path())?.count(), 2);
    Ok(())
}

#[test]
fn changed_file_during_contention_is_not_retired() -> Result<()> {
    let root = fixture()?;
    let first = root.path().join("first.bin");
    let second = root.path().join("busy.bin");
    put(&first, b"one")?;
    put(&second, b"two")?;
    let mut changes = Changes::default();
    for path in [&first, &second] {
        changes.retire(path, digest(path)?)?;
    }
    let mut writer = OpenOptions::new()
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .open(&second)?;
    std::thread::scope(|scope| -> Result<()> {
        let observed = &first;
        let edit = scope.spawn(move || -> Result<()> {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while exists(observed)? {
                assert!(
                    std::time::Instant::now() < deadline,
                    "first move was not observed"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
            writer.write_all(b"new")?;
            drop(writer);
            Ok(())
        });
        let result = changes.commit(|| panic!("must not publish altered files"));
        edit.join().expect("controlled editor")?;
        assert_eq!(result, Err(Failure::Foreign));
        Ok(())
    })?;
    assert_eq!(fs::read(&first)?, b"one");
    assert_eq!(fs::read(&second)?, b"new");
    assert_eq!(fs::read_dir(root.path())?.count(), 2);
    Ok(())
}

#[test]
fn retry_budget_only_accepts_sharing_conflicts() {
    let mut budget = SharingBudget::default();
    for code in [2, 3, 5, 33, 80, 112, 183] {
        assert!(!budget.pause(&io::Error::from_raw_os_error(code)));
    }
    assert_eq!(budget.waits, 0);
    assert_eq!(SharingBudget::DELAYS_MS.iter().sum::<u64>(), 430);
    budget.waits = SharingBudget::DELAYS_MS.len();
    assert!(!budget.pause(&io::Error::from_raw_os_error(32)));
}

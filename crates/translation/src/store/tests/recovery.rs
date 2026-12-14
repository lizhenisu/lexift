use super::*;

/// Simulate an abrupt stop at either edge of the TOML replacement. The vault
/// outlives the Store like WinCred, but holds only disposable random bytes.
fn interrupt(store: &Store, before: &Config, publish: bool) -> Config {
    let p = Provider::DeepL;
    let mut lock = file::lock(&store.dir).unwrap();
    let path = store.dir.join("translation.toml");
    let scope = journal::scope(&store.dir).unwrap();
    let mut writes = vec![];
    let key = dummy();
    let mut after = before
        .changed(&Change::SetKey(p, key.clone()), &mut writes, &scope)
        .unwrap();
    let saved = file::encode(&after).unwrap();
    after.revision = Some(file::revision(&saved));
    assert!(journal::begin(&mut lock, before, &after, store.vault.as_ref(), &scope).unwrap());
    Rotation::new(store.vault.as_ref())
        .stage(before, &after, writes)
        .unwrap();
    if publish {
        let original = file::contents(&path).unwrap();
        file::replace(&path, original.as_deref(), &saved).unwrap();
    }
    drop(lock);
    let marker = fs::read(store.dir.join("translation.lock")).unwrap();
    assert!(
        !marker
            .windows(key.expose().len())
            .any(|v| v == key.expose())
    );
    after
}

fn relaunch(folder: &tempfile::TempDir, vault: Arc<Faults>) -> Store {
    Store {
        dir: folder.path().to_path_buf(),
        vault,
        isolated: true,
        deepl_fixture: None,
    }
}

#[test]
fn authenticated_recovery_checks_both_sides_and_survives_a_failed_cleanup() {
    for publish in [false, true] {
        let (store, vault, folder) = isolated();
        let old = store
            .save(
                &Config::default(),
                &Change::SetKey(Provider::DeepL, dummy()),
            )
            .unwrap();
        let new = interrupt(&store, &old, publish);
        drop(store);
        let next = relaunch(&folder, vault.clone());
        let (keep, drop) = if publish { (&new, &old) } else { (&old, &new) };
        let lock = next.dir.join("translation.lock");
        let marker = fs::read(&lock).unwrap();
        vault.fail_remove.store(1, Ordering::Relaxed);
        assert_eq!(next.load(), Err(Error::Cleanup));
        assert!(fs::read(&lock).unwrap() == marker);
        assert_eq!(next.load().unwrap(), *keep);
        assert!(
            keep.references()
                .all(|id| vault.memory.read(id).unwrap().is_some())
        );
        assert!(
            drop.references()
                .all(|id| vault.memory.read(id).unwrap().is_none())
        );
        assert_eq!(fs::metadata(&lock).unwrap().len(), 0);
        assert_eq!(next.load().unwrap(), *keep);
    }
}

#[test]
fn tamper_conflict_foreign_profile_and_missing_mac_key_never_trigger_deletion() {
    let (store, vault, _folder) = isolated();
    let saved = store
        .save(
            &Config::default(),
            &Change::SetKey(Provider::DeepL, dummy()),
        )
        .unwrap();
    let proposed = interrupt(&store, &saved, false);
    let file = store.dir.join("translation.toml");
    let lock = store.dir.join("translation.lock");
    let marker = fs::read(&lock).unwrap();
    let original = fs::read(&file).unwrap();
    let mut tampered = marker.clone();
    tampered[10] ^= 1;
    fs::write(&lock, &tampered).unwrap();
    assert_eq!(store.load(), Err(Error::Cleanup));
    assert!(fs::read(&lock).unwrap() == tampered);
    fs::write(&lock, &marker).unwrap();
    let mut changed = original.clone();
    changed.extend_from_slice(b"\n# external update\n");
    fs::write(&file, changed).unwrap();
    assert_eq!(store.load(), Err(Error::Conflict));
    fs::write(&file, &original).unwrap();

    let other = tempfile::tempdir().unwrap();
    fs::write(other.path().join("translation.toml"), &original).unwrap();
    let foreign = relaunch(&other, vault.clone());
    assert_eq!(foreign.load(), Err(Error::InvalidConfig));
    let lost = Store::isolated(store.dir.clone());
    assert_eq!(lost.load(), Err(Error::Cleanup));
    assert!(fs::read(&lock).unwrap() == marker);
    assert_eq!(vault.removes.load(Ordering::Relaxed), 0);
    for id in proposed.references().chain(saved.references()) {
        assert!(vault.memory.read(id).unwrap().is_some());
    }
}

#[test]
fn first_launch_and_non_secret_changes_do_not_create_vault_entries() {
    let (store, vault, _folder) = isolated();
    let data = store.load().unwrap();
    let disabled = store
        .save(&data, &Change::Enabled(Provider::Ollama, false))
        .unwrap();
    assert_eq!(
        store.save(&disabled, &Change::SetKey(Provider::Ollama, dummy())),
        Err(Error::Disabled)
    );
    let saved = store
        .save(
            &disabled,
            &Change::Languages(SourceLanguage::English, TargetLanguage::Japanese),
        )
        .unwrap();
    assert_eq!(store.load().unwrap(), saved);
    assert_eq!(vault.puts.load(Ordering::Relaxed), 0);
    assert_eq!(vault.removes.load(Ordering::Relaxed), 0);
}

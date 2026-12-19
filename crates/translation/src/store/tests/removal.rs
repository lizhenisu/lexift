use super::*;

fn stage(dir: &std::path::Path) {
    for name in ["translation.toml", "translation.lock"] {
        fs::rename(dir.join(name), dir.join(format!("{name}.held"))).unwrap();
    }
}

#[test]
fn removal_requires_exact_profile_and_a_staged_config_before_deleting() {
    let (store, vault, dir) = isolated();
    let original = dummy();
    let config = store
        .save(
            &Config::default(),
            &Change::SetKey(Provider::DeepL, original.clone()),
        )
        .unwrap();
    let live = config.references().next().unwrap();
    let recovery = format!(
        "translation.recovery.{}",
        journal::scope(dir.path()).unwrap()
    );
    let independent = tempfile::tempdir().unwrap();
    let foreign = Store {
        dir: independent.path().to_owned(),
        ..store.clone()
    };
    let other = foreign
        .save(
            &Config::default(),
            &Change::SetKey(Provider::DeepL, dummy()),
        )
        .unwrap();
    let other_key = other.references().next().unwrap();
    let before = vault.removes.load(Ordering::Relaxed);
    let pending = store.prepare_removal().unwrap();
    assert_eq!(pending.revision(), config.revision);
    assert_eq!(pending.commit(|| Ok::<_, Error>(())), Err(Error::Conflict));
    assert_eq!(vault.removes.load(Ordering::Relaxed), before);
    let path = dir.path().join("translation.toml");
    let contents = fs::read_to_string(&path).unwrap();
    fs::write(&path, contents.replace(live, other_key)).unwrap();
    assert!(matches!(store.prepare_removal(), Err(Error::InvalidConfig)));
    fs::write(&path, contents).unwrap();
    let pending = store.prepare_removal().unwrap();
    stage(dir.path());
    pending.commit(|| Ok::<_, Error>(())).unwrap();
    assert!(vault.read(live).unwrap().is_none());
    assert!(vault.read(&recovery).unwrap().is_none());
    assert!(vault.read(other_key).unwrap().is_some());
    assert!(foreign.load().is_ok());
}

#[test]
fn removal_restores_only_what_it_removed_when_vault_or_outer_commit_fails() {
    for failure in 0..=3 {
        let (store, vault, dir) = isolated();
        let value = dummy();
        let saved = store
            .save(
                &Config::default(),
                &Change::SetKey(Provider::DeepL, value.clone()),
            )
            .unwrap();
        let id = saved.references().next().unwrap();
        let recovery = format!(
            "translation.recovery.{}",
            journal::scope(dir.path()).unwrap()
        );
        let key = vault.read(&recovery).unwrap().unwrap();
        let pending = store.prepare_removal().unwrap();
        stage(dir.path());
        if failure == 0 {
            vault.fail_read.store(1, Ordering::Relaxed);
        } else if failure != 3 {
            vault.fail_remove.store(
                vault.removes.load(Ordering::Relaxed) + failure,
                Ordering::Relaxed,
            );
        }
        let committed = std::cell::Cell::new(false);
        let outcome = pending.commit(|| {
            committed.set(true);
            Err(Error::Storage)
        });
        assert_eq!(committed.get(), failure == 3);
        assert_eq!(
            outcome,
            Err(if failure == 3 {
                Error::Storage
            } else {
                Error::Credentials
            })
        );
        vault.fail_read.store(0, Ordering::Relaxed);
        assert!(vault.read(id).unwrap().unwrap().expose() == value.expose());
        assert!(vault.read(&recovery).unwrap().unwrap().expose() == key.expose());
    }
}

#[test]
fn rollback_keeps_a_replacement_and_restores_other_entries() {
    let (store, vault, dir) = isolated();
    let saved = store
        .save(
            &Config::default(),
            &Change::SetKey(Provider::DeepL, dummy()),
        )
        .unwrap();
    let id = saved.references().next().unwrap();
    let recovery = format!(
        "translation.recovery.{}",
        journal::scope(dir.path()).unwrap()
    );
    let pending = store.prepare_removal().unwrap();
    let newer = dummy();
    stage(dir.path());
    let result = pending.commit(|| {
        vault.put(id, &newer)?;
        Err(Error::Storage)
    });
    assert_eq!(result, Err(Error::Cleanup));
    assert!(vault.read(id).unwrap().unwrap().expose() == newer.expose());
    assert!(vault.read(&recovery).unwrap().is_some());
}

#[test]
fn changed_credential_after_preflight_is_not_retired() {
    let (store, vault, dir) = isolated();
    let saved = store
        .save(
            &Config::default(),
            &Change::SetKey(Provider::DeepL, dummy()),
        )
        .unwrap();
    let id = saved.references().next().unwrap();
    let pending = store.prepare_removal().unwrap();
    stage(dir.path());
    let changed = dummy();
    vault.put(id, &changed).unwrap();
    let outcome = pending.commit(|| -> Result<()> { panic!("changed before commit") });
    assert_eq!(outcome, Err(Error::Conflict));
    assert!(vault.read(id).unwrap().unwrap().expose() == changed.expose());
}

#[cfg(windows)]
#[test]
#[ignore = "writes and removes two random synthetic WinCred entries for a new temporary profile"]
fn temporary_wincred_purge_uses_only_the_new_profile_and_restores_on_failure() -> Result<()> {
    struct Owned {
        vault: Arc<dyn Vault>,
        entries: Vec<(String, Arc<Secret>)>,
    }
    impl Drop for Owned {
        fn drop(&mut self) {
            for (id, expected) in &self.entries {
                if let Ok(Some(stored)) = self.vault.read(id)
                    && stored.expose() == expected.expose()
                {
                    let _ = self.vault.remove(id);
                }
            }
        }
    }

    let dir = tempfile::Builder::new()
        .prefix("lexift-wincred-removal-")
        .rand_bytes(24)
        .tempdir()
        .map_err(|_| Error::Storage)?;
    let store = Store::system(dir.path().to_owned());
    let recovery = format!("translation.recovery.{}", journal::scope(dir.path())?);
    if store.vault.read(&recovery)?.is_some() {
        return Err(Error::Conflict);
    }
    let marker = dummy();
    let mut owned = Owned {
        vault: store.vault.clone(),
        entries: vec![(recovery.clone(), marker.clone())],
    };
    // Seed only our fresh random profile's empty slot. The normal journal
    // writer also rejects every generated service reference if already in use.
    store.vault.put(&recovery, &marker)?;
    let mock = dummy();
    let config = store.save(
        &Config::default(),
        &Change::SetKey(Provider::DeepL, mock.clone()),
    )?;
    let service = config
        .references()
        .next()
        .ok_or(Error::InvalidConfig)?
        .clone();
    owned.entries.push((service, mock.clone()));
    assert!(store.secret(&config, Provider::DeepL)?.is_some());
    let plan = store.prepare_removal()?;
    stage(dir.path());
    assert_eq!(plan.commit(|| Err(Error::Storage)), Err(Error::Storage));
    for (id, expected) in &owned.entries {
        let value = store.vault.read(id)?.ok_or(Error::MissingKey)?;
        assert!(value.expose() == expected.expose());
    }
    for name in ["translation.toml", "translation.lock"] {
        fs::rename(
            dir.path().join(format!("{name}.held")),
            dir.path().join(name),
        )
        .map_err(|_| Error::Storage)?;
    }
    let plan = store.prepare_removal()?;
    stage(dir.path());
    plan.commit(|| Ok::<_, Error>(()))?;
    for (id, _) in &owned.entries {
        assert!(store.vault.read(id)?.is_none());
    }
    Ok(())
}

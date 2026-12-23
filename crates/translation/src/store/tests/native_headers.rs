//! Opt-in native storage only. The logical IDs from the synthetic profile
//! are mapped to fresh test targets. Never enumerate or import user keys.
use super::*;
use std::{collections::HashMap, os::windows::fs::OpenOptionsExt, sync::Mutex};

struct Entry {
    target: String,
    expected: Option<Secret>,
}

struct Checked {
    system: CredentialStore,
    scope: String,
    entries: Mutex<HashMap<String, Entry>>,
    puts: AtomicUsize,
    deletes: AtomicUsize,
    fail_put: AtomicUsize,
    fail_delete: AtomicUsize,
}

impl Checked {
    fn new(scope: String) -> Self {
        Self {
            system: CredentialStore::system(),
            scope,
            entries: Mutex::default(),
            puts: AtomicUsize::default(),
            deletes: AtomicUsize::default(),
            fail_put: AtomicUsize::default(),
            fail_delete: AtomicUsize::default(),
        }
    }
    fn check_scope(&self, id: &str) -> Result<()> {
        if id == format!("translation.recovery.{}", self.scope)
            || (id.starts_with("translation.lmstudio.header.") && journal::valid(id, &self.scope))
        {
            Ok(())
        } else {
            Err(Error::Restricted)
        }
    }
    fn inspect(&self, entry: &Entry) -> Result<Option<Secret>> {
        let actual = Vault::read(&self.system, &entry.target)?;
        if actual.as_ref().map(Secret::expose) != entry.expected.as_ref().map(Secret::expose) {
            return Err(Error::Conflict);
        }
        Ok(actual)
    }
    fn assert_live(&self, count: usize) -> Result<()> {
        let entries = self.entries.lock().map_err(|_| Error::Credentials)?;
        let mut actual = 0;
        for entry in entries.values() {
            if self.inspect(entry)?.is_some() {
                actual += 1;
            }
        }
        assert_eq!(actual, count);
        Ok(())
    }
    fn cleanup(&self) -> Result<()> {
        let entries = self.entries.lock().map_err(|_| Error::Credentials)?;
        let ids: Vec<String> = entries.keys().cloned().collect();
        drop(entries);
        for id in ids {
            self.remove(&id)?;
        }
        self.assert_live(0)
    }
}

impl Vault for Checked {
    fn read(&self, id: &str) -> Result<Option<Secret>> {
        self.check_scope(id)?;
        let entries = self.entries.lock().map_err(|_| Error::Credentials)?;
        match entries.get(id) {
            None => Ok(None),
            Some(entry) => self.inspect(entry),
        }
    }
    fn put(&self, id: &str, value: &Secret) -> Result<()> {
        self.check_scope(id)?;
        if self.puts.fetch_add(1, Ordering::Relaxed) + 1 == self.fail_put.load(Ordering::Relaxed) {
            return Err(Error::Credentials);
        }
        let mut entries = self.entries.lock().map_err(|_| Error::Credentials)?;
        if entries.len() >= 32 {
            return Err(Error::Restricted);
        }
        let entry = entries.entry(id.to_owned()).or_insert_with(|| Entry {
            target: format!("translation.test.{}", uuid::Uuid::new_v4().simple()),
            expected: None,
        });
        self.inspect(entry)?;
        let expected = Secret::new(value.expose().to_vec()).map_err(|_| Error::Credentials)?;
        Vault::put(&self.system, &entry.target, value)?;
        entry.expected = Some(expected);
        self.inspect(entry)?;
        Ok(())
    }
    fn remove(&self, id: &str) -> Result<()> {
        self.check_scope(id)?;
        if self.deletes.fetch_add(1, Ordering::Relaxed) + 1
            == self.fail_delete.load(Ordering::Relaxed)
        {
            return Err(Error::Credentials);
        }
        let mut entries = self.entries.lock().map_err(|_| Error::Credentials)?;
        if let Some(entry) = entries.get_mut(id)
            && self.inspect(entry)?.is_some()
        {
            Vault::remove(&self.system, &entry.target)?;
            entry.expected = None;
            self.inspect(entry)?;
        }
        Ok(())
    }
}

impl Drop for Checked {
    fn drop(&mut self) {
        self.fail_delete.store(0, Ordering::Relaxed);
        let _ = self.cleanup();
    }
}

fn verify_headers(store: &Store, config: &Config, draft: &ConnectionDraft) -> Result<()> {
    let from_disk = store.load()?;
    assert!(from_disk == *config);
    let connection = store.prepare_connection(&from_disk, &from_disk.draft(Provider::LmStudio))?;
    assert_eq!(connection.active.headers.len(), 3);
    let file = fs::read(store.dir.join("translation.toml")).map_err(|_| Error::Storage)?;
    for (i, (_, value)) in connection.active.headers.iter().enumerate() {
        let expected = draft.current().headers[i].value.as_ref().unwrap();
        assert!(value.expose() == expected.expose());
        assert!(
            !file
                .windows(value.expose().len())
                .any(|bytes| bytes == value.expose())
        );
    }
    Ok(())
}

#[test]
#[ignore = "uses fresh synthetic Windows test targets and a private temporary directory"]
fn three_headers_recover_after_native_writes_retirement_and_sharing_denial() -> Result<()> {
    let dir = tempfile::Builder::new()
        .prefix("lexift-headers-")
        .rand_bytes(24)
        .tempdir()
        .map_err(|_| Error::Storage)?;
    let vault = Arc::new(Checked::new(journal::scope(dir.path())?));
    let open = || Store {
        dir: dir.path().to_owned(),
        vault: vault.clone(),
        isolated: false,
        deepl_fixture: None,
    };
    let store = open();
    let initial = store.load()?;
    let first = headers(&initial);
    let previous = store.save(&initial, &Change::Connection(first.clone()))?;
    let next = headers(&previous);
    let change = Change::Connection(next.clone());
    let path = dir.path().join("translation.toml");
    let before = fs::read(&path).map_err(|_| Error::Storage)?;
    let unchanged = || -> Result<()> {
        assert!(fs::read(&path).map_err(|_| Error::Storage)? == before);
        verify_headers(&open(), &previous, &first)?;
        // Three header values plus one recovery key.
        vault.assert_live(4)
    };
    unchanged()?;
    vault
        .fail_put
        .store(vault.puts.load(Ordering::Relaxed) + 2, Ordering::Relaxed);
    assert_eq!(
        store.save(&previous, &change).err(),
        Some(Error::Credentials)
    );
    unchanged()?;
    vault
        .fail_delete
        .store(vault.deletes.load(Ordering::Relaxed) + 2, Ordering::Relaxed);
    assert_eq!(
        store.save(&previous, &change).err(),
        Some(Error::Credentials)
    );
    unchanged()?;
    let held = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&path)
        .map_err(|_| Error::Storage)?;
    assert_eq!(store.save(&previous, &change).err(), Some(Error::Storage));
    drop(held);
    unchanged()?;
    let saved = store.save(&previous, &change)?;
    verify_headers(&open(), &saved, &next)?;
    vault.assert_live(4)?;
    for old in previous.references() {
        assert!(vault.read(old)?.is_none());
    }
    vault.cleanup()
}

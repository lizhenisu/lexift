use super::*;
mod deepseek;
mod recovery;
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct Faults {
    memory: Isolated,
    puts: AtomicUsize,
    fail_put: AtomicUsize,
    fail_remove: AtomicUsize,
    removes: AtomicUsize,
    fail_read: AtomicUsize,
}

impl Vault for Faults {
    fn read(&self, id: &str) -> Result<Option<Secret>> {
        if self.fail_read.load(Ordering::Relaxed) != 0 {
            Err(Error::Credentials)
        } else {
            self.memory.read(id)
        }
    }
    fn put(&self, id: &str, value: &Secret) -> Result<()> {
        let n = self.puts.fetch_add(1, Ordering::Relaxed) + 1;
        if self.fail_put.load(Ordering::Relaxed) == n {
            return Err(Error::Credentials);
        }
        self.memory.put(id, value)
    }
    fn remove(&self, id: &str) -> Result<()> {
        let n = self.removes.fetch_add(1, Ordering::Relaxed) + 1;
        if self.fail_remove.load(Ordering::Relaxed) == n {
            return Err(Error::Credentials);
        }
        self.memory.remove(id)
    }
}

fn isolated() -> (Store, Arc<Faults>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let faults = Arc::new(Faults::default());
    let store = Store {
        dir: folder.path().to_owned(),
        vault: faults.clone(),
        isolated: true,
        deepl_fixture: None,
    };
    (store, faults, folder)
}

fn dummy() -> Arc<Secret> {
    Arc::new(Secret::new(uuid::Uuid::new_v4().simple().to_string().into_bytes()).unwrap())
}

#[test]
fn snapshots_reject_lost_updates_corruption_future_versions_and_lock_conflicts() {
    let (store, _, _dir) = isolated();
    let path = store.dir.join("translation.toml");
    let first = store.load().unwrap();
    assert_eq!(first, Config::default());
    assert!(!path.exists());
    let current = store
        .save(
            &first,
            &Change::Languages(SourceLanguage::English, TargetLanguage::PortugueseBrazil),
        )
        .unwrap();
    assert_eq!(store.load().unwrap(), current);
    assert_eq!(current.source, SourceLanguage::English);
    assert_eq!(current.target, TargetLanguage::PortugueseBrazil);
    let change = Change::Enabled(Provider::DeepL, false);
    assert_eq!(store.save(&first, &change), Err(Error::Conflict));
    let guard = file::lock(&store.dir).unwrap();
    assert_eq!(store.save(&current, &change), Err(Error::Busy));
    drop(guard);
    let mut raw = fs::read(&path).unwrap();
    raw.extend_from_slice(b"\n# external edit\n");
    fs::write(&path, &raw).unwrap();
    assert_eq!(store.save(&current, &change), Err(Error::Conflict));
    assert_eq!(fs::read(&path).unwrap(), raw);
    for (invalid, reason) in [
        ("version=2\nnew=true", Error::FutureVersion),
        (" ", Error::InvalidConfig),
        ("version = [", Error::InvalidConfig),
    ] {
        fs::write(&path, invalid).unwrap();
        assert_eq!(store.load(), Err(reason));
        assert_eq!(store.save(&current, &change), Err(reason));
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
}

#[test]
fn credentials_are_scoped_rotated_and_never_serialized() {
    let (store, faults, _dir) = isolated();
    let key = dummy();
    let p = Provider::DeepL;
    let first = store
        .save(&Config::default(), &Change::SetKey(p, key.clone()))
        .unwrap();
    assert!(first.has_key(p));
    assert!(!first.has_key(Provider::DeepSeek));
    let id = first.service(p).key.as_ref().unwrap();
    let raw = fs::read_to_string(store.dir.join("translation.toml")).unwrap();
    assert!(!raw.contains(std::str::from_utf8(key.expose()).unwrap()));
    assert!(!format!("{first:?} {key:?}").contains(std::str::from_utf8(key.expose()).unwrap()));
    assert!(store.secret(&first, p).unwrap().unwrap().expose() == key.expose());
    let next = store.save(&first, &Change::SetKey(p, dummy())).unwrap();
    assert_ne!(next.service(p).key.as_ref(), Some(id));
    assert!(faults.memory.read(id).unwrap().is_none());
    assert!(matches!(store.secret(&first, p), Err(Error::Conflict)));
    let deleted = store.save(&next, &Change::DeleteKey(p)).unwrap();
    assert!(!deleted.has_key(p));
    assert!(store.secret(&deleted, p).unwrap().is_none());
    let invalid = raw.replace(id, "translation.deepseek.key.invalid");
    assert!(matches!(
        file::parse(Some(invalid.as_bytes())),
        Err(Error::InvalidConfig)
    ));
}

fn headers(config: &Config) -> ConnectionDraft {
    let mut draft = config.draft(Provider::LmStudio);
    draft.current_mut().headers = ["X-First", "X-Second", "X-Third"]
        .map(|s| HeaderDraft {
            name: s.into(),
            value: Some(dummy()),
        })
        .into();
    draft
}

#[test]
fn header_write_and_retirement_failures_restore_the_original_file_and_values() {
    let (store, faults, _dir) = isolated();
    let original = headers(&Config::default());
    let saved = store
        .save(&Config::default(), &Change::Connection(original.clone()))
        .unwrap();
    let updated = Change::Connection(headers(&saved));
    let path = store.dir.join("translation.toml");
    let before = fs::read(&path).unwrap();
    faults.fail_read.store(1, Ordering::Relaxed);
    assert_eq!(store.save(&saved, &updated), Err(Error::Credentials));
    faults.fail_read.store(0, Ordering::Relaxed);
    faults
        .fail_put
        .store(faults.puts.load(Ordering::Relaxed) + 2, Ordering::Relaxed);
    assert_eq!(store.save(&saved, &updated), Err(Error::Credentials));
    assert_eq!(fs::read(&path).unwrap(), before);
    faults.fail_remove.store(
        faults.removes.load(Ordering::Relaxed) + 2,
        Ordering::Relaxed,
    );
    assert_eq!(store.save(&saved, &updated), Err(Error::Credentials));
    assert_eq!(fs::read(&path).unwrap(), before);
    let current = store.load().unwrap();
    assert_eq!(saved, current);
    let bound = store
        .prepare_connection(&current, &current.draft(Provider::LmStudio))
        .unwrap();
    for (index, (_, value)) in bound.active.headers.iter().enumerate() {
        assert!(
            value.expose()
                == original.current().headers[index]
                    .value
                    .as_ref()
                    .unwrap()
                    .expose()
        );
        assert!(
            !std::str::from_utf8(&before)
                .unwrap()
                .contains(std::str::from_utf8(value.expose()).unwrap())
        );
    }
    let retried = store.save(&current, &updated).unwrap();
    assert_ne!(retried, current);
    assert!(
        current
            .references()
            .all(|id| faults.memory.read(id).unwrap().is_none())
    );
}

#[cfg(windows)]
#[test]
fn locked_destination_keeps_the_old_credential_after_staging() {
    use std::os::windows::fs::OpenOptionsExt;
    let (store, _, _dir) = isolated();
    let p = Provider::DeepL;
    let old = dummy();
    let saved = store
        .save(&Config::default(), &Change::SetKey(p, old.clone()))
        .unwrap();
    let update = Change::SetKey(p, dummy());
    let guard = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(store.dir.join("translation.toml"))
        .unwrap();
    assert_eq!(store.save(&saved, &update), Err(Error::Storage));
    assert!(store.secret(&saved, p).unwrap().unwrap().expose() == old.expose());
    drop(guard);
    assert!(store.save(&saved, &update).is_ok());
}

fn discovery(config: &Config, ids: &[&str]) -> Change {
    let service = config.service(Provider::Ollama);
    Change::Catalog(Discovery {
        provider: service.provider,
        endpoint: service.endpoint(),
        revision: config.revision,
        models: ids
            .iter()
            .map(|s| Model {
                id: (*s).into(),
                lm_identity: None,
                aliases: vec![],
                reasoning: vec![],
                issue: None,
            })
            .collect(),
    })
}

#[test]
fn catalog_opt_in_selection_and_endpoint_changes_are_independent() {
    let (store, _, _dir) = isolated();
    let p = Provider::Ollama;
    let data = store.load().unwrap();
    let sync = discovery(&data, &["model", "new"]);
    let data = store.save(&data, &sync).unwrap();
    let select = Change::Select(p, Some("model".into()));
    assert_eq!(store.save(&data, &select), Err(Error::Unavailable));
    let data = store
        .save(&data, &Change::ModelEnabled(p, "model".into(), true))
        .unwrap();
    let data = store.save(&data, &select).unwrap();
    assert!(data.is_ready(p));
    let data = store
        .save(
            &data,
            &Change::Options(
                p,
                "model".into(),
                Parameters {
                    temperature: Some(14),
                    ..Default::default()
                },
                false,
            ),
        )
        .unwrap();
    let offline = store.save(&data, &discovery(&data, &["new"])).unwrap();
    assert!(!offline.is_ready(p));
    assert!(offline.model(p, "model").unwrap().enabled);
    assert!(matches!(store.prepare(&offline), Err(Error::Unavailable)));
    assert_eq!(store.save(&offline, &sync), Err(Error::Conflict));
    let data = store
        .save(&offline, &discovery(&offline, &["model", "new"]))
        .unwrap();
    assert!(data.is_ready(p));
    assert!(!data.model(p, "model").unwrap().streaming);
    assert_eq!(
        data.model(p, "model").unwrap().parameters.temperature,
        Some(14)
    );
    let disabled = store.save(&data, &Change::Enabled(p, false)).unwrap();
    assert!(matches!(store.prepare(&disabled), Err(Error::Disabled)));
    let enabled = store.save(&disabled, &Change::Enabled(p, true)).unwrap();
    assert_eq!(enabled, data);
    let mut connection = enabled.draft(p);
    connection.current_mut().base_url = "http://127.0.0.1:9907".into();
    let moved = store
        .save(&enabled, &Change::Connection(connection))
        .unwrap();
    assert!(!moved.is_ready(p));
    assert_eq!(store.save(&moved, &sync), Err(Error::Conflict));
    let refreshed = store.save(&moved, &discovery(&moved, &["model"])).unwrap();
    assert!(!refreshed.model(p, "model").unwrap().enabled);
    assert!(refreshed.model(p, "model").unwrap().available);
}

#[test]
fn isolated_profiles_never_read_environment_or_contact_hostnames() {
    let (store, _, _dir) = isolated();
    let config = store
        .save(&Config::default(), &Change::Environment(true))
        .unwrap();
    let mut draft = config.draft(Provider::DeepSeek);
    assert!(matches!(
        store.prepare_connection(&config, &draft),
        Err(Error::Restricted)
    ));
    draft.current_mut().base_url = "http://127.0.0.1:65530".into();
    assert!(matches!(
        store.prepare_connection(&config, &draft),
        Err(Error::MissingKey)
    ));
    draft.current_mut().base_url = "https://example.invalid".into();
    assert!(matches!(
        store.prepare_connection(&config, &draft),
        Err(Error::Restricted)
    ));
    assert!(matches!(
        store.with_deepl_fixture(0),
        Err(Error::Restricted)
    ));
}

mod removal;

#[cfg(windows)]
mod native_headers;

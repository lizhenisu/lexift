use super::*;
use lexift_storage::{Change, Language, Theme};
use lexift_translation::{Change as Update, Config, Provider, Secret};
use std::{fs, sync::Arc};
use tempfile::{TempDir, tempdir};
mod preferences;

fn sample() -> Result<(TempDir, PathBuf, Translation, Config)> {
    let folder = tempdir()?;
    let path = folder.path().join("LexiftNext");
    let mut store = Store::new(path.clone(), Language::English);
    store.apply(Change::Theme(Theme::Dark)).unwrap();
    store.record_success(lexift_commands::QUIT, 14).unwrap();
    preferences::write_samples(&mut store);
    let history = path.join("history");
    fs::create_dir(&history)?;
    let (name, magic, _) = lexift_history_native::archive_layout();
    let envelope = [magic, &3u32.to_le_bytes(), &[1, 2, 3]].concat();
    fs::write(history.join(name), envelope)?;
    fs::create_dir_all(path.join("ocr").join(Pack::Base.version()))?;
    let (file, marker) = REMOVAL_MARKER;
    fs::write(path.join("ocr").join(file), marker)?;
    let translator = Translation::isolated(path.clone());
    let value = Arc::new(Secret::new(vec![b'Z'; 31]).unwrap());
    let config = translator.save(&Config::default(), &Update::SetKey(Provider::DeepL, value))?;
    Ok((folder, path, translator, config))
}

fn prepare(path: &Path, translator: &Translation) -> Result<(Removal, Changes)> {
    let mut changes = Changes::default();
    let plan = Removal::plan(&mut changes, true, path, |dir| {
        assert_eq!(dir, path);
        translator.clone()
    })?;
    Ok((plan, changes))
}

#[test]
fn opt_in_only_and_retry_after_final_commit_failure() -> Result<()> {
    let (_folder, path, translator, config) = sample()?;
    let documents = preferences::snapshot(&path)?;
    let mut changes = Changes::default();
    let keep = Removal::plan(&mut changes, false, &path, |_| panic!("unexpected store"))?;
    keep.commit(changes, || Ok(()))?;
    assert_eq!(preferences::snapshot(&path)?, documents);
    assert!(translator.secret(&config, Provider::DeepL)?.is_some());
    let original = fs::read(path.join("translation.toml"))?;
    let (plan, changes) = prepare(&path, &translator)?;
    assert_eq!(
        plan.commit(changes, || {
            assert!(!path.join(Store::CONFIG_FILE).exists());
            assert!(!path.join(Store::HISTORY_FILE).exists());
            assert!(!path.join("translation.toml").exists());
            for file in PreferenceFile::ALL {
                assert!(!path.join(file.filename()).exists());
            }
            Err(Failure::Registry)
        }),
        Err(Failure::Registry)
    );
    assert_eq!(fs::read(path.join("translation.toml"))?, original);
    assert_eq!(preferences::snapshot(&path)?, documents);
    assert!(translator.secret(&config, Provider::DeepL)?.is_some());
    assert!(path.join(Store::CONFIG_FILE).exists());
    assert!(path.join(Store::HISTORY_FILE).exists());
    let (plan, changes) = prepare(&path, &translator)?;
    plan.commit(changes, || Ok(()))?;
    assert!(!path.exists());
    // Restore only the public configuration to prove retirement of the vault entry.
    fs::create_dir(&path)?;
    fs::write(path.join("translation.toml"), original)?;
    assert!(translator.secret(&config, Provider::DeepL)?.is_none());
    Ok(())
}

#[test]
fn preserve_unlisted_content_legacy_and_user_media() -> Result<()> {
    let (folder, path, translator, _) = sample()?;
    let legacy = folder.path().join("Lexift");
    fs::create_dir(&legacy)?;
    let retained = [
        legacy.join(Store::CONFIG_FILE),
        path.join("recording.mp4"),
        path.join("history").join("unregistered.dat"),
        path.join("ocr")
            .join(Pack::Base.version())
            .join("custom.onnx"),
        path.join("output.png"),
    ];
    for file in &retained {
        fs::write(file, b"retained")?;
    }
    let (plan, changes) = prepare(&path, &translator)?;
    plan.commit(changes, || Ok(()))?;
    for file in retained {
        assert_eq!(fs::read(file)?, b"retained");
    }
    assert!(!path.join(Store::CONFIG_FILE).exists());
    assert!(
        !path
            .join("history")
            .join(lexift_history_native::archive_layout().0)
            .exists()
    );
    Ok(())
}

#[test]
fn unverified_recent_database_prevents_the_entire_explicit_purge() -> Result<()> {
    let (_folder, path, translator, config) = sample()?;
    let file = path.join(Store::HISTORY_FILE);
    let settings = fs::read(path.join(Store::CONFIG_FILE))?;
    let mut changed = fs::read(&file)?;
    // Keep the expected SQL in place but report an additional schema cell.
    changed[104] = 2;
    fs::write(&file, &changed)?;
    assert!(matches!(prepare(&path, &translator), Err(Failure::Data)));
    assert_eq!(fs::read(&file)?, changed);
    assert_eq!(fs::read(path.join(Store::CONFIG_FILE))?, settings);
    assert!(translator.secret(&config, Provider::DeepL)?.is_some());
    Ok(())
}

#[test]
fn unknown_versions_corrupt_archives_and_modified_ocr_block_purge() -> Result<()> {
    let (folder, path, translator, config) = sample()?;
    let (archive, _, _) = lexift_history_native::archive_layout();
    let altered = [
        path.join(Store::CONFIG_FILE),
        path.join(PreferenceFile::SavePaths.filename()),
        path.join("translation.toml"),
        path.join("translation.lock"),
        path.join(Store::HISTORY_FILE),
        path.join("history").join(archive),
        path.join("ocr").join(REMOVAL_MARKER.0),
    ];
    for file in altered {
        let original = fs::read(&file)?;
        fs::write(&file, b"version = 29\n")?;
        assert!(prepare(&path, &translator).is_err());
        assert_eq!(fs::read(&file)?, b"version = 29\n");
        fs::write(&file, original)?;
        assert!(translator.secret(&config, Provider::DeepL)?.is_some());
    }
    let model = path.join("ocr").join(Pack::Base.version()).join("det.onnx");
    fs::write(&model, b"changed")?;
    assert!(matches!(prepare(&path, &translator), Err(Failure::Foreign)));
    assert_eq!(fs::read(&model)?, b"changed");
    fs::remove_file(&model)?;
    let other = folder.path().join("foreign-link");
    fs::hard_link(path.join("translation.lock"), &other)?;
    assert!(matches!(prepare(&path, &translator), Err(Failure::Foreign)));
    assert!(other.exists());
    assert!(translator.secret(&config, Provider::DeepL)?.is_some());
    Ok(())
}

#[test]
fn a_concurrent_write_rolls_back_every_already_staged_file() -> Result<()> {
    let (_folder, path, translator, config) = sample()?;
    let (plan, changes) = prepare(&path, &translator)?;
    let log = path.join("translation.lock");
    fs::write(&log, b"new")?;
    assert_eq!(
        plan.commit(changes, || panic!("should refuse before registry commit")),
        Err(Failure::Foreign)
    );
    assert_eq!(fs::read(&log)?, b"new");
    assert!(path.join(Store::CONFIG_FILE).exists());
    assert!(
        path.join("history")
            .join(lexift_history_native::archive_layout().0)
            .exists()
    );
    fs::write(&log, b"")?;
    assert!(translator.secret(&config, Provider::DeepL)?.is_some());
    Ok(())
}

#[test]
fn no_store_or_profile_is_created_without_translation_data() -> Result<()> {
    let folder = tempdir()?;
    let root = folder.path().join("LexiftNext");
    for exists in [false, true] {
        if exists {
            fs::create_dir(&root)?;
        }
        let mut files = Changes::default();
        let plan = Removal::plan(&mut files, true, &root, |_| {
            panic!("unexpected vault access")
        })?;
        plan.commit(files, || Ok(()))?;
        assert!(!root.exists());
    }
    Ok(())
}

#[test]
#[ignore = "requires both local pinned package archives under target/m9/ocr"]
fn both_ocr_packages_survive_rollback_and_retire_on_explicit_success() -> Result<()> {
    use std::sync::atomic::AtomicBool;
    let id = std::env::var("LEXIFT_OCR_CASE").map_err(|_| Failure::Invalid)?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::Invalid);
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or(Failure::Location)?;
    let archives = repo.join("target/m9/ocr").join(id).join("packages");
    let _pins = files::pin(&archives)?;
    let folder = tempdir()?;
    let root = folder.path().join("LexiftNext");
    fs::create_dir(&root)?;
    let path = root.join("ocr");
    let local = lexift_ocr::LocalOcr::new(path.clone());
    let active = AtomicBool::new(false);
    let translator = Translation::isolated(root.clone());
    for pack in [Pack::Base, Pack::Korean] {
        let file = archives.join(pack.filename());
        assert!(files::exists(&file)?);
        let state = local
            .install(pack, &file, &active, |_| {})
            .map_err(|_| Failure::Data)?;
        assert!(state.get(pack).ready());
    }
    drop(local);
    let (plan, changes) = prepare(&root, &translator)?;
    assert_eq!(
        plan.commit(changes, || Err(Failure::Registry)),
        Err(Failure::Registry)
    );
    let state = lexift_ocr::LocalOcr::new(path)
        .resources()
        .map_err(|_| Failure::Data)?;
    assert!(state.base.ready() && state.korean.ready());
    let (plan, changes) = prepare(&root, &translator)?;
    plan.commit(changes, || Ok(()))?;
    assert!(!root.exists());
    Ok(())
}

#[test]
fn only_valid_diagnostics_retire_on_explicit_purge_and_roll_back_with_settings() -> Result<()> {
    use lexift_storage::diagnostics::{self, Event, Report};
    let (_folder, path, translator, _) = sample()?;
    let record = Report {
        event: Event::Shell,
        uptime_ms: 125,
        handled: 2,
        failures: 1,
        skipped: 0,
    };
    let rows = (0..5)
        .map(|day| {
            let name = diagnostics::file(day);
            let data = diagnostics::append(day, None, record).unwrap();
            (path.join(name), data)
        })
        .collect::<Vec<_>>();
    for (file, data) in &rows {
        fs::write(file, data)?;
    }
    let mut changes = Changes::default();
    let keep = Removal::plan(&mut changes, false, &path, |_| panic!("no purge requested"))?;
    keep.commit(changes, || Ok(()))?;
    let check = || -> Result<()> {
        for (file, data) in &rows {
            assert_eq!(&fs::read(file)?, data);
        }
        Ok(())
    };
    check()?;
    let (plan, changes) = prepare(&path, &translator)?;
    assert_eq!(
        plan.commit(changes, || {
            assert!(rows.iter().all(|(file, _)| !file.exists()));
            Err(Failure::Registry)
        }),
        Err(Failure::Registry)
    );
    check()?;
    for bad in [
        b"not a Lexift log".to_vec(),
        rows[0].1.clone(),
        vec![0; diagnostics::LIMIT + 1],
    ] {
        fs::write(&rows[4].0, &bad)?;
        assert!(prepare(&path, &translator).is_err());
        assert_eq!(fs::read(&rows[4].0)?, bad);
        assert!(path.join(Store::CONFIG_FILE).exists());
    }
    fs::write(&rows[4].0, &rows[4].1)?;
    let other = path.join("other.log");
    fs::write(&other, b"unrelated")?;
    let (plan, changes) = prepare(&path, &translator)?;
    plan.commit(changes, || Ok(()))?;
    assert_eq!(fs::read(&other)?, b"unrelated");
    assert!(rows.iter().all(|(file, _)| !file.exists()));
    Ok(())
}

//! Controlled native regressions. Never use the application data root or a
//! user-selected file. Tests emit timings, byte counts and edit distances only.
use super::*;
use std::{fs, time::Instant};
mod calibration;
mod cold;
mod crops;
mod metrics;
mod performance;
mod seams;
mod threads;

#[test]
#[ignore = "one controlled process comparing bounded resource verification strategies"]
fn cold_inspection() -> Result<()> {
    cold::run()
}

#[test]
#[ignore = "dedicated CPU comparison using controlled local models and layouts"]
fn thread_comparison() -> Result<()> {
    threads::compare(false)
}

#[test]
#[ignore = "same balanced series with spinning limited to active inference"]
fn spinning_comparison() -> Result<()> {
    threads::compare(true)
}

#[test]
#[ignore = "dedicated real ONNX tile seams, payload limits and in-flight cancellation"]
fn seams() -> Result<()> {
    seams::run()
}

#[test]
#[ignore = "dedicated process memory, CPU and forty-megapixel boundary"]
fn performance() -> Result<()> {
    performance::run()
}
#[test]
#[ignore = "one thousand isolated dual reader lifetimes with controlled local models"]
fn endurance() -> Result<()> {
    performance::endurance()
}

#[test]
#[ignore = "balanced ONNX thread comparison and 50 release cycles"]
fn stress() -> Result<()> {
    performance::compare()
}

fn scan(ocr: &LocalOcr, pixels: &image::RgbaImage, strategy: Strategy) -> String {
    match ocr.recognize(pixels.width(), pixels.height(), pixels, strategy, &NEVER) {
        Ok(text) => text,
        Err(Error::NoText) => String::new(),
        Err(e) => panic!("inference failed {e:?}"),
    }
}

#[test]
#[ignore = "controlled diagnostic split only"]
fn crop_diagnostics() -> Result<()> {
    crops::run(false)
}

#[test]
#[ignore = "independent, frozen review split only"]
fn crop_review() -> Result<()> {
    crops::run(true)
}

#[test]
#[ignore = "the controlled 57-image independent holdout and timed layouts"]
fn corpus() -> Result<()> {
    let dir = home();
    let ocr = acquire(&dir.join("models"), false)?;
    let fixtures = dir.join("corpus");
    calibration::verify(&ocr, &fixtures)?;
    ocr.release();
    let report = metrics::measure(&fixtures, |img| scan(&ocr, img, Strategy::AutomaticKorean));
    println!(
        "verified corpus edits={} chars={}",
        report["groups"]["all"]["edits"], report["groups"]["all"]["chars"]
    );
    record("next", report.clone());
    ocr.release();
    let direct = {
        let mut reader = inference::Engine::new(&ocr.root, &NEVER)?;
        metrics::measure(&fixtures, |img| {
            let line = white_background(img.width(), img.height(), img, &NEVER).unwrap();
            let universal = reader.candidates(&line, Pack::Base, 1).unwrap().remove(0);
            let korean = reader.candidates(&line, Pack::Korean, 1).unwrap().remove(0);
            recognition::select(&universal, &korean)
        })
    };
    record("direct", direct.clone());
    assert_eq!(direct["groups"]["all"]["images"], 57);
    assert!(direct["groups"]["all"]["edits"].as_u64().unwrap() <= 2);
    let times = metrics::benchmark(&fixtures, |img, reload| {
        if reload {
            ocr.release();
        }
        scan(&ocr, img, Strategy::Automatic)
    });
    record("benchmark", times.clone());
    let holdout = metrics::rows(&fixtures, "validation");
    for &code in LANGUAGES {
        let row = holdout
            .iter()
            .find(|r| r.language == code && r.file.ends_with("-34.png"))
            .unwrap();
        let image = image::open(fixtures.join(&row.file)).unwrap().into_rgba8();
        let lang = Strategy::from_settings(Some(&row.language), "en-US", false)?;
        assert!(
            scan(&ocr, &image, lang) == row.text,
            "manual recognition mismatch"
        );
    }
    assert_eq!(report["groups"]["all"]["images"], 57);
    assert_eq!(report["groups"]["all"]["chars"], 1092);
    assert!(report["groups"]["all"]["edits"].as_u64().unwrap() <= 8);
    assert_eq!(report["groups"]["continuous"]["edits"], 0);
    assert!(
        times
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["expected_rows"] == v["rows"])
    );
    assert!(times.as_array().unwrap().iter().all(|v| v["edits"] == 0));
    Ok(())
}

/// Cargo tracks the compile-time environment value in the dep-info file.
/// Copies with older timestamps must still identify the exact input set.
fn verified_inputs() -> &'static str {
    // Ordinary unit-test builds have no acceptance driver. They may compile
    // normally, but an empty fingerprint cannot authorize a controlled run.
    let inputs = option_env!("LEXIFT_OCR_TEST_INPUTS").unwrap_or_default();
    assert!(
        inputs.len() == 64
            && inputs
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
            && std::env::var("LEXIFT_OCR_TEST_INPUTS").is_ok_and(|s| s == inputs),
        "mismatched OCR build inputs"
    );
    inputs
}

#[test]
#[ignore = "bind a generated case to its controlled OCR test program"]
fn build_identity() {
    use sha2::{Digest, Sha256};
    let path = std::env::current_exe().unwrap();
    let mut binary = fs::File::open(path).unwrap();
    let mut digest = Sha256::new();
    std::io::copy(&mut binary, &mut digest).unwrap();
    record(
        "build",
        serde_json::json!({
            "case":std::env::var("LEXIFT_OCR_CASE").unwrap(),
            "inputs":verified_inputs(),
            "host":format!("{:X}", digest.finalize()),
        }),
    );
}

fn home() -> PathBuf {
    verified_inputs();
    let id = std::env::var("LEXIFT_OCR_CASE").expect("use scripts/ocr/run.ps1");
    assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/m9/ocr")
        .join(id);
    assert!(files::root_ok(&dir).unwrap());
    dir
}

fn record(namespace: &str, report: serde_json::Value) {
    fs::write(
        home().join(format!("{namespace}.json")),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
}

fn acquire(root: &Path, public: bool) -> Result<LocalOcr> {
    use std::cell::Cell;
    let owner = LocalOcr::new(root.to_owned());
    let initial = owner.resources()?;
    assert_eq!(initial.base.status, Status::Missing);
    assert_eq!(initial.korean.status, Status::Missing);
    for pack in [Pack::Base, Pack::Korean] {
        let started = Instant::now();
        let last = Cell::new(0u64);
        let stages = Cell::new(0u8);
        let latest = Cell::new(Stage::Transfer);
        let progress = |p: Progress| {
            assert_eq!(p.pack, pack);
            assert!(p.stage >= latest.replace(p.stage));
            stages.set(stages.get() | 1 << (p.stage as u8));
            assert!(p.received >= last.get() && p.received <= p.total);
            assert_eq!(p.total, pack.download_bytes());
            assert_eq!(owner.resources(), Err(Error::Busy));
            last.set(p.received);
        };
        let info = if public {
            owner.download(pack, &NEVER, progress)
        } else {
            owner.install(
                pack,
                &home().join("packages").join(pack.filename()),
                &NEVER,
                progress,
            )
        }?;
        assert_eq!(last.get(), pack.download_bytes());
        assert_eq!(stages.get(), 7);
        assert_eq!(info.get(pack).status, Status::Ready);
        assert_eq!(info.get(pack).installed_bytes, pack.installed_bytes());
        if pack == Pack::Base {
            assert_eq!(info.required(Strategy::AutomaticKorean), Some(Pack::Korean));
            assert_eq!(
                owner
                    .recognize(1, 1, &[255; 4], Strategy::AutomaticKorean, &NEVER)
                    .err(),
                Some(Error::Required(Pack::Korean))
            );
        }
        println!(
            "verified {pack:?} bytes={} ms={}",
            pack.download_bytes(),
            started.elapsed().as_millis()
        );
    }
    Ok(owner)
}

#[test]
#[ignore = "downloads the two pinned public archives only"]
fn published_resources() -> Result<()> {
    let root = home().join("public");
    let port = acquire(&root, true)?;
    let state = port.refresh()?;
    assert!(state.base.ready() && state.korean.ready());
    assert_eq!(port.remove(Pack::Korean)?.korean.status, Status::Missing);
    assert!(port.resources()?.base.ready());
    assert_eq!(port.remove(Pack::Base)?.base.status, Status::Missing);
    record(
        "published",
        serde_json::json!({"base":state.base.installed_bytes,"korean":state.korean.installed_bytes}),
    );
    Ok(())
}

#[test]
#[ignore = "requires synthetic images and the two pinned archives"]
fn real_models() -> Result<()> {
    let dir = home();
    let ocr = acquire(&dir.join("runtime"), false)?;
    // Cancel before transfer, while checking integrity and immediately
    // before replacing a version. The prior installation must stay intact.
    let base = dir.join("packages").join(Pack::Base.filename());
    for point in [Stage::Transfer, Stage::Verifying, Stage::Installing] {
        let cancelled = AtomicBool::new(false);
        let response = ocr.install(Pack::Base, &base, &cancelled, |event| {
            if event.stage == point {
                cancelled.store(true, Ordering::Release);
            }
        });
        assert_eq!(response, Err(Error::Cancelled));
        assert!(ocr.refresh()?.base.ready());
    }
    // A correct-length replacement with the wrong digest must not activate.
    let corrupt = dir.join("corrupt.zip");
    fs::copy(&base, &corrupt).map_err(files::io_error)?;
    {
        use std::io::Write;
        fs::OpenOptions::new()
            .write(true)
            .open(&corrupt)
            .unwrap()
            .write_all(b"BAD")
            .unwrap();
    }
    assert_eq!(
        ocr.install(Pack::Base, &corrupt, &NEVER, |_| {}),
        Err(Error::Integrity)
    );
    fs::remove_file(corrupt).map_err(files::io_error)?;
    assert!(ocr.refresh()?.base.ready());
    let input = image::open(dir.join("corpus/validation-0-34.png"))
        .map_err(|_| Error::InvalidImage)?
        .into_rgba8();
    let scan = |strategy| ocr.recognize(input.width(), input.height(), &input, strategy, &NEVER);
    let start = Instant::now();
    let actual = scan(Strategy::Automatic)?;
    let cold = start.elapsed().as_micros();
    assert!(
        actual == "本地识别不需要网络连接",
        "unexpected standard input"
    );
    assert!(
        ocr.lock()?
            .engine
            .as_ref()
            .is_some_and(|v| v.readers() == (true, false))
    );
    let start = Instant::now();
    assert!(scan(Strategy::Automatic)? == actual);
    let warm = start.elapsed().as_micros();
    let label = dir.join("runtime/korean-v1/korean.txt");
    let original = fs::read(&label).map_err(files::io_error)?;
    fs::write(&label, b"damaged").map_err(files::io_error)?;
    let state = ocr.resources()?;
    assert!(state.base.ready() && state.korean.status == Status::Damaged);
    assert!(ocr.lock()?.engine.is_none());
    assert_eq!(
        scan(Strategy::AutomaticKorean).err(),
        Some(Error::Required(Pack::Korean))
    );
    fs::write(label, original).map_err(files::io_error)?;
    assert!(scan(Strategy::AutomaticKorean)? == actual);
    assert!(
        ocr.lock()?
            .engine
            .as_ref()
            .is_some_and(|v| v.readers() == (true, true))
    );
    ocr.release_korean();
    assert!(
        ocr.lock()?
            .engine
            .as_ref()
            .is_some_and(|v| v.readers() == (true, false))
    );
    let mut hidden = input.clone();
    for p in hidden.pixels_mut() {
        p[3] = 0;
    }
    assert_eq!(
        ocr.recognize(
            hidden.width(),
            hidden.height(),
            &hidden,
            Strategy::Automatic,
            &NEVER
        )
        .err(),
        Some(Error::NoText)
    );
    let mut backdrop = image::RgbaImage::new(input.width(), input.height() * 3);
    image::imageops::replace(&mut backdrop, &input, 0, 0);
    image::imageops::replace(&mut backdrop, &hidden, 0, i64::from(input.height() * 2));
    assert!(
        ocr.recognize(
            backdrop.width(),
            backdrop.height(),
            &backdrop,
            Strategy::Automatic,
            &NEVER
        )? == actual
    );
    // Concurrent cancellation is polled between inference stages and
    // batches. Returning late text after cancellation is forbidden.
    let tall = image::open(dir.join("corpus/tall.png"))
        .unwrap()
        .into_rgba8();
    let cancel = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            cancel.store(true, Ordering::Release);
        });
        ocr.recognize(
            tall.width(),
            tall.height(),
            &tall,
            Strategy::Automatic,
            &cancel,
        )
    });
    assert_eq!(result.err(), Some(Error::Cancelled));
    ocr.release();
    assert!(ocr.lock()?.engine.is_none());
    assert!(scan(Strategy::Automatic)? == actual);
    assert_eq!(ocr.remove(Pack::Base)?.base.status, Status::PendingRemoval);
    assert_eq!(ocr.cleanup_pending()?.base.status, Status::PendingRemoval);
    assert_eq!(scan(Strategy::Automatic).err(), Some(Error::PendingRemoval));
    println!("verified inference cold_us={cold} warm_us={warm}");
    record(
        "recognition",
        serde_json::json!({"cold_us":cold,"warm_us":warm,"alpha":true,"reload":true,"pending":true}),
    );
    Ok(())
}

#[test]
#[ignore = "run with the private junction prepared by scripts/ocr/run.ps1"]
fn junction() -> Result<()> {
    let dir = home();
    let root = dir.join("guard/ocr");
    let link = root.join(Pack::Base.version());
    use std::os::windows::fs::MetadataExt;
    assert_ne!(
        fs::symlink_metadata(link).unwrap().file_attributes() & 0x400,
        0
    );
    let ocr = LocalOcr::new(root.clone());
    assert_eq!(ocr.resources(), Err(Error::UnsafePath));
    assert_eq!(ocr.remove(Pack::Base), Err(Error::UnsafePath));
    files::mark(&root)?;
    assert_eq!(ocr.cleanup_pending(), Err(Error::UnsafePath));
    assert!(root.join(files::MARKER).exists());
    assert!(fs::read(dir.join("guard/control/det.onnx")).unwrap() == b"sentinel");
    Ok(())
}

#[test]
#[ignore = "run in the next process after real_models"]
fn retire_runtime() -> Result<()> {
    let ocr = LocalOcr::new(home().join("runtime"));
    assert_eq!(ocr.resources()?.base.status, Status::PendingRemoval);
    let clean = ocr.cleanup_pending()?;
    assert_eq!(clean.base.status, Status::Missing);
    assert_eq!(clean.korean.status, Status::Missing);
    Ok(())
}

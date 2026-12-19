use super::*;
use std::{
    fs,
    process::{self, Command},
};

fn sample(tag: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m16/diagnostics")
        .join(tag)
}
fn unique() -> String {
    // Several libtest threads may observe the same Windows clock tick.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        "{}-{}-{}",
        process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

#[test]
fn backlog_preserves_terminal_capacity_and_counts_skipped_messages() {
    let state = State::new(sample(&unique()));
    let (tx, rx) = mpsc::sync_channel(CAPACITY + 2);
    assert!(state.writer.set(tx).is_ok());
    for _ in 0..4096 {
        state.submit(Event::Dispatch);
    }
    assert_eq!(state.counts.pending.load(Ordering::Relaxed), CAPACITY);
    let skipped = 4096 - CAPACITY as u32;
    assert_eq!(state.counts.skipped.load(Ordering::Relaxed), skipped);
    std::thread::scope(|scope| {
        let send = scope.spawn(|| state.submit(Event::Exit));
        for n in 1..=CAPACITY {
            let msg = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(msg.report.failures, n as u32);
            assert_eq!(msg.report.event, Event::Dispatch);
            assert!(msg.done.is_none());
        }
        let msg = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(msg.report.failures, 4096);
        assert_eq!(msg.report.skipped, skipped);
        assert_eq!(msg.report.event, Event::Exit);
        let _ = msg.done.unwrap().send(());
        send.join().unwrap();
    });
    drop(rx);
    state.submit(Event::Panic);
    assert_eq!(state.counts.skipped.load(Ordering::Relaxed), skipped + 1);
}

#[test]
fn no_recursion_or_wait_while_worker_is_starting() {
    let state = State::new(sample(&unique()));
    let starting = state.starting.lock().unwrap();
    state.submit(Event::Panic);
    assert!(state.writer.get().is_none());
    assert_eq!(state.counts.skipped.load(Ordering::Relaxed), 1);
    drop(starting);
    IN_REPORT.with(|flag| {
        flag.set(true);
        state.submit(Event::Panic);
        flag.set(false);
    });
    assert_eq!(state.counts.failures.load(Ordering::Relaxed), 1);
    assert!(state.writer.get().is_none());
    assert!(!state.directory.exists());
}

#[cfg(windows)]
#[test]
fn a_blocked_directory_cannot_leak_or_disable_future_reports() {
    let home = sample(&unique());
    fs::create_dir_all(&home).unwrap();
    let root = home.join("blocked");
    fs::write(&root, b"other file").unwrap();
    let state = State::new(root.clone());
    state.submit(Event::Preferences);
    state.submit(Event::Exit);
    assert_eq!(fs::read(&root).unwrap(), b"other file");
    assert_eq!(state.counts.skipped.load(Ordering::Relaxed), 2);
    fs::rename(&root, home.join("preserved")).unwrap();
    state.submit(Event::Shell);
    state.submit(Event::Exit);
    let rows = inspect(&root);
    assert!(rows.contains(" shell 0 2 2\n"));
    assert!(rows.contains(" exit 0 2 2\n"));
}

#[cfg(windows)]
fn inspect(root: &Path) -> String {
    let mut rows = String::new();
    let mut count = 0;
    for child in fs::read_dir(root).unwrap() {
        let child = child.unwrap();
        let bytes = fs::read(child.path()).unwrap();
        assert!(format::recognizes(
            child.file_name().to_str().unwrap(),
            &bytes
        ));
        rows.push_str(std::str::from_utf8(&bytes).unwrap());
        count += 1;
    }
    assert!((1..=5).contains(&count));
    assert!(!rows.contains("DO-NOT-LOG"));
    assert!(!rows.contains(['\\', '@', ':']));
    rows
}

// Spawn this exact test only. Normal invocations are inert. A test process
// keeps its panic hook isolated from all other libtest threads.
#[cfg(windows)]
#[test]
fn controlled_child() {
    let Ok(name) = std::env::var("LEXIFT_DIAGNOSTIC_PROBE") else {
        return;
    };
    assert!(
        name.len() <= 64
            && !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    );
    let root = sample(&name);
    assert!(root.is_dir());
    let mode = std::env::var("LEXIFT_DIAGNOSTIC_MODE").unwrap();
    let guard = install(root.clone()).unwrap();
    handled();
    handled();
    assert!(guard.0.writer.get().is_none());
    match mode.as_str() {
        "clean" => {}
        "failure" => {
            fault(Event::Preferences);
            fault(Event::Shell);
        }
        "panic" => panic!("DO-NOT-LOG synthetic user@example.test"),
        _ => unreachable!(),
    }
    drop(guard);
    fault(Event::Panic);
}

#[cfg(windows)]
#[test]
fn local_fault_reports_never_contain_the_panic_payload_or_the_profile_path() {
    for mode in ["clean", "failure", "panic"] {
        let name = unique();
        let root = sample(&name);
        fs::create_dir_all(root.parent().unwrap()).unwrap();
        fs::create_dir(&root).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "diagnostics::tests::controlled_child",
                "--test-threads",
                "1",
            ])
            .env("LEXIFT_DIAGNOSTIC_PROBE", &name)
            .env("LEXIFT_DIAGNOSTIC_MODE", mode)
            .output()
            .unwrap();
        assert_eq!(child.status.success(), mode != "panic");
        assert!(!String::from_utf8_lossy(&child.stderr).contains("DO-NOT-LOG"));
        if mode == "clean" {
            assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        } else {
            let rows = inspect(&root);
            if mode == "panic" {
                assert!(rows.contains(" panic 2 1 0\n"));
                assert!(!rows.contains(" exit "));
            } else {
                assert!(rows.contains(" preferences 2 1 0\n"));
                assert!(rows.contains(" shell 2 2 0\n"));
                assert!(rows.contains(" exit 2 2 0\n"));
                assert!(!rows.contains(" panic "));
            }
        }
    }
}

use super::*;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn own_query_matches_native_snapshot() {
    let direct = own_ids().expect("self query unavailable");
    assert!(snapshot_ids().is_ok_and(|snapshot| snapshot == direct));
    assert!(parent_id(Some(direct), || panic!("unexpected fallback")).is_ok());
}

#[test]
fn fallback_is_for_unavailable_api_only() {
    let own = process::id() as usize;
    let parent = if own == 1 { 2 } else { 1 };
    assert!(parent_id(None, || Ok((own, parent))).is_ok_and(|p| p == parent as u32));
    assert!(parent_id(None, || Err(denied())).is_err());
    for pair in [(0, parent), (own + 1, parent), (own, 0), (own, own)] {
        assert!(parent_id(Some(pair), || panic!("invalid ID accepted")).is_err());
        assert!(parent_id(None, || Ok(pair)).is_err());
    }
    #[cfg(target_pointer_width = "64")]
    assert!(parent_id(Some((own, usize::MAX)), || unreachable!()).is_err());
}

const PROBE: &str = "LEXIFT_WORKER_TEST_SUBPROCESS";
const ALLOWED: i32 = 41;
const REFUSED: i32 = 42;

fn probe(path: &Path, mode: &str, input: Stdio, output: Stdio, same: bool) -> i32 {
    let mut child = Command::new(path)
        .args(["--exact", "tests::worker_probe"])
        .env(PROBE, mode)
        .stdin(input)
        .stdout(output)
        .stderr(Stdio::null())
        .spawn()
        .expect("launch test worker");
    // A worker with piped input waits for EOF. Validate the live process,
    // then close stdin to release it even when the image did not match.
    let image = child.stdin.is_some().then(|| verify_child(&child).is_ok());
    drop(child.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll test worker") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("test worker timed out");
        }
        thread::sleep(Duration::from_millis(5));
    };
    if let Some(matched) = image {
        assert_eq!(matched, same);
    }
    status.code().expect("test worker terminated abnormally")
}

#[test]
fn worker_probe() {
    let Ok(mode) = env::var(PROBE) else { return };
    let accepted = verified_parent().is_ok();
    if mode == "relay" {
        assert!(accepted);
        // Same image throughout, but one pair is owned by the grandparent.
        let status = probe(
            &env::current_exe().unwrap(),
            "child",
            Stdio::inherit(),
            Stdio::piped(),
            true,
        );
        process::exit(status);
    }
    assert_eq!(mode, "child");
    let _ = io::stdin().read_exact(&mut [0]);
    process::exit(if accepted { ALLOWED } else { REFUSED });
}

#[test]
fn both_streams_must_come_from_the_immediate_parent() {
    let exe = env::current_exe().unwrap();
    assert_eq!(
        probe(&exe, "child", Stdio::piped(), Stdio::piped(), true),
        ALLOWED
    );
    assert_eq!(
        probe(&exe, "child", Stdio::null(), Stdio::piped(), true),
        REFUSED
    );
    assert_eq!(
        probe(&exe, "child", Stdio::piped(), Stdio::null(), true),
        REFUSED
    );
    assert_eq!(
        probe(&exe, "relay", Stdio::piped(), Stdio::piped(), true),
        REFUSED
    );
}

#[test]
fn another_image_is_refused_on_both_sides() {
    let exe = env::current_exe().unwrap();
    let dir = tempfile::tempdir_in(exe.parent().unwrap()).unwrap();
    let other = dir.path().join("copy.exe");
    fs::copy(&exe, &other).unwrap();
    assert_eq!(
        probe(&other, "child", Stdio::piped(), Stdio::piped(), false),
        REFUSED
    );
    dir.close().unwrap();
}

//! Verifies the same Windows HTTP stack as the released application.
#![cfg(windows)]
use lexift_translation::{Cancel, Client, Error, Provider, Store};
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

#[test]
fn schannel_rejects_untrusted_loopback_certificate_before_http() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/translation-service");
    let mut child = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
        .arg(root.join("untrusted.ps1"))
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let port = lines
        .next()
        .expect("no test port")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::isolated(dir.path().to_owned());
    let config = store.load().unwrap();
    let mut draft = config.draft(Provider::Ollama);
    draft.current_mut().base_url = format!("https://127.0.0.1:{port}");
    let frozen = store.prepare_connection(&config, &draft).unwrap();
    let result = Client::new().unwrap().check(&frozen, &Cancel::new());
    let closed = lines.next().transpose().unwrap();
    let status = child.wait().unwrap();
    assert!(status.success() && closed.as_deref() == Some("closed"));
    assert!(matches!(result, Err(Error::Connect | Error::Network)));
}

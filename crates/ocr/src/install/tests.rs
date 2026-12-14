use super::*;
use crate::{NEVER, manifest::Entry};
use std::{
    io::{self, Cursor},
    net::TcpListener,
    sync::atomic::Ordering,
    thread,
};

fn tiny() -> Manifest {
    Manifest {
        version: "v1".into(),
        compatible_base: "v1".into(),
        runtime_version: "1.22.0".into(),
        url: String::new(),
        bytes: 1,
        sha256: String::new(),
        recognition_batch: 4,
        files: vec![Entry {
            name: "det.onnx".into(),
            bytes: 2,
            sha256: format!("{:x}", Sha256::digest(b"ok")),
        }],
    }
}
fn zip_bytes(entries: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap()
}
#[test]
fn whitelist_missing_extra_traversal_length_hash_and_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let pack = tiny();
    for inputs in [
        zip_bytes(&[]),
        zip_bytes(&[("det.onnx", b"ok"), ("surplus", b"more")]),
        zip_bytes(&[("../outside", b"ok")]),
        zip_bytes(&[("det.onnx", b"bad-size")]),
        zip_bytes(&[("det.onnx", b"no")]),
    ] {
        let stage = tempfile::tempdir_in(root.path()).unwrap();
        assert_eq!(
            extract(inputs, stage.path(), &pack, &NEVER),
            Err(Error::Integrity)
        );
        assert!(!root.path().join("outside").exists());
    }
    let stage = tempfile::tempdir_in(root.path()).unwrap();
    let valid = || zip_bytes(&[("det.onnx", b"ok")]);
    assert_eq!(
        extract(valid(), stage.path(), &pack, &AtomicBool::new(true)),
        Err(Error::Cancelled)
    );
    assert_eq!(extract(valid(), stage.path(), &pack, &NEVER), Ok(()));
}
#[test]
fn short_write_and_full_volume_are_storage_failures() {
    struct Full;
    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::StorageFull.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let bundle = tiny();
    let entry = &bundle.files[0];
    assert_eq!(
        checked_write(&mut &b"ok"[..], &mut Full, entry, &NEVER),
        Err(Error::Storage)
    );
    assert_eq!(
        checked_write(&mut &b"ok"[..], &mut &mut [0; 1][..], entry, &NEVER),
        Err(Error::Storage)
    );
    assert_eq!(
        checked_write(&mut &b"extra"[..], &mut Vec::new(), entry, &NEVER),
        Err(Error::Integrity)
    );
}
#[test]
fn activation_failure_restores_previous_and_never_replaces_valid_payload() {
    let dir = tempfile::tempdir().unwrap();
    let active = dir.path().join("v1");
    let old = dir.path().join("previous");
    let missing = dir.path().join("missing");
    fs::create_dir(&active).unwrap();
    fs::write(active.join("det.onnx"), b"previous").unwrap();
    assert_eq!(
        activate(dir.path(), &missing, &old, &tiny(), &NEVER),
        Err(Error::Storage)
    );
    assert!(!old.exists());
    assert_eq!(fs::read(active.join("det.onnx")).unwrap(), b"previous");
    fs::write(active.join("det.onnx"), b"ok").unwrap();
    activate(dir.path(), &missing, &old, &tiny(), &NEVER).unwrap();
    assert_eq!(fs::read(active.join("det.onnx")).unwrap(), b"ok");
}

#[derive(Clone, Copy)]
enum Fault {
    Missing,
    Size,
    Interrupted,
    Stalled,
}
fn request(fault: Fault) -> Result<()> {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/fixture", server.local_addr().unwrap());
    let cancelled = AtomicBool::new(false);
    thread::scope(|s| {
        let flag = &cancelled;
        let worker = s.spawn(move || {
            server.set_nonblocking(true).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            let mut sock = loop {
                if let Ok((s, _)) = server.accept() {
                    break s;
                }
                assert!(Instant::now() < until, "loopback accept timeout");
                thread::sleep(Duration::from_millis(5));
            };
            sock.set_nonblocking(false).unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut request = [0u8; 2048];
            assert!(sock.read(&mut request).unwrap() > 0);
            match fault {
                Fault::Missing => sock
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                    .unwrap(),
                Fault::Size => sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx")
                    .unwrap(),
                Fault::Interrupted | Fault::Stalled => {
                    write!(
                        sock,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\npart",
                        Pack::Base.download_bytes()
                    )
                    .unwrap();
                    if matches!(fault, Fault::Stalled) {
                        thread::sleep(Duration::from_millis(100));
                        flag.store(true, Ordering::Release);
                        // The client must drop a stalled body without waiting
                        // for another data event or a full HTTP timeout.
                        let mut data = [0u8; 1];
                        assert!(matches!(sock.read(&mut data), Ok(0) | Err(_)));
                    }
                }
            }
        });
        let mut transfer = Transfer {
            pack: Pack::Base,
            file: tempfile::tempfile().unwrap(),
            hash: Sha256::new(),
            received: 0,
            last: Instant::now(),
            cancel: &cancelled,
            progress: |_: Progress| {},
        };
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(transfer.fetch(&address, true));
        worker.join().unwrap();
        result
    })
}

#[test]
fn loopback_status_size_and_interrupted_body_are_distinct() {
    assert_eq!(request(Fault::Missing), Err(Error::Network));
    assert_eq!(request(Fault::Size), Err(Error::Integrity));
    assert_eq!(request(Fault::Interrupted), Err(Error::Network));
}

#[test]
fn hung_body_can_be_cancelled_without_any_new_bytes() {
    let now = Instant::now();
    assert_eq!(request(Fault::Stalled), Err(Error::Cancelled));
    assert!(now.elapsed() < Duration::from_secs(2));
}

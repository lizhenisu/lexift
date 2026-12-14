//! Downloads and explicit local imports share the same authenticated archive
//! pipeline. Only the exact payload changes places with a version directory.
use crate::{Error, Pack, Progress, Result, Stage, cancelled, files, manifest::Manifest};
use files::io_error;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

struct Transfer<'a, F> {
    pack: Pack,
    file: File,
    hash: Sha256,
    received: u64,
    last: Instant,
    cancel: &'a AtomicBool,
    progress: F,
}

impl<F: Fn(Progress)> Transfer<'_, F> {
    fn push(&mut self, bytes: &[u8]) -> Result<()> {
        cancelled(self.cancel)?;
        self.received = self
            .received
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= self.pack.download_bytes())
            .ok_or(Error::Integrity)?;
        self.file.write_all(bytes).map_err(io_error)?;
        self.hash.update(bytes);
        if self.last.elapsed() >= Duration::from_millis(50) {
            self.notify(Stage::Transfer);
        }
        Ok(())
    }
    fn notify(&mut self, stage: Stage) {
        (self.progress)(Progress {
            pack: self.pack,
            stage,
            received: self.received,
            total: self.pack.download_bytes(),
        });
        self.last = Instant::now();
    }

    fn local(&mut self, path: &Path) -> Result<()> {
        let mut source = files::open(path)?;
        if source.metadata().map_err(io_error)?.len() != self.pack.download_bytes() {
            return Err(Error::Integrity);
        }
        let mut buf = [0; 65536];
        loop {
            cancelled(self.cancel)?;
            let n = source.read(&mut buf).map_err(io_error)?;
            if n == 0 {
                return Ok(());
            }
            self.push(&buf[..n])?;
        }
    }

    fn online(&mut self) -> Result<()> {
        let url = &self.pack.manifest().url;
        // A standalone bounded worker owns the runtime. No nested block_on.
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(Error::Busy);
        }
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(io_error)?
            .block_on(self.fetch(url, false))
    }

    async fn fetch(&mut self, url: &str, fixture: bool) -> Result<()> {
        let cancel = self.cancel;
        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .read_timeout(Duration::from_secs(45))
            .referer(false)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() < 6
                    && attempt.url().scheme() == "https"
                    && matches!(
                        attempt.url().host_str(),
                        Some(
                            "github.com"
                                | "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                        )
                    )
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }));
        if fixture {
            #[cfg(test)]
            if !url.starts_with("http://127.0.0.1:") {
                return Err(Error::Network);
            }
            #[cfg(not(test))]
            return Err(Error::Network);
            #[cfg(test)]
            {
                builder = builder
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none());
            }
        } else {
            builder = builder.https_only(true);
        }
        let client = builder.build().map_err(network)?;
        let transfer = async {
            let mut response = client.get(url).send().await.map_err(network)?;
            if response.status() != reqwest::StatusCode::OK {
                return Err(Error::Network);
            }
            if response
                .content_length()
                .is_some_and(|n| n != self.pack.download_bytes())
            {
                return Err(Error::Integrity);
            }
            while let Some(chunk) = response.chunk().await.map_err(network)? {
                self.push(&chunk)?;
            }
            Ok(())
        };
        // Atomic cancellation has no waker. Only an in-flight HTTP transfer
        // owns this timer. Dropping a stalled response also cancels the body.
        let stop = async {
            loop {
                if cancelled(cancel).is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        };
        tokio::select! {biased; _=stop=>Err(Error::Cancelled), result=transfer=>result}
    }
}

fn network(e: reqwest::Error) -> Error {
    if e.is_timeout() {
        Error::Timeout
    } else {
        Error::Network
    }
}

fn extract<R: Read + Seek>(input: R, dir: &Path, m: &Manifest, cancel: &AtomicBool) -> Result<()> {
    let mut archive = zip::ZipArchive::new(input).map_err(|_| Error::Integrity)?;
    if archive.len() != m.files.len() {
        return Err(Error::Integrity);
    }
    let mut seen = vec![false; m.files.len()];
    for n in 0..archive.len() {
        cancelled(cancel)?;
        let mut item = archive.by_index(n).map_err(|_| Error::Integrity)?;
        let index = m
            .files
            .iter()
            .position(|e| e.name.as_bytes() == item.name_raw())
            .ok_or(Error::Integrity)?;
        let entry = &m.files[index];
        if seen[index]
            || !item.is_file()
            || item.is_symlink()
            || item.encrypted()
            || item.size() != entry.bytes
        {
            return Err(Error::Integrity);
        }
        seen[index] = true;
        // Join only the trusted literal names specified in the binary.
        let mut out = File::create_new(dir.join(&entry.name)).map_err(io_error)?;
        checked_write(&mut item, &mut out, entry, cancel)?;
        out.sync_all().map_err(io_error)?;
    }
    Ok(())
}

fn checked_write(
    item: &mut impl Read,
    out: &mut impl Write,
    entry: &crate::manifest::Entry,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut buf = [0; 65536];
    let mut count = 0u64;
    let mut hash = Sha256::new();
    loop {
        cancelled(cancel)?;
        let n = item.read(&mut buf).map_err(|_| Error::Integrity)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > entry.bytes {
            return Err(Error::Integrity);
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(io_error)?;
    }
    if count != entry.bytes || format!("{:x}", hash.finalize()) != entry.sha256 {
        return Err(Error::Integrity);
    }
    Ok(())
}

fn activate(
    root: &Path,
    staged: &Path,
    old: &Path,
    m: &Manifest,
    cancel: &AtomicBool,
) -> Result<()> {
    if !files::root_ok(root)? || files::pending(root)? {
        return Err(Error::PendingRemoval);
    }
    let dest = root.join(&m.version);
    let exists = files::owned(&dest, m)?;
    if exists && files::verify(&dest, m, cancel)? {
        return Ok(());
    }
    cancelled(cancel)?;
    if exists {
        fs::rename(&dest, old).map_err(io_error)?;
    }
    if fs::rename(staged, &dest).is_err() {
        if exists {
            fs::rename(old, &dest).map_err(io_error)?;
        }
        return Err(Error::Storage);
    }
    Ok(())
}
#[cfg(test)]
mod tests;

pub(crate) fn run(
    root: &Path,
    pack: Pack,
    source: Option<&Path>,
    cancel: &AtomicBool,
    progress: impl Fn(Progress),
) -> Result<()> {
    cancelled(cancel)?;
    files::ensure_root(root)?;
    let _guard = files::protect(root)?;
    if files::pending(root)? {
        return Err(Error::PendingRemoval);
    }
    let m = pack.manifest();
    let folder = tempfile::Builder::new()
        .prefix(".incoming-")
        .tempdir_in(root)
        .map_err(io_error)?;
    let draft = folder.path().join("payload");
    let old = folder.path().join("previous");
    let mut incoming = Transfer {
        file: tempfile::tempfile_in(folder.path()).map_err(io_error)?,
        pack,
        hash: Sha256::new(),
        received: 0,
        last: Instant::now(),
        cancel,
        progress,
    };
    incoming.notify(Stage::Transfer);
    cancelled(cancel)?;
    match source {
        Some(path) => incoming.local(path)?,
        None => incoming.online()?,
    }
    cancelled(cancel)?;
    incoming.notify(Stage::Verifying);
    cancelled(cancel)?;
    if incoming.received != m.bytes || format!("{:x}", incoming.hash.finalize_reset()) != m.sha256 {
        return Err(Error::Integrity);
    }
    incoming.file.rewind().map_err(io_error)?;
    fs::create_dir(&draft).map_err(io_error)?;
    extract(&mut incoming.file, &draft, m, cancel)?;
    if !files::verify(&draft, m, cancel)? {
        return Err(Error::Integrity);
    }
    incoming.notify(Stage::Installing);
    cancelled(cancel)?;
    if let Err(e) = activate(root, &draft, &old, m, cancel) {
        // Preserve the previous version if its rollback itself was blocked.
        if old.try_exists().unwrap_or(true) {
            let _ = folder.keep();
        }
        return Err(e);
    }
    // The previous payload is the only part of the temporary tree that
    // didn't originate in this process. Never recursively remove its data.
    if files::erase(&old, m).is_err() {
        let _ = folder.keep();
        return Err(Error::Storage);
    }
    Ok(())
}

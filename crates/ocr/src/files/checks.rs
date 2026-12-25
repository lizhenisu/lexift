//! Bound work to the two immutable catalogs. Never hold an open resource
//! after the inspection returns. No pools, queue, or background preloading.
use super::{Entry, Pack, Path, Resources, Result, Status, cancelled, verify, verify_entries};
use crate::Error;
use std::{sync::atomic::AtomicBool, thread};

#[cfg(test)]
thread_local! {
    pub(crate) static TRIAL: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    pub(crate) static DISPATCHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static NO_THREADS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Use at most the OCR operator budget, including the calling worker.
// One worker on small or unknown hosts and at most two extra threads.
// This is evaluated only on a cold inspection, after the stamp check.
fn budget(logical: usize) -> usize {
    (logical / 4).clamp(1, 3)
}

fn available() -> usize {
    #[cfg(test)]
    if let Some(n) = TRIAL.get() {
        return n.clamp(1, 3);
    }
    thread::available_parallelism().map_or(1, |n| budget(n.get()))
}

// Split once, preserving manifest order, at the boundary nearest half the
// bytes. A file remains intact and is hashed from its own read-only handle.
fn split(files: &[Entry]) -> usize {
    let total = files.iter().map(|e| u128::from(e.bytes)).sum::<u128>();
    files
        .iter()
        .take(files.len().saturating_sub(1))
        .scan(0u128, |sum, file| {
            *sum += u128::from(file.bytes);
            Some(sum.abs_diff(total - *sum))
        })
        .enumerate()
        .min_by_key(|(_, gap)| *gap)
        .map_or(files.len(), |(index, _)| index + 1)
}

pub(super) fn inspect_ready(
    root: &Path,
    report: &mut Resources,
    cancel: &AtomicBool,
) -> Result<()> {
    let base = report.base.status == Status::Damaged;
    let korean = report.korean.status == Status::Damaged;
    if !base && !korean {
        return Ok(());
    }
    let workers = if base { available() } else { 1 };
    #[cfg(test)]
    DISPATCHED.set(1);
    let (base_ok, korean_ok) = if workers == 1 {
        let check = |kind: Pack| verify(&root.join(kind.version()), kind.manifest(), cancel);
        (base && check(Pack::Base)?, korean && check(Pack::Korean)?)
    } else {
        let base_dir = root.join(Pack::Base.version());
        let ext_dir = root.join(Pack::Korean.version());
        let base = &Pack::Base.manifest().files;
        let extra = if korean {
            &Pack::Korean.manifest().files[..]
        } else {
            &[]
        };
        let (a, b) = base.split_at(split(base));
        parallel(&base_dir, a, b, &ext_dir, extra, cancel, workers)?
    };
    cancelled(cancel)?;
    if base_ok {
        report.base.status = Status::Ready;
    }
    if korean_ok && base_ok {
        report.korean.status = Status::Ready;
    }
    Ok(())
}

fn spawn<'scope, 'env: 'scope>(
    scope: &'scope thread::Scope<'scope, 'env>,
    work: impl FnOnce() -> Result<bool> + Send + 'scope,
) -> Option<thread::ScopedJoinHandle<'scope, Result<bool>>> {
    #[cfg(test)]
    if NO_THREADS.get() {
        return None;
    }
    thread::Builder::new().spawn_scoped(scope, work).ok()
}

fn parallel(
    primary: &Path,
    front: &[Entry],
    rest: &[Entry],
    extension: &Path,
    extra: &[Entry],
    cancel: &AtomicBool,
    workers: usize,
) -> Result<(bool, bool)> {
    cancelled(cancel)?;
    thread::scope(|scope| {
        // If a worker cannot start, the caller does that part. Always join
        // every started worker, including on failure or cancellation.
        let second = || verify_entries(primary, rest, cancel);
        let third = || verify_entries(extension, extra, cancel);
        let tail = spawn(scope, second);
        let ext = if workers >= 3 && !extra.is_empty() {
            spawn(scope, third)
        } else {
            None
        };
        #[cfg(test)]
        DISPATCHED.set(1 + usize::from(tail.is_some()) + usize::from(ext.is_some()));
        let first = verify_entries(primary, front, cancel);
        let second = match tail {
            Some(handle) => handle.join().unwrap_or(Err(Error::Runtime)),
            None if matches!(first, Ok(true)) => second(),
            None => Ok(false),
        };
        let third = match ext {
            Some(handle) => handle.join().unwrap_or(Err(Error::Runtime)),
            None if !extra.is_empty() => third(),
            None => Ok(false),
        };
        cancelled(cancel)?;
        let base = first? && second?;
        Ok((base, third?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn entry(name: &str, data: &[u8]) -> Entry {
        Entry {
            name: name.to_owned(),
            bytes: data.len() as u64,
            sha256: format!("{:x}", Sha256::digest(data)),
        }
    }

    #[test]
    fn cold_budget_counts_the_caller_and_caps_temporary_threads() {
        for (logical, workers) in [
            (0, 1),
            (1, 1),
            (4, 1),
            (7, 1),
            (8, 2),
            (11, 2),
            (12, 3),
            (16, 3),
            (32, 3),
            (usize::MAX, 3),
        ] {
            assert_eq!(budget(logical), workers);
        }
    }

    #[test]
    fn split_preserves_order_and_is_bounded_by_input_length() {
        let files = [
            entry("a", &[1]),
            entry("b", &[2; 7]),
            entry("c", &[3; 6]),
            entry("d", &[4; 4]),
        ];
        assert_eq!(split(&files), 2);
        assert_eq!(split(&files[..1]), 1);
        assert_eq!(split(&[]), 0);
    }

    #[test]
    fn a_missing_or_corrupt_part_never_becomes_ready() {
        let root = tempfile::tempdir().unwrap();
        let primary = root.path().join("base");
        let extension = root.path().join("ext");
        std::fs::create_dir(&primary).unwrap();
        std::fs::create_dir(&extension).unwrap();
        let a = [entry("a", b"checked")];
        let b = [entry("b", b"second")];
        let k = [entry("c", b"additional")];
        for n in [2, 3] {
            std::fs::write(primary.join("a"), b"checked").unwrap();
            std::fs::write(primary.join("b"), b"second").unwrap();
            std::fs::write(extension.join("c"), b"additional").unwrap();
            let read = |extra: &[Entry], flag| {
                parallel(
                    &primary,
                    &a,
                    &b,
                    &extension,
                    extra,
                    &AtomicBool::new(flag),
                    n,
                )
            };
            assert_eq!(read(&k, false), Ok((true, true)));
            assert_eq!(super::DISPATCHED.get(), n);
            NO_THREADS.set(true);
            assert_eq!(read(&k, false), Ok((true, true)));
            assert_eq!(super::DISPATCHED.get(), 1);
            NO_THREADS.set(false);
            assert_eq!(read(&[], false), Ok((true, false)));
            assert_eq!(read(&k, true), Err(Error::Cancelled));
            std::fs::write(extension.join("c"), b"wrong-size!").unwrap();
            assert_eq!(read(&k, false), Ok((true, false)));
            std::fs::write(primary.join("b"), b"alter!").unwrap();
            assert_eq!(read(&k, false), Ok((false, false)));
            NO_THREADS.set(true);
            assert_eq!(read(&k, false), Ok((false, false)));
            NO_THREADS.set(false);
            std::fs::remove_file(primary.join("a")).unwrap();
            assert_eq!(read(&k, false), Ok((false, false)));
        }
    }
}

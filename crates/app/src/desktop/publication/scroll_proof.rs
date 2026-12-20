//! Only a prevalidated native test profile may hold a scroll result
//! before commit. Neither the clipboard nor any user folder is consulted.
use super::super::pictures::save::destination::Scope;
use super::{AtomicBool, Error, Ordering, Result};
use std::{
    fs::File,
    io::{ErrorKind, Read},
    path::Path,
    time::Duration,
};

pub(in crate::desktop) enum Stage {
    Copy,
    Window,
    Editor,
}

fn marker(scope: &Scope, path: &Path, stage: Stage) -> Result<bool> {
    scope.verify(path).map_err(|_| Error::Stale)?;
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(Error::Stale),
    };
    let mut bytes = Vec::with_capacity(8);
    file.take(8)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Stale)?;
    Ok(bytes
        == match stage {
            Stage::Copy => b"hold".as_slice(),
            Stage::Window => b"picture".as_slice(),
            Stage::Editor => b"editor".as_slice(),
        })
}

pub(in crate::desktop) fn hold(
    root: &Path,
    stage: Stage,
    stop: &AtomicBool,
    live: impl Fn() -> bool,
) -> Result<()> {
    let scope = Scope {
        root: Some(root.to_path_buf()),
    };
    if !marker(&scope, &root.join("lexift-scroll-copy-delay"), stage)? {
        return Ok(());
    }
    let signal = |name: &str| {
        let path = root.join(name);
        scope.verify(&path).map_err(|_| Error::Stale)?;
        File::create_new(path).map(drop).map_err(|_| Error::Stale)
    };
    signal("lexift-scroll-copy-ready")?;
    signal(wait(stop, live, || {
        std::thread::sleep(Duration::from_millis(10))
    }))?;
    Err(Error::Stale)
}

fn wait(stop: &AtomicBool, live: impl Fn() -> bool, tick: impl Fn()) -> &'static str {
    for _ in 0..360 {
        if stop.load(Ordering::Acquire) || !live() {
            return if stop.load(Ordering::Acquire) {
                "lexift-scroll-copy-cancelled"
            } else {
                "lexift-scroll-copy-stale"
            };
        }
        tick();
    }
    "lexift-scroll-copy-timeout"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn cancellation_precedes_blur_and_the_unattended_wait_is_bounded() {
        let stop = AtomicBool::new(false);
        let count = Cell::new(0);
        let step = || count.set(count.get() + 1);
        assert_eq!(wait(&stop, || true, step), "lexift-scroll-copy-timeout");
        assert_eq!(count.get(), 360);
        assert_eq!(wait(&stop, || false, step), "lexift-scroll-copy-stale");
        assert_eq!(
            wait(
                &stop,
                || {
                    stop.store(true, Ordering::Release);
                    false
                },
                step
            ),
            "lexift-scroll-copy-cancelled"
        );
        assert_eq!(count.get(), 360);
    }
}

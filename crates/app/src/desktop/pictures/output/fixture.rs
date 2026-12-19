//! Delay copying only in an isolated native test profile.
use super::{AtomicBool, Error, Ordering, save::destination::Scope};
use std::{fs, path::PathBuf, time::Duration};

pub(super) fn copy_path(scope: &Scope, stop: &AtomicBool) -> Result<PathBuf, Error> {
    let root = scope.root.as_ref().ok_or(Error::InvalidSource)?;
    let path = root.join("copied.png");
    scope.verify(&path)?;
    if scope.marker("picture-copy-delay").ok().as_deref() != Some("hold") {
        return Ok(path);
    }
    let signal = |name: &str| {
        let marker = root.join(name);
        scope.verify(&marker)?;
        fs::File::create_new(marker)
            .map(drop)
            .map_err(|_| Error::Write)
    };
    signal("picture-copy-ready")?;
    for _ in 0..360 {
        if stop.load(Ordering::Acquire) {
            signal("picture-copy-cancelled")?;
            return Err(Error::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    signal("picture-copy-timeout")?;
    Err(Error::Busy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_test_profile_cannot_create_a_copy_gate() {
        assert_eq!(
            copy_path(&Scope::default(), &AtomicBool::new(false)),
            Err(Error::InvalidSource)
        );
    }
}

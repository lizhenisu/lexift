//! A short-lived, per-user transaction coordinator embedded in the installer.
//! No general-purpose file management commands are exposed.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod deploy;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod profile;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod shell;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match deploy::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(failure) => std::process::ExitCode::from(failure as u8),
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}

#[cfg(any(windows, test))]
fn permits(previous: &str, candidate: &str) -> bool {
    let Ok(previous) = semver::Version::parse(previous) else {
        return false;
    };
    semver::Version::parse(candidate).is_ok_and(|v| !v.cmp_precedence(&previous).is_lt())
}

#[cfg(test)]
mod tests {
    #[test]
    fn enforces_semantic_version_precedence_including_candidates() {
        for (installed, requested, expected) in [
            ("0.1.0-alpha.0", "0.1.0-alpha.1", true),
            ("0.1.0-alpha.9", "0.1.0-alpha.10", true),
            ("0.1.0-rc.1", "0.1.0-alpha.10", false),
            ("0.1.0", "0.1.0-rc.9", false),
            ("0.1.0", "0.1.0", true),
            ("0.1.0+xyz", "0.1.0+abc", true),
            ("0.2", "0.4.0", false),
            ("", "0.1.1", false),
        ] {
            assert_eq!(super::permits(installed, requested), expected);
        }
    }
}

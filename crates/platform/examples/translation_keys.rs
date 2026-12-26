//! Offline, user-invoked Windows entry point for a single translation test slot.
//! No network or credential read API is used by this executable.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "translation_keys/prompt.rs"]
mod prompt;

#[cfg(windows)]
fn main() {
    if std::env::args_os().len() == 1
        && let Ok(path) = std::env::current_exe()
        && let Some((service, id)) = slot(&path)
    {
        prompt::show(service, id);
    } else {
        std::process::exit(2);
    }
}

#[cfg(not(windows))]
fn main() {
    std::process::exit(2);
}

#[cfg(any(windows, test))]
fn slot(path: &std::path::Path) -> Option<(&'static str, &str)> {
    let service = match path.file_name()?.to_str()? {
        "Lexift-Next-DeepL.exe" => "DeepL",
        "Lexift-Next-DeepSeek.exe" => "DeepSeek",
        _ => return None,
    };
    let parent = path.parent()?;
    let id = parent.file_name()?.to_str()?;
    (parent.parent()?.ends_with("target/translation-keys")
        && id.len() == 32
        && id.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')))
    .then_some((service, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn only_the_two_named_offline_entries_in_an_isolated_session_are_accepted() {
        let id = "0123456789abcdef".repeat(2);
        for provider in ["DeepL", "DeepSeek"] {
            let path = format!("target/translation-keys/{id}/Lexift-Next-{provider}.exe");
            assert_eq!(slot(Path::new(&path)), Some((provider, id.as_str())));
            for bad in [
                path.replace("target", "dist"),
                path.replace("translation-keys", "profiles"),
                path.replace(&id, &id.to_uppercase()),
                path.replace(&id, "session"),
                path.replace(&id, &"z".repeat(32)),
                path.replace(provider, "custom"),
                path.replace(".exe", ".exe.bak"),
            ] {
                assert!(slot(Path::new(&bad)).is_none());
            }
        }
    }
}

//! Locate a synthetic image profile when a native-test binary is carried to
//! an offline machine. No environment variable or command line supplies a path.
use super::{Launch, Target};
use std::io;
use std::path::{Path, PathBuf};

impl Launch {
    pub(super) fn fixture_directory(&self, id: &str) -> io::Result<PathBuf> {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let image = std::env::current_exe()?;
        if image.starts_with(workspace) {
            return Ok(workspace.join("target/m3/profiles").join(id));
        }

        // Other native suites bind their own destinations to the original
        // workspace, some in independent processes. Do not relocate those.
        if !matches!(self.target, Target::OpenImage | Target::PinImage)
            || self.live_clipboard
            || self.selection_source.is_some()
            || self.ocr_source.is_some()
            || self.ocr_archives.is_some()
            || self.translation_port.is_some()
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        image_profile(&image, &std::env::current_dir()?, id)
            .filter(|dir| lexift_platform::clipboard::local_output_directory(dir))
            .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
    }
}

fn image_profile(image: &Path, evidence: &Path, id: &str) -> Option<PathBuf> {
    let binaries = image.parent()?;
    let target = binaries.parent()?;
    let (label, nonce) = id.split_once('-')?;
    if !target.is_absolute()
        || !binaries.ends_with("target/m10")
        || !matches!(label, "pzh96" | "pen96" | "pzh120" | "pen120")
        || nonce.len() != 32
        || !nonce.bytes().all(|c| c.is_ascii_hexdigit())
        || evidence.parent()? != target.join("m12/ui")
        || evidence.file_name().is_none()
    {
        return None;
    }
    Some(target.join("m3/profiles").join(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_image_binds_the_profile_to_its_own_evidence_tree() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
        let image = workspace.join("target/m10/probe.exe");
        let evidence = workspace.join("target/m12/ui/run");
        let id = format!("pzh96-{}", "a".repeat(32));
        assert_eq!(
            image_profile(&image, &evidence, &id),
            Some(workspace.join("target/m3/profiles").join(&id))
        );
        for candidate in [
            "pzh96-".to_owned(),
            format!("pzh96-{}.", "a".repeat(31)),
            format!("../{id}"),
            format!("service-{}", "a".repeat(32)),
        ] {
            assert!(image_profile(&image, &evidence, &candidate).is_none());
        }
        let other = workspace.join("other/target/m12/ui/run");
        assert!(image_profile(&image, &other, &id).is_none());
        assert!(image_profile(&image, &evidence.join("deeper"), &id).is_none());
        assert!(image_profile(&workspace.join("probe.exe"), &evidence, &id).is_none());
    }
}

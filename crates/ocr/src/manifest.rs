//! All executable assets, dictionaries and calibration data are pinned at
//! build time. There is no runtime manifest, override URL or external command.
use crate::{Error, Pack, Result};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
pub(crate) struct Entry {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Deserialize)]
pub(crate) struct Manifest {
    pub version: String,
    pub compatible_base: String,
    pub runtime_version: String,
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
    pub files: Vec<Entry>,
    pub recognition_batch: u32,
}

impl Manifest {
    pub fn entry(&self, name: &str) -> Result<&Entry> {
        self.files
            .iter()
            .find(|e| e.name == name)
            .ok_or(Error::Integrity)
    }

    pub fn validate(&self, kind: Pack) -> Result<()> {
        let (version, required): (_, &[_]) = match kind {
            Pack::Base => (
                "v1",
                &[
                    "LICENSE-ONNXRuntime.txt",
                    "LICENSE-PaddleOCR.txt",
                    "NOTICES-ONNXRuntime.txt",
                    "det.onnx",
                    "onnxruntime.dll",
                    "onnxruntime_providers_shared.dll",
                    "universal.onnx",
                    "universal.txt",
                ],
            ),
            Pack::Korean => (
                "korean-v1",
                &["LICENSE-PaddleOCR.txt", "korean.onnx", "korean.txt"],
            ),
        };
        if self.version != version
            || self.compatible_base != "v1"
            || self.runtime_version != "1.22.0"
            || self.recognition_batch != 4
        {
            return Err(Error::Incompatible);
        }
        let sha = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
        if self.files.len() != required.len()
            || !sha(&self.sha256)
            || self.bytes == 0
            || self.bytes > 64 * 1024 * 1024
            || !self
                .url
                .starts_with("https://github.com/lizhenisu/lexift/releases/download/ocr-v1/")
        {
            return Err(Error::Integrity);
        }
        for &name in required {
            let entry = self.entry(name)?;
            if entry.bytes == 0 || entry.bytes > 32 * 1024 * 1024 || !sha(&entry.sha256) {
                return Err(Error::Integrity);
            }
        }
        Ok(())
    }
}

impl Pack {
    pub(crate) fn manifest(self) -> &'static Manifest {
        static BASE: OnceLock<Manifest> = OnceLock::new();
        static KOREAN: OnceLock<Manifest> = OnceLock::new();
        let (cell, text) = match self {
            Self::Base => (&BASE, include_str!("assets.json")),
            Self::Korean => (&KOREAN, include_str!("korean-assets.json")),
        };
        cell.get_or_init(|| {
            let manifest: Manifest = serde_json::from_str(text).expect("compiled OCR catalog");
            manifest
                .validate(self)
                .expect("invalid compiled OCR catalog");
            manifest
        })
    }
    pub fn version(self) -> &'static str {
        &self.manifest().version
    }
    /// Exact installed payloads. The uninstaller never enumerates a directory
    /// or trusts resource names and digests from a runtime manifest.
    pub fn payload(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.manifest()
            .files
            .iter()
            .map(|entry| (entry.name.as_str(), entry.sha256.as_str()))
    }
    pub fn download_bytes(self) -> u64 {
        self.manifest().bytes
    }
    pub fn installed_bytes(self) -> u64 {
        self.manifest().files.iter().map(|e| e.bytes).sum()
    }
    /// Catalog sizes of detection, recognition including its dictionary,
    /// and runtime plus licenses, in that order.
    pub fn component_bytes(self) -> [u64; 3] {
        let mut sizes = [0; 3];
        for file in &self.manifest().files {
            let index = match file.name.as_str() {
                "det.onnx" => 0,
                "universal.onnx" | "universal.txt" | "korean.onnx" | "korean.txt" => 1,
                _ => 2,
            };
            sizes[index] += file.bytes;
        }
        sizes
    }
    pub fn filename(self) -> &'static str {
        self.manifest()
            .url
            .rsplit('/')
            .next()
            .expect("compiled resource name")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_binds_compatible_versions_and_all_licensed_payloads() {
        assert_eq!(Pack::Base.download_bytes(), 28_579_850);
        assert_eq!(Pack::Base.installed_bytes(), 41_213_107);
        assert_eq!(Pack::Korean.download_bytes(), 8_332_170);
        assert_eq!(Pack::Korean.installed_bytes(), 13_467_974);
        assert_eq!(
            Pack::Base.component_bytes(),
            [4_748_769, 21_247_711, 15_216_627]
        );
        assert_eq!(Pack::Korean.component_bytes(), [0, 13_456_598, 11_376]);
        let mut changed: Manifest =
            serde_json::from_str(include_str!("korean-assets.json")).unwrap();
        changed.compatible_base = "next".into();
        assert_eq!(changed.validate(Pack::Korean), Err(Error::Incompatible));
        changed.compatible_base = Pack::Base.version().into();
        changed.files[1].name = "../other".into();
        assert_eq!(changed.validate(Pack::Korean), Err(Error::Integrity));
    }
}

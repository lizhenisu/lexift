use super::*;
use std::{
    env,
    fs::{self, OpenOptions},
    os::windows::fs::MetadataExt,
    path::Path,
    ptr::NonNull,
    slice,
};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW,
};
use zeroize::Zeroize;

struct Record(NonNull<CREDENTIALW>);
impl Drop for Record {
    fn drop(&mut self) {
        // SAFETY: Our single CredReadW allocation owns its blob until CredFree.
        unsafe {
            let item = self.0.as_ref();
            if !item.CredentialBlob.is_null() && item.CredentialBlobSize != 0 {
                slice::from_raw_parts_mut(item.CredentialBlob, item.CredentialBlobSize as usize)
                    .zeroize();
            }
            CredFree(self.0.as_ptr().cast());
        }
    }
}

fn load(id: &str, provider: Provider) -> Result<Secret> {
    let label = match provider {
        Provider::DeepL => "DeepL",
        Provider::DeepSeek => "DeepSeek",
        _ => return Err(Error::Restricted),
    };
    let target: Vec<u16> = format!("LexiftNext.Verification.v1/{id}/{label}")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut raw = std::ptr::null_mut();
    // SAFETY: Input is terminated and raw receives the owned record.
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
        return Err(Error::Credentials);
    }
    let buffer = Record(NonNull::new(raw).ok_or(Error::Credentials)?);
    // SAFETY: This reference cannot escape buffer's lifetime.
    let value = unsafe { buffer.0.as_ref() };
    require(
        value.Persist == CRED_PERSIST_SESSION
            && value.Type == CRED_TYPE_GENERIC
            && (8..=240).contains(&value.CredentialBlobSize)
            && !value.CredentialBlob.is_null(),
    )?;
    // SAFETY: Only the record's checked byte length is read.
    let bytes =
        unsafe { slice::from_raw_parts(value.CredentialBlob, value.CredentialBlobSize as usize) };
    require(bytes.iter().all(u8::is_ascii_graphic))?;
    Secret::new(bytes.to_vec()).map_err(|_| Error::InvalidSecret)
}

fn directory(path: &Path) -> Result<()> {
    let data = fs::symlink_metadata(path).map_err(|_| Error::Restricted)?;
    require(data.is_dir() && data.file_attributes() & 0x400 == 0)
}

pub(super) fn authorized() -> Result<(Budget, Secret)> {
    // Normal cargo test (including a broad --ignored run) cannot opt in.
    let args = env::args().skip(1).collect::<Vec<_>>();
    require(
        args == [
            "--exact",
            "client::allowance::approved_online_translation",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ],
    )?;
    let plan = env::var("LEXIFT_TEST_APPROVED_TRANSLATION").map_err(|_| Error::Restricted)?;
    let mut budget = Budget::parse(&plan)?;
    let location = env::current_dir().map_err(|_| Error::Restricted)?;
    let id = location
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or(Error::Restricted)?;
    require(id.len() == 32 && id.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')))?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or(Error::Restricted)?;
    let target = root.join("target");
    let entries = target.join("translation-keys");
    require(location == entries.join(id))?;
    for folder in [root, &target, &entries, &location] {
        directory(folder)?;
    }
    let provider = budget.service.provider();
    let guard = location.join(if provider == Provider::DeepL {
        "deepl.used"
    } else {
        "deepseek.used"
    });
    require(guard.try_exists().is_ok_and(|exists| !exists))?;
    let key = load(id, provider)?;
    // The service is inferred in memory only. No credential goes to a
    // second origin on failure, and the caller cannot choose an arbitrary URL.
    if provider == Provider::DeepL {
        let detected = match Store::deepl_origin(&key) {
            url if url == Service::Free.base() => Service::Free,
            url if url == Service::Pro.base() => Service::Pro,
            _ => return Err(Error::Restricted),
        };
        if plan.starts_with("DeepLAuto ") {
            budget.service = detected;
        }
        require(detected == budget.service)?;
    }
    // A crash, timeout or HTTP rejection does not renew the same authorization.
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(guard)
        .map_err(|_| Error::Restricted)?;
    Ok((budget, key))
}

//! Current user's generic credentials on this machine. Never search other
//! names or fall back to a shared target, a file or a process cache.

use std::ptr::{NonNull, null_mut};

use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_NO_SUCH_LOGON_SESSION, ERROR_NOT_FOUND, ERROR_SERVICE_DISABLED,
        ERROR_SERVICE_NOT_ACTIVE, GetLastError,
    },
    Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    },
};

use crate::{CredentialError, Secret, ServiceKey, credentials::wipe};

fn target(key: &ServiceKey) -> Vec<u16> {
    "LexiftNext.Service.v1/"
        .encode_utf16()
        .chain(key.as_str().encode_utf16())
        .chain([0])
        .collect()
}

fn error(code: u32) -> CredentialError {
    match code {
        ERROR_ACCESS_DENIED => CredentialError::AccessDenied,
        ERROR_NO_SUCH_LOGON_SESSION | ERROR_SERVICE_DISABLED | ERROR_SERVICE_NOT_ACTIVE => {
            CredentialError::Unavailable
        }
        _ => CredentialError::System(code),
    }
}

pub(crate) fn write(key: &ServiceKey, secret: &Secret) -> Result<(), CredentialError> {
    let mut name = target(key);
    let bytes = secret.expose();
    let record = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: CredWriteW borrows the credential and its contents as input only.
    // Both buffers outlive the synchronous call. Secret enforces the native limit.
    unsafe {
        if CredWriteW(&record, 0) == 0 {
            return Err(error(GetLastError()));
        }
    }
    Ok(())
}

pub(crate) fn delete(key: &ServiceKey) -> Result<bool, CredentialError> {
    let name = target(key);
    // SAFETY: The NUL-terminated target lives for the entire call.
    unsafe {
        if CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 {
            return Ok(true);
        }
        match GetLastError() {
            ERROR_NOT_FOUND => Ok(false),
            code => Err(error(code)),
        }
    }
}

/// Own the single allocation returned by CredReadW, including its blob.
struct ReadBuffer(NonNull<CREDENTIALW>);

impl ReadBuffer {
    fn copy_secret(&self) -> Result<Secret, CredentialError> {
        // SAFETY: A successful CredReadW produced this record, still owned by self.
        let record = unsafe { self.0.as_ref() };
        if record.Type != CRED_TYPE_GENERIC
            || record.CredentialBlob.is_null()
            || !(1..=CRED_MAX_CREDENTIAL_BLOB_SIZE).contains(&record.CredentialBlobSize)
        {
            return Err(CredentialError::InvalidRecord);
        }
        // SAFETY: The blob is part of the live allocation and the byte count
        // supplied by WinCred is nonzero and within its documented limit.
        let bytes = unsafe {
            std::slice::from_raw_parts(record.CredentialBlob, record.CredentialBlobSize as usize)
        };
        Secret::new(bytes.to_vec())
    }
}

impl Drop for ReadBuffer {
    fn drop(&mut self) {
        // SAFETY: We own this WinCred buffer exclusively. The blob's pointer
        // and length come from the same successful call. No borrow survives
        // this wipe or the one matching CredFree.
        unsafe {
            let record = self.0.as_ref();
            let len = record.CredentialBlobSize as usize;
            if !record.CredentialBlob.is_null() && len > 0 && len <= isize::MAX as usize {
                wipe(std::slice::from_raw_parts_mut(record.CredentialBlob, len));
            }
            CredFree(self.0.as_ptr().cast());
        }
    }
}

pub(crate) fn read(key: &ServiceKey) -> Result<Option<Secret>, CredentialError> {
    let name = target(key);
    let mut raw = null_mut();
    // SAFETY: Both input and output pointers are valid for this call. A
    // successful call transfers ownership of the record to the guard below.
    unsafe {
        if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
            return match GetLastError() {
                ERROR_NOT_FOUND => Ok(None),
                code => Err(error(code)),
            };
        }
    }
    let record = ReadBuffer(NonNull::new(raw).ok_or(CredentialError::InvalidRecord)?);
    record.copy_secret().map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_and_errors_stay_in_the_application_namespace() {
        let key = ServiceKey::new("provider-1").unwrap();
        assert_eq!(
            String::from_utf16(&target(&key)).unwrap(),
            "LexiftNext.Service.v1/provider-1\0"
        );
        assert_eq!(
            error(ERROR_NO_SUCH_LOGON_SESSION),
            CredentialError::Unavailable
        );
        assert_eq!(error(ERROR_SERVICE_DISABLED), CredentialError::Unavailable);
        assert_eq!(
            error(ERROR_SERVICE_NOT_ACTIVE),
            CredentialError::Unavailable
        );
        assert_eq!(error(ERROR_ACCESS_DENIED), CredentialError::AccessDenied);
        assert_eq!(error(1), CredentialError::System(1));
    }

    #[cfg(feature = "native-tests")]
    #[test]
    #[ignore = "writes and removes one random temporary Next credential"]
    fn temporary_credential_isolated_round_trip() -> Result<(), CredentialError> {
        use crate::{CredentialStore, credentials::WIPED};
        use windows_sys::{Win32::System::Com::CoCreateGuid, core::GUID};

        struct Cleanup<'a>(Option<&'a ServiceKey>);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                if let Some(key) = self.0.take() {
                    let _ = CredentialStore::system().delete(key);
                }
            }
        }

        let mut guid = GUID::from_u128(0);
        // SAFETY: A single writable GUID remains live until CoCreateGuid returns.
        assert_eq!(unsafe { CoCreateGuid(&mut guid) }, 0);
        let key = ServiceKey::new(&format!(
            "native-check-{:08x}{:04x}{:04x}{:016x}",
            guid.data1,
            guid.data2,
            guid.data3,
            u64::from_be_bytes(guid.data4)
        ))?;
        let store = CredentialStore::system();
        assert!(store.read(&key)?.is_none());
        let first = Secret::new(vec![0x52, 0, 0xaa, 0xff, 0, 0x11])?;
        store.write(&key, &first)?;
        let mut cleanup = Cleanup(Some(&key));
        let disabled = CredentialStore::unavailable_for_test();
        let replacement = Secret::new(vec![0x5a; CRED_MAX_CREDENTIAL_BLOB_SIZE as usize])?;
        assert_eq!(
            disabled.write(&key, &replacement),
            Err(CredentialError::Unavailable)
        );
        assert_eq!(disabled.delete(&key), Err(CredentialError::Unavailable));
        assert_eq!(
            disabled.read(&key).unwrap_err(),
            CredentialError::Unavailable
        );
        let verify = |value: &Secret| -> Result<(), CredentialError> {
            let before = WIPED.get();
            let result = store.read(&key)?.expect("test credential missing");
            assert!(result.expose() == value.expose(), "round-trip mismatch");
            assert_eq!(WIPED.get() - before, value.expose().len());
            drop(result);
            assert_eq!(WIPED.get() - before, value.expose().len() * 2);
            Ok(())
        };
        verify(&first)?;
        store.write(&key, &replacement)?;
        verify(&replacement)?;
        assert!(store.delete(&key)?);
        cleanup.0 = None;
        assert!(store.read(&key)?.is_none());
        assert!(!store.delete(&key)?);
        Ok(())
    }
}

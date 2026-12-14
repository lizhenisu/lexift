//! Exact-key credential access for Lexift Next. Call on a background worker.
//! The store does not enumerate, cache, log, or persist a fallback secret.

use std::{error::Error, fmt};
use zeroize::Zeroize;

use crate::native::credentials as backend;

/// An application service ID, not a native credential target or a user name.
/// Store this reference, never the associated credential, in ordinary settings.
#[derive(Clone, Eq, PartialEq, Hash)]
pub struct ServiceKey(String);

impl ServiceKey {
    pub fn new(id: &str) -> Result<Self, CredentialError> {
        if id.is_empty()
            || id.len() > 64
            || !id.as_bytes()[0].is_ascii_lowercase()
            || !id.split(['.', '-', '_']).all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            })
        {
            return Err(CredentialError::InvalidServiceKey);
        }
        Ok(Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Sensitive bytes held for the duration of one request. Take ownership of the
/// original allocation, avoid implicit copying, and expose only an explicit borrow.
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Result<Self, CredentialError> {
        // Adopt even invalid input so rejection runs the same cleanup.
        let secret = Self(bytes);
        if secret.0.is_empty() {
            return Err(CredentialError::EmptySecret);
        }
        if secret.0.len() > 2560 {
            return Err(CredentialError::SecretTooLarge);
        }
        Ok(secret)
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.spare_capacity_mut().zeroize();
        wipe(&mut self.0);
    }
}

pub(crate) fn wipe(bytes: &mut [u8]) {
    bytes.zeroize();
    #[cfg(test)]
    {
        // Observe memory while still owned. Never read a deallocated buffer.
        assert!(bytes.iter().all(|&byte| byte == 0), "secret was not wiped");
        WIPED.with(|count| count.set(count.get() + bytes.len()));
    }
}

#[cfg(test)]
thread_local! { pub(crate) static WIPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Typed errors carry neither the credential target nor secret material.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CredentialError {
    InvalidServiceKey,
    EmptySecret,
    SecretTooLarge,
    InvalidRecord,
    AccessDenied,
    Unavailable,
    System(u32),
}

impl Error for CredentialError {}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidServiceKey => f.write_str("invalid credential reference"),
            Self::EmptySecret => f.write_str("empty credential"),
            Self::SecretTooLarge => f.write_str("credential exceeds storage limit"),
            Self::InvalidRecord => f.write_str("invalid credential record"),
            Self::AccessDenied => f.write_str("credential access denied"),
            Self::Unavailable => f.write_str("credential store unavailable"),
            Self::System(code) => write!(f, "credential operation failed ({code})"),
        }
    }
}

/// Access the operating system's private user credential store, one target
/// at a time. No method accepts an arbitrary native target or search pattern.
#[derive(Clone, Copy)]
pub struct CredentialStore {
    #[cfg(any(test, feature = "native-tests"))]
    unavailable: bool,
}

impl CredentialStore {
    pub const fn system() -> Self {
        Self {
            #[cfg(any(test, feature = "native-tests"))]
            unavailable: false,
        }
    }

    #[cfg(any(test, feature = "native-tests"))]
    pub const fn unavailable_for_test() -> Self {
        Self { unavailable: true }
    }

    fn ensure_available(&self) -> Result<(), CredentialError> {
        #[cfg(any(test, feature = "native-tests"))]
        if self.unavailable {
            return Err(CredentialError::Unavailable);
        }
        Ok(())
    }

    /// None means the exact service has no credential. Store failures are errors.
    pub fn read(&self, key: &ServiceKey) -> Result<Option<Secret>, CredentialError> {
        self.ensure_available()?;
        backend::read(key)
    }

    pub fn write(&self, key: &ServiceKey, secret: &Secret) -> Result<(), CredentialError> {
        self.ensure_available()?;
        backend::write(key, secret)
    }

    /// Returns false if the exact record was already absent.
    pub fn delete(&self, key: &ServiceKey) -> Result<bool, CredentialError> {
        self.ensure_available()?;
        backend::delete(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_ids_cannot_escape_the_namespace() {
        for id in [
            "",
            "a\0b",
            "../old",
            "foo:bar",
            r"a\b",
            "*",
            "a..b",
            "a--b",
            ".start",
            "end-",
            "a b",
            "r#value",
            "A",
            "9a",
            "服务",
            &"a".repeat(65),
        ] {
            assert!(matches!(
                ServiceKey::new(id),
                Err(CredentialError::InvalidServiceKey)
            ));
        }
        for id in ["a", "translate.cloud-v1", "provider_1", &"a".repeat(64)] {
            assert_eq!(ServiceKey::new(id).unwrap().as_str(), id);
        }
    }

    #[test]
    fn debug_is_constant_and_drop_wipes_accepted_and_rejected_input() {
        let before = WIPED.get();
        let secret = Secret::new(vec![0x5a; 2560]).unwrap();
        assert_eq!(format!("{secret:?}"), "Secret([redacted])");
        assert_eq!(format!("{secret:#?}"), "Secret([redacted])");
        drop(secret);
        assert_eq!(WIPED.get() - before, 2560);
        assert_eq!(
            Secret::new(vec![0x6b; 2561]).unwrap_err(),
            CredentialError::SecretTooLarge
        );
        assert_eq!(WIPED.get() - before, 5121);
        assert_eq!(
            Secret::new(Vec::new()).unwrap_err(),
            CredentialError::EmptySecret
        );
    }

    #[test]
    fn unavailable_is_not_reported_as_absent_or_as_success() {
        let store = CredentialStore::unavailable_for_test();
        let key = ServiceKey::new("test.disabled").unwrap();
        let value = Secret::new(vec![0x55; 32]).unwrap();
        assert_eq!(store.read(&key).unwrap_err(), CredentialError::Unavailable);
        assert_eq!(store.write(&key, &value), Err(CredentialError::Unavailable));
        assert_eq!(store.delete(&key), Err(CredentialError::Unavailable));
    }
}

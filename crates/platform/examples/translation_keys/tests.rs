use super::*;

#[test]
fn only_opaque_header_values_are_accepted_without_normalization() {
    let demo = "X".repeat(37);
    for input in [&demo, &".".repeat(8), &"~".repeat(240)] {
        assert!(bytes(&wide(input)).is_some_and(|buf| buf.as_slice() == input.as_bytes()));
    }
    for input in [
        "",
        "!",
        "invalid example",
        "leading   ",
        "extra\nline",
        "键值不能包含非英文字符",
        &"A".repeat(241),
    ] {
        assert!(bytes(&wide(input)).is_none());
    }
    assert!(bytes(&[55; 20]).is_none());
}

#[test]
fn each_provider_and_session_has_its_own_non_application_target() {
    let name = target("DeepL", "one");
    assert_eq!(name, wide("LexiftNext.Verification.v1/one/DeepL"));
    assert_ne!(name, target("DeepSeek", "one"));
    assert_ne!(name, target("DeepL", "two"));
    assert!(!name.starts_with(&"LexiftNext.Service.v1/".encode_utf16().collect::<Vec<_>>()));
}

#[cfg(feature = "native-tests")]
#[test]
#[ignore = "writes and removes only one new synthetic session credential"]
fn synthetic_session_entry_is_not_machine_persistent() {
    use std::{ptr::null_mut, slice};
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW};

    // This non-provider suffix is not valid for any user entry. No key list
    // or other logon data is queried, even if creating the test entry fails.
    let probe_id = nonce().unwrap();
    let id = probe_id.as_str();
    let name = target("SyntheticProbe", id);
    let mut example = Zeroizing::new(vec![b'A'; 32]);
    assert!(write("SyntheticProbe", id, &mut example));
    let mut record = null_mut();
    // SAFETY: The generated target lives until the end of the test. A
    // successful read returns a single record freed exactly once.
    let (ok, removed) = unsafe {
        let result = CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut record);
        let ok = if result != 0 && !record.is_null() {
            let item = &*record;
            let same = item.Persist == CRED_PERSIST_SESSION
                && item.Type == CRED_TYPE_GENERIC
                && item.CredentialBlobSize == 32
                && !item.CredentialBlob.is_null()
                && slice::from_raw_parts(item.CredentialBlob, 32) == example.as_slice();
            CredFree(record.cast());
            same
        } else {
            false
        };
        (ok, CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0)
    };
    assert!(removed && ok);
}

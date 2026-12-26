use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, ERROR_SUCCESS},
    Globalization::GetUserDefaultUILanguage,
    Security::Credentials::{
        CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW, CREDUI_FLAGS_ALWAYS_SHOW_UI,
        CREDUI_FLAGS_DO_NOT_PERSIST, CREDUI_FLAGS_EXCLUDE_CERTIFICATES,
        CREDUI_FLAGS_GENERIC_CREDENTIALS, CREDUI_FLAGS_KEEP_USERNAME, CREDUI_INFOW,
        CREDUI_MAX_USERNAME_LENGTH, CredUIPromptForCredentialsW, CredWriteW,
    },
    System::Com::CoCreateGuid,
    UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW},
};
use zeroize::Zeroizing;

const FLAGS: u32 = CREDUI_FLAGS_GENERIC_CREDENTIALS
    | CREDUI_FLAGS_DO_NOT_PERSIST
    | CREDUI_FLAGS_ALWAYS_SHOW_UI
    | CREDUI_FLAGS_KEEP_USERNAME
    | CREDUI_FLAGS_EXCLUDE_CERTIFICATES;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn target(service: &str, id: &str) -> Vec<u16> {
    wide(&format!("LexiftNext.Verification.v1/{id}/{service}"))
}

fn bytes(password: &[u16]) -> Option<Zeroizing<Vec<u8>>> {
    let end = password.iter().position(|&ch| ch == 0)?;
    // Keys are opaque header values. Do not trim, transcode Unicode, or
    // accept a value which might have filled and truncated the input field.
    if !(8..=240).contains(&end) || !password[..end].iter().all(|ch| (33..=126).contains(ch)) {
        return None;
    }
    let mut key = Zeroizing::new(Vec::with_capacity(end));
    key.extend(password[..end].iter().map(|&ch| ch as u8));
    Some(key)
}

fn write(service: &str, id: &str, key: &mut [u8]) -> bool {
    let mut dest = target(service, id);
    let mut user = wide(service);
    let record = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: dest.as_mut_ptr(),
        UserName: user.as_mut_ptr(),
        CredentialBlobSize: key.len() as u32,
        CredentialBlob: key.as_mut_ptr(),
        Persist: CRED_PERSIST_SESSION,
        ..Default::default()
    };
    // SAFETY: The three inputs are owned for the duration of this synchronous
    // call. Never fall back to machine persistence if the session is unavailable.
    unsafe { CredWriteW(&record, 0) != 0 }
}

fn nonce() -> Result<String, ()> {
    let mut fresh = windows_sys::core::GUID::default();
    // SAFETY: One writable GUID. No COM object is retained.
    if unsafe { CoCreateGuid(&mut fresh) } < 0 {
        return Err(());
    }
    Ok(format!(
        "{:08x}{:04x}{:04x}{:016x}",
        fresh.data1,
        fresh.data2,
        fresh.data3,
        u64::from_be_bytes(fresh.data4)
    ))
}

fn ask(service: &str, id: &str, title: &[u16], message: &[u16]) -> Result<bool, ()> {
    // The UI target is ephemeral and distinct from the storage target. In
    // particular, reopening the tool must never prefill a saved test key.
    let ephemeral = wide(&format!("LexiftNext.Input.v1/{}", nonce()?));
    let info = CREDUI_INFOW {
        cbSize: size_of::<CREDUI_INFOW>() as u32,
        pszMessageText: message.as_ptr(),
        pszCaptionText: title.as_ptr(),
        ..Default::default()
    };
    let user = wide(service);
    let mut name = Zeroizing::new([0u16; CREDUI_MAX_USERNAME_LENGTH as usize + 1]);
    name[..user.len()].copy_from_slice(&user);
    let mut password = Zeroizing::new([0u16; 257]);
    let mut save = 0;
    // SAFETY: The prompt is synchronous. Input strings are terminated and
    // the mutable buffers have room for the indicated number of UTF-16 units.
    let status = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            ephemeral.as_ptr(),
            null(),
            0,
            name.as_mut_ptr(),
            name.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            FLAGS,
        )
    };
    if status == ERROR_CANCELLED {
        return Ok(false);
    }
    if status != ERROR_SUCCESS || save != 0 || name.get(..user.len()) != Some(user.as_slice()) {
        return Err(());
    }
    let mut key = bytes(&password[..]).ok_or(())?;
    drop(password);
    write(service, id, &mut key).then_some(true).ok_or(())
}

pub(super) fn show(service: &str, id: &str) {
    // SAFETY: No pointer arguments. Only the language ID is queried.
    let zh = (unsafe { GetUserDefaultUILanguage() } & 0x3ff) == 4;
    let title = wide(&format!("Lexift Next · {service}"));
    let message = wide(&if zh {
        format!(
            "请在密码框输入 {service} 专用测试密钥。不要输入账户密码。只更新本轮的 Windows 会话凭据，注销后失效。此操作不联网。"
        )
    } else {
        format!(
            "Enter the {service} test API key in the password field. Do not use an account password. This only updates the test credential for this Windows sign-in. No network requests."
        )
    });
    let (text, icon) = match ask(service, id, &title, &message) {
        Ok(false) => return,
        Ok(true) => (
            if zh {
                "测试密钥已存入当前登录会话。尚未调用服务。"
            } else {
                "Test key saved for this sign-in. No service was called."
            },
            MB_ICONINFORMATION,
        ),
        Err(()) => (
            if zh {
                "未能保存测试密钥。请检查输入及 Windows 凭据管理器。"
            } else {
                "Could not save this test key. Check the input and Windows Credential Manager."
            },
            MB_ICONERROR,
        ),
    };
    // SAFETY: Both strings are fixed, terminated, and alive for the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            title.as_ptr(),
            MB_OK | icon,
        )
    };
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

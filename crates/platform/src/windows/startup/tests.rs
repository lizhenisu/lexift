use super::*;

#[test]
fn untrusted_paths_cannot_add_a_login_argument() {
    for bad in [r"relative.exe", "C:\\bad\0name.exe", "C:\\a.exe\" --other"] {
        assert_eq!(
            command(Path::new(bad)).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
    }
    let prefix = r"C:\";
    let suffix = r#".exe" --background"#;
    let count = MAX_COMMAND - 1 - prefix.len() - suffix.len();
    let limit = format!("{prefix}{}.exe", "中".repeat(count));
    assert_eq!(command(Path::new(&limit)).unwrap().len(), MAX_COMMAND + 1);
    assert!(command(Path::new(&format!("{limit}x"))).is_err());
}

#[test]
fn unicode_and_spaces_remain_one_executable_argument() -> Result<()> {
    use windows_sys::Win32::{Foundation::LocalFree, UI::Shell::CommandLineToArgvW};

    let path = r"C:\工具 目录\Lexift Next\lexift-next.exe";
    let value = command(Path::new(path))?;
    assert_eq!(
        String::from_utf16(&value).unwrap(),
        format!("\"{path}\" --background\0")
    );
    let mut argc = 0;
    // SAFETY: Input is a terminated string and argc points to writable memory.
    let args = unsafe { CommandLineToArgvW(value.as_ptr(), &mut argc) };
    if args.is_null() {
        return Err(Error::last_os_error());
    }
    // SAFETY: The system returned argc terminated strings in one allocation.
    // Copy only fixture bytes before freeing that allocation exactly once.
    let parsed: Vec<Vec<u16>> = unsafe {
        let words = std::slice::from_raw_parts(args, argc as usize);
        let result = words
            .iter()
            .map(|word| {
                let mut n = 0;
                while *word.add(n) != 0 {
                    n += 1;
                }
                std::slice::from_raw_parts(*word, n + 1).to_vec()
            })
            .collect();
        LocalFree(args.cast());
        result
    };
    assert_eq!(parsed, [wide(path), wide("--background")]);
    Ok(())
}

#[test]
fn fixture_id_never_selects_a_real_startup_location() -> Result<()> {
    fn assert_thread_safe<T: Clone + Send + Sync>() {}
    assert_thread_safe::<Startup>();
    for id in [
        "",
        ".",
        "..",
        r"..\Run",
        "a/b",
        "a\0b",
        "a b",
        "名",
        &"a".repeat(65),
    ] {
        assert!(Startup::for_test(id).is_err());
    }
    assert_eq!(
        Startup::for_test("app_Test-42")?.path(),
        wide(r"Software\LexiftNext\Tests\app_Test-42\Run")
    );
    assert!(Startup::for_test(&"z".repeat(64)).is_ok());
    Ok(())
}

#[cfg(feature = "native-tests")]
fn verify_registered_command(fixture: &Startup) -> Result<()> {
    use windows_sys::{
        Win32::{
            Foundation::ERROR_SUCCESS,
            System::Registry::{HKEY_CURRENT_USER, RRF_NOEXPAND, RRF_RT_REG_SZ, RegGetValueW},
        },
        core::w,
    };

    assert!(matches!(fixture.scope, Scope::Test(_)));
    let path = fixture.path();
    let mut data = [0u16; MAX_COMMAND + 1];
    let mut bytes = size_of_val(&data) as u32;
    // SAFETY: Read the fixture with a different registry API. The exact test
    // path and stack array remain valid for this call. No actual Run access.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            w!("LexiftNext"),
            RRF_NOEXPAND | RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    assert_eq!(status, ERROR_SUCCESS);
    assert_eq!(bytes as usize, size_of_val(fixture.command.as_slice()));
    assert!(data[..fixture.command.len()] == fixture.command);

    let read_only = Key::read_only(&path)?.expect("registered test key");
    assert_eq!(
        read_only.write(&fixture.command).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert_eq!(
        read_only.delete().unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert!(fixture.enabled()?);
    Ok(())
}

#[cfg(feature = "native-tests")]
#[test]
#[ignore = "writes and removes one isolated random LexiftNext test registry key"]
fn isolated_run_registration_rejects_conflicts_and_rolls_back() -> Result<()> {
    use windows_sys::{Win32::System::Com::CoCreateGuid, core::GUID};

    struct Cleanup(Startup);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.cleanup_test();
        }
    }

    let mut guid = GUID::from_u128(0);
    // SAFETY: A writable GUID lives through the call.
    assert_eq!(unsafe { CoCreateGuid(&mut guid) }, 0);
    let id = format!(
        "startup-{:08x}{:04x}{:04x}{:016x}",
        guid.data1,
        guid.data2,
        guid.data3,
        u64::from_be_bytes(guid.data4)
    );
    let parent = wide(&format!(r"Software\LexiftNext\Tests\{id}"));
    let mut isolated = Startup::for_test(&id)?;
    isolated.command = command(Path::new(r"C:\工具 目录\Lexift Next\lexift-next.exe"))?;
    assert!(Key::read_only(&parent)?.is_none());
    let _cleanup = Cleanup(isolated.clone());
    assert!(!isolated.enabled()?);
    isolated.set_enabled(false)?;
    assert!(
        Key::read_only(&parent)?.is_none(),
        "read or disable created a key"
    );
    let denied = isolated.clone().with_write_failure_for_test();
    assert_eq!(
        denied.set_enabled(true).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert!(
        Key::read_only(&parent)?.is_none(),
        "creation rollback failed"
    );

    isolated.set_enabled(true)?;
    isolated.set_enabled(true)?;
    assert!(isolated.clone().enabled()?);
    verify_registered_command(&isolated)?;
    assert_eq!(
        denied.set_enabled(false).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert!(isolated.enabled()?, "deletion rollback failed");

    let another = Startup::for_test(&id)?;
    assert!(!another.enabled()?);
    for result in [
        another.set_enabled(true),
        another.set_enabled(false),
        another.cleanup_test(),
    ] {
        assert_eq!(result.unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert!(isolated.enabled()?, "mismatched command was modified");
    }
    isolated.set_enabled(false)?;
    assert!(!isolated.enabled()?);
    let _another = Cleanup(another.clone());
    another.set_enabled(true)?;
    assert!(another.enabled()?);
    verify_registered_command(&another)?;
    another.cleanup_test()?;
    assert!(
        Key::read_only(&parent)?.is_none(),
        "fixture key still present"
    );
    another.cleanup_test()?;
    assert!(!isolated.enabled()?);
    Ok(())
}

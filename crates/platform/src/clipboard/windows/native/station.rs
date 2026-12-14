//! A disposable broker creates a fresh private station. It has no clipboard
//! calls. Child test processes are launched with explicit station + desktop,
//! no inherited handles and no visible console. They revalidate attachment
//! before initializing any clipboard owner, codec or test case.

use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::{Error, ErrorKind, Result, Write},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Security::{Authorization::*, *},
        System::{Com::CoCreateGuid, StationsAndDesktops::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::GUID,
};

const PREFIX: &str = "LexiftNext.Clipboard.";
const FLAGS: u32 = (WINSTA_CREATEDESKTOP
    | WINSTA_ACCESSCLIPBOARD
    | WINSTA_ACCESSGLOBALATOMS
    | WINSTA_READATTRIBUTES
    | WINSTA_ENUMDESKTOPS) as u32;

fn require(value: bool) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::PermissionDenied,
            "isolated station required",
        ))
    }
}

fn ok(success: i32) -> Result<()> {
    if success == 0 {
        Err(Error::last_os_error())
    } else {
        Ok(())
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn identity() -> Result<String> {
    let mut guid = GUID::from_u128(0);
    // SAFETY: A single writable GUID remains live for the call.
    require(unsafe { CoCreateGuid(&mut guid) } == 0)?;
    Ok(format!(
        "{:08x}{:04x}{:04x}{:016x}",
        guid.data1,
        guid.data2,
        guid.data3,
        u64::from_be_bytes(guid.data4)
    ))
}

struct Local(HLOCAL);
impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: Owned allocations from the SID / SDDL conversion functions.
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn private_descriptor() -> Result<Local> {
    // SAFETY: Query a single logon SID into aligned, bounded storage. The SID
    // is used only to restrict the new objects and is never printed.
    unsafe {
        let mut token = null_mut();
        ok(OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY,
            &mut token,
        ))?;
        let token = OwnedHandle::from_raw_handle(token);
        let mut info = [0u64; 64];
        let mut written = 0;
        ok(GetTokenInformation(
            token.as_raw_handle(),
            TokenLogonSid,
            info.as_mut_ptr().cast(),
            size_of_val(&info) as u32,
            &mut written,
        ))?;
        require(written as usize >= size_of::<TOKEN_GROUPS>())?;
        let groups = &*info.as_ptr().cast::<TOKEN_GROUPS>();
        require(groups.GroupCount == 1)?;
        let mut raw = null_mut();
        ok(ConvertSidToStringSidW(groups.Groups[0].Sid, &mut raw))?;
        let _name = Local(raw.cast());
        let mut len = 0;
        while *raw.add(len) != 0 {
            len += 1;
        }
        let sid = String::from_utf16(std::slice::from_raw_parts(raw, len))
            .map_err(|_| ErrorKind::InvalidData)?;
        let text = wide(&format!("D:P(A;;GA;;;SY)(A;;GA;;;{sid})"));
        let mut descriptor = null_mut();
        ok(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ))?;
        Ok(Local(descriptor))
    }
}

fn name(object: HANDLE) -> Result<String> {
    let mut buf = [0u16; 512];
    let mut len = 0;
    // SAFETY: The caller holds a window station or desktop handle. Reported
    // sizes are bytes. Reject truncation, missing terminator and empty names.
    unsafe {
        ok(GetUserObjectInformationW(
            object,
            UOI_NAME,
            buf.as_mut_ptr().cast(),
            size_of_val(&buf) as u32,
            &mut len,
        ))?;
    }
    let count = len as usize / 2;
    require(len % 2 == 0 && count > 1 && count <= buf.len() && buf[count - 1] == 0)?;
    String::from_utf16(&buf[..count - 1]).map_err(|_| ErrorKind::InvalidData.into())
}

fn noninteractive(station: HWINSTA, desk: HDESK) -> Result<()> {
    let mut flags = USEROBJECTFLAGS::default();
    let mut input = 1i32;
    let mut len = 0;
    // SAFETY: Both typed output buffers are local and sizes are in bytes.
    unsafe {
        ok(GetUserObjectInformationW(
            station,
            UOI_FLAGS,
            (&raw mut flags).cast(),
            size_of_val(&flags) as u32,
            &mut len,
        ))?;
        require(len as usize == size_of_val(&flags) && flags.dwFlags & WSF_VISIBLE as u32 == 0)?;
        ok(GetUserObjectInformationW(
            desk,
            UOI_IO,
            (&raw mut input).cast(),
            size_of_val(&input) as u32,
            &mut len,
        ))?;
        require(len as usize == size_of_val(&input) && input == 0)
    }
}

pub(super) struct Verified {
    pub id: String,
    location: String,
    log: PathBuf,
}

impl Verified {
    fn confirm(station: HWINSTA, desk: HDESK, expected: &str) -> Result<Self> {
        let station_name = name(station)?;
        let desktop_name = name(desk)?;
        let nonce = desktop_name
            .strip_prefix(PREFIX)
            .ok_or(ErrorKind::PermissionDenied)?;
        require(nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_hexdigit()))?;
        require(!station_name.eq_ignore_ascii_case("WinSta0") && !station_name.contains('\\'))?;
        let location = format!("{station_name}\\{desktop_name}");
        require(location == expected)?;
        noninteractive(station, desk)?;
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m5");
        fs::create_dir_all(&folder)?;
        Ok(Self {
            id: nonce.to_owned(),
            location,
            log: folder.join(format!("clipboard-{nonce}.jsonl")),
        })
    }

    pub fn child() -> Result<Self> {
        let expected = std::env::var("LEXIFT_TEST_CLIPBOARD_STATION")
            .map_err(|_| ErrorKind::PermissionDenied)?;
        // SAFETY: Read only our process and thread attachments. The returned
        // handles are borrowed. No input desktop or clipboard API is used.
        unsafe {
            Self::confirm(
                GetProcessWindowStation(),
                GetThreadDesktop(GetCurrentThreadId()),
                &expected,
            )
        }
    }

    pub fn record(&self, step: &'static str) -> Result<()> {
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)?;
        writeln!(log, "{{\"step\":\"{step}\"}}")
    }

    pub fn run(&self, case: &'static str) -> Result<()> {
        let executable = std::env::current_exe()?;
        let path: Vec<u16> = executable.as_os_str().encode_wide().chain([0]).collect();
        let mut command = wide(&format!(
            "fixture.exe --ignored --exact {case} --test-threads=1 --nocapture"
        ));
        let mut desktop = wide(&self.location);
        let mut environment = wide(&format!("LEXIFT_TEST_CLIPBOARD_STATION={}", self.location));
        let root = std::env::var_os("SystemRoot").ok_or(ErrorKind::NotFound)?;
        environment.extend(
            OsStr::new("SystemRoot=")
                .encode_wide()
                .chain(root.encode_wide())
                .chain([0, 0]),
        );
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: desktop.as_mut_ptr(),
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: CreateProcess receives a fully qualified lpApplicationName,
        // writable command line and terminated environment. Inheritable window
        // station handles would override lpDesktop and are forbidden here.
        unsafe {
            ok(CreateProcessW(
                path.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                null(),
                &startup,
                &mut info,
            ))?;
            let child = OwnedHandle::from_raw_handle(info.hProcess);
            drop(OwnedHandle::from_raw_handle(info.hThread));
            let handle = child.as_raw_handle();
            if WaitForSingleObject(handle, 15000) != WAIT_OBJECT_0 {
                // Only this child, via the exact process handle we own.
                TerminateProcess(handle, 124);
                WaitForSingleObject(handle, 2000);
                return Err(ErrorKind::TimedOut.into());
            }
            let mut status = 0;
            ok(GetExitCodeProcess(handle, &mut status))?;
            if status != 0 {
                return Err(Error::other(format!("isolated worker returned {status}")));
            }
        }
        Ok(())
    }
}

pub(super) fn broker(case: &'static str) -> Result<()> {
    // This exact, opt-in libtest process is dedicated to the broker. Never
    // reassign the station of a shared test runner or the product process.
    let args: Vec<_> = std::env::args().collect();
    let filters: Vec<_> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    require(
        args.iter().any(|a| a == "--exact")
            && args.iter().any(|a| a == "--test-threads=1")
            && filters.len() == 1
            && matches!(
                filters[0].as_str(),
                "clipboard::windows::native::isolated_station_preflight"
                    | "clipboard::windows::native::isolated_station_clipboard"
            ),
    )?;
    let nonce = identity()?;
    let candidate = wide(&format!("{PREFIX}{nonce}"));
    let security = private_descriptor()?;
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security.0,
        bInheritHandle: 0,
    };
    // SAFETY: This broker process has no UI. It creates only private,
    // non-inheritable objects. Original handles are borrowed, never closed.
    unsafe {
        let original = GetProcessWindowStation();
        let previous = GetThreadDesktop(GetCurrentThreadId());
        require(!original.is_null() && !previous.is_null())?;
        let mut fresh = CreateWindowStationW(candidate.as_ptr(), CWF_CREATE_ONLY, FLAGS, &sa);
        if fresh.is_null() {
            let reason = Error::last_os_error();
            eprintln!("named station refused: {:?}", reason.raw_os_error());
            if !matches!(
                reason.raw_os_error().map(|n| n as u32),
                Some(ERROR_ACCESS_DENIED | ERROR_PRIVILEGE_NOT_HELD)
            ) {
                return Err(reason);
            }
            // Windows may reserve explicit station names for administrators.
            // A generated name is safe only when the object is newly created.
            fresh = CreateWindowStationW(null(), CWF_CREATE_ONLY, FLAGS, &sa);
        }
        if fresh.is_null() {
            let reason = Error::last_os_error();
            eprintln!(
                "fresh generated station refused: {:?}",
                reason.raw_os_error()
            );
            return Err(reason);
        }
        let mut desk = null_mut();
        let result = (|| {
            let created = name(fresh)?;
            require(
                !created.eq_ignore_ascii_case(&name(original)?)
                    && !created.eq_ignore_ascii_case("WinSta0"),
            )?;
            eprintln!("binding fresh station");
            ok(SetProcessWindowStation(fresh))?;
            let access = DESKTOP_CREATEWINDOW
                | DESKTOP_READOBJECTS
                | DESKTOP_WRITEOBJECTS
                | DESKTOP_CREATEMENU
                | DESKTOP_ENUMERATE;
            desk = CreateDesktopW(candidate.as_ptr(), null(), null(), 0, access, &sa);
            if desk.is_null() {
                return Err(Error::last_os_error());
            }
            ok(SetThreadDesktop(desk))?;
            let expected = format!("{created}\\{PREFIX}{nonce}");
            let session = Verified::confirm(
                GetProcessWindowStation(),
                GetThreadDesktop(GetCurrentThreadId()),
                &expected,
            )?;
            println!("clipboard-station {}", session.id);
            session.record("fresh-private-station")?;
            session.run(case)?;
            session.record("worker-exit")
        })();
        let reset_station = ok(SetProcessWindowStation(original));
        let reset_desk = ok(SetThreadDesktop(previous));
        let closed_desk = if desk.is_null() {
            Ok(())
        } else {
            ok(CloseDesktop(desk))
        };
        let closed_station = ok(CloseWindowStation(fresh));
        result
            .and(reset_station)
            .and(reset_desk)
            .and(closed_desk)
            .and(closed_station)
    }
}

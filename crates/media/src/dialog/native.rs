use super::*;
use crate::{Format, export::Approval};
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::AsRawHandle,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
use windows::{
    Win32::{
        Foundation::*,
        System::{Diagnostics::ToolHelp::*, JobObjects::*, Pipes::*, Threading::*},
        UI::{
            Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, PWSTR, w},
};
mod shell;

const PROPERTY: PCWSTR = w!("LexiftNext.Media.SaveOwner");
const MAGIC: [u8; 4] = *b"LXD2";
const MAX_UNITS: usize = 32767;
const MAX_REPLY: usize = 2 + size_of::<Approval>() + MAX_UNITS * 2;
type Selection = (PathBuf, Format, Option<Approval>);
struct Kernel(HANDLE);
impl Drop for Kernel {
    fn drop(&mut self) {
        // SAFETY: Every kernel object here has one owning handle.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn denied<T>() -> io::Result<T> {
    Err(io::ErrorKind::PermissionDenied.into())
}
fn reject(_: windows::core::Error) -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn same_image(process: HANDLE) -> io::Result<()> {
    let mut name = vec![0u16; 32768];
    let mut count = name.len() as u32;
    // SAFETY: Never expose the image or query any user-defined command line.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(name.as_mut_ptr()),
            &mut count,
        )
    }
    .map_err(reject)?;
    let observed = PathBuf::from(OsString::from_wide(&name[..count as usize]));
    if fs::canonicalize(observed)? != fs::canonicalize(env::current_exe()?)? {
        return denied();
    }
    Ok(())
}

fn authenticate() -> io::Result<u32> {
    // SAFETY: Locate only this helper's parent. Match the creating PID
    // of both anonymous pipes and validate both executable images.
    unsafe {
        let list = Kernel(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(reject)?);
        let mut item = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        Process32FirstW(list.0, &mut item).map_err(reject)?;
        while item.th32ProcessID != process::id() {
            Process32NextW(list.0, &mut item).map_err(reject)?
        }
        let parent = item.th32ParentProcessID;
        if parent == 0 {
            return denied();
        }
        for pipe in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle()] {
            let (mut server, mut client) = (0, 0);
            GetNamedPipeServerProcessId(HANDLE(pipe), &mut server).map_err(reject)?;
            GetNamedPipeClientProcessId(HANDLE(pipe), &mut client).map_err(reject)?;
            if server != parent || client != parent {
                return denied();
            }
        }
        let owner =
            Kernel(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, parent).map_err(reject)?);
        same_image(owner.0)?;
        Ok(parent)
    }
}

#[cfg(feature = "native-tests")]
static PROFILE: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
#[cfg(feature = "native-tests")]
pub fn restrict_dialog_for_test(id: &str) -> Result<()> {
    if id.len() != 32 || !id.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Err(Error::PermissionDenied);
    }
    PROFILE
        .set(id.as_bytes().try_into().unwrap())
        .map_err(|_| Error::Stale)
}

#[derive(Clone, Copy)]
struct Owner {
    window: WindowToken,
    pid: u32,
    thread: u32,
    epoch: usize,
}
impl Owner {
    fn hwnd(self) -> HWND {
        HWND(self.window.0 as _)
    }
    fn valid(self) -> bool {
        let mut actual = 0;
        let h = self.hwnd();
        // SAFETY: A reused HWND cannot borrow another request's epoch.
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut actual)) == self.thread
                && actual == self.pid
                && GetPropW(h, PROPERTY).0 as usize == self.epoch
                && IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
        }
    }
}

pub struct SaveDialog {
    owner: Owner,
    chinese: bool,
    gif: bool,
    profile: [u8; 32],
}
impl Drop for SaveDialog {
    fn drop(&mut self) {
        let h = self.owner.hwnd();
        let mut current = 0;
        // SAFETY: Only restore a live matching owner that was enabled at
        // admission. In particular, a killed Shell process cannot strand it.
        unsafe {
            if GetWindowThreadProcessId(h, Some(&mut current)) == self.owner.thread
                && current == self.owner.pid
                && GetPropW(h, PROPERTY).0 as usize == self.owner.epoch
            {
                let _ = RemovePropW(h, PROPERTY);
                if !IsWindowEnabled(h).as_bool() {
                    let _ = EnableWindow(h, true);
                }
            }
        }
    }
}
impl SaveDialog {
    pub fn new(window: WindowToken, chinese: bool, gif_allowed: bool) -> Result<Self> {
        #[cfg(feature = "native-tests")]
        let profile = *PROFILE.get().ok_or(Error::PermissionDenied)?;
        #[cfg(not(feature = "native-tests"))]
        let profile = [0; 32];
        static SERIAL: AtomicUsize = AtomicUsize::new(1);
        let mut pid = 0;
        let h = HWND(window.0 as _);
        // SAFETY: Save requests must originate in the active, visible local
        // editor. Reject concurrent dialogs instead of replacing their token.
        unsafe {
            let thread = GetWindowThreadProcessId(h, Some(&mut pid));
            if thread == 0
                || pid != process::id()
                || GetForegroundWindow() != h
                || !IsWindowEnabled(h).as_bool()
                || !IsWindowVisible(h).as_bool()
                || !GetPropW(h, PROPERTY).is_invalid()
            {
                return Err(Error::Stale);
            }
            let epoch = SERIAL.fetch_add(1, Ordering::Relaxed);
            SetPropW(h, PROPERTY, Some(HANDLE(epoch as _))).map_err(|_| Error::PermissionDenied)?;
            Ok(Self {
                owner: Owner {
                    window,
                    pid,
                    thread,
                    epoch,
                },
                chinese,
                gif: gif_allowed,
                profile,
            })
        }
    }

    fn packet(&self) -> [u8; 58] {
        let mut data = [0; 58];
        data[..4].copy_from_slice(&MAGIC);
        data[4..12].copy_from_slice(&(self.owner.window.0 as i64).to_le_bytes());
        data[12..16].copy_from_slice(&self.owner.thread.to_le_bytes());
        data[16..24].copy_from_slice(&(self.owner.epoch as u64).to_le_bytes());
        data[24] = self.chinese.into();
        data[25] = self.gif.into();
        data[26..].copy_from_slice(&self.profile);
        data
    }

    /// Modal work is isolated in a temporary child STA. This blocking
    /// method belongs on the application's export worker.
    pub fn choose(self, cancel: &AtomicBool) -> Result<Option<Destination>> {
        crate::export::check(cancel)?;
        if !self.owner.valid() {
            return Err(Error::Stale);
        }
        let job = unsafe {
            let job =
                Kernel(CreateJobObjectW(None, PCWSTR::null()).map_err(|_| Error::Unavailable)?);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            limits.ProcessMemoryLimit = 384 * 1024 * 1024;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
            .map_err(|_| Error::Unavailable)?;
            job
        };
        let mut child = Command::new(env::current_exe()?)
            .arg("--media-save-dialog")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()?;
        let h = HANDLE(child.as_raw_handle());
        // SAFETY: Only the exact newly launched same-image child is admitted.
        if unsafe { AssignProcessToJobObject(job.0, h) }.is_err() || same_image(h).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::PermissionDenied);
        }
        let _ = unsafe { AllowSetForegroundWindow(child.id()) };
        let mut input = child.stdin.take().ok_or(Error::Unavailable)?;
        input.write_all(&self.packet())?;
        drop(input);
        let output = child.stdout.take().ok_or(Error::Unavailable)?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let reader = thread::Builder::new()
            .name("lexift-media-dialog".into())
            .spawn(move || {
                let mut bytes = vec![];
                let result = output
                    .take((MAX_REPLY + 1) as u64)
                    .read_to_end(&mut bytes)
                    .map(|_| bytes);
                let _ = tx.send(result);
            })?;
        let result = loop {
            if cancel.load(Ordering::Acquire) {
                break Err(Error::Cancelled);
            }
            if !self.owner.valid() {
                break Err(Error::Stale);
            }
            match rx.recv_timeout(std::time::Duration::from_millis(80)) {
                Ok(data) => break data.map_err(Error::from),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    break Err(Error::Unavailable);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        if result.is_err() || unsafe { WaitForSingleObject(h, 2000) } != WAIT_OBJECT_0 {
            drop(job)
        }
        let status = child.wait()?;
        let _ = reader.join();
        let bytes = result?;
        crate::export::check(cancel)?;
        if !status.success() || !self.owner.valid() {
            return Err(Error::Unavailable);
        }
        let chosen = decode(&bytes, self.gif)?;
        let Some((path, format, approved)) = chosen else {
            return Ok(None);
        };
        check_scope(&path, self.profile)?;
        Destination::from_dialog(path, format, approved).map(Some)
    }
}

fn decode(data: &[u8], gif: bool) -> Result<Option<Selection>> {
    if data == [0] {
        return Ok(None);
    }
    if !(4..=MAX_REPLY).contains(&data.len()) || !data.len().is_multiple_of(2) || data[1] > 1 {
        return Err(Error::Unavailable);
    }
    let format = match data[0] {
        1 => Format::Mp4,
        2 if gif => Format::Gif,
        _ => return Err(Error::Unavailable),
    };
    let (approved, encoded) = if data[1] != 0 {
        let (id, name) = data[2..]
            .split_first_chunk::<{ size_of::<Approval>() }>()
            .ok_or(Error::Unavailable)?;
        (Some(*id), name)
    } else {
        (None, &data[2..])
    };
    if encoded.is_empty() || encoded.len() > MAX_UNITS * 2 {
        return Err(Error::Unavailable);
    }
    let wide: Vec<_> = encoded
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| u16::from_le_bytes(*v))
        .collect();
    let path = PathBuf::from(OsString::from_wide(&wide));
    if wide.contains(&0)
        || !path.is_absolute()
        || !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| format.accepts_extension(s))
    {
        return Err(Error::PermissionDenied);
    }
    Ok(Some((path, format, approved)))
}

fn folder(profile: [u8; 32]) -> Result<Option<PathBuf>> {
    #[cfg(feature = "native-tests")]
    {
        if !profile.iter().all(u8::is_ascii_hexdigit) {
            return Err(Error::PermissionDenied);
        }
        let id = std::str::from_utf8(&profile).map_err(|_| Error::PermissionDenied)?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .ok_or(Error::PermissionDenied)?;
        let mut dir = root.to_owned();
        for component in ["target", "m15", "dialog", id] {
            dir.push(component);
            if let Err(e) = fs::create_dir(&dir)
                && e.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(e.into());
            }
            use std::os::windows::fs::MetadataExt;
            let data = fs::symlink_metadata(&dir)?;
            if !data.is_dir() || data.file_attributes() & 0x400 != 0 {
                return Err(Error::PermissionDenied);
            }
        }
        Ok(Some(dir))
    }
    #[cfg(not(feature = "native-tests"))]
    if profile == [0; 32] {
        Ok(None)
    } else {
        Err(Error::PermissionDenied)
    }
}
fn check_scope(path: &Path, profile: [u8; 32]) -> Result<()> {
    if let Some(allowed) = folder(profile)?
        && path.parent() != Some(&allowed)
    {
        return Err(Error::PermissionDenied);
    }
    Ok(())
}

pub(super) fn serve() -> io::Result<()> {
    let Ok(pid) = authenticate() else {
        return Ok(());
    };
    let mut packet = [0u8; 58];
    io::stdin().lock().read_exact(&mut packet)?;
    if packet[..4] != MAGIC || packet[24] > 1 || packet[25] > 1 {
        return denied();
    }
    let owner = Owner {
        window: WindowToken(i64::from_le_bytes(packet[4..12].try_into().unwrap()) as isize),
        pid,
        thread: u32::from_le_bytes(packet[12..16].try_into().unwrap()),
        epoch: u64::from_le_bytes(packet[16..24].try_into().unwrap()) as usize,
    };
    if owner.epoch == 0 || !owner.valid() {
        return denied();
    }
    let profile = packet[26..].try_into().unwrap();
    let target = folder(profile).map_err(|_| io::ErrorKind::PermissionDenied)?;
    let selected = shell::show(owner, packet[24] != 0, packet[25] != 0, target)
        .map_err(|_| io::ErrorKind::Other)?;
    if let Some((path, _, _)) = &selected {
        check_scope(path, profile).map_err(|_| io::ErrorKind::PermissionDenied)?;
    }
    let mut stdout = io::stdout().lock();
    stdout.write_all(&reply(selected)?)?;
    stdout.flush()
}

fn reply(selected: Option<Selection>) -> io::Result<Vec<u8>> {
    let Some((path, format, approved)) = selected else {
        return Ok(vec![0]);
    };
    let mut bytes = vec![
        match format {
            Format::Mp4 => 1,
            Format::Gif => 2,
        },
        approved.is_some().into(),
    ];
    if let Some(id) = approved {
        bytes.extend_from_slice(&id);
    }
    if path.as_os_str().is_empty() {
        return denied();
    }
    for (i, value) in path.as_os_str().encode_wide().enumerate() {
        if i >= MAX_UNITS || value == 0 {
            return denied();
        }
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_only_accepts_complete_approved_targets() {
        assert_eq!(decode(&reply(None).unwrap(), false).unwrap(), None);
        for format in [Format::Mp4, Format::Gif] {
            for token in [None, Some([42; size_of::<Approval>()])] {
                let path = PathBuf::from(format!(r"C:\LexiftTest\片段.{}", format.extension()));
                let choice = Some((path, format, token));
                let bytes = reply(choice.clone()).unwrap();
                assert_eq!(decode(&bytes, true).unwrap(), choice);
                if format == Format::Gif {
                    assert!(decode(&bytes, false).is_err());
                }
                for n in 0..bytes.len() {
                    assert!(decode(&bytes[..n], true).is_err());
                }
                let mut invalid = bytes;
                invalid[1] = 9;
                assert!(decode(&invalid, true).is_err());
            }
        }
        assert!(decode(&vec![1; MAX_REPLY + 2], true).is_err());
    }

    #[test]
    fn a_confirmation_cannot_approve_a_different_file_at_the_same_path() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("recording.mp4");
        fs::write(&path, b"AAAA").unwrap();
        let approved = crate::export::approval(&path).unwrap();
        let accept = |id| Destination::from_dialog(path.clone(), Format::Mp4, id);
        assert!(accept(approved).is_ok());
        assert!(matches!(accept(None), Err(Error::Exists)));
        let time = fs::metadata(&path).unwrap().modified().unwrap();
        fs::rename(&path, root.path().join("original")).unwrap();
        assert!(matches!(accept(approved), Err(Error::Stale)));
        let mut replacement = fs::File::create_new(&path).unwrap();
        replacement.write_all(b"BBBB").unwrap();
        replacement.set_modified(time).unwrap();
        drop(replacement);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), time);
        assert!(matches!(accept(approved), Err(Error::Stale)));
        assert_eq!(fs::read(&path).unwrap(), b"BBBB");
        assert!(accept(crate::export::approval(&path).unwrap()).is_ok());
    }

    #[test]
    fn restoring_mtime_after_an_in_place_edit_requires_new_consent() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("unchanged-size.mp4");
        fs::write(&path, b"AAAA").unwrap();
        let approved = crate::export::approval(&path).unwrap();
        let prior = crate::export::stamp(&path).unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(40));
        let mut file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.write_all(b"BBBB").unwrap();
        file.sync_all().unwrap();
        file.set_modified(modified).unwrap();
        drop(file);
        assert_eq!(crate::export::stamp(&path).unwrap(), prior);
        assert!(matches!(
            Destination::from_dialog(path.clone(), Format::Mp4, approved),
            Err(Error::Stale)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"BBBB");
        assert!(
            Destination::from_dialog(
                path.clone(),
                Format::Mp4,
                crate::export::approval(&path).unwrap()
            )
            .is_ok()
        );
    }
}

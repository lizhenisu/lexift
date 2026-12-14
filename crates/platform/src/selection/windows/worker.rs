//! A provider can block inside COM, even when its client has a deadline. A
//! short-lived process in a private, kill-on-close job bounds that lifetime.
use super::{
    Error, MAX_RECTS, MAX_RUNTIME, MAX_UNITS, Operation, SelectionSnapshot, SelectionTarget,
    allowed, provider,
};
use crate::Rect;
use std::{
    env, fs,
    io::{self, Read, Write},
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{self, Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PeekNamedPipe},
        Threading::{
            CREATE_NO_WINDOW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
};
use zeroize::Zeroizing;

const REQUEST_BYTES: usize = 33;
const REPLY_BYTES: usize = 3 + 16 * MAX_RECTS + 3 * MAX_UNITS;
const DEADLINE: Duration = Duration::from_millis(800);
static CLIENTS: AtomicUsize = AtomicUsize::new(0);

struct Slot;
impl Slot {
    fn claim() -> Result<Self, Error> {
        CLIENTS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < 2).then_some(count + 1)
            })
            .map(|_| Slot)
            .map_err(|_| Error::Busy)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        CLIENTS.fetch_sub(1, Ordering::Release);
    }
}

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Only newly owned kernel handles are passed here.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: null security attributes make an unnamed, non-inheritable job.
    let job = owned(unsafe { CreateJobObjectW(null(), null()) })?;
    let mut settings = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    settings.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    settings.ProcessMemoryLimit = 256 * 1024 * 1024;
    // SAFETY: settings is correctly sized and borrowed for this call only.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const settings).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

fn encode(target: SelectionTarget, operation: Operation) -> [u8; REQUEST_BYTES] {
    let mut bytes = [0_u8; REQUEST_BYTES];
    bytes[..4].copy_from_slice(b"LXS1");
    bytes[4..12].copy_from_slice(&(target.root as i64).to_le_bytes());
    bytes[12..20].copy_from_slice(&(target.focus as i64).to_le_bytes());
    bytes[20..24].copy_from_slice(&target.process.to_le_bytes());
    bytes[24..28].copy_from_slice(&target.thread.to_le_bytes());
    bytes[28..32].copy_from_slice(&target.focus_thread.to_le_bytes());
    bytes[32] = operation as u8;
    bytes
}

fn decode(bytes: [u8; REQUEST_BYTES]) -> Option<(SelectionTarget, Operation)> {
    if &bytes[..4] != b"LXS1" {
        return None;
    }
    let operation = match bytes[32] {
        0 => Operation::Read,
        1 => Operation::Inspect,
        2 => Operation::ConfirmFocus,
        4 => Operation::ReadBounds,
        5 => Operation::Editable,
        _ => return None,
    };
    let target = SelectionTarget {
        root: i64::from_le_bytes(bytes[4..12].try_into().ok()?)
            .try_into()
            .ok()?,
        focus: i64::from_le_bytes(bytes[12..20].try_into().ok()?)
            .try_into()
            .ok()?,
        process: u32::from_le_bytes(bytes[20..24].try_into().ok()?),
        thread: u32::from_le_bytes(bytes[24..28].try_into().ok()?),
        focus_thread: u32::from_le_bytes(bytes[28..32].try_into().ok()?),
    };
    Some((target, operation))
}

fn response(bytes: &[u8]) -> Result<Option<String>, Error> {
    match bytes {
        [0] => Ok(None),
        [1, data @ ..] if !data.is_empty() && !data.contains(&0) => decode_text(data).map(Some),
        [2] => Err(Error::Protected),
        [3] => Err(Error::TooLarge),
        [4] => Err(Error::Stale),
        [5] => Err(Error::Timeout),
        _ => Err(Error::Unavailable),
    }
}

fn decode_text(bytes: &[u8]) -> Result<String, Error> {
    if bytes.is_empty() || bytes.contains(&0) {
        return Err(Error::Unavailable);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::Unavailable)?;
    if text.encode_utf16().count() > MAX_UNITS {
        return Err(Error::TooLarge);
    }
    Ok(text.to_owned())
}

fn decode_reply(bytes: &[u8], op: Operation) -> Result<Option<SelectionSnapshot>, Error> {
    if let [8, lo, hi, payload @ ..] = bytes {
        if op != Operation::ReadBounds {
            return Err(Error::Unavailable);
        }
        let n = usize::from(u16::from_le_bytes([*lo, *hi]));
        if n == 0 || n > MAX_RECTS || payload.len() <= 16 * n {
            return Err(Error::Unavailable);
        }
        let (geometry, text) = payload.split_at(n * 16);
        let mut rects = Vec::with_capacity(n);
        for raw in geometry.as_chunks::<16>().0 {
            let mut v = raw
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(i32::from_le_bytes);
            let (x, y, w, h) = (
                v.next().unwrap(),
                v.next().unwrap(),
                v.next().unwrap(),
                v.next().unwrap(),
            );
            if w <= 0 || h <= 0 || x.checked_add(w).is_none() || y.checked_add(h).is_none() {
                return Err(Error::Unavailable);
            }
            rects.push(Rect::new(x, y, w, h));
        }
        return Ok(Some(SelectionSnapshot {
            text: decode_text(text)?,
            rects,
        }));
    }
    match response(bytes)? {
        None => Ok(None),
        Some(text) if op == Operation::Read => Ok(Some(SelectionSnapshot {
            text,
            rects: Vec::new(),
        })),
        _ => Err(Error::Unavailable),
    }
}

pub(super) fn run(target: SelectionTarget, operation: Operation) -> Result<Option<String>, Error> {
    Ok(run_full(target, operation)?.map(|data| data.text))
}

pub(super) fn run_full(
    target: SelectionTarget,
    operation: Operation,
) -> Result<Option<SelectionSnapshot>, Error> {
    execute(target, operation, decode_reply)
}

pub(super) fn editable(target: SelectionTarget) -> Result<Vec<i32>, Error> {
    execute(target, Operation::Editable, decode_identity)
}

fn decode_identity(bytes: &[u8], operation: Operation) -> Result<Vec<i32>, Error> {
    if operation != Operation::Editable {
        return Err(Error::Unavailable);
    }
    match bytes {
        [9, n, payload @ ..]
            if (1..=MAX_RUNTIME).contains(&usize::from(*n))
                && payload.len() == usize::from(*n) * 4 =>
        {
            Ok(payload
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(i32::from_le_bytes)
                .collect())
        }
        [2] => Err(Error::Protected),
        [4] => Err(Error::Stale),
        [5] => Err(Error::Timeout),
        _ => Err(Error::Unavailable),
    }
}

fn execute<T>(
    target: SelectionTarget,
    operation: Operation,
    decode: fn(&[u8], Operation) -> Result<T, Error>,
) -> Result<T, Error> {
    #[cfg(feature = "native-tests")]
    if !crate::native::fixture::permits(target.process, operation == Operation::ReadBounds) {
        return Err(Error::Protected);
    }
    let _slot = Slot::claim()?;
    if !allowed(target, process::id()) {
        return Err(Error::Stale);
    }
    let clock = Instant::now();
    let job = job().map_err(|_| Error::Unavailable)?;
    let mut child = Command::new(env::current_exe().map_err(|_| Error::Unavailable)?)
        .arg("--selection-worker")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Error::Unavailable)?;
    let result = exchange(
        &mut child,
        &job,
        encode(target, operation),
        operation,
        clock,
        decode,
    );
    if result.is_err() {
        let _ = child.kill();
    }
    drop(job);
    let _ = child.wait();
    if !allowed(target, process::id()) {
        return Err(Error::Stale);
    }
    result
}

fn exchange<T>(
    child: &mut Child,
    job: &OwnedHandle,
    request: [u8; REQUEST_BYTES],
    operation: Operation,
    clock: Instant,
    decode: fn(&[u8], Operation) -> Result<T, Error>,
) -> Result<T, Error> {
    // SAFETY: Both handles remain owned through the call. No request is sent
    // until assignment succeeds. A parent crash before this closes stdin.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        return Err(Error::Unavailable);
    }
    child
        .stdin
        .take()
        .ok_or(Error::Unavailable)?
        .write_all(&request)
        .map_err(|_| Error::Unavailable)?;
    let mut stdout = child.stdout.take().ok_or(Error::Unavailable)?;
    let mut output = Zeroizing::new(Vec::new());
    let mut exited = false;
    loop {
        if clock.elapsed() >= DEADLINE {
            return Err(Error::Timeout);
        }
        let mut available = 0;
        // SAFETY: This is our private pipe. The peek transfers only a count;
        // only this thread reads it, never requesting more than available.
        let open = unsafe {
            PeekNamedPipe(
                stdout.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        } != 0;
        if open && available > 0 {
            let start = output.len();
            let size = start + available as usize;
            if size > REPLY_BYTES {
                return Err(Error::TooLarge);
            }
            output.resize(size, 0);
            stdout
                .read_exact(&mut output[start..])
                .map_err(|_| Error::Unavailable)?;
            continue;
        }
        if exited {
            let status = child.try_wait().map_err(|_| Error::Unavailable)?;
            if !status.is_some_and(|code| code.success()) {
                return Err(Error::Unavailable);
            }
            return decode(&output, operation);
        }
        // SAFETY: Only wait on our process handle, for at most a few ms at a
        // time so a reply larger than the OS pipe buffer can make progress.
        match unsafe { WaitForSingleObject(child.as_raw_handle(), 4) } {
            WAIT_OBJECT_0 => exited = true,
            WAIT_TIMEOUT => {}
            _ => return Err(Error::Unavailable),
        }
    }
}

fn parent_id() -> io::Result<u32> {
    // SAFETY: Snapshot entries are read into a properly sized caller buffer.
    // Only the current process's parent ID is inspected.
    unsafe {
        let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut item = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut valid = Process32FirstW(snapshot.as_raw_handle(), &mut item);
        while valid != 0 {
            if item.th32ProcessID == process::id() {
                return Ok(item.th32ParentProcessID);
            }
            valid = Process32NextW(snapshot.as_raw_handle(), &mut item);
        }
    }
    Err(io::ErrorKind::PermissionDenied.into())
}

fn qualified_parent() -> io::Result<u32> {
    let parent = parent_id()?;
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    for pipe in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle()] {
        let (mut server, mut client) = (0, 0);
        // SAFETY: Both sides of each inherited pipe were created by our
        // launcher. Windows rejects non-pipe handles and invalid endpoints.
        unsafe {
            if GetNamedPipeServerProcessId(pipe, &mut server) == 0
                || GetNamedPipeClientProcessId(pipe, &mut client) == 0
                || server != parent
                || client != parent
            {
                return Err(denied());
            }
        }
    }
    let mut path = vec![0_u16; 32768];
    let mut length = path.len() as u32;
    // SAFETY: Query-only access to the identified parent. No memory or
    // document data is requested. path has room for length UTF-16 units.
    unsafe {
        let handle = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, parent))?;
        if QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
            == 0
        {
            return Err(denied());
        }
    }
    let parent_path = std::ffi::OsString::from_wide(&path[..length as usize]);
    if fs::canonicalize(parent_path)? != fs::canonicalize(env::current_exe()?)? {
        return Err(denied());
    }
    Ok(parent)
}

pub(super) fn serve() -> io::Result<()> {
    // Unqualified shell invocations quietly do nothing. No input is read and
    // no errors, provider details or paths are emitted to the terminal.
    let Ok(parent) = qualified_parent() else {
        return Ok(());
    };
    let mut request = [0; REQUEST_BYTES];
    io::stdin().read_exact(&mut request)?;
    let Some((target, operation)) = decode(request) else {
        return Ok(());
    };
    // This is a fresh process. It does not inherit the UI parent's DPI
    // awareness, and the helper entry point precedes the main event loop.
    // Standard EDIT providers otherwise return virtualized coordinates.
    if operation == Operation::ReadBounds {
        crate::enable_per_monitor_dpi()?;
    }
    let current = || {
        allowed(target, parent)
            && (!matches!(operation, Operation::ReadBounds | Operation::Editable)
                || target.is_foreground())
    };
    if operation == Operation::Editable {
        let mut stdout = io::stdout().lock();
        let result = if current() {
            provider::editable(target)
        } else {
            Err(Error::Stale)
        };
        match result {
            Ok(words) if current() && (1..=MAX_RUNTIME).contains(&words.len()) => {
                stdout.write_all(&[9, words.len() as u8])?;
                for word in words {
                    stdout.write_all(&word.to_le_bytes())?;
                }
            }
            Err(Error::Protected) => stdout.write_all(&[2])?,
            Err(Error::Timeout) => stdout.write_all(&[5])?,
            Err(Error::Stale) | Ok(_) => stdout.write_all(&[4])?,
            _ => stdout.write_all(&[6])?,
        }
        return stdout.flush();
    }
    let result = if current() {
        provider::query(target, parent, operation)
    } else {
        Err(Error::Stale)
    };
    let mut stdout = io::stdout().lock();
    let code = match result {
        Ok(Some(snapshot))
            if matches!(operation, Operation::Read | Operation::ReadBounds) && current() =>
        {
            let text = Zeroizing::new(snapshot.text);
            if operation == Operation::ReadBounds {
                let n = snapshot.rects.len();
                if n == 0 || n > MAX_RECTS {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let [lo, hi] = (n as u16).to_le_bytes();
                stdout.write_all(&[8, lo, hi])?;
                for r in snapshot.rects {
                    for field in [r.x(), r.y(), r.width(), r.height()] {
                        stdout.write_all(&field.to_le_bytes())?;
                    }
                }
            } else {
                stdout.write_all(&[1])?;
            }
            stdout.write_all(text.as_bytes())?;
            return stdout.flush();
        }
        Ok(None) => 0,
        Err(Error::Protected) => 2,
        Err(Error::TooLarge) => 3,
        Ok(Some(_)) | Err(Error::Stale) => 4,
        Err(Error::Timeout) => 5,
        Err(_) => 6,
    };
    stdout.write_all(&[code])?;
    stdout.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_reply_requires_a_complete_valid_requested_packet() {
        let mut packet = vec![8, 2, 0];
        for word in [-5_i32, 6, 7, 8, 9, 10, 11, 12] {
            packet.extend(word.to_le_bytes());
        }
        for n in 0..=packet.len() {
            assert!(decode_reply(&packet[..n], Operation::ReadBounds).is_err());
        }
        packet.extend("fixture".as_bytes());
        let data = decode_reply(&packet, Operation::ReadBounds)
            .unwrap()
            .unwrap();
        assert!(data.text == "fixture");
        assert_eq!(
            data.rects,
            [Rect::new(-5, 6, 7, 8), Rect::new(9, 10, 11, 12)]
        );
        for operation in [Operation::Read, Operation::Inspect, Operation::ConfirmFocus] {
            assert!(decode_reply(&packet, operation).is_err());
        }
        assert!(decode_reply(&[1, 65], Operation::ReadBounds).is_err());
        packet[3..7].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(decode_reply(&packet, Operation::ReadBounds).is_err());
        packet[1..3].copy_from_slice(&257_u16.to_le_bytes());
        assert!(decode_reply(&packet, Operation::ReadBounds).is_err());
    }

    #[test]
    fn request_requires_its_version_and_exact_operation() {
        let target = SelectionTarget {
            root: 0x1234,
            focus: 0x3456,
            process: 12,
            thread: 13,
            focus_thread: 14,
        };
        for check in [
            Operation::Read,
            Operation::Inspect,
            Operation::ConfirmFocus,
            Operation::ReadBounds,
            Operation::Editable,
        ] {
            assert_eq!(decode(encode(target, check)), Some((target, check)));
        }
        let mut packet = encode(target, Operation::Read);
        packet[32] = 3;
        assert_eq!(decode(packet), None);
        packet[32] = 0;
        packet[3] = b'2';
        assert_eq!(decode(packet), None);
    }

    #[test]
    fn editable_identity_rejects_text_empty_truncated_or_cross_operation_frames() {
        let mut packet = vec![9, 2];
        for word in [19i32, -4] {
            packet.extend(word.to_le_bytes());
        }
        for n in 0..packet.len() {
            assert!(decode_identity(&packet[..n], Operation::Editable).is_err());
        }
        assert_eq!(
            decode_identity(&packet, Operation::Editable),
            Ok(vec![19, -4])
        );
        assert!(decode_identity(&packet, Operation::Read).is_err());
        assert!(decode_reply(&packet, Operation::Read).is_err());
        packet.push(0);
        for sample in [&[0][..], &[9, 0], &[1, 97], &packet, &vec![9; 4 * 129 + 2]] {
            assert!(decode_identity(sample, Operation::Editable).is_err());
        }
        assert_eq!(
            decode_identity(&[2], Operation::Editable),
            Err(Error::Protected)
        );
    }

    #[test]
    fn reply_never_accepts_damaged_or_unexpected_payloads() {
        assert_eq!(response(&[0]), Ok(None));
        assert_eq!(response(&[2]), Err(Error::Protected));
        assert_eq!(response(&[3]), Err(Error::TooLarge));
        assert_eq!(response(&[4]), Err(Error::Stale));
        assert_eq!(response(&[5]), Err(Error::Timeout));
        for bytes in [&[][..], &[1], &[2, 0], &[1, 255], &[1, 0], &[0, 1], &[7]] {
            assert_eq!(response(bytes), Err(Error::Unavailable));
        }
    }

    #[test]
    fn utf16_boundary_counts_surrogate_pairs_before_returning_text() {
        let value = "𝄞".repeat(MAX_UNITS / 2);
        let mut packet = vec![1];
        packet.extend_from_slice(value.as_bytes());
        assert_eq!(response(&packet), Ok(Some(value)));
        packet.push(b'x');
        assert_eq!(response(&packet), Err(Error::TooLarge));
    }

    #[test]
    fn reader_has_two_non_queueing_slots_and_returns_capacity_on_drop() {
        let first = Slot::claim().unwrap();
        let second = Slot::claim().unwrap();
        assert!(matches!(Slot::claim(), Err(Error::Busy)));
        drop(first);
        let again = Slot::claim().unwrap();
        assert!(matches!(Slot::claim(), Err(Error::Busy)));
        drop((second, again));
    }
}

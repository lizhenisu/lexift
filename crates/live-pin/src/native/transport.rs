//! An unnamed section with one in-flight frame and metadata-only pipes.
//! The child receives no process permissions beyond its authorized source
//! handle. Its capture resources cannot outlive the owning job.
use crate::{
    Failure, Frame, Request, SLOT_BYTES, Update,
    protocol::{Config, Message, denied},
};
use std::{
    env, fs,
    io::{self, ErrorKind},
    os::windows::{
        ffi::OsStringExt,
        io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{self, Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};
use windows_sys::Win32::{
    Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    },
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
        Memory::*,
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
        Threading::{
            CREATE_NO_WINDOW, CreateEventW, GetCurrentProcess, GetProcessId, INFINITE, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
            SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
        },
    },
};
fn owned(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Called only after receiving a new, unshared kernel handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: Unnamed non-inheritable job. All limit structures are local.
    unsafe {
        let handle = owned(CreateJobObjectW(null(), null()))?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        limits.ProcessMemoryLimit = 256 * 1024 * 1024;
        if SetInformationJobObject(
            handle.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(handle)
    }
}

fn actual_parent() -> io::Result<u32> {
    // SAFETY: Only read the parent ID of the current helper. Never inspect
    // any foreign process's memory, command line or documents.
    unsafe {
        let list = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut info = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(list.as_raw_handle(), &mut info);
        while more != 0 {
            if info.th32ProcessID == process::id() {
                return Ok(info.th32ParentProcessID);
            }
            more = Process32NextW(list.as_raw_handle(), &mut info);
        }
    }
    denied()
}

fn private_parent() -> io::Result<()> {
    let parent = actual_parent()?;
    for pipe in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle()] {
        let (mut server, mut client) = (0, 0);
        // SAFETY: Inputs must be local anonymous pipes with both creating
        // endpoints in the verified image, not a console or arbitrary file.
        if unsafe {
            GetNamedPipeServerProcessId(pipe, &mut server) == 0
                || GetNamedPipeClientProcessId(pipe, &mut client) == 0
        } || parent == 0
            || server != parent
            || client != parent
        {
            return denied();
        }
    }
    same_image(parent)
}

fn same_image(parent: u32) -> io::Result<()> {
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    // SAFETY: Query only the image path for the already validated parent,
    // with a full-size buffer. The path is never logged or sent to the host.
    unsafe {
        let handle = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, parent))?;
        if QueryFullProcessImageNameW(handle.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut length)
            == 0
        {
            return denied();
        }
    }
    let path = std::ffi::OsString::from_wide(&buffer[..length as usize]);
    if fs::canonicalize(path)? != fs::canonicalize(env::current_exe()?)? {
        return denied();
    }
    Ok(())
}

pub(super) struct Slot {
    memory: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}
impl Slot {
    pub(super) fn writable(&mut self, n: usize) -> Result<&mut [u8], Failure> {
        if n > self.len {
            return Err(Failure::Limit);
        }
        // SAFETY: Only called on the child's writable mapping, exclusively
        // between acknowledgments. The borrow ends before signalling.
        Ok(unsafe { std::slice::from_raw_parts_mut(self.memory.Value.cast::<u8>(), n) })
    }
    fn open(file: &OwnedHandle, len: usize, access: FILE_MAP) -> io::Result<Self> {
        // SAFETY: Private unnamed section, never inherited. Requested bytes
        // are exactly the validated physical BGRA extent.
        let memory = unsafe { MapViewOfFile(file.as_raw_handle(), access, 0, 0, len) };
        if memory.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { memory, len })
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        // SAFETY: Never unmap while the current process accesses the slot.
        unsafe {
            UnmapViewOfFile(self.memory);
        }
    }
}

fn nonce() -> io::Result<[i64; 2]> {
    let mut bytes = [0_i64; 2];
    // SAFETY: The system RNG receives only a fixed-size, writable buffer.
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr().cast(),
            size_of_val(&bytes) as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 || bytes == [0; 2] {
        return denied();
    }
    Ok(bytes)
}

pub(crate) struct Target {
    pub pid: u32,
    pub thread: u32,
    pub token: isize,
    owner: OwnedHandle,
}
impl Target {
    pub fn current(&self) -> bool {
        // SAFETY: The retained source process is queried by handle. Reuse of
        // either an HWND or PID cannot authorize a different process.
        let alive = unsafe {
            GetProcessId(self.owner.as_raw_handle()) == self.pid
                && WaitForSingleObject(self.owner.as_raw_handle(), 0) == WAIT_TIMEOUT
        };
        alive && super::identity(self.token) == (self.thread, self.pid)
    }
}
fn open_target(request: Request) -> io::Result<Target> {
    let candidate = request.candidate;
    let (thread, pid) = super::identity(candidate.window.0);
    if thread == 0 || pid != candidate.process_id || pid == process::id() {
        return denied();
    }
    #[cfg(feature = "native-tests")]
    if !lexift_desktop_capture::is_fixture(pid) {
        return denied();
    }
    // SAFETY: Synchronization and basic identity checks only. No access to
    // process memory, window contents or credentials is requested here.
    let owner = owned(unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    })?;
    let target = Target {
        pid,
        thread,
        token: candidate.window.0,
        owner,
    };
    if !target.current() {
        return denied();
    }
    Ok(target)
}

// A static or minimized source already checks its geometry every 150/200 ms.
// Allow a clean unwind, including WGC callbacks and RoUninitialize. A hung
// GPU driver must not pin the reader in its synchronous response pipe.
const STOP_GRACE_MS: u32 = 700;
const REAP_MS: u32 = 300;

pub(crate) struct Control {
    stopped: AtomicBool,
    signal: OwnedHandle,
    job: Mutex<Option<OwnedHandle>>,
    #[cfg(feature = "native-tests")]
    clean: Arc<AtomicBool>,
}
impl Control {
    fn new() -> io::Result<Self> {
        // SAFETY: unnamed, manual-reset and non-inheritable. Only this
        // process can signal it. The child will receive SYNCHRONIZE only.
        let signal = owned(unsafe { CreateEventW(null(), 1, 0, null()) })?;
        Ok(Self {
            stopped: AtomicBool::new(false),
            signal,
            job: Mutex::new(None),
            #[cfg(feature = "native-tests")]
            clean: Arc::new(AtomicBool::new(false)),
        })
    }
    fn install(&self, job: OwnedHandle) -> io::Result<()> {
        let mut slot = self.job.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped.load(Ordering::Acquire) || slot.is_some() {
            return denied();
        }
        *slot = Some(job);
        Ok(())
    }
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        // SAFETY: the owning request retains the event for this call. A
        // failed notification must still tear down the contained worker.
        if unsafe { SetEvent(self.signal.as_raw_handle()) } == 0 {
            self.release_job(false);
        }
    }
    fn release_job(&self, _already_exited: bool) {
        let pending = self.job.lock().unwrap_or_else(|e| e.into_inner()).take();
        #[cfg(feature = "native-tests")]
        if pending.is_some() && _already_exited {
            self.clean.store(true, Ordering::Release);
        }
        drop(pending);
    }
    fn supervise(self: &Arc<Self>, child: &Child) -> io::Result<thread::JoinHandle<()>> {
        let process = child.as_handle().try_clone_to_owned()?;
        let control = self.clone();
        // One wait per active permit. No polling and no detached timers.
        // The reader always joins this guard before releasing the permit.
        thread::Builder::new()
            .name("lexift-pin-retirement".into())
            .spawn(move || {
                let exited = wait_for_exit(&process, &control.signal, STOP_GRACE_MS);
                // Closing a completed job is harmless. On a timeout or an
                // invalid wait this is the original KILL_ON_JOB_CLOSE fence.
                control.release_job(exited);
            })
    }
}

fn wait_for_exit(process: &OwnedHandle, signal: &OwnedHandle, grace: u32) -> bool {
    let handles = [process.as_raw_handle(), signal.as_raw_handle()];
    // SAFETY: both owned references remain valid through both waits.
    unsafe {
        match WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) {
            WAIT_OBJECT_0 => true,
            event if event == WAIT_OBJECT_0 + 1 => {
                WaitForSingleObject(handles[0], grace) == WAIT_OBJECT_0
            }
            _ => false,
        }
    }
}
struct ScopedChild {
    child: Child,
    control: Arc<Control>,
    supervisor: Option<thread::JoinHandle<()>>,
}
impl Drop for ScopedChild {
    fn drop(&mut self) {
        self.control.stop();
        // Drop our ends before waiting, including on partial initialization.
        self.child.stdin.take();
        self.child.stdout.take();
        if let Some(supervisor) = self.supervisor.take() {
            let _ = supervisor.join();
        }
        self.control.release_job(false);
        // SAFETY: we still own this child. Never wait indefinitely on the
        // failure path after closing the private job.
        unsafe { WaitForSingleObject(self.child.as_raw_handle(), REAP_MS) };
        let _ = self.child.try_wait();
    }
}
fn duplicate(handle: &OwnedHandle, child: &Child, wait_only: bool) -> io::Result<isize> {
    let mut other = null_mut();
    // SAFETY: The handle is live, non-inheritable and granted only to the
    // verified child. The child takes ownership of its own duplicate.
    if unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle.as_raw_handle(),
            child.as_raw_handle(),
            &mut other,
            if wait_only {
                SYNCHRONIZATION_SYNCHRONIZE
            } else {
                0
            },
            0,
            if wait_only { 0 } else { DUPLICATE_SAME_ACCESS },
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(other as isize)
}

fn pump(
    request: Request,
    target: Target,
    control: &Arc<Control>,
    events: &async_channel::Sender<Update>,
) -> io::Result<()> {
    // SAFETY: Page-file backed, unnamed and non-inheritable. Parent memory
    // never becomes writeable to the helper except this explicit section.
    let section = owned(unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            null(),
            PAGE_READWRITE,
            0,
            SLOT_BYTES as u32,
            null(),
        )
    })?;
    let slot = Slot::open(&section, SLOT_BYTES, FILE_MAP_READ)?;
    let job = job()?;
    if control.stopped.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut child = Command::new(env::current_exe()?)
        .arg(crate::WORKER)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // SAFETY: No source information is released before containment.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        child.stdin.take();
        child.stdout.take();
        let _ = child.kill();
        // SAFETY: this is the new, unconfigured process returned by spawn.
        unsafe { WaitForSingleObject(child.as_raw_handle(), REAP_MS) };
        let _ = child.try_wait();
        return denied();
    }
    let mut scoped = ScopedChild {
        child,
        control: control.clone(),
        supervisor: None,
    };
    control.install(job)?;
    scoped.supervisor = Some(control.supervise(&scoped.child)?);
    let child = &mut scoped.child;
    same_image(child.id())?;
    if control.stopped.load(Ordering::Acquire) || !target.current() {
        return denied();
    }
    let config = Config {
        request,
        nonce: nonce()?,
        memory: duplicate(&section, child, false)?,
        target: duplicate(&target.owner, child, false)?,
        stop: duplicate(&control.signal, child, true)?,
        thread: target.thread,
    };
    let mut reader = io::BufReader::new(child.stdout.take().ok_or(ErrorKind::BrokenPipe)?);
    let mut writer = io::BufWriter::new(child.stdin.take().ok_or(ErrorKind::BrokenPipe)?);
    config.transmit(&mut writer)?;
    let mut serial = 0_i64;
    while !control.stopped.load(Ordering::Acquire) {
        serial = serial.checked_add(1).ok_or(ErrorKind::InvalidData)?;
        let message = config.event(&mut reader, serial)?;
        if control.stopped.load(Ordering::Acquire) {
            return Ok(());
        }
        let value = match message {
            Message::Frame(width, height) => {
                if !target.current() {
                    return Ok(());
                }
                let bytes = (width as usize) * (height as usize) * 4;
                if bytes > slot.len {
                    return denied();
                }
                // SAFETY: A complete matching response owns the mapping until
                // release. Keep an independent copy for asynchronous presentation.
                let bgra =
                    unsafe { std::slice::from_raw_parts(slot.memory.Value.cast::<u8>(), bytes) }
                        .to_vec();
                if !target.current() {
                    return Ok(());
                }
                Update::Frame(Frame {
                    serial: serial as u64,
                    width,
                    height,
                    bgra,
                })
            }
            Message::Pause(reason) => Update::Pause(reason),
            Message::End(reason) => {
                let _ = events.force_send(Update::Ended(reason));
                return Ok(());
            }
        };
        if control.stopped.load(Ordering::Acquire) {
            return Ok(());
        }
        config.release(&mut writer, serial)?;
        if events.force_send(value).is_err() {
            return Ok(());
        }
    }
    Ok(())
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
struct Permit {
    _finished: async_channel::Sender<()>,
}
impl Drop for Permit {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
    }
}
pub(super) fn start(request: Request) -> Result<crate::Stream, Failure> {
    let target = open_target(request).map_err(|_| Failure::Changed)?;
    let control = Arc::new(Control::new().map_err(|_| Failure::Unavailable)?);
    if ACTIVE.swap(true, Ordering::AcqRel) {
        return Err(Failure::Limit);
    }
    let (done, finished) = async_channel::bounded(1);
    let permit = Permit { _finished: done };
    let (events, receiver) = async_channel::bounded(1);
    let worker = control.clone();
    thread::Builder::new()
        .name("lexift-window-pin".into())
        .spawn(move || {
            let _permit = permit;
            if pump(request, target, &worker, &events).is_err() {
                let _ = events.force_send(Update::Ended(Failure::Unavailable));
            }
        })
        .map_err(|_| Failure::Unavailable)?;
    Ok(crate::Stream {
        receiver,
        retirement: crate::Retirement {
            finished,
            #[cfg(feature = "native-tests")]
            clean: control.clean.clone(),
            control: Arc::downgrade(&control),
        },
        control,
    })
}

pub(super) fn serve() -> io::Result<()> {
    private_parent()?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let config = Config::receive(&mut input)?;
    let memory = owned(config.memory as HANDLE)?;
    let signal = owned(config.stop as HANDLE)?;
    // SAFETY: the wait-only duplicate belongs to this authenticated session.
    // An invalid handle or failed wait also revokes capture permission.
    let stopping = || unsafe { WaitForSingleObject(signal.as_raw_handle(), 0) != WAIT_TIMEOUT };
    let target = Target {
        pid: config.request.candidate.process_id,
        thread: config.thread,
        token: config.request.candidate.window.0,
        owner: owned(config.target as HANDLE)?,
    };
    if stopping() {
        return Ok(());
    }
    if !target.current() {
        return denied();
    }
    let mut slot = Slot::open(&memory, SLOT_BYTES, FILE_MAP_WRITE)?;
    let mut serial = 0_i64;
    let result = super::capture::run(config.request, &target, &mut slot, stopping, |outcome| {
        if stopping() {
            return Err(Failure::Cancelled);
        }
        serial = serial.checked_add(1).ok_or(Failure::Limit)?;
        config
            .signal(&mut output, serial, outcome)
            .and_then(|_| config.check_release(&mut input, serial))
            .map_err(|_| Failure::Cancelled)
    });
    let reason = result.err().unwrap_or(Failure::Changed);
    if !stopping()
        && reason != Failure::Cancelled
        && let Some(next) = serial.checked_add(1)
    {
        config.signal(&mut output, next, Message::End(reason))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signalled(event: &OwnedHandle) -> bool {
        // SAFETY: this is a test-owned manual-reset event, never a child.
        unsafe { WaitForSingleObject(event.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }

    #[test]
    fn cancellation_before_install_cannot_arm_a_worker_or_touch_another_request() {
        let first = Arc::new(Control::new().unwrap());
        let second = Control::new().unwrap();
        let (_permit, finished) = async_channel::bounded(1);
        let receipt = crate::Retirement {
            finished,
            control: Arc::downgrade(&first),
            #[cfg(feature = "native-tests")]
            clean: first.clean.clone(),
        };
        receipt.request();
        receipt.request();
        assert!(signalled(&first.signal));
        assert!(first.install(job().unwrap()).is_err());
        drop(first);
        receipt.request();
        assert!(receipt.control.upgrade().is_none());
        assert!(!signalled(&second.signal));
    }

    #[test]
    fn the_worker_cannot_signal_the_wait_only_duplicate() {
        let control = Control::new().unwrap();
        let mut duplicate = null_mut();
        // SAFETY: duplicate only our own event, into this test process.
        unsafe {
            let process = GetCurrentProcess();
            assert_ne!(
                DuplicateHandle(
                    process,
                    control.signal.as_raw_handle(),
                    process,
                    &mut duplicate,
                    SYNCHRONIZATION_SYNCHRONIZE,
                    0,
                    0,
                ),
                0
            );
            let copy = owned(duplicate).unwrap();
            assert_eq!(SetEvent(copy.as_raw_handle()), 0);
            assert!(!signalled(&control.signal));
            control.stop();
            assert!(signalled(&copy));
        }
    }

    #[test]
    fn an_idle_child_can_exit_but_a_stall_has_a_deadline() {
        // Only these two synthetic events participate in the native wait.
        // One is already signalled before each potentially blocking call.
        let child = Control::new().unwrap();
        let stop = Control::new().unwrap();
        stop.stop();
        assert!(signalled(&stop.signal));
        assert!(!wait_for_exit(&child.signal, &stop.signal, 10));
        child.stop();
        assert!(wait_for_exit(&child.signal, &stop.signal, 0));
        let live = Control::new().unwrap();
        assert!(wait_for_exit(&child.signal, &live.signal, 0));
        assert!(!signalled(&live.signal));
    }

    #[cfg(feature = "native-tests")]
    #[test]
    fn a_fallback_close_cannot_become_a_clean_receipt_on_another_wait() {
        for ready in [false, true] {
            let control = Arc::new(Control::new().unwrap());
            control.install(job().unwrap()).unwrap();
            assert!(control.install(job().unwrap()).is_err());
            let (done, finished) = async_channel::bounded(1);
            let receipt = crate::Retirement {
                finished,
                control: Arc::downgrade(&control),
                clean: control.clean.clone(),
            };
            control.release_job(ready);
            control.release_job(!ready);
            assert!(!receipt.retired_before_job_close());
            drop(done);
            assert_eq!(receipt.retired_before_job_close(), ready);
        }
    }
}

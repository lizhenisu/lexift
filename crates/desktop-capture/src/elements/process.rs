//! A provider can stall inside a COM call. A kill-on-close job protects the
//! host and releases every provider at session end or after a missed deadline.
use super::{Hit, Request, wire};
use std::{
    env,
    io::{self, ErrorKind},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    ptr::null,
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread::{self, JoinHandle},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Threading::CREATE_NO_WINDOW,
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

struct Exchange(Request, SyncSender<io::Result<Hit>>);
pub(super) struct Session {
    worker: Child,
    job: Option<OwnedHandle>,
    input: Option<SyncSender<Exchange>>,
    ready: Option<Receiver<io::Result<()>>>,
    pump: Option<JoinHandle<()>>,
}
impl Session {
    pub fn start() -> io::Result<Self> {
        let job = job()?;
        let mut command = Command::new(env::current_exe()?);
        #[cfg(feature = "native-tests")]
        command.env(
            "LEXIFT_TEST_GEOMETRY_PID",
            crate::fixture::process()?.to_string(),
        );
        let mut child = command
            .arg("--capture-elements-worker")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // SAFETY: This process owns both the job and this exact child.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        if let Err(error) = lexift_worker::verify_child(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        let (send, recv) = mpsc::sync_channel::<Exchange>(1);
        let (started, ready) = mpsc::sync_channel(1);
        let mut session = Self {
            worker: child,
            job: Some(job),
            input: Some(send),
            ready: Some(ready),
            pump: None,
        };
        let mut input = session.worker.stdin.take().ok_or(ErrorKind::BrokenPipe)?;
        let mut output = session.worker.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        session.pump = Some(
            thread::Builder::new()
                .name("lexift-screen-geometry".into())
                .spawn(move || {
                    let result = wire::receive_ready(&mut output);
                    let failed = result.is_err();
                    if started.send(result).is_err() || failed {
                        return;
                    }
                    while let Ok(Exchange(request, back)) = recv.recv() {
                        let result = wire::send_request(&mut input, request)
                            .and_then(|_| wire::receive_hit(&mut output, request));
                        let stop = result.is_err();
                        if back.send(result).is_err() || stop {
                            break;
                        }
                    }
                })?,
        );
        Ok(session)
    }

    pub fn wait_ready(&mut self, deadline: Instant) -> io::Result<()> {
        if let Some(ready) = &self.ready {
            let left = deadline
                .checked_duration_since(Instant::now())
                .ok_or(ErrorKind::TimedOut)?;
            ready.recv_timeout(left).map_err(|e| match e {
                RecvTimeoutError::Disconnected => ErrorKind::BrokenPipe,
                RecvTimeoutError::Timeout => ErrorKind::TimedOut,
            })??;
            self.ready.take();
        }
        Ok(())
    }

    pub fn ask(&mut self, request: Request, deadline: Instant) -> io::Result<Hit> {
        self.wait_ready(deadline)?;
        let (send, answer) = mpsc::sync_channel(1);
        let duration = deadline
            .checked_duration_since(Instant::now())
            .ok_or(ErrorKind::TimedOut)?;
        self.input
            .as_ref()
            .ok_or(ErrorKind::BrokenPipe)?
            .try_send(Exchange(request, send))
            .map_err(|_| ErrorKind::BrokenPipe)?;
        answer.recv_timeout(duration).map_err(|e| match e {
            RecvTimeoutError::Disconnected => ErrorKind::BrokenPipe,
            RecvTimeoutError::Timeout => ErrorKind::TimedOut,
        })?
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.input.take();
        // Close the private job before joining. A hung provider cannot hold
        // the pipe open after its helper process has been retired.
        self.job.take();
        let _ = self.worker.wait();
        if let Some(pump) = self.pump.take() {
            let _ = pump.join();
        }
    }
}

pub(super) use lexift_worker::verified_parent as private_parent;

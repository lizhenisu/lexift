//! Each native WGC stream owns one child job and one unnamed shared BGRA
//! slot. Provider or injected overlay allocations cannot survive its process.
#[cfg(feature = "prepare-profile")]
use super::preparation::{self, Phase, Producer, Worker};
use super::{
    arrival::Notice,
    capture::{self, Timing},
};
use lexift_capture::Rect;
use lexift_worker::verified_parent as private_parent;
use std::{
    env,
    io::{self, ErrorKind, Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    ptr::null,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::Foundation::{E_FAIL, RO_E_CLOSED};
use windows_sys::Win32::{
    Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    },
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Memory::*,
        Threading::{CREATE_NO_WINDOW, GetCurrentProcess, WaitForSingleObject},
    },
};
mod transition;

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

fn denied<T>() -> io::Result<T> {
    Err(ErrorKind::PermissionDenied.into())
}

struct Slot {
    memory: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}
impl Slot {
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

fn bytes(roi: Rect, monitor: Rect) -> io::Result<usize> {
    if crate::capture_bytes(roi).is_err() || !monitor.contains_rect(roi) {
        return denied();
    }
    roi.pixel_bytes()
        .map_err(|_| ErrorKind::InvalidInput.into())
}

#[cfg(feature = "native-tests")]
pub(crate) mod device_probe;
mod opening;
use opening::{DeviceWait, Wake};

const CAN_BIND: i64 = 7;
const READY: i64 = 0;
const FRAME: i64 = 1;
const ERROR: i64 = 2;
const CLOSED: i64 = 3;
const LAYOUT: i64 = 4;
const GRANTED: i64 = 5;
const BEGIN: u8 = 2;
const FINAL: u8 = 3;
const PAUSED_FINAL: u8 = 4;
const REFRESH: u8 = 5;
const BIND: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Authority {
    Prepared(i64),
    Bound(i64),
    Streaming(i64),
    Final,
}
impl Authority {
    fn grant(self, command: u8, timestamp: i64, now: i64) -> io::Result<Self> {
        if timestamp <= 0 || timestamp > now {
            return denied();
        }
        match (self, command) {
            (Self::Prepared(at), BIND) if timestamp >= at => Ok(Self::Bound(timestamp)),
            (Self::Bound(at), BEGIN) if timestamp > at => Ok(Self::Streaming(timestamp)),
            (Self::Prepared(at), BEGIN) if timestamp >= at => Ok(Self::Streaming(timestamp)),
            (Self::Streaming(last), REFRESH) if timestamp > last => Ok(Self::Streaming(timestamp)),
            (Self::Streaming(last), FINAL) if timestamp > last => Ok(Self::Final),
            (Self::Prepared(at), PAUSED_FINAL) if timestamp >= at => Ok(Self::Final),
            _ => denied(),
        }
    }
}

fn write(pipe: &mut impl Write, words: [i64; 3]) -> io::Result<()> {
    let mut data = [0; 24];
    for (dst, v) in data.as_chunks_mut::<8>().0.iter_mut().zip(words) {
        *dst = v.to_le_bytes()
    }
    pipe.write_all(&data)?;
    pipe.flush()
}
fn read(pipe: &mut impl Read) -> io::Result<[i64; 3]> {
    let mut bytes = [0; 24];
    pipe.read_exact(&mut bytes)?;
    Ok(std::array::from_fn(|i| {
        i64::from_le_bytes(bytes.as_chunks::<8>().0[i])
    }))
}

const MAGIC: [u8; 4] = *b"LXR1";
// Same bounded request, but the consumer owns pointer composition.
const CLEAN: [u8; 4] = *b"LXR2";
fn request(
    roi: Rect,
    monitor: Rect,
    handle: HANDLE,
    pid: u32,
    hwnd: isize,
    clean: bool,
) -> [u8; 56] {
    let mut data = [0; 56];
    data[..4].copy_from_slice(if clean { &CLEAN } else { &MAGIC });
    data[4..12].copy_from_slice(&(handle as i64).to_le_bytes());
    data[12..16].copy_from_slice(&pid.to_le_bytes());
    data[16..24].copy_from_slice(&(hwnd as i64).to_le_bytes());
    let coords = [
        roi.left,
        roi.top,
        roi.right,
        roi.bottom,
        monitor.left,
        monitor.top,
        monitor.right,
        monitor.bottom,
    ];
    for (dst, n) in data[24..].as_chunks_mut::<4>().0.iter_mut().zip(coords) {
        *dst = n.to_le_bytes()
    }
    data
}

struct Config {
    clean: bool,
    section: OwnedHandle,
    roi: Rect,
    monitor: Rect,
}
fn receive_config(
    #[cfg(feature = "prepare-profile")] profile: Option<&mut Producer>,
) -> io::Result<Config> {
    let mut data = [0; 56];
    io::stdin().lock().read_exact(&mut data)?;
    #[cfg(feature = "prepare-profile")]
    if let Some(profile) = profile {
        profile.stamp(Worker::ConfigRead);
    }
    let clean = data[..4] == CLEAN;
    if !clean && data[..4] != MAGIC {
        return denied();
    }
    let raw = i64::from_le_bytes(data[4..12].try_into().unwrap());
    let pid = u32::from_le_bytes(data[12..16].try_into().unwrap());
    let hwnd = i64::from_le_bytes(data[16..24].try_into().unwrap());
    if raw <= 0 {
        return denied();
    }
    let section = owned(raw as HANDLE)?;
    #[cfg(feature = "native-tests")]
    super::guarded::restrict_recording_for_test(pid, &[hwnd as isize])
        .map_err(|_| ErrorKind::PermissionDenied)?;
    #[cfg(not(feature = "native-tests"))]
    if pid != 0 || hwnd != 0 {
        return denied();
    }
    let coords = data[24..].as_chunks::<4>().0;
    let n = |k: usize| i32::from_le_bytes(coords[k]);
    let roi = Rect::new(n(0), n(1), n(2), n(3));
    let monitor = Rect::new(n(4), n(5), n(6), n(7));
    bytes(roi, monitor)?;
    Ok(Config {
        clean,
        section,
        roi,
        monitor,
    })
}

/// The producer writes a single mapped frame and then waits for an explicit
/// release. WGC coalesces arrivals while the GUI process owns the slot.
pub fn serve() -> io::Result<()> {
    #[cfg(feature = "prepare-profile")]
    let mut profile = Producer::enter();
    if private_parent().is_err() {
        return Ok(());
    }
    #[cfg(feature = "prepare-profile")]
    if let Some(profile) = &mut profile {
        profile.stamp(Worker::Parent);
    }
    let cfg = receive_config(
        #[cfg(feature = "prepare-profile")]
        profile.as_mut(),
    )?;
    #[cfg(feature = "prepare-profile")]
    if let Some(profile) = &mut profile {
        profile.stamp(Worker::ConfigChecked);
    }
    let slot = Slot::open(&cfg.section, bytes(cfg.roi, cfg.monitor)?, FILE_MAP_WRITE)?;
    let (events, wait) = mpsc::sync_channel(2);
    let ready = events.clone();
    let mut admitted = None;
    #[cfg(feature = "prepare-profile")]
    let measure_only = profile.is_some();
    #[cfg(not(feature = "prepare-profile"))]
    let measure_only = false;
    let mut stdout = io::stdout().lock();
    #[cfg(feature = "prepare-profile")]
    if let Some(profile) = &mut profile {
        profile.stamp(Worker::Mapping);
    }
    #[cfg(feature = "adapter-profile")]
    let mut experiment = super::adapter::Selection::default();
    let Ok(device) = capture::Device::new(
        cfg.roi,
        cfg.monitor,
        cfg.clean,
        || {
            // Diagnostics request a full device handshake and never bind.
            if !measure_only {
                let failed = |_| windows::core::Error::from_hresult(E_FAIL);
                let at = capture::qpc_100ns()?;
                opening::commands(events.clone(), Some(at), cfg.roi, cfg.monitor)
                    .map_err(failed)?;
                write(&mut stdout, [CAN_BIND, 0, at]).map_err(failed)?;
                admitted = Some(at);
            }
            Ok(())
        },
        #[cfg(feature = "prepare-profile")]
        profile
            .as_mut()
            .map(|p| p as &mut dyn capture::DeviceObserver),
        #[cfg(feature = "adapter-profile")]
        Some(&mut experiment),
    ) else {
        return write(&mut stdout, [ERROR, 0, 0]);
    };
    let clock = capture::qpc_100ns().map_err(|_| ErrorKind::Other)?;
    write(&mut stdout, [READY, 0, clock])?;
    #[cfg(feature = "prepare-profile")]
    if let Some(profile) = &mut profile {
        #[cfg(feature = "adapter-profile")]
        profile.adapter(experiment.header()?);
        profile.write(&mut stdout, clock)?;
    }
    // On a preparation-only run the reader may process shutdown, but it
    // receives no authority to open an item. The worker checks again below.
    if measure_only {
        opening::commands(events, None, cfg.roi, cfg.monitor)?;
    }
    let mut authority = Authority::Prepared(admitted.unwrap_or(clock));
    let mut target = None;
    let mut active: Option<capture::Capture<'_>> = None;
    let mut opening = false;
    let mut owned = true;
    loop {
        let wake = if active.is_none() {
            wait.recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        } else {
            wait.recv_timeout(Duration::from_millis(250))
        };
        match wake {
            Ok(Wake::Exit) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(Wake::Bound(time, item)) => {
                if measure_only || target.is_some() || active.is_some() {
                    return denied();
                }
                let now = capture::qpc_100ns().map_err(|_| ErrorKind::Other)?;
                authority = authority.grant(BIND, time, now)?;
                target = Some(item);
                continue;
            }
            Ok(Wake::Authorize(op, time)) => {
                if measure_only || op == BIND || time < clock {
                    return denied();
                }
                let now = capture::qpc_100ns().map_err(|_| ErrorKind::Other)?;
                authority = authority.grant(op, time, now)?;
                // The parent abandons any outstanding slot before granting.
                // Drop every queued surface on refresh without tearing down
                // the active session. A failed reset terminates this producer.
                owned = true;
                opening = op == BEGIN;
                if op == REFRESH {
                    let Some(stream) = active.as_mut() else {
                        return denied();
                    };
                    if stream.authorize(time).is_err() {
                        return write(&mut stdout, [ERROR, 0, 0]);
                    }
                    write(&mut stdout, [GRANTED, time, stream.texture_bytes() as i64])?;
                    continue;
                }
                // Finishing still requires an independent final session.
                drop(active.take());
                // Never reuse backing surfaces or the subscription. If the
                // live session cannot be separated by compositor ticks, use
                // the independent item path on this same monitored region.
                if op == FINAL && !transition::can_reuse() {
                    target = None;
                }
                let item = match &target {
                    Some(loaded) => loaded,
                    None => {
                        let Ok(fresh) = device.bind() else {
                            return write(&mut stdout, [ERROR, 0, 0]);
                        };
                        target.insert(fresh)
                    }
                };
                let notify = ready.clone();
                let notice = Notice::new(move || {
                    let _ = notify.try_send(Wake::Arrived);
                });
                match device.start(notice, time, item) {
                    Ok(stream) => {
                        write(&mut stdout, [GRANTED, time, stream.texture_bytes() as i64])?;
                        active = Some(stream);
                    }
                    Err(_) => return write(&mut stdout, [ERROR, 0, 0]),
                }
            }
            Ok(Wake::Release) if !owned => owned = true,
            Ok(Wake::Release) => return denied(),
            _ if !owned => continue,
            _ => {}
        }
        let Some(source) = active.as_ref() else {
            continue;
        };
        // SAFETY: Access is serialized by the Ready/Frame/Release pipe.
        // Never access a frame after transfer until the host releases it.
        let target =
            unsafe { std::slice::from_raw_parts_mut(slot.memory.Value.cast::<u8>(), slot.len) };
        match first_slot(
            opening,
            |after| source.read(target, after),
            capture::qpc_100ns,
        ) {
            Ok(None) => continue,
            Ok(Some(timing)) => {
                opening = false;
                owned = false;
                write(
                    &mut stdout,
                    [FRAME, timing.source_100ns, (timing.read_ms * 1e6) as i64],
                )?;
            }
            Err(e) => {
                let code = if e.code() == RO_E_CLOSED {
                    CLOSED
                } else if e.message().contains("layout") {
                    LAYOUT
                } else {
                    ERROR
                };
                return write(&mut stdout, [code, 0, 0]);
            }
        }
    }
}

// TryGetNextFrame is non-blocking. Before the first notification, the
// initial GPU map can leave an older image ahead of the latest WGC slot.
// Make at most one additional drain. An empty drain does not write the
// shared buffer and must not discard a static source's only frame.
fn first_slot(
    opening: bool,
    mut read: impl FnMut(i64) -> windows::core::Result<Option<Timing>>,
    clock: impl FnOnce() -> windows::core::Result<i64>,
) -> windows::core::Result<Option<Timing>> {
    let Some(first) = read(0)? else {
        return Ok(None);
    };
    const ONE_FRAME: i64 = 10_000_000 / 60;
    if !opening || clock()?.saturating_sub(first.source_100ns) <= ONE_FRAME {
        return Ok(Some(first));
    }
    let first_started = first.received;
    let minimum = first.source_100ns.saturating_add(1);
    let mut latest = match read(minimum)? {
        None => first,
        Some(item) if item.source_100ns >= minimum => item,
        Some(_) => return Err(windows::core::Error::from_hresult(E_FAIL)),
    };
    latest.read_ms = first_started.elapsed().as_secs_f64() * 1000.;
    Ok(Some(latest))
}

// The pump alone owns the sender. Keeping a second strong sender in
// the capture or the gate would mask EOF after an unexpected child exit.
struct Replies {
    tx: mpsc::SyncSender<[i64; 3]>,
    cancelled: std::sync::atomic::AtomicBool,
}
impl crate::service::CaptureWait for Replies {
    fn interrupt(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Release);
        // A full queue already wakes the receiver. The flag also rejects
        // an older READY or GRANTED which got to the queue first.
        let _ = self.tx.try_send([ERROR, 0, 0]);
    }
}

/// A worker whose configuration has been sent, but which has not yet
/// acknowledged readiness. This type cannot grant access to any frame.
/// If media setup fails, dropping it retires the job and the reader.
pub(super) struct PendingCapture {
    source: Capture,
    sent: Instant,
    #[cfg(feature = "prepare-profile")]
    extension: Option<Arc<std::sync::OnceLock<preparation::Packet>>>,
}
pub(super) struct Capture {
    child: Child,
    job: Option<OwnedHandle>,
    pump: Option<JoinHandle<()>>,
    updates: Receiver<[i64; 3]>,
    replies: std::sync::Weak<Replies>,
    slot: Slot,
    notice: Arc<Notice>,
    texture: u64,
    device_wait: Option<DeviceWait>,
    #[cfg(feature = "native-tests")]
    device_hold: Option<device_probe::Hold>,
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.request_exit();
        // Graceful producer retirement first; a stuck driver cannot keep
        // the private Job, shared slot or reader thread alive indefinitely.
        if unsafe { WaitForSingleObject(self.child.as_raw_handle(), 700) } != WAIT_OBJECT_0 {
            self.job.take();
        }
        let _ = self.child.wait();
        if let Some(pump) = self.pump.take() {
            let _ = pump.join();
        }
    }
}
impl Capture {
    // Closing stdin also retires the worker if the explicit exit byte
    // cannot be delivered. Drop still owns the process and joins the pump.
    pub(super) fn request_exit(&mut self) -> io::Result<()> {
        if let Some(mut input) = self.child.stdin.take() {
            input.write_all(&[0])?;
        }
        Ok(())
    }
    pub(super) fn begin(
        roi: Rect,
        monitor: Rect,
        notice: Arc<Notice>,
        clean: bool,
        #[cfg(feature = "native-tests")] device_hold: Option<device_probe::Hold>,
        #[cfg(feature = "prepare-profile")] profile: Option<&mut preparation::Host>,
    ) -> windows::core::Result<PendingCapture> {
        Self::start(
            roi,
            monitor,
            notice,
            clean,
            #[cfg(feature = "native-tests")]
            device_hold,
            #[cfg(feature = "prepare-profile")]
            profile,
        )
        .map_err(|_| windows::core::Error::from_hresult(E_FAIL))
    }
    fn start(
        roi: Rect,
        monitor: Rect,
        notice: Arc<Notice>,
        clean: bool,
        #[cfg(feature = "native-tests")] device_hold: Option<device_probe::Hold>,
        #[cfg(feature = "prepare-profile")] mut profile: Option<&mut preparation::Host>,
    ) -> io::Result<PendingCapture> {
        let len = bytes(roi, monitor)?;
        #[cfg(feature = "native-tests")]
        let (pid, hwnd) = {
            let r = windows::Win32::Foundation::RECT {
                left: monitor.left,
                top: monitor.top,
                right: monitor.right,
                bottom: monitor.bottom,
            };
            let _dpi = capture::Dpi::physical().map_err(|_| ErrorKind::PermissionDenied)?;
            let h = super::guarded::window(r).map_err(|_| ErrorKind::PermissionDenied)?;
            (
                super::guarded::owner().ok_or(ErrorKind::PermissionDenied)?,
                h.0 as isize,
            )
        };
        #[cfg(not(feature = "native-tests"))]
        let (pid, hwnd) = (0, 0);
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            profile.stamp(Phase::Guard);
        }
        // SAFETY: Anonymous pagefile mapping. Only the verified spawned child
        // receives a duplicated handle, the host view is read-only.
        let section = owned(unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                null(),
                PAGE_READWRITE,
                0,
                len as u32,
                null(),
            )
        })?;
        let slot = Slot::open(&section, len, FILE_MAP_READ)?;
        let job = job()?;
        let mut child = {
            let mut command = Command::new(env::current_exe()?);
            command
                .arg("--recording-source-worker")
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            #[cfg(feature = "prepare-profile")]
            if let Some(profile) = &mut profile {
                command.arg(preparation::ONLY);
                profile.stamp(Phase::Spawn);
            }
            command.spawn()?
        };
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            profile.stamp(Phase::Spawned);
        }
        // SAFETY: Unassigned or mismatched processes never receive config.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let _ = child.kill();
            let _ = child.wait();
            return denied();
        }
        let (tx, updates) = mpsc::sync_channel(3);
        let replies = Arc::new(Replies {
            tx,
            cancelled: std::sync::atomic::AtomicBool::new(false),
        });
        let mut source = Self {
            child,
            job: Some(job),
            pump: None,
            updates,
            replies: Arc::downgrade(&replies),
            slot,
            notice: notice.clone(),
            texture: 0,
            device_wait: None,
            #[cfg(feature = "native-tests")]
            device_hold,
        };
        let h = source.child.as_raw_handle();
        lexift_worker::verify_child(&source.child)?;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            profile.stamp(Phase::Assigned);
        }
        let mut mapped = std::ptr::null_mut();
        if unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                section.as_raw_handle(),
                h,
                &mut mapped,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        } == 0
        {
            return denied();
        }
        let mut output = source.child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        #[cfg(feature = "prepare-profile")]
        let extension = profile
            .as_ref()
            .map(|_| Arc::new(std::sync::OnceLock::new()));
        #[cfg(feature = "prepare-profile")]
        let incoming = extension.clone();
        #[cfg(feature = "prepare-profile")]
        let hold = profile.as_ref().and_then(|probe| probe.hold.clone());
        #[cfg(feature = "native-tests")]
        let mut device_probe = source
            .device_hold
            .as_ref()
            .map(|h| h.reader(&source.child))
            .transpose()?;
        source.pump = Some(
            thread::Builder::new()
                .name("lexift-source-reader".into())
                .spawn(move || {
                    while let Ok(response) = read(&mut output) {
                        #[cfg(feature = "native-tests")]
                        if let Some(probe) = &mut device_probe {
                            match probe.withhold(response) {
                                Some(false) => {}
                                Some(true) => continue,
                                None => break,
                            }
                        }
                        #[cfg(feature = "prepare-profile")]
                        if let Some(target) = &incoming {
                            if response[0] != READY
                                || response[1] != 0
                                || response[2] <= 0
                                || target.get().is_some()
                            {
                                break;
                            }
                            let Ok(packet) = preparation::Packet::read(&mut output, response[2])
                            else {
                                break;
                            };
                            if target.set(packet).is_err() {
                                break;
                            }
                            if let Some(hold) = &hold {
                                if hold.try_send(preparation::WaitPoint::Reader).is_err() {
                                    break;
                                }
                                continue;
                            }
                        }
                        if replies.tx.try_send(response).is_err() {
                            break;
                        }
                        if response[0] != CAN_BIND {
                            notice.signal()
                        }
                    }
                    drop(replies);
                    notice.signal();
                })?,
        );
        let input = source.child.stdin.as_mut().ok_or(ErrorKind::BrokenPipe)?;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            profile.stamp(Phase::Pump);
        }
        input.write_all(&request(roi, monitor, mapped, pid, hwnd, clean))?;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = &mut profile {
            profile.stamp(Phase::Sent);
        }
        Ok(PendingCapture {
            source,
            sent: Instant::now(),
            #[cfg(feature = "prepare-profile")]
            extension,
        })
    }
}
impl PendingCapture {
    pub(super) fn interrupt_handle(&self) -> std::sync::Weak<dyn crate::service::CaptureWait> {
        self.source.replies.clone()
    }

    #[cfg(feature = "native-tests")]
    pub(super) fn verify_exit(self) -> io::Result<()> {
        use std::os::windows::io::AsHandle;
        use windows_sys::Win32::Foundation::WAIT_TIMEOUT;

        let worker = self.source.child.as_handle().try_clone_to_owned()?;
        // SAFETY: This private duplicate identifies exactly the process
        // launched above, even after the job and its original handle close.
        let status = || unsafe { WaitForSingleObject(worker.as_raw_handle(), 0) };
        if status() != WAIT_TIMEOUT {
            return denied();
        }
        drop(self);
        if status() != WAIT_OBJECT_0 {
            return denied();
        }
        Ok(())
    }

    pub(super) fn wait(
        self,
        #[cfg(feature = "prepare-profile")] profile: Option<&mut preparation::Host>,
    ) -> windows::core::Result<Capture> {
        self.ready(
            #[cfg(feature = "prepare-profile")]
            profile,
        )
        .map_err(|_| windows::core::Error::from_hresult(E_FAIL))
    }
    fn ready(
        self,
        #[cfg(feature = "prepare-profile")] profile: Option<&mut preparation::Host>,
    ) -> io::Result<Capture> {
        let PendingCapture {
            mut source,
            sent,
            #[cfg(feature = "prepare-profile")]
            extension,
        } = self;
        // Time spent setting up the encoder on the calling thread counts
        // towards this same deadline, even if the producer has not replied.
        let remaining = opening::PREPARE_TIMEOUT
            .checked_sub(sent.elapsed())
            .ok_or(ErrorKind::TimedOut)?;
        #[cfg(feature = "prepare-profile")]
        if let Some(hold) = profile.as_ref().and_then(|profile| profile.hold.as_ref()) {
            hold.try_send(preparation::WaitPoint::Host)
                .map_err(|_| ErrorKind::Interrupted)?;
        }
        let reply = source
            .updates
            .recv_timeout(remaining)
            .map_err(|_| ErrorKind::TimedOut)?;
        if source.interrupted() {
            return denied();
        }
        #[cfg(feature = "prepare-profile")]
        let measured = profile.is_some();
        #[cfg(not(feature = "prepare-profile"))]
        let measured = false;
        source.device_wait = opening::admission(
            reply,
            sent,
            measured,
            capture::qpc_100ns().map_err(|_| ErrorKind::Other)?,
        )?;
        #[cfg(feature = "prepare-profile")]
        if let Some(profile) = profile {
            profile.accept(
                extension
                    .as_ref()
                    .and_then(|slot| slot.get())
                    .ok_or(ErrorKind::InvalidData)?,
            );
        }
        Ok(source)
    }
}
impl Capture {
    fn interrupted(&self) -> bool {
        self.replies
            .upgrade()
            .is_none_or(|reader| reader.cancelled.load(std::sync::atomic::Ordering::Acquire))
    }

    pub(super) fn device_deadline(&self) -> Option<Duration> {
        self.device_wait.map(|wait| wait.remaining())
    }

    /// A readiness notification never grants a frame. Consume the second
    /// acknowledgement before the host checks exclusions and sends BEGIN.
    pub(super) fn check_device(&mut self, block: bool) -> windows::core::Result<()> {
        let fail = || windows::core::Error::from_hresult(E_FAIL);
        if self.interrupted() {
            return Err(fail());
        }
        if let Some(pending) = self.device_wait {
            self.notice.consume();
            #[cfg(feature = "native-tests")]
            if block && let Some(hold) = &self.device_hold {
                hold.waiting();
            }
            let result =
                pending.complete(&self.updates, block, || capture::qpc_100ns().unwrap_or(0));
            #[cfg(feature = "native-tests")]
            if let Some(hold) = &self.device_hold
                && matches!(&result, Err(error) if error.kind() == ErrorKind::TimedOut)
                && pending.remaining().is_zero()
                && !self.interrupted()
            {
                hold.expired();
            }
            let completed = result.map_err(|_| fail())?;
            if self.interrupted() || block && !completed {
                return Err(fail());
            }
            if completed {
                self.device_wait = None;
            }
        }
        Ok(())
    }

    pub(super) fn bind(&mut self) -> windows::core::Result<()> {
        if self.texture != 0 {
            return Err(windows::core::Error::from_hresult(E_FAIL));
        }
        self.send_command(BIND).map(|_| ())
    }
    pub fn authorize(&mut self, finishing: bool) -> windows::core::Result<i64> {
        let command = if finishing {
            if self.texture == 0 {
                PAUSED_FINAL
            } else {
                FINAL
            }
        } else {
            BEGIN
        };
        self.grant(command)
    }
    pub fn refresh(&mut self) -> windows::core::Result<i64> {
        if self.texture == 0 {
            return Err(windows::core::Error::from_hresult(E_FAIL));
        }
        self.grant(REFRESH)
    }
    fn send_command(&mut self, command: u8) -> windows::core::Result<i64> {
        #[cfg(feature = "native-tests")]
        if command != BIND
            && let Some(hold) = &self.device_hold
        {
            hold.invalid();
            return Err(windows::core::Error::from_hresult(E_FAIL));
        }
        if self.interrupted() || (command != BIND && self.device_wait.is_some()) {
            return Err(windows::core::Error::from_hresult(E_FAIL));
        }
        let time = capture::qpc_100ns()?;
        let mut grant = [command; 9];
        grant[1..].copy_from_slice(&time.to_le_bytes());
        let reject = || windows::core::Error::from_hresult(E_FAIL);
        self.child
            .stdin
            .as_mut()
            .ok_or_else(reject)?
            .write_all(&grant)
            .map_err(|_| reject())?;
        #[cfg(feature = "native-tests")]
        if let Some(hold) = &self.device_hold {
            hold.bound();
        }
        Ok(time)
    }
    fn grant(&mut self, command: u8) -> windows::core::Result<i64> {
        let time = self.send_command(command)?;
        let reject = || windows::core::Error::from_hresult(E_FAIL);
        let end = Instant::now() + Duration::from_secs(4);
        loop {
            let reply = self
                .updates
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .map_err(|_| reject())?;
            if self.interrupted() {
                return Err(reject());
            }
            match reply {
                [FRAME, _, _] if matches!(command, REFRESH | FINAL) => continue,
                [GRANTED, stamp, texture] if stamp == time && texture > 0 => {
                    self.texture = texture as u64;
                    return Ok(time);
                }
                _ => return Err(reject()),
            }
        }
    }
    pub fn texture_bytes(&self) -> u64 {
        self.texture
    }
    pub fn read(
        &mut self,
        out: &mut [u8],
        fresh: i64,
        finishing: bool,
    ) -> windows::core::Result<Option<Timing>> {
        self.notice.consume();
        let received = Instant::now();
        let [code, time, ns] = match self.updates.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => {
                return Err(windows::core::Error::from_hresult(RO_E_CLOSED));
            }
        };
        if code == CLOSED {
            return Err(windows::core::Error::from_hresult(RO_E_CLOSED));
        }
        if code == LAYOUT {
            return Err(windows::core::Error::new(E_FAIL, "layout"));
        }
        if code != FRAME || self.slot.len != out.len() || time <= 0 || ns < 0 {
            return Err(windows::core::Error::from_hresult(E_FAIL));
        }
        if time >= fresh {
            // SAFETY: Read only while the producer is waiting for this
            // frame's release. No other frame can overwrite this region.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.slot.memory.Value.cast::<u8>(),
                    out.as_mut_ptr(),
                    out.len(),
                )
            }
        }
        // Never ask the producer for another capture after accepting
        // the final protected frame. A stale slot still needs release.
        if last_slot(finishing, time, fresh) {
            self.request_exit()
        } else {
            self.child
                .stdin
                .as_mut()
                .ok_or_else(|| io::Error::from(ErrorKind::BrokenPipe))
                .and_then(|input| input.write_all(&[1]))
        }
        .map_err(|_| windows::core::Error::from_hresult(RO_E_CLOSED))?;
        Ok((time >= fresh).then_some(Timing {
            received,
            source_100ns: time,
            read_ms: ns as f64 / 1e6,
        }))
    }
}

fn last_slot(finishing: bool, timestamp: i64, grant: i64) -> bool {
    finishing && timestamp >= grant
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timed(source_100ns: i64) -> Timing {
        Timing {
            source_100ns,
            received: Instant::now(),
            read_ms: 0.,
        }
    }

    #[test]
    fn empty_final_and_current_samples_never_take_another_slot() {
        let missing = first_slot(
            true,
            |after| {
                assert_eq!(after, 0);
                Ok(None)
            },
            || unreachable!(),
        )
        .unwrap();
        assert!(missing.is_none());
        for (opening, age) in [(false, 950_000), (true, 166_666), (true, -10)] {
            let mut reads = 0;
            let result = first_slot(
                opening,
                |after| {
                    reads += 1;
                    assert_eq!(after, 0);
                    Ok(Some(timed(700_000)))
                },
                || {
                    assert!(opening);
                    Ok(700_000 + age)
                },
            )
            .unwrap()
            .unwrap();
            assert_eq!((reads, result.source_100ns), (1, 700_000));
        }
    }

    #[test]
    fn only_the_opening_frame_may_catch_up_once_without_losing_a_static_sample() {
        for next in [None, Some(1001), Some(700_000)] {
            let mut reads = 0;
            let mut slot = 0;
            let result = first_slot(
                true,
                |after| {
                    reads += 1;
                    match reads {
                        1 => {
                            assert_eq!(after, 0);
                            slot = 1000;
                            Ok(Some(timed(slot)))
                        }
                        2 => {
                            assert_eq!(after, 1001);
                            Ok(next.map(|stamp| {
                                slot = stamp;
                                timed(slot)
                            }))
                        }
                        _ => unreachable!(),
                    }
                },
                || Ok(701_000),
            )
            .unwrap()
            .unwrap();
            assert_eq!(reads, 2);
            assert_eq!(result.source_100ns, next.unwrap_or(1000));
            assert_eq!(slot, result.source_100ns);
        }
    }

    #[test]
    fn never_publish_a_replaced_slot_when_its_read_fails_or_time_regresses() {
        for bad in [None, Some(999), Some(1000)] {
            let result = first_slot(
                true,
                |after| {
                    if after == 0 {
                        return Ok(Some(timed(1000)));
                    }
                    match bad {
                        None => Err(windows::core::Error::from_hresult(RO_E_CLOSED)),
                        Some(stamp) => Ok(Some(timed(stamp))),
                    }
                },
                || Ok(700_000),
            );
            assert!(result.is_err());
        }
    }

    #[test]
    fn cancellation_wakes_an_empty_wait_and_invalidates_a_full_reply_queue() {
        use crate::service::CaptureWait;
        for full in [false, true] {
            let (tx, rx) = mpsc::sync_channel(1);
            let replies = Arc::new(Replies {
                tx,
                cancelled: std::sync::atomic::AtomicBool::new(false),
            });
            let weak = Arc::downgrade(&replies);
            if full {
                replies.tx.try_send([READY, 0, 15]).unwrap();
            }
            replies.interrupt();
            assert!(replies.cancelled.load(std::sync::atomic::Ordering::Acquire));
            let code = rx.try_recv().unwrap()[0];
            assert_eq!(code, if full { READY } else { ERROR });
            drop(replies);
            assert!(weak.upgrade().is_none());
            assert!(matches!(rx.try_recv(), Err(TryRecvError::Disconnected)));
        }
    }

    #[test]
    fn only_a_fresh_final_slot_closes_the_producer_pipe() {
        for stamp in [997, 998, 999] {
            assert!(!last_slot(false, stamp, 998));
        }
        assert!(!last_slot(true, 997, 998));
        assert!(last_slot(true, 998, 998));
        assert!(last_slot(true, 999, 998));
    }
    #[test]
    fn binding_does_not_permit_frames_or_relax_timestamp_checks() {
        let prepared = Authority::Prepared(8);
        for stale in [0, 7, 12] {
            assert!(prepared.grant(BIND, stale, 11).is_err());
        }
        let bound = prepared.grant(BIND, 10, 11).unwrap();
        assert_eq!(bound, Authority::Bound(10));
        for invalid in [BIND, FINAL, PAUSED_FINAL, REFRESH] {
            assert!(bound.grant(invalid, 12, 13).is_err());
        }
        for stamp in [9, 10, 14] {
            assert!(bound.grant(BEGIN, stamp, 13).is_err());
        }
        let stream = bound.grant(BEGIN, 12, 13).unwrap();
        assert_eq!(stream, Authority::Streaming(12));
        assert!(stream.grant(BIND, 14, 14).is_err());
        let done = stream.grant(FINAL, 14, 15).unwrap();
        assert!(done.grant(BIND, 16, 17).is_err());
    }

    #[test]
    fn admissions_require_a_fresh_unreplayed_grant() {
        let start = Authority::Prepared(8);
        for (command, stamp) in [
            (FINAL, 10),
            (BEGIN, 0),
            (BEGIN, 7),
            (BEGIN, 11),
            (1, 9),
            (0, 9),
        ] {
            assert!(start.grant(command, stamp, 10).is_err())
        }
        let live = start.grant(BEGIN, 10, 11).unwrap();
        assert!(start.grant(REFRESH, 10, 11).is_err());
        assert!(live.grant(REFRESH, 10, 11).is_err());
        assert!(live.grant(REFRESH, 12, 11).is_err());
        let refreshed = live.grant(REFRESH, 12, 12).unwrap();
        assert!(refreshed.grant(FINAL, 11, 13).is_err());
        assert!(refreshed.grant(REFRESH, 12, 13).is_err());
        let again = refreshed.grant(REFRESH, 13, 14).unwrap();
        assert_eq!(again.grant(FINAL, 15, 16).unwrap(), Authority::Final);
        assert!(live.grant(BEGIN, 11, 11).is_err());
        assert!(live.grant(PAUSED_FINAL, 11, 11).is_err());
        assert!(live.grant(FINAL, 10, 11).is_err());
        let done = live.grant(FINAL, 11, 12).unwrap();
        assert_eq!(done, Authority::Final);
        assert!(done.grant(BEGIN, 12, 12).is_err());
        assert!(done.grant(REFRESH, 12, 12).is_err());
        assert!(done.grant(FINAL, 12, 12).is_err());
        assert_eq!(start.grant(PAUSED_FINAL, 10, 11).unwrap(), Authority::Final);
    }
}

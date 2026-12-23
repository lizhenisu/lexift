//! A real Win32 message queue and private HWND. No system subscription,
//! clipboard access, foreground activation, keyboard or mouse injection.
use super::*;
use crate::service::Command;
use crate::watch::read::Observer;
use lexift_platform::clipboard;
use std::{os::windows::io::AsHandle, sync::atomic::AtomicU32};

const WAIT: Duration = Duration::from_secs(4);
#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Ready,
    BlockRegistration,
    DenyRegistration,
    BlockRead,
    DenyOnce,
    Quit,
}
struct Driver {
    registered: mpsc::Receiver<isize>,
    removed: mpsc::Receiver<()>,
    entered: mpsc::Receiver<()>,
    completed: mpsc::Receiver<Result<()>>,
    release: mpsc::SyncSender<()>,
    stamp: Arc<AtomicU32>,
}
struct Fixture {
    observer: Observer,
    mode: Mode,
    registered: mpsc::SyncSender<isize>,
    removed: mpsc::SyncSender<()>,
    entered: mpsc::SyncSender<()>,
    completed: mpsc::SyncSender<Result<()>>,
    release: mpsc::Receiver<()>,
    stamp: Arc<AtomicU32>,
}
fn fixture(mode: Mode) -> (Fixture, Driver) {
    let (registered, r) = mpsc::sync_channel(1);
    let (removed, d) = mpsc::sync_channel(1);
    let (entered, e) = mpsc::sync_channel(8);
    let (completed, c) = mpsc::sync_channel(8);
    let (release, b) = mpsc::sync_channel(1);
    let stamp = Arc::new(AtomicU32::new(1));
    let source = Fixture {
        observer: Observer::default(),
        mode,
        registered,
        removed,
        entered,
        completed,
        release: b,
        stamp: stamp.clone(),
    };
    let driver = Driver {
        registered: r,
        removed: d,
        entered: e,
        completed: c,
        release,
        stamp,
    };
    (source, driver)
}
impl Source for Fixture {
    const UPDATE: u32 = WM_APP + 0x421;
    fn register(&mut self, hwnd: HWND) -> Result<()> {
        self.registered
            .send(hwnd as isize)
            .map_err(|_| Error::Monitoring)?;
        if self.mode == Mode::DenyRegistration {
            return Err(Error::Monitoring);
        }
        if self.mode == Mode::BlockRegistration {
            self.release
                .recv_timeout(WAIT)
                .map_err(|_| Error::Monitoring)?;
        }
        Ok(())
    }
    fn unregister(&mut self, _: HWND) {
        let _ = self.removed.send(());
    }
    fn read(&mut self, gate: &Gate, epoch: u64, request: Option<Ticket>) -> Result<()> {
        let mode = std::mem::replace(&mut self.mode, Mode::Ready);
        let result = self.observer.read_at(
            gate,
            epoch,
            request,
            || Some(self.stamp.load(Ordering::Acquire)),
            |_| None,
            |seq, _| {
                self.entered.send(()).unwrap();
                match mode {
                    Mode::BlockRead => self.release.recv_timeout(WAIT).unwrap(),
                    Mode::DenyOnce => return Err(clipboard::Error::Busy),
                    Mode::Quit => {
                        // SAFETY: Only the current synthetic worker exits.
                        unsafe { PostQuitMessage(0) };
                        return Ok(None);
                    }
                    _ => {}
                }
                Ok(Some(format!("sample-{seq}")))
            },
        );
        self.completed.send(result).unwrap();
        result
    }
}

fn online() -> (Arc<Gate>, async_channel::Receiver<Command>) {
    let (sender, inbox) = async_channel::bounded(16);
    let gate = Gate::new(sender);
    gate.start();
    (gate, inbox)
}
fn update(hwnd: isize) {
    let mut owner = 0;
    // SAFETY: Send only a payload-free private message to the verified
    // fixture window in this process.
    unsafe {
        assert_ne!(GetWindowThreadProcessId(hwnd as HWND, &mut owner), 0);
        assert_eq!(owner, std::process::id());
        assert_ne!(PostMessageW(hwnd as HWND, Fixture::UPDATE, 0, 0), 0);
    }
}
fn worker_handle(watch: &Watch) -> OwnedHandle {
    watch
        .task
        .as_ref()
        .unwrap()
        .as_handle()
        .try_clone_to_owned()
        .unwrap()
}
fn retired(handle: &OwnedHandle) {
    // SAFETY: We own a duplicated real thread handle through this wait.
    assert_eq!(
        unsafe { WaitForSingleObject(handle.as_raw_handle(), 3000) },
        WAIT_OBJECT_0
    );
}

impl Watch {
    pub(crate) fn denied_for_test(gate: Arc<Gate>) -> Result<Self> {
        let (source, _driver) = fixture(Mode::DenyRegistration);
        Self::launch(gate, source, Arc::default(), START)
    }
    pub(crate) fn dead_for_test(gate: Arc<Gate>) -> Result<Self> {
        let (source, _driver) = fixture(Mode::Quit);
        let watch = Self::launch(gate, source, Arc::default(), START)?;
        retired(&worker_handle(&watch));
        Ok(watch)
    }
    pub(crate) fn ready_for_test(gate: Arc<Gate>) -> Result<Self> {
        let (source, driver) = fixture(Mode::Ready);
        let watch = Self::launch(gate, source, Arc::default(), START)?;
        driver.completed.recv_timeout(WAIT).unwrap()?;
        Ok(watch)
    }
}

#[test]
fn private_messages_stop_without_another_notification_or_leaked_window() {
    let slots: Arc<AtomicUsize> = Arc::default();
    let (gate, inbox) = online();
    for _ in 0..12 {
        let (source, d) = fixture(Mode::Ready);
        let watch = Watch::launch(gate.clone(), source, slots.clone(), START).unwrap();
        let hwnd = d.registered.recv_timeout(WAIT).unwrap();
        assert_eq!(d.completed.recv_timeout(WAIT).unwrap(), Ok(()));
        assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
        assert_eq!(gate.drain().len(), 1);
        // Clear rotates the sampling epoch, not the registration.
        let prior = gate.receiving_epoch().unwrap();
        gate.remove_on_success(None, EventOrder::mark(), || Ok(()))
            .unwrap();
        assert_ne!(gate.receiving_epoch(), Some(prior));
        d.stamp.store(2, Ordering::Release);
        update(hwnd);
        assert_eq!(d.completed.recv_timeout(WAIT).unwrap(), Ok(()));
        assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
        assert!(gate.drain()[0].text.as_str() == "sample-2");
        gate.stop();
        drop(watch);
        d.removed.try_recv().unwrap();
        // SAFETY: Only a validity check. No stale handle is dereferenced.
        assert_eq!(unsafe { IsWindow(hwnd as HWND) }, 0);
        assert_eq!(slots.load(Ordering::Acquire), 0);
        gate.start();
    }
}

#[test]
fn shutdown_does_not_wait_for_a_blocked_notification_provider() {
    let slots: Arc<AtomicUsize> = Arc::default();
    let (gate, inbox) = online();
    let (source, d) = fixture(Mode::BlockRead);
    let watch = Watch::launch(gate.clone(), source, slots.clone(), START).unwrap();
    let old = worker_handle(&watch);
    let hwnd = d.registered.recv_timeout(WAIT).unwrap();
    d.entered.recv_timeout(WAIT).unwrap();
    update(hwnd);
    gate.stop();
    let started = Instant::now();
    drop(watch);
    let prompt = started.elapsed() < Duration::from_millis(650);
    assert_eq!(slots.load(Ordering::Acquire), 1);
    gate.start();
    let (new_source, new) = fixture(Mode::Ready);
    new.stamp.store(3, Ordering::Release);
    let replacement = Watch::launch(gate.clone(), new_source, slots.clone(), START).unwrap();
    assert_eq!(new.completed.recv_timeout(WAIT).unwrap(), Ok(()));
    let (third, _) = fixture(Mode::Ready);
    assert!(matches!(
        Watch::launch(gate.clone(), third, slots.clone(), START),
        Err(Error::Monitoring)
    ));
    d.release.send(()).unwrap();
    assert_eq!(
        d.completed.recv_timeout(WAIT).unwrap(),
        Err(Error::Cancelled)
    );
    retired(&old);
    d.removed.try_recv().unwrap();
    assert!(d.entered.try_recv().is_err());
    assert_eq!(slots.load(Ordering::Acquire), 1);
    assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
    assert!(inbox.is_empty());
    let rows = gate.drain();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].text.as_str() == "sample-3");
    gate.stop();
    drop(replacement);
    assert_eq!(slots.load(Ordering::Acquire), 0);
    assert!(
        prompt,
        "shutdown blocked on the provider or undeliverable quit message"
    );
}

#[test]
fn late_registration_cannot_sample_even_after_reenable() {
    let slots: Arc<AtomicUsize> = Arc::default();
    let (gate, inbox) = online();
    let (source, d) = fixture(Mode::BlockRegistration);
    let before = Instant::now();
    let result = Watch::launch(
        gate.clone(),
        source,
        slots.clone(),
        Duration::from_millis(300),
    );
    assert!(matches!(result, Err(Error::Monitoring)));
    assert!(before.elapsed() < Duration::from_secs(2));
    d.registered.recv_timeout(WAIT).unwrap();
    gate.stop();
    gate.start();
    d.release.send(()).unwrap();
    d.removed.recv_timeout(WAIT).unwrap();
    assert!(d.entered.recv_timeout(WAIT).is_err());
    assert!(inbox.is_empty());
    let (rejected, _d) = fixture(Mode::DenyRegistration);
    assert!(matches!(
        Watch::launch(gate, rejected, slots, START),
        Err(Error::Monitoring)
    ));
}

#[test]
fn manual_retry_uses_only_the_current_observers_failure() {
    let (gate, inbox) = online();
    let (source, d) = fixture(Mode::DenyOnce);
    let watch = Watch::launch(gate.clone(), source, Arc::default(), START).unwrap();
    let Err(Error::ReadFailed(id)) = d.completed.recv_timeout(WAIT).unwrap() else {
        panic!("missing failure")
    };
    assert_eq!(watch.retry(EventOrder::mark()), Err(Error::Changed));
    assert_eq!(watch.retry(id), Ok(()));
    assert_eq!(watch.retry(id), Err(Error::Changed));
    assert!(
        matches!(inbox.try_recv(),Ok(Command::MonitorError(_,Some(Error::ReadFailed(token)))) if token==id)
    );
    assert!(matches!(inbox.try_recv(), Ok(Command::Capture)));
    assert_eq!(gate.drain().len(), 1);
    gate.stop();
    drop(watch);
}

#[test]
fn failed_signal_does_not_replay_a_retry_or_leave_an_idle_thread() {
    let (gate, _inbox) = online();
    let slots: Arc<AtomicUsize> = Arc::default();
    let (source, d) = fixture(Mode::DenyOnce);
    let mut watch = Watch::launch(gate.clone(), source, slots.clone(), START).unwrap();
    let Err(Error::ReadFailed(id)) = d.completed.recv_timeout(WAIT).unwrap() else {
        panic!("missing failure")
    };
    assert_eq!(watch.retry_with(id, |_| false), Err(Error::ReadFailed(id)));
    assert!(watch.signals.take().is_none());
    assert_eq!(watch.retry(id), Ok(()));
    assert_eq!(d.completed.recv_timeout(WAIT).unwrap(), Ok(()));
    gate.stop();
    watch.retire(|_| false);
    d.removed.try_recv().unwrap();
    assert!(d.completed.try_recv().is_err());
    assert_eq!(slots.load(Ordering::Acquire), 0);
}

#[test]
fn unexpected_loop_exit_reports_monitoring_and_releases_the_slot() {
    let (gate, inbox) = online();
    let slots: Arc<AtomicUsize> = Arc::default();
    let (source, d) = fixture(Mode::Quit);
    let watch = Watch::launch(gate.clone(), source, slots.clone(), START).unwrap();
    retired(&worker_handle(&watch));
    d.removed.try_recv().unwrap();
    assert!(watch.failed());
    assert_eq!(watch.retry(EventOrder::mark()), Err(Error::Monitoring));
    assert!(matches!(
        inbox.try_recv(),
        Ok(Command::MonitorError(_, Some(Error::Monitoring)))
    ));
    assert_eq!(slots.load(Ordering::Acquire), 0);
    drop(watch);
}

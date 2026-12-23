//! One permit per logical endpoint. A late driver call must unwind on its
//! own apartment before the next recording can open the same source.
use super::*;
use std::{
    os::windows::io::AsRawHandle,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

const JOIN_MS: u32 = 200;
static SYSTEM: AtomicBool = AtomicBool::new(false);
static MICROPHONE: AtomicBool = AtomicBool::new(false);

struct Lease(&'static AtomicBool);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct Resources {
    shared: Arc<Shared>,
    _lease: Lease,
}
impl Drop for Resources {
    fn drop(&mut self) {
        // There is no remaining wait on this thread. A notification in
        // flight can retain Shared but must never signal a recycled handle.
        let mut event = self.shared.event.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(raw) = event.take() {
            // SAFETY: Sole owner of the command event across all exit paths.
            unsafe {
                let _ = CloseHandle(HANDLE(raw as *mut _));
            }
        }
    }
}

pub(super) fn open(system: bool) -> Result<Source> {
    let slot = if system { &SYSTEM } else { &MICROPHONE };
    launch(system, slot, move |shared| run(shared, system))
}

fn launch(
    system: bool,
    slot: &'static AtomicBool,
    body: impl FnOnce(Arc<Shared>) + Send + 'static,
) -> Result<Source> {
    let mode = source(system);
    slot.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| failure(mode, AudioFault::Unresponsive))?;
    let lease = Lease(slot);
    // SAFETY: anonymous, non-inherited, auto-reset event.
    let event = unsafe { CreateEventW(None, false, false, None) }
        .map_err(|e| failure(mode, classify(e.code(), false)))?;
    let shared = Arc::new(Shared {
        state: Mutex::new(State::default()),
        changed: OnceLock::new(),
        event: Mutex::new(Some(event.0 as isize)),
    });
    let resources = Resources {
        shared: shared.clone(),
        _lease: lease,
    };
    let thread = thread::Builder::new()
        .name(
            if system {
                "lexift-loopback"
            } else {
                "lexift-microphone"
            }
            .into(),
        )
        .spawn(move || {
            body(resources.shared.clone());
            drop(resources);
        })
        .map_err(|_| failure(mode, AudioFault::InitializationFailed))?;
    static NEXT: AtomicU64 = AtomicU64::new(1);
    Ok(Source {
        token: NEXT.fetch_add(1, Ordering::Relaxed),
        mode,
        shared,
        thread: Some(thread),
    })
}

impl Drop for Source {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.retired = true;
            state.commands = VecDeque::new();
            state.packets = VecDeque::new();
            state.frames = 0;
        }
        self.shared.signal();
        let Some(task) = self.thread.take() else {
            return;
        };
        // SAFETY: The join handle is owned throughout the wait. A stuck
        // native call must unwind in its original apartment, never on UI.
        if unsafe { WaitForSingleObject(HANDLE(task.as_raw_handle()), JOIN_MS) } == WAIT_OBJECT_0 {
            let _ = task.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    fn packet() -> Packet {
        Packet {
            silence_gap: false,
            qpc: 1,
            position: 0,
            discontinuity: false,
            frames: vec![[0.; 2]; 3],
        }
    }

    #[test]
    fn blocked_apartment_loses_packets_and_rejects_replacement_until_actual_release() {
        static INPUT: AtomicBool = AtomicBool::new(false);
        let (entered, ready) = mpsc::sync_channel(1);
        let (resume, wait) = mpsc::sync_channel(1);
        let (outcome, late) = mpsc::sync_channel(1);
        let instance = launch(false, &INPUT, move |shared| {
            shared.state.lock().unwrap().push(packet()).unwrap();
            entered.send(()).unwrap();
            // A controlled external call. The test owns both sides.
            let _ = wait.recv_timeout(Duration::from_secs(5));
            let mut state = shared.state.lock().unwrap();
            let refused = state.push(packet()).is_err();
            let _ = outcome.send((refused, state.frames, state.packets.len()));
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let retained = instance.shared.clone();
        let started = Instant::now();
        drop(instance);
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(retained.event.lock().unwrap().is_some());
        {
            let state = retained.state.lock().unwrap();
            assert!(state.retired && state.commands.is_empty() && state.packets.is_empty());
            assert_eq!(state.frames, 0);
        }
        for _ in 0..5 {
            assert_eq!(
                launch(false, &INPUT, |_| panic!("second owner")).err(),
                Some(failure(AudioMode::Microphone, AudioFault::Unresponsive))
            );
        }
        resume.send(()).unwrap();
        assert_eq!(late.recv_timeout(Duration::from_secs(2)), Ok((true, 0, 0)));
        let timer = Instant::now();
        while INPUT.load(Ordering::Acquire) {
            assert!(timer.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(1));
        }
        assert!(retained.event.lock().unwrap().is_none());
        // Model a callback retaining Shared after COM unregisters. Signaling
        // it now must never affect the new worker's command event.
        let again = launch(false, &INPUT, |state| {
            let raw = state.event.lock().unwrap().unwrap();
            // SAFETY: worker-owned event is live until this closure returns.
            let _ = unsafe { WaitForSingleObject(HANDLE(raw as *mut _), 2000) };
        })
        .unwrap();
        retained.signal();
        let next = again.shared.clone();
        drop(again);
        assert!(next.event.lock().unwrap().is_none());
        assert!(!INPUT.load(Ordering::Acquire));
    }

    #[test]
    fn normal_end_retires_the_event_and_permit_before_reconfiguration() {
        static OUTPUT: AtomicBool = AtomicBool::new(false);
        for _ in 0..12 {
            let instance = launch(true, &OUTPUT, |shared| {
                let raw = shared.event.lock().unwrap().unwrap();
                // SAFETY: event is owned by Resources until this call returns.
                let _ = unsafe { WaitForSingleObject(HANDLE(raw as *mut _), 2000) };
            })
            .unwrap();
            let retained = instance.shared.clone();
            drop(instance);
            assert!(retained.event.lock().unwrap().is_none());
            assert!(!OUTPUT.load(Ordering::Acquire));
        }
    }

    #[test]
    fn stalled_progress_cannot_return_stale_data_but_idle_time_is_unlimited() {
        let input = Source::inert_microphone(true, true);
        let expected = failure(AudioMode::Microphone, AudioFault::Unresponsive);
        {
            let mut state = input.shared.state.lock().unwrap();
            state.last_service = Some(Instant::now() - AUDIO_RESPONSE_LIMIT);
        }
        assert_eq!(input.status(), Err(expected));
        assert_eq!(input.drain().err(), Some(expected));
        input.shared.state.lock().unwrap().running = false;
        assert_eq!(input.status(), Ok((true, false)));
    }
}

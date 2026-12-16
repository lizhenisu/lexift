//! One event-driven apartment per endpoint. Only owned PCM and commands cross
//! the boundary; cancellation never substitutes another thread for a stuck one.
use super::audio_capture::{Endpoint, Packet};
use lexift_media::{Error, Result, audio::MAX_QUEUE_FRAMES};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use windows::Win32::{Foundation::*, System::Threading::*};

#[derive(Clone, Copy)]
enum Command {
    Start,
    Stop,
    Exit,
}
#[derive(Default)]
struct State {
    ready: bool,
    running: bool,
    error: Option<&'static str>,
    commands: VecDeque<Command>,
    packets: VecDeque<Packet>,
    frames: usize,
}
struct Shared {
    state: Mutex<State>,
    changed: AtomicBool,
    event: Mutex<Option<isize>>,
}
struct AudioPriority(HANDLE);
impl AudioPriority {
    fn acquire() -> Option<Self> {
        match unsafe { AvSetMmThreadCharacteristicsW(windows::core::w!("Audio"), &mut 0) } {
            Ok(handle) => Some(Self(handle)),
            Err(_) => None,
        }
    }
}
impl Drop for AudioPriority {
    fn drop(&mut self) {
        unsafe {
            let _ = AvRevertMmThreadCharacteristics(self.0);
        }
    }
}
impl Shared {
    fn signal(&self) {
        let event = self.event.lock().unwrap();
        if let Some(event) = *event {
            unsafe {
                let _ = SetEvent(HANDLE(event as *mut _));
            }
        }
    }
    fn fail(&self, error: windows::core::Error) {
        use windows::Win32::Media::{Audio::*, MediaFoundation::*};
        let code = error.code();
        let detail = error.message();
        let message = if code == E_ACCESSDENIED {
            "Recording audio permission denied"
        } else if code == AUDCLNT_E_DEVICE_INVALIDATED || detail.contains("endpoint changed") {
            "Recording audio device changed"
        } else if code == AUDCLNT_E_SERVICE_NOT_RUNNING {
            "Recording audio service unavailable"
        } else if code == AUDCLNT_E_UNSUPPORTED_FORMAT || code == MF_E_INVALIDMEDIATYPE {
            "Recording audio format unsupported"
        } else if detail.contains("500ms") {
            "Recording audio queue is full"
        } else {
            "Recording audio unavailable"
        };
        let mut state = self.state.lock().unwrap();
        state.error = Some(message);
        state.running = false;
    }
}
pub(super) struct Source {
    pub token: u64,
    shared: Arc<Shared>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Source {
    pub fn prepare(system: bool) -> Result<Self> {
        let event = unsafe { CreateEventW(None, false, false, None) }.map_err(|_| Error::Audio)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: AtomicBool::new(false),
            event: Mutex::new(Some(event.0 as isize)),
        });
        let owner = shared.clone();
        let thread = match thread::Builder::new()
            .name(
                if system {
                    "lexift-loopback"
                } else {
                    "lexift-microphone"
                }
                .into(),
            )
            .spawn(move || run(owner, system))
        {
            Ok(thread) => thread,
            Err(error) => {
                unsafe {
                    let _ = CloseHandle(event);
                }
                return Err(Error::from(error));
            }
        };
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Ok(Self {
            token: NEXT.fetch_add(1, Ordering::Relaxed),
            shared,
            thread: Some(thread),
        })
    }
    pub fn status(&self) -> Result<(bool, bool)> {
        let state = self.shared.state.lock().unwrap();
        if let Some(error) = &state.error {
            return Err(Error::new(error));
        }
        Ok((state.ready, state.running))
    }
    fn command(&self, command: Command) {
        let mut state = self.shared.state.lock().unwrap();
        if matches!(command, Command::Exit) {
            state.commands.clear();
            state.commands.push_back(Command::Exit);
        } else if state.commands.len() < 8 {
            state.commands.push_back(command);
        } else {
            state.error = Some("Recording audio queue is full");
            state.commands.clear();
            state.commands.push_back(Command::Exit);
        }
        drop(state);
        self.shared.signal();
    }
    pub fn start(&self) {
        self.command(Command::Start);
    }
    pub fn stop(&self) {
        self.command(Command::Stop);
    }
    pub fn drain(&self) -> Result<Vec<Packet>> {
        let mut state = self.shared.state.lock().unwrap();
        if let Some(error) = &state.error {
            return Err(Error::new(error));
        }
        state.frames = 0;
        Ok(state.packets.drain(..).collect())
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        self.command(Command::Exit);
        // Only the native encoder owner drops Source; never the UI thread.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // A queued device notification may briefly retain Shared after COM
        // unregisters. It must retain neither PCM nor a usable kernel handle.
        {
            let mut state = self.shared.state.lock().unwrap();
            state.packets = VecDeque::new();
            state.commands = VecDeque::new();
            state.frames = 0;
        }
        if let Some(event) = self.shared.event.lock().unwrap().take() {
            unsafe {
                let _ = CloseHandle(HANDLE(event as *mut _));
            }
        }
    }
}
fn run(shared: Arc<Shared>, system: bool) {
    let result = (|| -> windows::core::Result<()> {
        let _apartment = super::Apartment::new()?;
        let _media = lexift_media::codec::Runtime::start()
            .map_err(|_| windows::core::Error::from_hresult(E_FAIL))?;
        let mut endpoint = Endpoint::prepare(system)?;
        let _priority = AudioPriority::acquire();
        let notification = shared.clone();
        endpoint.watch(Arc::new(move || {
            notification.changed.store(true, Ordering::Release);
            notification.signal();
        }))?;
        shared.state.lock().unwrap().ready = true;
        let command_event = shared.event.lock().unwrap().unwrap();
        let events = [HANDLE(command_event as *mut _), endpoint.event()];
        let mut last_packet = std::time::Instant::now();
        loop {
            let running = shared.state.lock().unwrap().running;
            let wait = unsafe {
                WaitForMultipleObjects(&events, false, if running { 500 } else { INFINITE })
            };
            if wait == WAIT_FAILED {
                return Err(windows::core::Error::from_thread());
            }
            if wait == WAIT_TIMEOUT && running {
                endpoint.check_health()?;
                if !system && last_packet.elapsed() >= std::time::Duration::from_millis(500) {
                    return Err(windows::core::Error::new(
                        E_FAIL,
                        "Recording microphone stopped delivering samples",
                    ));
                }
            }
            if shared.changed.load(Ordering::Acquire) {
                return Err(windows::core::Error::new(
                    E_FAIL,
                    "Recording audio endpoint changed",
                ));
            }
            loop {
                let command = shared.state.lock().unwrap().commands.pop_front();
                match command {
                    Some(Command::Exit) => return Ok(()),
                    Some(Command::Start) => {
                        endpoint.start()?;
                        last_packet = std::time::Instant::now();
                        shared.state.lock().unwrap().running = true;
                    }
                    Some(Command::Stop) => {
                        let tail = endpoint.finish()?;
                        let mut state = shared.state.lock().unwrap();
                        for packet in tail {
                            if state.packets.len() >= 1024
                                || state.frames.saturating_add(packet.frames.len())
                                    > MAX_QUEUE_FRAMES
                            {
                                return Err(windows::core::Error::new(
                                    E_FAIL,
                                    "Recording audio backlog exceeded 500ms",
                                ));
                            }
                            state.frames += packet.frames.len();
                            state.packets.push_back(packet);
                        }
                        state.running = false;
                    }
                    None => break,
                }
            }
            if !shared.state.lock().unwrap().running {
                continue;
            }
            while let Some(packet) = endpoint.read()? {
                last_packet = std::time::Instant::now();
                let mut state = shared.state.lock().unwrap();
                if state.packets.len() >= 1024
                    || state.frames.saturating_add(packet.frames.len()) > MAX_QUEUE_FRAMES
                {
                    return Err(windows::core::Error::new(
                        E_FAIL,
                        "Recording audio backlog exceeded 500ms",
                    ));
                }
                state.frames += packet.frames.len();
                state.packets.push_back(packet);
            }
        }
    })();
    if let Err(error) = result {
        shared.fail(error);
    }
}

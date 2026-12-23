//! One event-driven apartment per endpoint. Only owned PCM and commands cross
//! the boundary; cancellation never substitutes another thread for a stuck one.
use super::audio_capture::{Endpoint, Packet};
use super::audio_failure::{classify, failure, source};
use lexift_media::{AudioFault, AudioMode, Result, audio::MAX_QUEUE_FRAMES};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::Duration,
};
use windows::Win32::{
    Foundation::*, Media::Audio::AUDCLNT_E_BUFFER_TOO_LARGE, System::Threading::*,
};

const PACKET_LIMIT: Duration = Duration::from_millis(500);

// Empty callbacks must not buy another 500 ms. A quiet loopback, however,
// legitimately has no data and only needs the normal health check.
fn wait_ms(system: bool, running: bool, age: Duration) -> u32 {
    if !running {
        INFINITE
    } else if system {
        PACKET_LIMIT.as_millis() as u32
    } else {
        PACKET_LIMIT
            .saturating_sub(age)
            .as_nanos()
            .div_ceil(1_000_000) as u32
    }
}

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
    error: Option<AudioFault>,
    commands: VecDeque<Command>,
    packets: VecDeque<Packet>,
    frames: usize,
}
impl State {
    fn push(&mut self, packet: Packet) -> windows::core::Result<()> {
        if self.packets.len() >= 1024
            || self.frames.saturating_add(packet.frames.len()) > MAX_QUEUE_FRAMES
        {
            return Err(windows::core::Error::from_hresult(
                AUDCLNT_E_BUFFER_TOO_LARGE,
            ));
        }
        self.frames += packet.frames.len();
        self.packets.push_back(packet);
        Ok(())
    }
}
struct Shared {
    state: Mutex<State>,
    changed: OnceLock<AudioFault>,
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
    fn fail(&self, kind: AudioFault) {
        let mut state = self.state.lock().unwrap();
        state.error.get_or_insert(kind);
        state.running = false;
    }
}
pub(super) struct Source {
    pub token: u64,
    mode: AudioMode,
    shared: Arc<Shared>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Source {
    #[cfg(test)]
    pub(super) fn inert_microphone(running: bool, has_packet: bool) -> Self {
        // Exercise the real queue and state logic without creating a thread,
        // device, event, media session, file or playback stream.
        let mut state = State {
            ready: true,
            running,
            ..State::default()
        };
        if has_packet {
            state
                .push(Packet {
                    silence_gap: false,
                    qpc: 0,
                    position: 0,
                    discontinuity: false,
                    frames: vec![[0.; 2]],
                })
                .unwrap();
        }
        Self {
            token: 1,
            mode: AudioMode::Microphone,
            thread: None,
            shared: Arc::new(Shared {
                state: Mutex::new(state),
                changed: OnceLock::new(),
                event: Mutex::new(None),
            }),
        }
    }

    pub fn prepare(system: bool) -> Result<Self> {
        let mode = source(system);
        let event = unsafe { CreateEventW(None, false, false, None) }
            .map_err(|e| failure(mode, classify(e.code(), false)))?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: OnceLock::new(),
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
            Err(_) => {
                unsafe {
                    let _ = CloseHandle(event);
                }
                return Err(failure(mode, AudioFault::InitializationFailed));
            }
        };
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Ok(Self {
            token: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            mode,
            shared,
            thread: Some(thread),
        })
    }
    pub fn status(&self) -> Result<(bool, bool)> {
        let state = self.shared.state.lock().unwrap();
        if let Some(error) = state.error.or_else(|| self.shared.changed.get().copied()) {
            return Err(failure(self.mode, error));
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
            state.error.get_or_insert(AudioFault::Backlog);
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
        if let Some(error) = state.error.or_else(|| self.shared.changed.get().copied()) {
            return Err(failure(self.mode, error));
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
        endpoint.watch(Arc::new(move |kind| {
            let _ = notification.changed.set(kind);
            notification.signal();
        }))?;
        shared.state.lock().unwrap().ready = true;
        let command_event = shared.event.lock().unwrap().unwrap();
        let events = [HANDLE(command_event as *mut _), endpoint.event()];
        let mut last_packet = std::time::Instant::now();
        loop {
            let running = shared.state.lock().unwrap().running;
            let wait = unsafe {
                WaitForMultipleObjects(
                    &events,
                    false,
                    wait_ms(system, running, last_packet.elapsed()),
                )
            };
            if wait == WAIT_FAILED {
                return Err(windows::core::Error::from_thread());
            }
            if let Some(&kind) = shared.changed.get() {
                shared.fail(kind);
                return Ok(());
            }
            if wait == WAIT_TIMEOUT && running {
                endpoint.check_health()?;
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
                            state.push(packet)?;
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
                shared.state.lock().unwrap().push(packet)?;
            }
            if wait_ms(system, true, last_packet.elapsed()) == 0 {
                shared.fail(AudioFault::NoSamples);
                return Ok(());
            }
        }
    })();
    if let Err(error) = result {
        let ready = shared.state.lock().unwrap().ready;
        shared.fail(classify(error.code(), ready));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_wakes_never_restart_the_microphone_deadline() {
        for ms in [0, 10, 405, 499, 500, 501, 980] {
            let age = Duration::from_millis(ms);
            assert_eq!(wait_ms(false, true, age), 500_u32.saturating_sub(ms as u32));
            assert_eq!(wait_ms(true, true, age), 500);
            assert_eq!(wait_ms(false, false, age), INFINITE);
        }
        assert_eq!(
            wait_ms(false, true, PACKET_LIMIT - Duration::from_nanos(1)),
            1
        );
    }

    #[test]
    fn a_pending_device_notification_blocks_status_and_pcm_before_worker_wakes() {
        let mic = Source::inert_microphone(true, true);
        mic.shared
            .changed
            .set(AudioFault::DeviceDisconnected)
            .unwrap();
        let expected = failure(AudioMode::Microphone, AudioFault::DeviceDisconnected);
        assert_eq!(mic.status(), Err(expected));
        assert_eq!(mic.drain().err(), Some(expected));
    }

    #[test]
    fn stop_tail_and_live_input_share_the_same_half_second_budget() {
        let mut s = State::default();
        let packet = |frames| Packet {
            silence_gap: false,
            qpc: 0,
            position: 0,
            discontinuity: false,
            frames: vec![[0.; 2]; frames],
        };
        s.push(packet(MAX_QUEUE_FRAMES)).unwrap();
        let code = s.push(packet(1)).unwrap_err().code();
        assert_eq!(classify(code, true), AudioFault::Backlog);
        assert_eq!((s.packets.len(), s.frames), (1, MAX_QUEUE_FRAMES));
    }
}

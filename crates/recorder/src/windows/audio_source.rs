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

use super::AUDIO_RESPONSE_LIMIT;
mod worker;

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
    retired: bool,
    last_service: Option<std::time::Instant>,
    error: Option<AudioFault>,
    commands: VecDeque<Command>,
    packets: VecDeque<Packet>,
    frames: usize,
}
impl State {
    fn fault(&self, shared: &Shared) -> Option<AudioFault> {
        self.error
            .or_else(|| shared.changed.get().copied())
            .or_else(|| {
                // No new polling. A healthy loopback checks the endpoint at
                // least every 500 ms, including when no sound is playing.
                (self.running
                    && self
                        .last_service
                        .is_some_and(|at| at.elapsed() >= AUDIO_RESPONSE_LIMIT))
                .then_some(AudioFault::Unresponsive)
            })
    }
    fn push(&mut self, packet: Packet) -> windows::core::Result<()> {
        if self.retired {
            return Err(windows::core::Error::from_hresult(E_ABORT));
        }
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
        worker::open(system)
    }
    pub fn status(&self) -> Result<(bool, bool)> {
        let state = self.shared.state.lock().unwrap();
        if let Some(error) = state.fault(&self.shared) {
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
        if let Some(error) = state.fault(&self.shared) {
            return Err(failure(self.mode, error));
        }
        state.frames = 0;
        Ok(state.packets.drain(..).collect())
    }
}
fn run(shared: Arc<Shared>, system: bool) {
    let result = (|| -> windows::core::Result<()> {
        if shared.state.lock().unwrap().retired {
            return Ok(());
        }
        let _apartment = super::Apartment::new()?;
        let _media = lexift_media::codec::Runtime::start()
            .map_err(|_| windows::core::Error::from_hresult(E_FAIL))?;
        let mut endpoint = Endpoint::prepare(system)?;
        if shared.state.lock().unwrap().retired {
            return Ok(());
        }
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
            let running = {
                let state = shared.state.lock().unwrap();
                if state.retired {
                    return Ok(());
                }
                state.running
            };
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
            if shared.state.lock().unwrap().retired {
                return Ok(());
            }
            if let Some(&kind) = shared.changed.get() {
                shared.fail(kind);
                return Ok(());
            }
            if wait == WAIT_TIMEOUT && running {
                endpoint.check_health()?;
            }
            loop {
                let command = {
                    let mut state = shared.state.lock().unwrap();
                    if state.retired {
                        return Ok(());
                    }
                    state.commands.pop_front()
                };
                match command {
                    Some(Command::Exit) => return Ok(()),
                    Some(Command::Start) => {
                        endpoint.start()?;
                        last_packet = std::time::Instant::now();
                        let mut state = shared.state.lock().unwrap();
                        if state.retired {
                            return Ok(());
                        }
                        state.running = true;
                        state.last_service = Some(last_packet);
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
            loop {
                {
                    let mut state = shared.state.lock().unwrap();
                    if state.retired {
                        return Ok(());
                    }
                    if !state.running || !state.commands.is_empty() {
                        break;
                    }
                    state.last_service = Some(std::time::Instant::now());
                }
                let Some(packet) = endpoint.read()? else {
                    break;
                };
                last_packet = std::time::Instant::now();
                shared.state.lock().unwrap().push(packet)?;
            }
            let waiting_for_data = {
                let state = shared.state.lock().unwrap();
                state.running && state.commands.is_empty() && !state.retired
            };
            if waiting_for_data && wait_ms(system, true, last_packet.elapsed()) == 0 {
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

use super::{
    SpeechError as Failure, SpeechEvent, SpeechSide, SpeechState,
    policy::{Job, Mailbox, Token, segment},
};
use async_channel::{Receiver, Sender, bounded};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    },
};
mod runtime;
mod sapi;
#[cfg(feature = "native-tests")]
mod verification;

type Outcome<T> = Result<T, Failure>;

#[derive(Clone)]
struct Signal(Arc<OwnedHandle>);
impl Signal {
    fn new() -> io::Result<Self> {
        // SAFETY: A new unnamed non-inheritable auto-reset event.
        let handle = unsafe { CreateEventW(null(), 0, 0, null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: This successful creation transfers the only owned handle.
        Ok(Self(Arc::new(unsafe {
            OwnedHandle::from_raw_handle(handle)
        })))
    }
    fn raw(&self) -> HANDLE {
        self.0.as_raw_handle()
    }
    fn fire(&self) {
        // SAFETY: The event outlives this call, including from COM callbacks.
        unsafe { SetEvent(self.raw()) };
    }
}

struct Bus {
    events: Sender<SpeechEvent>,
    mailbox: Mutex<Mailbox>,
    wake: Signal,
    #[cfg(feature = "native-tests")]
    verified: verification::Verified,
}

impl Bus {
    fn publish(&self, t: Token, state: SpeechState) {
        let _ = self.events.force_send(t.event(state));
    }
    fn current(&self, t: Token) -> bool {
        self.mailbox.lock().unwrap().desired == Some(t)
    }
    fn check(&self, t: Token) -> Outcome<()> {
        self.current(t).then_some(()).ok_or(Failure::Unavailable)
    }
    fn wait(&self, t: Token, event: HANDLE) -> Outcome<()> {
        if event.is_null() {
            return Err(Failure::Unavailable);
        }
        let handles = [self.wake.raw(), event];
        loop {
            self.check(t)?;
            // SAFETY: Both handles are borrowed for the duration of this
            // wait on the dedicated worker. No polling during speech or idle.
            let status = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 600_000) };
            if status == WAIT_OBJECT_0 {
                continue;
            }
            if status == WAIT_OBJECT_0 + 1 {
                return self.check(t);
            }
            if status == WAIT_TIMEOUT {
                return Err(Failure::Synthesis);
            }
            return Err(Failure::Unavailable);
        }
    }

    fn run(&self) {
        // SAFETY: A dedicated MTA with all media and voice interfaces created
        // and released on this worker, before balancing RoUninitialize.
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        loop {
            let job = {
                let mut inbox = self.mailbox.lock().unwrap();
                if inbox.closed {
                    break;
                }
                inbox.next.take()
            };
            let Some(job) = job else {
                // SAFETY: The controller signals on change or shutdown.
                if unsafe { WaitForSingleObject(self.wake.raw(), INFINITE) } != WAIT_OBJECT_0 {
                    break;
                }
                continue;
            };
            let token = job.token;
            let outcome = if initialized {
                self.play(job)
            } else {
                Err(Failure::Unavailable)
            };
            let mut inbox = self.mailbox.lock().unwrap();
            let state = if inbox.desired == Some(token) {
                inbox.desired = None;
                outcome.map_or_else(SpeechState::Failed, |()| SpeechState::Stopped)
            } else {
                SpeechState::Stopped
            };
            drop(inbox);
            self.publish(token, state);
        }
        if initialized {
            // SAFETY: This thread successfully initialized WinRT above.
            unsafe { RoUninitialize() };
        }
        self.events.close();
    }

    fn play(&self, job: Job) -> Outcome<()> {
        self.check(job.token)?;
        let mut content = job.text.as_str();
        let fallback = || sapi::Voice::select(&job.language).map(Engine::Sapi);
        #[cfg(feature = "native-tests")]
        let desktop_only = self.verified.desktop;
        #[cfg(not(feature = "native-tests"))]
        let desktop_only = false;
        let voice = if desktop_only {
            fallback()?
        } else {
            match runtime::Voice::select(&job.language) {
                Ok(voice) => Engine::Runtime(voice),
                Err(Failure::NoVoice | Failure::Unavailable) => fallback()?,
                Err(e) => return Err(e),
            }
        };
        let mut first = true;
        while !content.is_empty() {
            self.check(job.token)?;
            let (piece, rest) = segment(content);
            content = rest;
            if piece.trim().is_empty() {
                continue;
            }
            match &voice {
                Engine::Runtime(v) => v.play(piece, self, job.token, first)?,
                Engine::Sapi(v) => v.play(piece, self, job.token, first)?,
            }
            first = false;
        }
        Ok(())
    }
}
enum Engine {
    Runtime(runtime::Voice),
    Sapi(sapi::Voice),
}

struct Controller {
    bus: Arc<Bus>,
    output: Receiver<SpeechEvent>,
    worker: Mutex<Option<JoinHandle<()>>>,
}
impl Controller {
    fn shutdown(&self) {
        let mut handle = self.worker.lock().unwrap();
        if let Some(worker) = handle.take() {
            let mut mailbox = self.bus.mailbox.lock().unwrap();
            mailbox.closed = true;
            mailbox.desired = None;
            mailbox.next.take();
            drop(mailbox);
            self.bus.wake.fire();
            let _ = worker.join();
            self.output.close();
        }
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Start lazily on the first explicit speech action. A clone shares the same
/// local audio channel. One Windows voice owns playback at any time.
#[derive(Clone)]
pub struct Speech(Arc<Controller>);
impl Speech {
    pub fn start() -> io::Result<Self> {
        Self::initialize(
            #[cfg(feature = "native-tests")]
            false,
        )
    }
    /// Exercise installed desktop SAPI voices even when WinRT succeeds.
    /// Test builds compile only explicitly in-memory audio sinks.
    #[cfg(feature = "native-tests")]
    pub fn start_desktop_for_test() -> io::Result<Self> {
        Self::initialize(true)
    }
    /// Independently decoded, non-silent PCM16 samples for WinRT and SAPI.
    #[cfg(feature = "native-tests")]
    pub fn verified_samples_for_test(&self) -> (u64, u64) {
        self.0.bus.verified.counts()
    }
    fn initialize(#[cfg(feature = "native-tests")] desktop: bool) -> io::Result<Self> {
        let (events, output) = bounded(32);
        let bus = Arc::new(Bus {
            events,
            mailbox: Mutex::new(Mailbox::default()),
            wake: Signal::new()?,
            #[cfg(feature = "native-tests")]
            verified: verification::Verified::new(desktop),
        });
        let actor = bus.clone();
        let worker = thread::Builder::new()
            .name("lexift-local-speech".into())
            .spawn(move || actor.run())?;
        Ok(Self(Arc::new(Controller {
            bus,
            output,
            worker: Mutex::new(Some(worker)),
        })))
    }
    pub fn events(&self) -> Receiver<SpeechEvent> {
        self.0.output.clone()
    }
    pub fn speak(
        &self,
        session: u64,
        side: SpeechSide,
        language: &str,
        text: &str,
    ) -> Outcome<u64> {
        let bus = &self.0.bus;
        if bus.events.is_closed() {
            return Err(Failure::Unavailable);
        }
        let (id, dropped) = bus
            .mailbox
            .lock()
            .unwrap()
            .put(session, side, language, text)?;
        if let Some(old) = dropped {
            bus.publish(old, SpeechState::Stopped);
        }
        bus.wake.fire();
        Ok(id)
    }
    pub fn stop(&self, session: u64) {
        let bus = &self.0.bus;
        let pending = bus.mailbox.lock().unwrap().stop(session);
        if let Some(old) = pending {
            bus.publish(old, SpeechState::Stopped);
        }
        bus.wake.fire();
    }
    pub fn shutdown(&self) {
        self.0.shutdown();
    }
}

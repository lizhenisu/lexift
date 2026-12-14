//! A single live query and a single replaceable waiter per frozen scene.
//! Never hold a UI thread while consulting an external provider.
use lexift_capture::{ElementCandidate, Point, WindowCandidate, WindowToken};
use std::{
    io::{self, ErrorKind},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
mod client;
mod process;
mod wire;

const BUDGET: Duration = Duration::from_millis(80);
const STARTUP: Duration = Duration::from_millis(250);
const BACKOFF: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Request {
    pub window: WindowCandidate,
    pub point: Point,
    pub thread: u32,
}
#[derive(Default)]
pub(crate) struct Hit {
    pub nodes: Vec<ElementCandidate>,
    pub leaf: bool,
}

#[derive(Default)]
struct State {
    generation: u64,
    busy: bool,
    helper: Option<process::Session>,
    failed: Option<(WindowToken, Instant)>,
    closed: bool,
}

impl State {
    fn check(&self, window: WindowToken, cancel: &AtomicBool) -> io::Result<()> {
        if cancelled(cancel) || self.closed {
            return Err(ErrorKind::Interrupted.into());
        }
        if let Some((last, time)) = self.failed
            && last == window
            && time.elapsed() < BACKOFF
        {
            return Err(ErrorKind::WouldBlock.into());
        }
        Ok(())
    }
}
#[derive(Default)]
pub(crate) struct Broker {
    state: Mutex<State>,
    changed: Condvar,
}

impl Broker {
    /// Overlap child process creation with a capture. No UIA request is
    /// issued until the application asks for a specific point. Initialization
    /// is opportunistic and must never turn off ordinary cropping.
    pub fn prepared() -> Self {
        Self {
            state: Mutex::new(State {
                helper: process::Session::start().ok(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    pub fn close(&self) {
        let helper = {
            let mut inner = self.state.lock().unwrap();
            inner.closed = true;
            self.changed.notify_all();
            inner.helper.take()
        };
        drop(helper);
    }

    /// Wait only for the broker's private COM client. The display thread
    /// can render and direct manual selections concurrently. No point or
    /// provider identity crosses the pipe during startup.
    pub fn wait_ready(&self, cancel: &AtomicBool) -> io::Result<()> {
        let deadline = Instant::now() + STARTUP;
        let mut state = self.state.lock().unwrap();
        if state.closed || cancelled(cancel) {
            return Err(ErrorKind::Interrupted.into());
        }
        if state.busy {
            return Err(ErrorKind::WouldBlock.into());
        }
        let mut worker = state.helper.take().ok_or(ErrorKind::Unsupported)?;
        state.busy = true;
        drop(state);
        let result = worker.wait_ready(deadline);
        let mut state = self.state.lock().unwrap();
        let stale = state.closed || cancelled(cancel);
        state.busy = false;
        if !state.closed && result.is_ok() {
            state.helper = Some(worker);
        }
        self.changed.notify_all();
        drop(state);
        if stale {
            return Err(ErrorKind::Interrupted.into());
        }
        result
    }

    pub fn run(&self, request: Request, cancel: &AtomicBool) -> io::Result<Hit> {
        self.run_until(request, cancel, Instant::now() + BUDGET)
    }

    fn run_until(
        &self,
        request: Request,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> io::Result<Hit> {
        let mut state = self.state.lock().unwrap();
        state.check(request.window.window, cancel)?;
        state.generation = state.generation.wrapping_add(1);
        let ticket = state.generation;
        self.changed.notify_all();
        while state.busy {
            let left = deadline
                .checked_duration_since(Instant::now())
                .ok_or(ErrorKind::TimedOut)?;
            let (next, timeout) = self.changed.wait_timeout(state, left).unwrap();
            state = next;
            if state.generation != ticket {
                return Err(ErrorKind::Interrupted.into());
            }
            // A previous call may have timed out while we were waiting.
            // Never spin up a replacement worker during that cooldown.
            state.check(request.window.window, cancel)?;
            if timeout.timed_out() {
                return Err(ErrorKind::TimedOut.into());
            }
        }
        state.busy = true;
        let mut worker = state.helper.take();
        drop(state);
        let result = (|| {
            if worker.is_none() {
                worker = Some(process::Session::start()?);
            }
            if cancelled(cancel) {
                return Err(ErrorKind::Interrupted.into());
            }
            worker.as_mut().unwrap().ask(request, deadline)
        })();
        let mut state = self.state.lock().unwrap();
        let expired = Instant::now() > deadline;
        let stale = state.closed || state.generation != ticket || cancelled(cancel);
        if !state.closed && !expired && result.is_ok() {
            state.helper = worker.take();
        } else if !state.closed && !cancelled(cancel) {
            state.failed = Some((request.window.window, Instant::now()));
        }
        state.busy = false;
        self.changed.notify_all();
        drop(state);
        drop(worker);
        if stale {
            return Err(ErrorKind::Interrupted.into());
        }
        if expired {
            return Err(ErrorKind::TimedOut.into());
        }
        result
    }
}

fn cancelled(c: &AtomicBool) -> bool {
    c.load(Ordering::Acquire)
}

/// Only the private matching-image parent may drive this helper. Running
/// its flag by hand reads no geometry and never writes to a terminal.
pub(crate) fn serve() -> io::Result<()> {
    if process::private_parent().is_err() {
        return Ok(());
    }
    #[cfg(feature = "native-tests")]
    let allowed = {
        let Some(pid) = std::env::var("LEXIFT_TEST_GEOMETRY_PID")
            .ok()
            .and_then(|v| v.parse().ok())
        else {
            return Ok(());
        };
        crate::restrict_capture_for_test(pid)?;
        pid
    };
    lexift_platform::enable_per_monitor_dpi()?;
    let client = client::Client::new().ok();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    wire::send_ready(&mut output, client.is_some())?;
    let Some(client) = client else { return Ok(()) };
    while let Ok(req) = wire::receive_request(&mut input) {
        #[cfg(feature = "native-tests")]
        if !matches!(crate::fixture::process(),Ok(pid) if pid==allowed && pid==req.window.process_id)
        {
            break;
        }
        #[cfg(feature = "native-tests")]
        if std::env::var_os("LEXIFT_GEOMETRY_STALL_FIXTURE").is_some() {
            std::thread::sleep(Duration::from_secs(2));
        }
        let hit = client.query(req).unwrap_or_default();
        wire::send_hit(&mut output, &hit)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Request {
        Request {
            window: WindowCandidate {
                window: WindowToken(52),
                process_id: 1,
                order: 0,
                bounds: lexift_capture::Rect::new(-80, -20, 140, 260),
            },
            point: Point { x: 40, y: 80 },
            thread: 17,
        }
    }

    #[test]
    fn backoff_targets_only_the_failed_window_and_respects_cancellation() {
        let mut state = State::default();
        let window = request().window.window;
        let flag = AtomicBool::new(false);
        state.failed = Some((window, Instant::now()));
        assert_eq!(
            state.check(window, &flag).unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        assert!(state.check(WindowToken(125), &flag).is_ok());
        flag.store(true, Ordering::Release);
        assert_eq!(
            state.check(window, &flag).unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        flag.store(false, Ordering::Release);
        state.failed = Some((window, Instant::now() - BACKOFF));
        assert!(state.check(window, &flag).is_ok());
    }
    #[test]
    fn superseded_waiters_and_retired_sessions_never_launch_helpers() {
        let broker = Broker::default();
        broker.state.lock().unwrap().busy = true;
        let flag = AtomicBool::new(false);
        let query = || {
            broker
                .run_until(request(), &flag, Instant::now() + Duration::from_secs(4))
                .err()
                .unwrap()
                .kind()
        };
        let admitted = |generation| {
            let (state, _) = broker
                .changed
                .wait_timeout_while(broker.state.lock().unwrap(), Duration::from_secs(2), |s| {
                    s.generation < generation
                })
                .unwrap();
            assert_eq!(state.generation, generation);
        };
        std::thread::scope(|scope| {
            let first = scope.spawn(query);
            admitted(1);
            let second = scope.spawn(query);
            admitted(2);
            broker.close();
            assert_eq!(first.join().unwrap(), ErrorKind::Interrupted);
            assert_eq!(second.join().unwrap(), ErrorKind::Interrupted);
        });
        assert_eq!(query(), ErrorKind::Interrupted);
        assert!(broker.state.lock().unwrap().helper.is_none());
    }
}

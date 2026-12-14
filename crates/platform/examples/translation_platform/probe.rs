use std::{
    env,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
    time::{Duration, Instant},
};

mod desktop;
mod keys;
mod speech;
type Checked<T> = Result<T, &'static str>;

fn require(value: bool, stage: &'static str) -> Checked<()> {
    value.then_some(()).ok_or(stage)
}

struct Notify(Thread);
impl Wake for Notify {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Block the process-local test runner, never the application or a COM callback.
fn wait<F: Future>(f: F) -> Checked<F::Output> {
    let waker = Waker::from(Arc::new(Notify(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(f);
    let limit = Instant::now() + Duration::from_secs(12);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return Ok(output);
        }
        let timeout = limit
            .checked_duration_since(Instant::now())
            .ok_or("timeout")?;
        thread::park_timeout(timeout);
    }
}

pub fn run() -> Checked<()> {
    let marker = env::var("LEXIFT_FIXTURE_MOUSE")
        .ok()
        .and_then(|s| usize::from_str_radix(&s, 16).ok())
        .filter(|m| (0x70000000..=0x7fffffff).contains(m))
        .ok_or("missing-guard")?;
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [mode] if mode == "--speech-memory" => speech::run(),
        [mode, pid, edit, dpi] if mode == "--controlled-edit" => desktop::run(
            pid.parse().map_err(|_| "pid")?,
            edit.parse().map_err(|_| "edit")?,
            dpi.parse().map_err(|_| "dpi")?,
            marker,
        ),
        _ => Err("arguments"),
    }
}

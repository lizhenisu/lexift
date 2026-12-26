use lexift_capture::{Rect, WindowCandidate, WindowToken};
use lexift_live_pin::{Failure, Pause, Request, Stream, Update};
use std::{
    io::{self, BufRead, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, RECT},
        Graphics::Gdi::*,
        System::Threading::CREATE_NO_WINDOW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};
type Check<T> = Result<T, &'static str>;
struct Surface(HWND);
impl Surface {
    fn new(bounds: Rect) -> Check<Self> {
        // SAFETY: Owned, non-activating standard STATIC control, no callback
        // pointers or input redirection. The window dies with this thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Lexift window-pin fixture"),
                WS_POPUP,
                bounds.left,
                bounds.top,
                bounds.width() as i32,
                bounds.height() as i32,
                None,
                None,
                None,
                None,
            )
        }
        .map_err(|_| "window")?;
        let surface = Self(hwnd);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Ok(surface)
    }
    fn paint(&self, n: u8) -> Check<()> {
        let mut r = RECT::default();
        // SAFETY: Every GDI object is used only with this synthetic client DC,
        // released on each frame and never selected into another process.
        unsafe {
            GetClientRect(self.0, &mut r).map_err(|_| "client")?;
            let dc = GetDC(Some(self.0));
            let brush = CreateSolidBrush(COLORREF(u32::from(n) | 77 << 8 | 42 << 16));
            let success = FillRect(dc, &r, brush);
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(self.0), dc);
            if success == 0 {
                return Err("draw");
            }
        }
        Ok(())
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
fn pump() {
    // SAFETY: Only dispatch this fixture's current thread queue.
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
fn paint(bounds: Rect) -> Check<()> {
    let surface = Surface::new(bounds)?;
    surface.paint(11)?;
    println!("{}", surface.0.0 as isize);
    io::stdout().flush().map_err(|_| "pipe")?;
    let stop = Arc::new(AtomicBool::new(false));
    let signaled = stop.clone();
    thread::spawn(move || {
        let _ = io::stdin().read_exact(&mut [0; 1]);
        signaled.store(true, Ordering::Release);
    });
    let now = Instant::now();
    let mut n = 0;
    while !stop.load(Ordering::Acquire) && now.elapsed() < Duration::from_secs(190) {
        pump();
        surface.paint(11 + n)?;
        n = (n + 1) % 220;
        thread::sleep(Duration::from_millis(13));
    }
    Ok(())
}
struct Field(Child);
impl Drop for Field {
    fn drop(&mut self) {
        self.0.stdin.take();
        let _ = self.0.wait();
    }
}
fn next(stream: &Stream, limit: Instant) -> Check<lexift_live_pin::Frame> {
    loop {
        pump();
        if Instant::now() > limit {
            return Err("timeout");
        }
        match stream.try_receive() {
            Some(Update::Frame(frame)) => return Ok(frame),
            Some(Update::Pause(_)) => return Err("unexpected pause"),
            Some(Update::Ended(reason)) => {
                return Err(match reason {
                    lexift_live_pin::Failure::Changed => "source changed",
                    lexift_live_pin::Failure::Limit => "budget",
                    lexift_live_pin::Failure::Selection => "selection",
                    _ => "capture unavailable",
                });
            }
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
}
fn valid(frame: &lexift_live_pin::Frame, bounds: Rect) -> bool {
    if frame.width != bounds.width() || frame.height != bounds.height() {
        return false;
    }
    let w = frame.width as usize;
    let h = frame.height as usize;
    let center = (h / 2 * w + w / 2) * 4;
    let c = &frame.bgra[center..center + 4];
    c[0] == 42 && c[1] == 77 && c[3] == 255 && (11..231).contains(&c[2])
}
fn fixture(args: &[String], bounds: Rect) -> Check<(Field, WindowCandidate)> {
    let mut child = Field(
        Command::new(std::env::current_exe().map_err(|_| "image")?)
            .arg("--paint")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "source start")?,
    );
    let mut response = String::new();
    io::BufReader::new(child.0.stdout.take().ok_or("pipe")?)
        .read_line(&mut response)
        .map_err(|_| "ready")?;
    let token = response.trim().parse().map_err(|_| "identity")?;
    let pid = child.0.id();
    lexift_desktop_capture::restrict_capture_for_test(pid).map_err(|_| "fixture")?;
    let candidate = WindowCandidate {
        window: WindowToken(token),
        process_id: pid,
        bounds,
        order: 0,
    };
    Ok((child, candidate))
}

fn check(args: &[String], bounds: Rect, loops: usize, covered: bool) -> Check<()> {
    let (_source, candidate) = fixture(args, bounds)?;
    let request = Request::new(candidate, None).map_err(|_| "request")?;
    for trial in 0..loops {
        let mut stream = None;
        let opened = Instant::now();
        while opened.elapsed() < Duration::from_secs(3) {
            match Stream::start(request) {
                Ok(owner) => {
                    stream = Some(owner);
                    break;
                }
                Err(lexift_live_pin::Failure::Limit) => thread::sleep(Duration::from_millis(16)),
                _ => return Err("start"),
            }
        }
        let stream = stream.ok_or("previous stream")?;
        let first = next(&stream, opened + Duration::from_secs(6))?;
        if !valid(&first, bounds) {
            return Err("first pixel");
        }
        let open_ms = opened.elapsed().as_millis();
        let overlay = if covered {
            let o = Surface::new(bounds)?;
            o.paint(240)?;
            Some(o)
        } else {
            None
        };
        let mut previous = first.bgra[2];
        drop(first);
        let start = Instant::now();
        let mut frames = 0;
        let mut unique = 0;
        while start.elapsed() < Duration::from_millis(4500) {
            let frame = next(&stream, start + Duration::from_secs(7))?;
            if !valid(&frame, bounds) {
                return Err("pixel mismatch");
            }
            let index =
                (frame.height as usize / 2 * frame.width as usize + frame.width as usize / 2) * 4
                    + 2;
            let code = frame.bgra[index];
            unique += usize::from(previous != code);
            previous = code;
            frames += 1;
        }
        let elapsed = start.elapsed();
        drop(stream);
        drop(overlay);
        println!(
            "trial={} covered={} open_ms={} frames={} changed={} ms={} fps={:.3}",
            trial + 1,
            covered,
            open_ms,
            frames,
            unique,
            elapsed.as_millis(),
            unique as f64 / elapsed.as_secs_f64()
        );
    }
    Ok(())
}
// Every mutation goes back to the HWND announced by this specific child.
// An external process or a recycled handle is never a test fixture.
fn owned(source: &mut Field, candidate: WindowCandidate) -> Check<HWND> {
    let hwnd = HWND(candidate.window.0 as _);
    let mut pid = 0;
    // SAFETY: The API writes only the provided local output.
    if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } == 0
        || pid != source.0.id()
        || source.0.try_wait().map_err(|_| "child")?.is_some()
    {
        return Err("wrong fixture");
    }
    Ok(hwnd)
}

fn place(source: &mut Field, candidate: WindowCandidate, area: Rect) -> Check<()> {
    let hwnd = owned(source, candidate)?;
    // SAFETY: The checked fixture owns this non-activating popup. No other
    // HWND changes Z order or receives input.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            area.left,
            area.top,
            area.width() as i32,
            area.height() as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    }
    .map_err(|_| "moving source")
}

fn wait_update(stream: &Stream, until: impl Fn(&Update) -> bool) -> Check<u128> {
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(5) {
        pump();
        if let Some(update) = stream.try_receive() {
            if until(&update) {
                return Ok(began.elapsed().as_millis());
            }
            if matches!(update, Update::Ended(_)) {
                return Err("premature end");
            }
        }
        thread::sleep(Duration::from_millis(3));
    }
    Err("transition timeout")
}

fn lifetime(args: &[String], bounds: Rect, x: i32, y: i32) -> Check<()> {
    let (mut source, candidate) = fixture(args, bounds)?;
    let crop = Rect::new(
        bounds.left + 40,
        bounds.top + 40,
        bounds.left + 520,
        bounds.top + 320,
    );
    let request = Request::new(candidate, Some(crop)).map_err(|_| "selection")?;
    let hwnd = owned(&mut source, candidate)?;
    // SAFETY: Only query the validated child. Coordinates are physical.
    let initial = unsafe { GetDpiForWindow(hwnd) };
    if !matches!(initial, 96 | 120) {
        return Err("initial dpi");
    }
    let stream = Stream::start(request).map_err(|_| "start")?;
    let good = |event: &Update| matches!(event, Update::Frame(frame) if valid(frame, crop));
    let open = wait_update(&stream, good)?;
    let hwnd = owned(&mut source, candidate)?;
    // SAFETY: No activation. The only window affected is our child's popup.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
    }
    let minimize = wait_update(&stream, |event| {
        matches!(event, Update::Pause(Pause::Minimized))
    })?;
    let hwnd = owned(&mut source, candidate)?;
    // SAFETY: Restore exactly the validated, synthetic child without focus.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    let restore = wait_update(&stream, good)?;
    place(
        &mut source,
        candidate,
        Rect::new(bounds.left, bounds.top, bounds.left + 210, bounds.top + 130),
    )?;
    let outside = wait_update(&stream, |event| {
        matches!(event, Update::Pause(Pause::OutsideClient))
    })?;
    place(&mut source, candidate, bounds)?;
    let resume = wait_update(&stream, good)?;
    place(&mut source, candidate, Rect::new(x, y, x + 800, y + 500))?;
    let hwnd = owned(&mut source, candidate)?;
    // SAFETY: Read-only DPI query on the validated child handle.
    let destination = unsafe { GetDpiForWindow(hwnd) };
    let expected = match (initial, destination) {
        (96, 120) => Rect::new(0, 0, 600, 350),
        (120, 96) => Rect::new(0, 0, 384, 224),
        _ => return Err("destination dpi"),
    };
    let moved = wait_update(
        &stream,
        |event| matches!(event, Update::Frame(frame) if valid(frame, expected)),
    )?;
    place(&mut source, candidate, bounds)?;
    let back = wait_update(&stream, good)?;
    source.0.stdin.take();
    let end = wait_update(&stream, |event| {
        matches!(event, Update::Ended(Failure::Changed))
    })?;
    println!(
        "dpi={initial} other={destination} open={open} minimize={minimize} restore={restore} outside={outside} resume={resume} move={moved} back={back} end={end}"
    );
    Ok(())
}

pub(super) fn run() -> Check<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, values @ ..] = args.as_slice() else {
        return Err("arguments");
    };
    let [x, y, width, height, other @ ..] = values else {
        return Err("dimensions");
    };
    let parse = |s: &str| s.parse::<i32>().map_err(|_| "number");
    let (x, y, w, h) = (parse(x)?, parse(y)?, parse(width)?, parse(height)?);
    if x.unsigned_abs() > 32768
        || y.unsigned_abs() > 32768
        || !(100..=2100).contains(&w)
        || !(90..=1200).contains(&h)
    {
        return Err("range");
    }
    // SAFETY: Per-monitor awareness applies only to this fixture thread.
    unsafe {
        if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .0
            .is_null()
        {
            return Err("dpi");
        }
    }
    let bounds = Rect::new(x, y, x + w, y + h);
    match (mode.as_str(), other) {
        ("--paint", []) => paint(bounds),
        ("--lifetime", [x, y]) if w == 800 && h == 500 => {
            let (x, y) = (parse(x)?, parse(y)?);
            if x.unsigned_abs() > 32768 || y.unsigned_abs() > 32768 {
                return Err("range");
            }
            lifetime(&values[..4], bounds, x, y)
        }
        ("--measure", [loops, cover]) if matches!(cover.as_str(), "0" | "1") => check(
            &values[..4],
            bounds,
            parse(loops)?.clamp(1, 10) as usize,
            cover == "1",
        ),
        _ => Err("unsupported arguments"),
    }
}

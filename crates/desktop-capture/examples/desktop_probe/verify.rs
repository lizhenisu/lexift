use super::{ACTIVATE_OTHER, Check, HORIZONTAL, VERTICAL, require};
use lexift_capture::{ElementQuery, Graph, Point, Rect, WindowToken, long_capture::Axis};
use lexift_desktop_capture::{
    Options, restrict_capture_for_test,
    scroll::{Status, Target},
    snapshot,
};
use std::{
    env,
    io::ErrorKind,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    System::Threading::{CREATE_NO_WINDOW, GetCurrentProcess, GetProcessHandleCount},
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

#[path = "long.rs"]
mod long;

fn point() -> Check<Point> {
    let mut p = POINT::default();
    // SAFETY: Read a transient position for restoring fixture input.
    require(unsafe { GetPhysicalCursorPos(&mut p) } != 0, "position")?;
    Ok(Point { x: p.x, y: p.y })
}

fn owns(hwnd: HWND, pid: u32) -> bool {
    let mut actual = 0;
    // SAFETY: Validate only the controlled process identity.
    unsafe { GetWindowThreadProcessId(hwnd, &mut actual) != 0 && actual == pid }
}
fn at(p: Point) -> HWND {
    // SAFETY: Does not activate or send input.
    unsafe { WindowFromPoint(POINT { x: p.x, y: p.y }) }
}
fn bounds(hwnd: HWND) -> Check<Rect> {
    let mut r = RECT::default();
    // SAFETY: Read only a controlled window's rectangle.
    require(unsafe { GetWindowRect(hwnd, &mut r) } != 0, "bounds")?;
    Ok(Rect::new(r.left, r.top, r.right, r.bottom))
}
fn active() -> HWND {
    // SAFETY: Scalar observation only.
    unsafe { GetForegroundWindow() }
}

fn center(b: Rect) -> Point {
    Point {
        x: b.left + b.width() as i32 / 2,
        y: b.top + b.height() as i32 / 2,
    }
}

struct Mouse {
    start: Point,
    last: Point,
    pid: u32,
}
impl Mouse {
    fn place(&mut self, p: Point) -> Check<()> {
        require(
            point()? == self.last && owns(at(p), self.pid) && owns(active(), self.pid),
            "pointer-changed",
        )?;
        // SAFETY: Reposition only over a verified test surface.
        require(unsafe { SetPhysicalCursorPos(p.x, p.y) } != 0, "move")?;
        self.last = p;
        thread::sleep(Duration::from_millis(30));
        require(point()? == p && owns(at(p), self.pid), "point-obstructed")
    }
}
impl Drop for Mouse {
    fn drop(&mut self) {
        if point().ok() == Some(self.last) {
            // SAFETY: Restore only if still at our last known test point.
            unsafe { SetPhysicalCursorPos(self.start.x, self.start.y) };
        }
    }
}
fn command(root: HWND, pid: u32, code: u32) -> Check<i32> {
    request(root, pid, code, 0)
}
fn request(root: HWND, pid: u32, code: u32, data: usize) -> Check<i32> {
    require(owns(root, pid), "receiver-changed")?;
    let mut result = 0;
    // SAFETY: Private pointer-free commands to our controlled root only.
    require(
        unsafe {
            SendMessageTimeoutW(
                root,
                code,
                data,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                500,
                &mut result,
            )
        } != 0,
        "receiver",
    )?;
    Ok(result as i32)
}
fn count(root: HWND, pid: u32, code: u32, expected: i32) -> Check<()> {
    let limit = Instant::now() + Duration::from_secs(1);
    while command(root, pid, code)? != expected {
        require(
            Instant::now() < limit,
            if code == VERTICAL {
                "vertical-wheel"
            } else {
                "horizontal-wheel"
            },
        )?;
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn handles() -> Check<u32> {
    let mut out = 0;
    // SAFETY: The current test process's own handle counter only.
    require(
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut out) } != 0,
        "handle-count",
    )?;
    Ok(out)
}

pub fn run() -> Check<()> {
    let settings = Options {
        windows: true,
        cursor: true,
    };
    require(
        snapshot(settings).is_err_and(|e| e.kind() == ErrorKind::PermissionDenied),
        "implicit-snapshot",
    )?;
    let args = env::args().nth(2).ok_or("arguments")?;
    let mut fields = args.split(',');
    let pid = fields
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or("pid")?;
    let windows: Vec<_> = fields
        .map(|s| s.parse::<isize>().map_err(|_| "window"))
        .collect::<Check<_>>()?;
    require(
        windows.len() == 2 && windows.iter().all(|&hwnd| owns(hwnd as HWND, pid)),
        "owned",
    )?;
    lexift_platform::freeze::restrict_desktop_for_test(pid, &windows).map_err(|_| "pixel-guard")?;
    restrict_capture_for_test(pid).map_err(|_| "geometry-guard")?;
    lexift_desktop_capture::restrict_viewport_for_test(pid, &windows)
        .map_err(|_| "viewport-guard")?;
    let root = active();
    require(
        windows.contains(&(root as isize)) && owns(root, pid),
        "foreground",
    )?;
    // SAFETY: Two synthetic child IDs from our registered test window.
    let (button, dpi) = unsafe {
        (
            GetDlgItem(GetDlgItem(root, 101), 102),
            GetDpiForWindow(root),
        )
    };
    require(owns(button, pid), "nested-control")?;
    let expected = bounds(button)?;
    let hit = center(expected);
    let start = point()?;
    let mut mouse = Mouse {
        start,
        last: start,
        pid,
    };
    mouse.place(hit)?;
    require(at(hit) == button, "button-target")?;
    // Record cold Win32 state, then account separately for Windows/Rust
    // lazy process startup, anonymous pipe and thread initialization. This
    // control does not create a job object or start UI Automation.
    drop(snapshot(Options::default()).map_err(|_| "control-freeze")?);
    let cold = handles()?;
    let status = Command::new(env::current_exe().map_err(|_| "current")?)
        .arg("--warm")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "warm")?;
    require(status.success(), "warm")?;
    thread::spawn(|| {}).join().map_err(|_| "warm-thread")?;
    let before = handles()?;
    let start = Instant::now();
    let scene = snapshot(settings).map_err(|_| "controlled-freeze")?;
    let capture = start.elapsed().as_micros();
    let frame = scene.frozen().map_err(|_| "projection")?;
    let layers = scene.layers.as_ref().ok_or("unstable-stack")?;
    require(
        layers.len() == 2
            && scene.windows.len() == 2
            && layers
                .iter()
                .all(|v| v.selectable && !v.coverage.is_empty()),
        "window-layers",
    )?;
    let window = *scene
        .windows
        .iter()
        .find(|w| w.window == WindowToken(root as isize))
        .ok_or("root-window")?;
    require(
        window.process_id == pid && scene.is_current(window) && window.bounds == bounds(root)?,
        "window-identity",
    )?;
    let cursor = scene.cursor.as_ref().ok_or("missing-cursor")?;
    require(
        cursor.hotspot == hit && cursor.bounds.contains(hit) && cursor.intersects(expected),
        "cursor-geometry",
    )?;
    let mut tile = vec![83; cursor.bounds.pixel_bytes().map_err(|_| "cursor-size")?];
    cursor.paint(cursor.bounds, &mut tile);
    require(tile.iter().any(|v| *v != 83), "cursor-output")?;
    println!("passed dpi={dpi} layers=2 cursor=1");
    let cancel = AtomicBool::new(false);
    require(
        scene
            .prepare_queries(&AtomicBool::new(true))
            .is_err_and(|e| e.kind() == ErrorKind::Interrupted),
        "init-cancel",
    )?;
    let init = Instant::now();
    scene.prepare_queries(&cancel).map_err(|e| match e.kind() {
        ErrorKind::TimedOut => "init-timeout",
        ErrorKind::Unsupported => "init-unavailable",
        _ => "init",
    })?;
    let ready = init.elapsed().as_micros();
    println!(
        "passed control_cold={cold} control_warm={before} scene_us={capture} ready_us={ready}"
    );
    let query = ElementQuery {
        window,
        point: hit,
        session: 1,
        request: 1,
        host: 77,
    };
    if env::var_os("LEXIFT_GEOMETRY_STALL_FIXTURE").is_some() {
        let first = Instant::now();
        let error = scene
            .query(query.clone(), &cancel)
            .err()
            .ok_or("missing-timeout")?;
        let elapsed = first.elapsed();
        require(
            error.kind() == ErrorKind::TimedOut && elapsed < Duration::from_millis(400),
            "timeout",
        )?;
        require(
            scene
                .query(query, &cancel)
                .is_err_and(|e| e.kind() == ErrorKind::WouldBlock),
            "backoff",
        )?;
        scene.retire_queries();
        let after = handles()?;
        if after > before + 1 {
            thread::sleep(Duration::from_millis(100));
            eprintln!(
                "failed timeout-leak cold={cold} before={before} after={after} later={}",
                handles()?
            );
            return Err("timeout-leak");
        }
        println!(
            "passed timeout_us={} backoff=1 after={after}",
            elapsed.as_micros()
        );
        return Ok(());
    }
    let mut times = Vec::new();
    for i in 0..25 {
        let q = ElementQuery {
            request: i + 1,
            ..query.clone()
        };
        let begin = Instant::now();
        let result = scene
            .query(q.clone(), &cancel)
            .map_err(|e| match e.kind() {
                ErrorKind::TimedOut => "geometry-deadline",
                ErrorKind::Interrupted => "geometry-stale",
                ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof => "geometry-pipe",
                _ => "geometry",
            })?;
        times.push(begin.elapsed().as_micros());
        require(
            result.query == q && !result.elements.is_empty(),
            "geometry-reply",
        )?;
        let graph = Graph::new(result.elements, &scene.windows);
        require(
            graph.leaf_bounds(&scene.windows, frame.bounds(), hit) == Some(expected),
            "leaf-bounds",
        )?;
    }
    let first = times.remove(0);
    times.sort_unstable();
    require(
        scene
            .query(query.clone(), &AtomicBool::new(true))
            .is_err_and(|e| e.kind() == ErrorKind::Interrupted),
        "cancelled-query",
    )?;
    scene.retire_queries();
    require(
        scene
            .query(query, &cancel)
            .is_err_and(|e| e.kind() == ErrorKind::Interrupted),
        "query-release",
    )?;
    let after = handles()?;
    require(after <= before + 1, "query-leak")?;
    println!(
        "passed queries=25 cold_us={first} warm_us={} p95_us={} before={before} after={after}",
        (times[11] + times[12]) / 2,
        times[22]
    );

    let viewport = Rect::new(
        window.bounds.left + 600,
        window.bounds.top + 340,
        window.bounds.left + 1050,
        window.bounds.top + 720,
    );
    require(
        window.bounds.contains_rect(viewport) && at(center(viewport)) == root && active() == root,
        "scroll-preflight",
    )?;
    let vertical = command(root, pid, VERTICAL)?;
    let horizontal = command(root, pid, HORIZONTAL)?;
    let mut target = Target::arm(viewport, None).map_err(|_| "arm")?;
    mouse.last = center(viewport);
    require(
        target.dpi() == dpi && target.status() == Status::Ready,
        "armed-dpi",
    )?;
    require(
        target.step(Axis::Vertical, 65).ok() == Some(Status::Ready),
        "vertical",
    )?;
    require(
        target
            .step(Axis::Horizontal, 45)
            .is_err_and(|e| e.kind() == ErrorKind::WouldBlock),
        "interval",
    )?;
    count(root, pid, VERTICAL, vertical - 65)?;
    mouse.place(hit)?;
    require(target.status() == Status::Outside, "outside")?;
    thread::sleep(Duration::from_millis(125));
    require(
        target.step(Axis::Horizontal, 45).ok() == Some(Status::Outside),
        "outside-dispatch",
    )?;
    require(
        command(root, pid, HORIZONTAL)? == horizontal,
        "outside-leak",
    )?;
    mouse.place(center(viewport))?;
    require(
        target.step(Axis::Horizontal, 45).ok() == Some(Status::Ready),
        "horizontal",
    )?;
    count(root, pid, HORIZONTAL, horizontal + 45)?;
    long::run(root, pid, viewport, &mut target)?;
    let final_vertical = command(root, pid, VERTICAL)?;
    require(command(root, pid, ACTIVATE_OTHER)? != 0, "switch")?;
    thread::sleep(Duration::from_millis(125));
    require(
        target.status() == Status::TargetChanged
            && target.step(Axis::Vertical, 65).ok() == Some(Status::TargetChanged),
        "retired",
    )?;
    require(
        command(root, pid, VERTICAL)? == final_vertical,
        "retired-input",
    )?;
    println!("passed vertical=65 horizontal=45 interval=110 outside=1 retired=1");
    Ok(())
}

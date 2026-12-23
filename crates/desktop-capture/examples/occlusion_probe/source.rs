//! Separate synthetic source process. The enumerator considers only these
//! windows, while the pixel guard admits only the verifier's opaque clients.
use super::{Check, ORDER, Role, Screen, cards::Window, require};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    ptr::null_mut,
    sync::mpsc::{Receiver, sync_channel},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Dwm::DwmFlush,
    System::Threading::{CREATE_NO_WINDOW, GetCurrentThreadId},
    UI::WindowsAndMessaging::*,
};

const MESSAGE: u32 = WM_APP + 221;
const COMMANDS: [&str; 9] = [
    "near", "far", "front", "restore", "pulse", "stop", "disjoint", "overlap", "stack",
];
struct Target {
    window: Window,
    screen: Screen,
    role: Role,
}

fn move_group(all: &[Target], role: Role, offset: i32) -> Check<()> {
    for layer in all.iter().filter(|layer| layer.role == role) {
        let point = layer.screen.area(role.rect());
        layer.window.move_to(point.left + offset, point.top)?;
    }
    Ok(())
}

fn reorder(all: &[Target], role: Role, behind: Role) -> Check<()> {
    for target in all.iter().filter(|t| t.role == role) {
        let sibling = all
            .iter()
            .find(|t| t.role == behind && t.screen.dpi == target.screen.dpi)
            .ok_or("missing-sibling")?;
        target.window.place_behind(&sibling.window)?;
    }
    Ok(())
}

fn input(thread_id: u32) {
    let mut pipe = io::stdin().lock();
    for _ in 0..32 {
        let mut text = String::new();
        if !matches!(pipe.by_ref().take(16).read_line(&mut text), Ok(1..)) {
            break;
        }
        let Some(code) = COMMANDS.iter().position(|&word| word == text.trim()) else {
            break;
        };
        // SAFETY: Only scalar, bounded commands addressed to our own thread.
        if unsafe { PostThreadMessageW(thread_id, MESSAGE, code, 0) } == 0 {
            break;
        }
    }
    // SAFETY: This message terminates only our own fixture message loop.
    unsafe { PostThreadMessageW(thread_id, WM_QUIT, 0, 0) };
}

pub(super) fn serve(layout: [Screen; 2]) -> Check<()> {
    let mut layers = Vec::new();
    for screen in layout {
        for role in ORDER {
            layers.push(Target {
                window: Window::layer(screen, role, None)?,
                screen,
                role,
            });
        }
    }
    super::cards::settle()?;
    // SAFETY: The live fixture windows established this thread's queue.
    let tid = unsafe { GetCurrentThreadId() };
    let input = thread::Builder::new()
        .name("occlusion-in".into())
        .spawn(move || input(tid))
        .map_err(|_| "input")?;
    let mut out = io::stdout().lock();
    for target in &layers {
        write!(out, "{} ", target.window.raw() as isize).map_err(|_| "pipe")?;
    }
    writeln!(out)
        .and_then(|_| out.flush())
        .map_err(|_| "pipe")?;
    let mut msg = MSG::default();
    let mut timer = 0;
    let mut offset = 0;
    // SAFETY: Messages are consumed and dispatched by the same thread that
    // created the private test windows. The timer has no callback or pointer.
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        if msg.hwnd.is_null() && msg.message == MESSAGE {
            let name = *COMMANDS.get(msg.wParam).ok_or("unknown-command")?;
            match name {
                "near" => move_group(&layers, Role::Near, 31)?,
                "far" => move_group(&layers, Role::Far, 31)?,
                "front" => move_group(&layers, Role::Front, 31)?,
                "disjoint" => reorder(&layers, Role::Detached, Role::Back)?,
                "overlap" => reorder(&layers, Role::Front, Role::Back)?,
                "stack" => {
                    reorder(&layers, Role::Front, Role::Glass)?;
                    reorder(&layers, Role::Detached, Role::Far)?;
                }
                "restore" | "stop" => {
                    if timer != 0 {
                        // SAFETY: Only our own currently installed timer.
                        require(unsafe { KillTimer(null_mut(), timer) } != 0, "timer-stop")?;
                        timer = 0;
                    }
                    for role in [Role::Near, Role::Far, Role::Front] {
                        move_group(&layers, role, 0)?;
                    }
                }
                "pulse" => {
                    require(timer == 0, "duplicate-timer")?;
                    offset = 0;
                    // SAFETY: Timer messages target our own thread's queue.
                    timer = unsafe { SetTimer(null_mut(), 0, 10, None) };
                    require(timer != 0, "timer-start")?;
                }
                _ => return Err("unknown-command"),
            }
            // SAFETY: Wait for the composition queue, never access its content.
            require(unsafe { DwmFlush() } >= 0, "source-flush")?;
            writeln!(out, "ok {name}")
                .and_then(|_| out.flush())
                .map_err(|_| "pipe")?;
        } else if msg.hwnd.is_null() && msg.message == WM_TIMER && msg.wParam == timer && timer != 0
        {
            offset += 1;
            move_group(&layers, Role::Near, offset % 73)?;
        } else {
            // SAFETY: Native dispatch on the source HWND's own thread.
            unsafe { DispatchMessageW(&msg) };
        }
    }
    input.join().map_err(|_| "source-join")?;
    Ok(())
}

pub(super) struct Source {
    child: Child,
    output: Receiver<String>,
    reader: Option<thread::JoinHandle<()>>,
    handles: Vec<isize>,
}

impl Source {
    pub fn open() -> Check<Self> {
        let exe = env::current_exe().map_err(|_| "binary")?;
        let mut child = Command::new(exe)
            .arg("--layers")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "launch")?;
        let stdout = child.stdout.take().ok_or("pipe")?;
        let (tx, output) = sync_channel(1);
        let mut source = Self {
            child,
            output,
            reader: None,
            handles: vec![],
        };
        source.reader = Some(
            thread::Builder::new()
                .name("occlusion-out".into())
                .spawn(move || {
                    let mut stream = BufReader::new(stdout);
                    for _ in 0..33 {
                        let mut line = String::new();
                        if !matches!(stream.by_ref().take(1024).read_line(&mut line), Ok(1..))
                            || !line.ends_with('\n')
                            || tx.try_send(line).is_err()
                        {
                            break;
                        }
                    }
                })
                .map_err(|_| "reader")?,
        );
        source.handles = source
            .receive()?
            .split_whitespace()
            .map(|id| id.parse().map_err(|_| "source-id"))
            .collect::<Check<_>>()?;
        require(source.handles.len() == 2 * ORDER.len(), "source-count")?;
        for (i, &id) in source.handles.iter().enumerate() {
            let mut pid = 0;
            // SAFETY: Check only PID ownership before any target is considered.
            let tid = unsafe { GetWindowThreadProcessId(id as HWND, &mut pid) };
            require(
                id != 0 && tid != 0 && pid == source.pid() && !source.handles[..i].contains(&id),
                "source-identity",
            )?;
        }
        Ok(source)
    }
    fn receive(&self) -> Check<String> {
        self.output
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "source-timeout")
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn hwnd(&self, screen: Screen, role: Role) -> isize {
        let set = if screen.dpi == 96 { 0 } else { 1 };
        self.handles[set * ORDER.len() + ORDER.iter().position(|&value| value == role).unwrap()]
    }
    pub fn command(&mut self, word: &str) -> Check<()> {
        require(COMMANDS.contains(&word), "invalid-command")?;
        writeln!(self.child.stdin.as_mut().ok_or("input")?, "{word}").map_err(|_| "send")?;
        require(self.receive()?.trim() == format!("ok {word}"), "reply")
    }
    pub fn hits(&self, screen: Screen) -> Check<()> {
        for (x, y, role) in [
            (32, 66, Role::Back),
            (180, 84, Role::Front),
            (90, 123, Role::Glass),
            (273, 160, Role::Near),
            (298, 172, Role::Front),
            (300, 188, Role::Back),
            (405, 72, Role::Front),
            (575, 55, Role::Far),
            (714, 127, Role::Detached),
        ] {
            let point = screen.point(x, y);
            // SAFETY: A point hit returns only an HWND. No unrelated window
            // is read, clicked, captured or sent messages.
            let hit = unsafe {
                WindowFromPoint(POINT {
                    x: point.x,
                    y: point.y,
                })
            };
            require(hit as isize == self.hwnd(screen, role), "physical-hit")?;
        }
        Ok(())
    }
    pub fn close(&mut self) -> Check<()> {
        self.child.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = self.child.try_wait().map_err(|_| "source-exit")? {
                return require(status.success(), "source-failed");
            }
            require(Instant::now() < deadline, "source-close-timeout")?;
            thread::sleep(Duration::from_millis(12));
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        self.child.stdin.take();
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
    }
}

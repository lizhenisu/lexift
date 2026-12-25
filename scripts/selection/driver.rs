//! Standalone harness linked against the exact tested platform artifact.
//! Never print selection data, handles or process metadata.
mod ranges;

use lexift_platform::{
    Foreground, NativeWindow,
    selection::{Error, SelectionTarget, serve_worker},
};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::{
    env,
    io::{self, Write},
    os::windows::process::CommandExt,
    process::{self, Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::CREATE_NO_WINDOW,
    UI::Input::KeyboardAndMouse::{EnableWindow, GetLastInputInfo, IsWindowEnabled, LASTINPUTINFO},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, IsIconic, IsWindowVisible, SW_SHOWNORMAL,
        SetForegroundWindow, ShowWindow, WS_CAPTION, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    },
};

struct Panel(HWND);

fn input_tick() -> u32 {
    let mut last = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: initialize a local record. Only equality is reported.
    assert_ne!(unsafe { GetLastInputInfo(&mut last) }, 0);
    last.dwTime
}

fn visible(panel: &Panel) -> bool {
    // SAFETY: This temporary fixture owns panel.0 throughout the inspection.
    unsafe {
        IsWindowVisible(panel.0) != 0 && IsWindowEnabled(panel.0) != 0 && IsIconic(panel.0) == 0
    }
}

impl HasWindowHandle for Panel {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = Win32WindowHandle::new(std::num::NonZeroIsize::new(self.0 as isize).unwrap());
        // SAFETY: The test owns this HWND until self is dropped.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // SAFETY: This wrapper is local to its creating thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn transport() -> io::Result<()> {
    let mut child = Command::new(env::current_exe()?)
        .arg("--selection-worker")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // Never a live target: both handles and thread IDs are null and the
    // process being asked about is the launcher itself. Must return Stale.
    let mut packet = [0_u8; 33];
    packet[..4].copy_from_slice(b"LXS1");
    packet[20..24].copy_from_slice(&process::id().to_le_bytes());
    child.stdin.take().unwrap().write_all(&packet)?;
    let reply = child.wait_with_output()?;
    if !reply.status.success() || reply.stdout != [4] {
        return Err(io::Error::other("private worker handshake rejected"));
    }
    println!("authenticated transport rejected the synthetic stale target");
    Ok(())
}

fn main() -> io::Result<()> {
    match env::args().nth(1).as_deref() {
        Some("--selection-worker") if env::var_os("LEXIFT_FIXTURE_HANG").is_some() => {
            std::thread::sleep(std::time::Duration::from_secs(5));
            Ok(())
        }
        Some("--selection-worker") => serve_worker(),
        Some("--transport") => transport(),
        Some("--fixture") => fixture(),
        Some("--ranges") => ranges::run(),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

fn fixture() -> io::Result<()> {
    let args: Vec<String> = env::args().collect();
    let pid: u32 = args[2].parse().map_err(|_| io::ErrorKind::InvalidInput)?;
    let scenario = args[3].as_str();
    let target = Foreground::capture()
        .and_then(SelectionTarget::capture)
        .filter(|t| t.process_id() == pid)
        .ok_or_else(|| io::Error::other("fixture is not foreground"))?;
    let audit = scenario.starts_with("guard-");
    let panel = if scenario == "panel" || audit {
        // SAFETY: Static names and a fresh window in the current process only.
        unsafe {
            let panel = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                windows_sys::w!("Lexift selection test"),
                WS_POPUP | WS_CAPTION | WS_VISIBLE | 0x100,
                730,
                160,
                260,
                90,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if !panel.is_null() {
                // The harness process starts hidden; explicitly show only the
                // synthetic test window after the initial startup show policy.
                ShowWindow(panel, SW_SHOWNORMAL);
                EnableWindow(panel, 1);
            }
            if panel.is_null()
                || SetForegroundWindow(panel) == 0
                || Foreground::capture()
                    .and_then(SelectionTarget::capture)
                    .is_some()
            {
                return Err(io::Error::other("own window was not excluded"));
            }
            let panel = Panel(panel);
            if !visible(&panel) {
                return Err(io::Error::other("controlled panel hidden"));
            }
            Some(panel)
        }
    } else {
        None
    };
    let tick = input_tick();
    let action = if audit {
        let panel = NativeWindow::from_window(panel.as_ref().unwrap())?;
        Some(target.prepare_copy(&panel).map_err(io::Error::other)?)
    } else {
        None
    };
    println!("captured");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    if line.trim() != "read" {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let now = std::time::Instant::now();
    if let Some(action) = action {
        let (denied, expected, checks, calls, may_return) = match scenario {
            "guard-unapproved" => (1, Err(Error::Stale), 1, 0, false),
            "guard-expired" => (2, Err(Error::Stale), 3, 0, false),
            "guard-password" => (0, Err(Error::Protected), 1, 0, false),
            "guard-managed-secret" | "guard-managed-button" => {
                (0, Err(Error::Protected), 1, 0, false)
            }
            "guard-managed-empty" => (0, Err(Error::Unavailable), 1, 0, false),
            "guard-managed" => (0, Ok(()), 15, 1, true),
            "guard-retired" => (0, Err(Error::Stale), 1, 0, false),
            "guard-empty" => (0, Err(Error::Unavailable), 7, 0, true),
            "guard-changed" => (8, Err(Error::Stale), 15, 0, true),
            "guard-unconfirmed" => (16, Err(Error::CopyUnconfirmed), 15, 1, true),
            "guard-approved" => (0, Ok(()), 15, 1, true),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        let guard = action.return_guard();
        let actual = action.inspect_without_copy(denied);
        let allowed = guard.can_return();
        if actual != (expected, checks, calls) || allowed != may_return {
            println!(
                "unexpected audit {} {} {} {:?} {} {} {}",
                actual.1,
                actual.2,
                u8::from(allowed),
                actual.0.err().unwrap_or(Error::Busy),
                u8::from(Foreground::capture().and_then(SelectionTarget::capture) == Some(target)),
                u8::from(visible(panel.as_ref().unwrap())),
                u8::from(input_tick() == tick),
            );
            return Err(io::Error::other("guard mismatch"));
        }
        drop(panel);
        if guard.can_return() {
            return Err(io::Error::other("retired panel eligible"));
        }
        println!("ok audit-{checks}-{calls} {}", now.elapsed().as_millis());
        return Ok(());
    }
    if scenario == "saturation" {
        let barrier = std::sync::Barrier::new(3);
        let outcomes = std::thread::scope(|cx| {
            let clients = [(); 3].map(|_| {
                cx.spawn(|| {
                    barrier.wait();
                    target.read().err()
                })
            });
            clients.map(|client| client.join().unwrap())
        });
        if outcomes.iter().filter(|e| **e == Some(Error::Busy)).count() != 1
            || outcomes
                .iter()
                .filter(|e| **e == Some(Error::Timeout))
                .count()
                != 2
            || target.read().err() != Some(Error::Timeout)
        {
            return Err(io::Error::other("worker capacity not recovered"));
        }
        println!("ok bounded {}", now.elapsed().as_millis());
        return Ok(());
    }
    let result = target.read();
    let elapsed = now.elapsed().as_millis();
    drop(panel);
    let outcome = match (scenario, result) {
        ("plain" | "panel", Ok(Some(s))) if s == "  测试 β🚀  " => "match",
        ("whitespace", Ok(Some(s))) if s == "   " => "match",
        ("limit", Ok(Some(s))) if s == "测".repeat(65536) => "match",
        ("empty", Ok(None)) => "empty",
        ("password", Err(Error::Protected)) => "protected",
        ("stale" | "retired", Err(Error::Stale)) => "stale",
        ("over", Err(Error::TooLarge)) => "too-large",
        ("timeout" | "hung", Err(Error::Timeout)) if elapsed < 1750 => "timed-out",
        (_, Err(error)) => {
            println!("unexpected {error:?} {elapsed}");
            return Err(io::Error::other("unexpected category"));
        }
        (_, Ok(None)) => return Err(io::Error::other("empty result")),
        (_, Ok(Some(_))) => return Err(io::Error::other("mismatched value")),
    };
    println!("ok {outcome} {elapsed}");
    Ok(())
}

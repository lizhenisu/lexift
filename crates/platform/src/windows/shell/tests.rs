//! Opt-in native tests. Never claim the user's Alt+Space or production mutex.
//! Run under the native-tests feature with one test thread on a free desktop.

use std::{
    pin::pin,
    task::{Context, Poll, Wake, Waker},
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, RECT},
    UI::{Input::KeyboardAndMouse::*, Shell::*},
};
use windows_sys::core::w;

use super::*;

mod desktop;

struct WakeThread(thread::Thread);
impl Wake for WakeThread {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(WakeThread(thread::current())));
    let mut context = Context::from_waker(&waker);
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "native operation timed out");
        thread::park_timeout(left);
    }
}

const MODIFIERS: u32 = MOD_ALT | MOD_CONTROL | MOD_SHIFT;

struct Blocker;
impl Blocker {
    fn acquire(key: u16) -> Result<Self> {
        // SAFETY: A test-local ID on the calling thread, always released by Drop.
        if unsafe { RegisterHotKey(std::ptr::null_mut(), 400, MODIFIERS, key.into()) } == 0 {
            return Err(Error::last_os_error());
        }
        Ok(Self)
    }
}
impl Drop for Blocker {
    fn drop(&mut self) {
        // SAFETY: Matching test registration on this thread only.
        unsafe { UnregisterHotKey(std::ptr::null_mut(), 400) };
    }
}

fn assert_busy(key: u16) {
    let error = Blocker::acquire(key).err().expect("expected contention");
    assert_eq!(
        error.raw_os_error(),
        Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32)
    );
}

fn labels() -> TrayLabels {
    TrayLabels::new("Open panel…", "Settings…", "Quit")
}

fn test_key(key: &str) -> Shortcut {
    Shortcut::new(true, true, true, false, key).unwrap()
}

fn fixture() -> TrayIcon {
    TrayIcon::rgba(32, [113, 84, 191, 255].repeat(32 * 32))
}

fn window(shell: &NativeShell) -> HWND {
    shell.0.shared.host.lock().unwrap().unwrap() as HWND
}

#[test]
#[ignore = "reserves Ctrl+Alt+Shift+F23/F24 briefly"]
fn rebind_is_transactional_even_during_cancellation() -> Result<()> {
    let current = test_key("F23");
    let next = test_key("F24");
    let shell = NativeShell::start_for_test(current, labels(), fixture(), true)?;
    let hwnd = window(&shell);
    assert_eq!(shell.status().hotkey_error(), None);
    assert_busy(VK_F23);
    let conflict = Blocker::acquire(VK_F24)?;
    let failure = wait(shell.begin_rebind(next)).err().expect("conflict");
    assert_eq!(
        failure.raw_os_error(),
        Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32)
    );
    drop(conflict);
    assert_busy(VK_F23);
    let reservation = wait(shell.begin_rebind(next))?;
    assert_busy(VK_F23);
    assert_busy(VK_F24);
    assert_eq!(
        wait(shell.begin_rebind(current)).err().unwrap().kind(),
        ErrorKind::WouldBlock
    );
    wait(reservation.rollback())?;
    drop(Blocker::acquire(VK_F24)?);
    assert_busy(VK_F23);
    for _ in 0..32 {
        drop(wait(shell.begin_rebind(next))?);
        // A barrier on the same queue verifies RAII rollback has settled.
        wait(shell.set_labels(labels()))?;
        drop(Blocker::acquire(VK_F24)?);
    }
    wait(wait(shell.begin_rebind(next))?.commit())?;
    assert_busy(VK_F24);
    drop(Blocker::acquire(VK_F23)?);
    wait(wait(shell.begin_rebind(next))?.commit())?;
    let staged = wait(shell.begin_rebind(current))?;
    let events = shell.events();
    shell.shutdown();
    shell.shutdown();
    assert!(events.is_closed());
    assert_eq!(
        wait(staged.commit()).unwrap_err().kind(),
        ErrorKind::BrokenPipe
    );
    drop(Blocker::acquire(VK_F23)?);
    drop(Blocker::acquire(VK_F24)?);
    // SAFETY: IsWindow checks the retired HWND without dereferencing it.
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    Ok(())
}

fn tray_rect(hwnd: HWND) -> Result<(RECT, i32)> {
    let identity = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    let mut rect = RECT::default();
    // SAFETY: This is our test window's icon, with a local output RECT.
    let hr = unsafe { Shell_NotifyIconGetRect(&identity, &mut rect) };
    if hr < 0 {
        return Err(Error::other(format!("missing icon ({hr:#x})")));
    }
    Ok((rect, hr))
}

#[test]
#[ignore = "requires Explorer and a temporary tray icon"]
fn double_failure_recovers_and_repopulates_our_explorer_entry() -> Result<()> {
    let blocker = Blocker::acquire(VK_F24)?;
    let shell = NativeShell::start_for_test(test_key("F24"), labels(), fixture(), true)?;
    let hwnd = window(&shell);
    let events = shell.events();
    assert!(shell.status().hotkey_conflict());
    assert!(shell.status().tray_error().is_some());
    assert!(
        wait(shell.set_labels(TrayLabels::new("面板", "设置", "退出")))?
            .tray_error()
            .is_some()
    );
    assert!(tray_rect(hwnd).is_err());
    let status = wait(shell.retry())?;
    assert!(status.hotkey_conflict());
    assert_eq!(status.tray_error(), None);
    let (r, hr) = tray_rect(hwnd)?;
    eprintln!(
        "tray hr={hr:x} size={}x{}",
        r.right - r.left,
        r.bottom - r.top
    );
    drop(blocker);
    assert_eq!(wait(shell.retry())?.hotkey_error(), None);
    assert_busy(VK_F24);
    // Simulate only the rebroadcast, after genuinely removing our own entry.
    // Never restart Explorer or notify other applications.
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe {
        assert_ne!(Shell_NotifyIconW(NIM_DELETE, &data), 0);
        assert!(tray_rect(hwnd).is_err());
        let message = RegisterWindowMessageW(w!("TaskbarCreated"));
        assert_ne!(PostMessageW(hwnd, message, 0, 0), 0);
    }
    let ShellEvent::StatusChanged(status) = wait(events.recv()).unwrap() else {
        panic!("expected registration event")
    };
    assert_eq!(status.tray_error(), None);
    tray_rect(hwnd)?;
    let before = wait(shell.set_labels(labels().with_guide("Guide")))?;
    assert_eq!(before, status);
    shell.shutdown();
    assert!(tray_rect(hwnd).is_err());
    drop(Blocker::acquire(VK_F24)?);
    Ok(())
}

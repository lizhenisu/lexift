//! Interactive test: real SendInput, Explorer icon, and Win32 popup menu.
//! No foreign command, application window or application data is used.
use super::*;
use std::{
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::Win32::Foundation::POINT;

struct Cursor(POINT);
impl Drop for Cursor {
    fn drop(&mut self) {
        // SAFETY: Restores only the position saved at test setup.
        unsafe { SetCursorPos(self.0.x, self.0.y) };
    }
}

struct Fixture(HWND);
impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: The fixture HWND belongs to this thread.
        unsafe { DestroyWindow(self.0) };
    }
}

fn idle_input() {
    for key in [
        VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN,
    ] {
        // SAFETY: Checking physical state before any test-generated input.
        assert!(
            unsafe { GetAsyncKeyState(i32::from(key)) } >= 0,
            "input in use"
        );
    }
}

fn send(input: &[INPUT]) {
    idle_input();
    // SAFETY: Each entry has a corresponding key/button release. The target
    // is revalidated by the caller immediately before this call.
    let sent = unsafe {
        SendInput(
            input.len() as u32,
            input.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    assert_eq!(sent as usize, input.len());
}

fn click(point: POINT, target: impl FnOnce(HWND) -> bool, right: bool) {
    idle_input();
    // SAFETY: Never send a click without rechecking both pointer and hit-test.
    unsafe {
        assert_ne!(SetCursorPos(point.x, point.y), 0);
        thread::sleep(Duration::from_millis(60));
        let mut cursor = POINT::default();
        assert_ne!(GetCursorPos(&mut cursor), 0);
        assert_eq!((cursor.x, cursor.y), (point.x, point.y));
        let hit = WindowFromPoint(cursor);
        assert!(!hit.is_null() && target(hit), "unexpected pointer target");
    }
    let flags = if right {
        [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP]
    } else {
        [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP]
    };
    send(&flags.map(|flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    }));
}

fn center(rect: RECT) -> POINT {
    POINT {
        x: (rect.left + rect.right) / 2,
        y: (rect.top + rect.bottom) / 2,
    }
}

fn verify_key(events: &Receiver<ShellEvent>) {
    // SAFETY: A short-lived STATIC with SS_NOTIFY accepts pointer focus. The
    // test never sends a keyboard chord to the user's current application.
    let fixture = unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            w!("Lexift Next"),
            WS_POPUP | 0x301,
            240,
            220,
            180,
            48,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!hwnd.is_null());
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Fixture(hwnd)
    };
    click(POINT { x: 300, y: 240 }, |hwnd| hwnd == fixture.0, false);
    // SAFETY: Only dispatch messages to the test fixture on its owner thread.
    unsafe {
        let mut message = MSG::default();
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            while PeekMessageW(&mut message, fixture.0, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
            if GetForegroundWindow() == fixture.0 && GetAsyncKeyState(VK_LBUTTON.into()) >= 0 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(GetForegroundWindow(), fixture.0);
    }
    let origin = Invocation::capture();
    send(
        &[
            (VK_CONTROL, 0),
            (VK_F24, 0),
            (VK_F24, KEYEVENTF_KEYUP),
            (VK_CONTROL, KEYEVENTF_KEYUP),
        ]
        .map(|(key, flags)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }),
    );
    assert_eq!(
        wait(events.recv()).unwrap(),
        ShellEvent::TogglePanel(origin)
    );
    eprintln!("received registered Ctrl+F24 with matching origin and screen");
}

fn click_tray(hwnd: HWND, right: bool) -> Result<()> {
    thread::sleep(Duration::from_millis(800));
    let (mut rect, hr) = tray_rect(hwnd)?;
    assert_eq!(hr, 0, "the test icon must be visible");
    // Explorer can return the overflow item's geometry while its host is
    // hidden. Only expand it at the UIA-verified chevron supplied by the runner.
    let (bar, overflow) = unsafe {
        (
            FindWindowW(w!("Shell_TrayWnd"), null()),
            FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), null()),
        )
    };
    if let Ok(location) = std::env::var("LEXIFT_TEST_TRAY_CHEVRON")
        && unsafe { IsWindowVisible(overflow) == 0 }
    {
        let (x, y) = location.split_once(',').expect("expected chevron x,y");
        let arrow = POINT {
            x: x.parse().unwrap(),
            y: y.parse().unwrap(),
        };
        click(
            arrow,
            |hit| unsafe { GetAncestor(hit, GA_ROOT) == bar },
            false,
        );
        thread::sleep(Duration::from_millis(400));
        rect = tray_rect(hwnd)?.0;
    }
    let point = center(rect);
    click(
        point,
        |hit| {
            let Ok((same, 0)) = tray_rect(hwnd) else {
                return false;
            };
            // SAFETY: Validate that the icon belongs to this shell registration
            // and the pointer still hits Explorer's primary tray.
            unsafe {
                let root = GetAncestor(hit, GA_ROOT);
                center(same).x == point.x
                    && center(same).y == point.y
                    && (root == bar
                        || root == FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), null()))
            }
        },
        right,
    );
    Ok(())
}

fn open_menu(hwnd: HWND, name: &str, index: u32) -> Result<(HWND, POINT)> {
    click_tray(hwnd, true)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        // SAFETY: Only query menus owned by this test's window thread.
        unsafe {
            let popup = FindWindowW(w!("#32768"), null());
            if !popup.is_null()
                && IsWindowVisible(popup) != 0
                && GetWindowThreadProcessId(popup, null_mut())
                    == GetWindowThreadProcessId(hwnd, null_mut())
            {
                let menu = SendMessageW(popup, MN_GETHMENU, 0, 0) as HMENU;
                assert!(!menu.is_null());
                let mut label = [0; 128];
                let len = GetMenuStringW(
                    menu,
                    index,
                    label.as_mut_ptr(),
                    label.len() as i32,
                    MF_BYPOSITION,
                );
                assert_eq!(String::from_utf16_lossy(&label[..len as usize]), name);
                let mut item = RECT::default();
                assert_ne!(GetMenuItemRect(null_mut(), menu, index, &mut item), 0);
                thread::sleep(Duration::from_millis(130));
                return Ok((popup, center(item)));
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err(Error::other("test menu not displayed"))
}

#[test]
#[ignore = "requires exclusive pointer, keyboard and visible Explorer test icon"]
fn explorer_menu_and_actual_hotkey() -> Result<()> {
    crate::enable_per_monitor_dpi()?;
    let mut cursor = Cursor(POINT::default());
    // SAFETY: Store a local pointer snapshot for restoration at test exit.
    assert_ne!(unsafe { GetCursorPos(&mut cursor.0) }, 0);
    let icon = if let Some(path) = std::env::var_os("LEXIFT_TEST_TRAY_ICO") {
        static RESOURCE: OnceLock<Vec<u8>> = OnceLock::new();
        let bytes = std::fs::read(path)?;
        TrayIcon::ico(RESOURCE.get_or_init(move || bytes))
    } else {
        fixture()
    };
    let shell = NativeShell::start(test_key_with_ctrl(), labels(), icon)?;
    let events = shell.events();
    assert_eq!(shell.status().tray_error(), None);
    assert_eq!(shell.status().hotkey_error(), None);
    let hwnd = window(&shell);
    verify_key(&events);
    click_tray(hwnd, false)?;
    assert!(matches!(
        wait(events.recv()).unwrap(),
        ShellEvent::OpenPanel(_)
    ));
    eprintln!("single tray click opened panel");
    let (menu, point) = open_menu(hwnd, "Settings…", 1)?;
    click(point, |hit| hit == menu, false);
    assert_eq!(wait(events.recv()).unwrap(), ShellEvent::OpenSettings);
    wait(shell.set_labels(TrayLabels::new("面板", "设置", "退出").with_guide("使用指南")))?;
    let (menu, point) = open_menu(hwnd, "使用指南", 2)?;
    click(point, |hit| hit == menu, false);
    assert_eq!(wait(events.recv()).unwrap(), ShellEvent::OpenGuide);
    let (menu, point) = open_menu(hwnd, "退出", 4)?;
    click(point, |hit| hit == menu, false);
    assert_eq!(wait(events.recv()).unwrap(), ShellEvent::Quit);
    eprintln!("English settings and Chinese guide/quit invoked by pointer");
    let _ = open_menu(hwnd, "面板", 0)?;
    shell.shutdown();
    assert!(events.is_closed());
    assert!(tray_rect(hwnd).is_err());
    eprintln!("shutdown dismissed menu, removed icon, and retired event stream");
    Ok(())
}

fn test_key_with_ctrl() -> Shortcut {
    Shortcut::new(true, false, false, false, "F24").unwrap()
}

use std::{
    io::{Error, Result},
    ptr::{null, null_mut},
    sync::OnceLock,
};

use windows_sys::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

use super::{RESTORE, STOP, TRAY_ACTION, TRAY_MESSAGE};

static TASKBAR: OnceLock<u32> = OnceLock::new();

/// A hidden *top-level* window is required for Explorer broadcasts. A
/// message-only HWND would silently miss TaskbarCreated.
pub(super) struct Host {
    class: Vec<u16>,
    instance: HINSTANCE,
    hwnd: HWND,
}

impl Host {
    pub(super) fn create() -> Result<Self> {
        // SAFETY: Windows copies the class name during registration. The
        // class, procedure, and module remain valid until Host::drop.
        unsafe {
            let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
            if taskbar == 0 {
                return Err(Error::last_os_error());
            }
            let _ = TASKBAR.set(taskbar);
            let instance = GetModuleHandleW(null());
            if instance.is_null() {
                return Err(Error::last_os_error());
            }
            let class: Vec<_> = format!("LexiftNext.Shell.{}", GetCurrentThreadId())
                .encode_utf16()
                .chain([0])
                .collect();
            let definition = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&definition) == 0 {
                return Err(Error::last_os_error());
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                w!("Lexift Next Shell"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                let error = Error::last_os_error();
                UnregisterClassW(class.as_ptr(), instance);
                return Err(error);
            }
            Ok(Self {
                class,
                instance,
                hwnd,
            })
        }
    }

    pub(super) fn hwnd(&self) -> HWND {
        self.hwnd
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: The owner thread has retired its menu and registrations.
        unsafe {
            DestroyWindow(self.hwnd);
            UnregisterClassW(self.class.as_ptr(), self.instance);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: No state is borrowed by this reentrant callback. Forward sent
    // messages into the outer pump before touching Rust-owned registrations.
    unsafe {
        match message {
            TRAY_MESSAGE => {
                if let Some(position) = super::tray::notification(w, l) {
                    PostMessageW(hwnd, TRAY_ACTION, position, l);
                }
            }
            STOP => {
                // A nested TrackPopupMenu pumps messages until dismissed.
                EndMenu();
            }
            WM_CLOSE => {}
            _ if TASKBAR.get() == Some(&message) => {
                PostMessageW(hwnd, RESTORE, 0, 0);
            }
            _ => return DefWindowProcW(hwnd, message, w, l),
        }
    }
    0
}

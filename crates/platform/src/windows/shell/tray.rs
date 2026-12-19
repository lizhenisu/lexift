use std::{
    io::{Error, Result},
    ptr::null,
};

use windows_sys::Win32::{
    Foundation::{ERROR_NOT_READY, HWND, LPARAM, POINT, RECT, WPARAM},
    UI::{Shell::*, WindowsAndMessaging::*},
};

use super::{TRAY_MESSAGE, icon::Icon};
use crate::{Invocation, ShellEvent, TrayIcon, TrayLabels};

const ICON_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

pub(super) fn is_activation(message: LPARAM) -> bool {
    message as u32 >> 16 == ICON_ID
        && matches!(
            message as u32 & 0xffff,
            NIN_SELECT | NIN_KEYSELECT | WM_CONTEXTMENU
        )
}

pub(super) struct Tray {
    hwnd: HWND,
    source: TrayIcon,
    labels: TrayLabels,
    registered: Option<Icon>,
}

impl Tray {
    pub(super) fn new(hwnd: HWND, source: TrayIcon, labels: TrayLabels) -> Self {
        Self {
            hwnd,
            source,
            labels,
            registered: None,
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let tip = format!("Lexift Next\n{}", self.labels.panel.replace('\t', "  "));
        let mut wide = [0; 128];
        for (unit, next) in wide[..127].iter_mut().zip(tip.encode_utf16()) {
            *unit = next;
        }
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            szTip: wide,
            uCallbackMessage: TRAY_MESSAGE,
            ..Default::default()
        }
    }

    /// Re-add on TaskbarCreated. A scale change can also cause a broadcast
    /// without Explorer having removed our old entry.
    pub(super) fn install(&mut self) -> Result<()> {
        let icon = Icon::create(&self.source)?;
        let mut data = self.data();
        data.hIcon = icon.handle();
        // SAFETY: All pointers and handles in NOTIFYICONDATAW remain valid
        // during each synchronous shell call. The HWND and ID are our own.
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 && Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
                return Err(unavailable());
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if Shell_NotifyIconW(NIM_SETVERSION, &data) == 0 {
                Shell_NotifyIconW(NIM_DELETE, &data);
                self.registered = None;
                return Err(unavailable());
            }
        }
        self.registered = Some(icon);
        Ok(())
    }

    pub(super) fn set_labels(&mut self, labels: TrayLabels) -> Result<()> {
        self.labels = labels;
        if let Some(icon) = self.registered.as_ref() {
            let mut data = self.data();
            data.hIcon = icon.handle();
            // SAFETY: The shell copies the tooltip before returning.
            if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0 {
                return Ok(());
            }
        }
        self.install()
    }

    pub(super) fn replace_labels(&mut self, labels: TrayLabels) {
        self.labels = labels;
    }

    pub(super) fn invoke(&self, position: WPARAM, message: LPARAM) -> Option<ShellEvent> {
        let (id, event) = (message as u32 >> 16, message as u32 & 0xffff);
        if self.registered.is_none() || id != ICON_ID {
            return None;
        }
        match event {
            NIN_SELECT | NIN_KEYSELECT => Some(ShellEvent::OpenPanel(Invocation::capture())),
            WM_CONTEXTMENU => {
                let invocation = Invocation::capture();
                let menu = Menu::create(&self.labels).ok()?;
                match menu.show(self.hwnd, position) {
                    1 => Some(ShellEvent::OpenPanel(invocation)),
                    2 => Some(ShellEvent::OpenSettings),
                    3 if self.labels.guide.is_some() => Some(ShellEvent::OpenGuide),
                    4 => Some(ShellEvent::Quit),
                    value if value >= 10 => self
                        .labels
                        .actions
                        .get((value - 10) as usize)
                        .map(|(id, _)| ShellEvent::Command(id)),
                    _ => {
                        // Return focus to the notification area on explicit
                        // cancellation only while the menu still owns focus.
                        // SAFETY: The tray HWND and its icon are still live.
                        unsafe {
                            if GetForegroundWindow() == self.hwnd {
                                Shell_NotifyIconW(NIM_SETFOCUS, &self.data());
                            }
                        }
                        None
                    }
                }
            }
            _ => None,
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if self.registered.is_some() {
            // SAFETY: The icon and host are alive until this removal finishes.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
        }
    }
}

fn unavailable() -> Error {
    Error::from_raw_os_error(ERROR_NOT_READY as i32)
}

struct Menu(HMENU);

impl Menu {
    fn create(labels: &TrayLabels) -> Result<Self> {
        // SAFETY: This thread owns the new menu. AppendMenuW copies each
        // terminated label, and errors drop a partially built menu.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return Err(Error::last_os_error());
            }
            let menu = Self(menu);
            for (id, text) in [
                (1, Some(&labels.panel)),
                (2, Some(&labels.settings)),
                (3, labels.guide.as_ref()),
                (4, Some(&labels.quit)),
            ] {
                let Some(text) = text else { continue };
                if id == 4 {
                    if !labels.actions.is_empty() {
                        if AppendMenuW(menu.0, MF_SEPARATOR, 0, null()) == 0 {
                            return Err(Error::last_os_error());
                        }
                        for (i, (_, label)) in labels.actions.iter().enumerate() {
                            let wide: Vec<_> = label.encode_utf16().chain([0]).collect();
                            if AppendMenuW(menu.0, MF_STRING, 10 + i, wide.as_ptr()) == 0 {
                                return Err(Error::last_os_error());
                            }
                        }
                    }
                    if AppendMenuW(menu.0, MF_SEPARATOR, 0, null()) == 0 {
                        return Err(Error::last_os_error());
                    }
                }
                let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
                if AppendMenuW(menu.0, MF_STRING, id, wide.as_ptr()) == 0 {
                    return Err(Error::last_os_error());
                }
            }
            Ok(menu)
        }
    }

    fn show(&self, owner: HWND, position: WPARAM) -> i32 {
        let mut point = POINT {
            x: position as i16 as i32,
            y: (position >> 16) as i16 as i32,
        };
        // SAFETY: The hidden top-level HWND owns the modal menu. TrackPopupMenu
        // returns the selected ID directly, so there is no deferred WM_COMMAND
        // callback tied to this transient HMENU.
        unsafe {
            // NOTIFYICON_VERSION_4 carries signed virtual-screen coordinates.
            // Keyboard invocation can provide the context-menu sentinel.
            if (point.x == -1 && point.y == -1) || position == 0 {
                let reference = NOTIFYICONIDENTIFIER {
                    cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                    hWnd: owner,
                    uID: ICON_ID,
                    ..Default::default()
                };
                let mut rect = RECT::default();
                if Shell_NotifyIconGetRect(&reference, &mut rect) == 0
                    && rect.left < rect.right
                    && rect.top < rect.bottom
                {
                    point.x = rect.left + (rect.right - rect.left) / 2;
                    point.y = rect.top + (rect.bottom - rect.top) / 2;
                } else if GetCursorPos(&mut point) == 0 {
                    return 0;
                }
            }
            SetForegroundWindow(owner);
            let chosen = TrackPopupMenu(
                self.0,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                owner,
                null(),
            );
            PostMessageW(owner, WM_NULL, 0, 0);
            chosen
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: The menu has no parent and is no longer in use.
        unsafe { DestroyMenu(self.0) };
    }
}

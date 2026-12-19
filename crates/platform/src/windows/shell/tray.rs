use std::{
    cell::Cell,
    io::{Error, Result},
    ptr::null,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{ERROR_NOT_READY, HWND, LPARAM, RECT, WPARAM},
    UI::{Shell::*, WindowsAndMessaging::*},
};

use super::{TRAY_MESSAGE, icon::Icon};
use crate::{Invocation, ShellEvent, TrayIcon, TrayLabels, TrayMenuRequest};

const ICON_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

// Explorer's version-4 context notification does not define a position.
// Remember only this icon's immediately preceding pointer gesture. Explorer
// can synthesize a right button down when the user presses the menu key.
thread_local! {
    static POINTER: Cell<Option<(Instant,WPARAM)>>=const {Cell::new(None)};
}
static TICKET: AtomicU64 = AtomicU64::new(1);
const KEYBOARD: WPARAM = WPARAM::MAX;

pub(super) fn notification(position: WPARAM, message: LPARAM) -> Option<WPARAM> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_APPS, VK_F10, VK_RBUTTON,
    };
    if message as u32 >> 16 != ICON_ID {
        return None;
    }
    match message as u32 & 0xffff {
        NIN_SELECT | NIN_KEYSELECT => {
            POINTER.set(None);
            Some(position)
        }
        WM_RBUTTONDOWN => {
            // SAFETY: Read only the three disambiguating keys on this
            // specific notification. No input listener or polling.
            let keyboard = unsafe {
                let right = GetAsyncKeyState(VK_RBUTTON.into());
                let menu = GetAsyncKeyState(VK_APPS.into());
                let f10 = GetAsyncKeyState(VK_F10.into());
                f10 < 0 || (right == 0 && (menu != 0 || f10 != 0))
            };
            POINTER.set((!keyboard).then(|| (Instant::now(), position)));
            None
        }
        WM_RBUTTONUP => {
            if POINTER.take().is_some() {
                POINTER.set(Some((Instant::now(), position)));
            }
            None
        }
        WM_CONTEXTMENU => Some(
            POINTER
                .take()
                .filter(|(start, _)| start.elapsed() < Duration::from_secs(5))
                .map_or(KEYBOARD, |(_, p)| p),
        ),
        _ => None,
    }
}

fn coordinates(position: WPARAM) -> (i32, i32) {
    (position as i16 as i32, (position >> 16) as i16 as i32)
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
                let keyboard = position == KEYBOARD;
                let anchor = if keyboard {
                    self.anchor()?
                } else {
                    coordinates(position)
                };
                let request = TrayMenuRequest {
                    ticket: TICKET.fetch_add(1, Ordering::Relaxed),
                    anchor,
                    keyboard,
                    invocation: Invocation::capture(),
                };
                if self.labels.app_menu {
                    Some(ShellEvent::TrayMenu(request))
                } else {
                    self.native_menu(request)
                }
            }
            _ => None,
        }
    }

    fn anchor(&self) -> Option<(i32, i32)> {
        let reference = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: ICON_ID,
            ..Default::default()
        };
        let mut rect = RECT::default();
        // SAFETY: This registration belongs to the live owner and an
        // initialized local rectangle receives its physical screen bounds.
        if unsafe { Shell_NotifyIconGetRect(&reference, &mut rect) } == 0
            && rect.left < rect.right
            && rect.top < rect.bottom
        {
            Some((
                rect.left + (rect.right - rect.left) / 2,
                rect.top + (rect.bottom - rect.top) / 2,
            ))
        } else {
            crate::Monitor::cursor_position().ok()
        }
    }

    pub(super) fn return_focus(&self) {
        if self.registered.is_some() {
            // SAFETY: The owner has revalidated the menu's foreground identity.
            unsafe { Shell_NotifyIconW(NIM_SETFOCUS, &self.data()) };
        }
    }

    pub(super) fn native_menu(&self, request: TrayMenuRequest) -> Option<ShellEvent> {
        self.registered.as_ref()?;
        let invocation = request.invocation;
        let menu = Menu::create(&self.labels).ok()?;
        match menu.show(self.hwnd, request.anchor) {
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

    fn show(&self, owner: HWND, point: (i32, i32)) -> i32 {
        // SAFETY: The owner lives for the whole modal call. No WM_COMMAND
        // or pointer into this menu survives its synchronous selection.
        unsafe {
            SetForegroundWindow(owner);
            let chosen = TrackPopupMenu(
                self.0,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.0,
                point.1,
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

#[cfg(test)]
mod tests {
    use super::{
        ICON_ID, KEYBOARD, POINTER, WM_CONTEXTMENU, WM_RBUTTONUP, coordinates, notification,
    };
    use std::time::{Duration, Instant};
    #[test]
    fn callback_accepts_only_our_icon_and_consumes_a_mouse_anchor_once() {
        let context = ((ICON_ID << 16) | WM_CONTEXTMENU) as isize;
        let release = ((ICON_ID << 16) | WM_RBUTTONUP) as isize;
        assert_eq!(notification(13, WM_CONTEXTMENU as isize), None);
        assert_eq!(notification(14, context), Some(KEYBOARD));
        let pos = ((-50i16 as u16 as usize) << 16) | (-220i16 as u16 as usize);
        POINTER.set(Some((Instant::now(), 89)));
        assert_eq!(notification(pos, release), None);
        assert_eq!(notification(17, context), Some(pos));
        assert_eq!(coordinates(pos), (-220, -50));
        assert_eq!(notification(18, context), Some(KEYBOARD));
        POINTER.set(Some((Instant::now() - Duration::from_secs(6), pos)));
        assert_eq!(notification(19, context), Some(KEYBOARD));
    }
}

//! Keep the confirmation's native lifetime inside the original dialog STA.
use super::{Cancellation, Error, IFileDialog, IOleWindow, Interface, Path, Surface};
use std::{
    cell::Cell,
    mem::{size_of, transmute},
    os::windows::ffi::OsStrExt,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE, HWND},
    System::{
        LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        Threading::GetCurrentThreadId,
    },
    UI::{
        Controls::{
            TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_WARNING_ICON, TDCBF_NO_BUTTON,
            TDCBF_YES_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_POSITION_RELATIVE_TO_WINDOW,
            TDM_CLICK_BUTTON, TDN_BUTTON_CLICKED, TDN_CREATED, TDN_DESTROYED,
        },
        WindowsAndMessaging::{
            GW_OWNER, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IDNO, IDYES,
            PostMessageW,
        },
    },
};
use windows_sys::core::w;

struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: We balance one successful LoadLibraryExW after the call.
        unsafe { FreeLibrary(self.0) };
    }
}

type Show = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut i32) -> i32;

fn load() -> Result<(Library, Show), Error> {
    // Resolve v6 only on demand. An environment lacking TaskDialogIndirect
    // must still start normally and refuse the unconfirmed replacement.
    unsafe {
        let dll = LoadLibraryExW(w!("comctl32.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if dll.is_null() {
            return Err(Error::Unavailable);
        }
        let library = Library(dll);
        let function =
            GetProcAddress(dll, c"TaskDialogIndirect".as_ptr().cast()).ok_or(Error::Unavailable)?;
        // SAFETY: Show is TaskDialogIndirect's Windows ABI. The returned
        // library guard is held until the final callback has returned.
        let show = transmute::<unsafe extern "system" fn() -> isize, Show>(function);
        Ok((library, show))
    }
}

struct Prompt<'a> {
    owner: HWND,
    cancel: &'a Cancellation,
    window: Cell<HWND>,
    clicked: Cell<Option<i32>>,
    destroyed: Cell<bool>,
}

unsafe extern "system" fn notify(
    hwnd: HWND,
    message: u32,
    button: usize,
    _: isize,
    data: isize,
) -> i32 {
    // SAFETY: TaskDialogIndirect calls us synchronously on this STA, using
    // exactly the pointer supplied in lpCallbackData for the duration of ask.
    let state = unsafe { &*(data as *const Prompt<'_>) };
    match message as i32 {
        TDN_CREATED => {
            let mut pid = 0;
            // SAFETY: Only register the native handle from this callback,
            // after checking that its owner and STA are the expected ones.
            unsafe {
                let thread = GetCurrentThreadId();
                if GetWindowThreadProcessId(hwnd, &mut pid) != thread
                    || pid != std::process::id()
                    || GetWindow(hwnd, GW_OWNER) != state.owner
                {
                    PostMessageW(hwnd, TDM_CLICK_BUTTON as u32, IDNO as usize, 0);
                    return 0;
                }
                state.window.set(hwnd);
                *state
                    .cancel
                    .0
                    .dialog
                    .0
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(Surface {
                    hwnd: hwnd as isize,
                    thread,
                    confirming: true,
                });
            }
            if state.cancel.is_cancelled() {
                state.cancel.0.dialog.close();
            }
        }
        TDN_BUTTON_CLICKED if state.window.get() == hwnd => {
            state.clicked.set(Some(button as i32));
        }
        TDN_DESTROYED if state.window.get() == hwnd => {
            state.cancel.0.dialog.clear();
            state.destroyed.set(true);
        }
        _ => {}
    }
    0
}

pub(super) fn ask(
    dialog: &IFileDialog,
    path: &Path,
    chinese: bool,
    cancel: &Cancellation,
) -> Result<bool, Error> {
    let (_library, show) = load()?;
    // SAFETY: The file dialog belongs to our current STA.
    let owner = unsafe {
        dialog
            .cast::<IOleWindow>()
            .and_then(|view| view.GetWindow())
            .map_err(|_| Error::Unavailable)?
            .0
    };
    if owner.is_null() {
        return Err(Error::Unavailable);
    }
    let name: Vec<u16> = path
        .file_name()
        .ok_or(Error::InvalidExtension)?
        .encode_wide()
        .chain(Some(0))
        .collect();
    let state = Prompt {
        owner,
        cancel,
        window: Cell::new(null_mut()),
        clicked: Cell::new(None),
        destroyed: Cell::new(false),
    };
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: owner,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: TDCBF_YES_BUTTON | TDCBF_NO_BUTTON,
        nDefaultButton: IDNO,
        pszWindowTitle: if chinese {
            w!("确认另存为")
        } else {
            w!("Confirm Save As")
        },
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_WARNING_ICON,
        },
        pszMainInstruction: if chinese {
            w!("替换已有文件？")
        } else {
            w!("Replace the existing file?")
        },
        pszContent: name.as_ptr(),
        pfCallback: Some(notify),
        lpCallbackData: (&raw const state) as isize,
        ..Default::default()
    };
    // Hand off cancellation to the inner modal loop. Its callback handles
    // any concurrent request that arrived before the prompt became visible.
    cancel.0.dialog.clear();
    // SAFETY: Do not activate a nested prompt over a user-selected window.
    if cancel.is_cancelled() || unsafe { GetForegroundWindow() } != owner {
        return Ok(false);
    }
    let mut selected = IDNO;
    // SAFETY: All pointers (including the borrowed state) remain alive
    // throughout this synchronous call. Neither optional output is needed.
    let status = unsafe { show(&config, &mut selected, null_mut(), null_mut()) };
    cancel.0.dialog.clear();
    if status != 0 || !state.destroyed.get() {
        return Err(Error::Unavailable);
    }
    Ok(selected == IDYES && state.clicked.get() == Some(IDYES) && !cancel.is_cancelled())
}

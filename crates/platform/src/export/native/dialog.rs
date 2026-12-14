use super::{Destination, Error, SaveOwner, Scope, Selection, alive, file};
use crate::{
    Foreground,
    export::{Cancellation, png_name},
};
use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, ERROR_CANCELLED, HWND, S_FALSE},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            Ole::IOleWindow,
        },
        UI::Shell::{
            CDCS_ENABLEDVISIBLE, CDCS_INACTIVE, Common::COMDLG_FILTERSPEC, FDE_OVERWRITE_RESPONSE,
            FDE_SHAREVIOLATION_RESPONSE, FDEOR_ACCEPT, FDEOR_REFUSE, FDESVR_ACCEPT,
            FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS,
            FOS_NOTESTFILECREATE, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_SHAREAWARE,
            FOS_STRICTFILETYPES, FileSaveDialog, IFileDialog, IFileDialogCustomize,
            IFileDialogEvents, IFileDialogEvents_Impl, IFileSaveDialog, IShellItem,
            SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
        },
    },
    core::{GUID, HRESULT, Interface, PCWSTR, PWSTR, Ref, Result as ComResult, implement, w},
};
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{
        Controls::TDM_CLICK_BUTTON,
        WindowsAndMessaging::{GetWindowThreadProcessId, IDNO, PostMessageW, WM_CLOSE},
    },
};

mod confirm;

const NOTE: u32 = 100;
const USER_CANCELLED: HRESULT = HRESULT::from_win32(ERROR_CANCELLED.0);

#[derive(Clone, Copy)]
struct Surface {
    hwnd: isize,
    thread: u32,
    confirming: bool,
}

#[derive(Default)]
pub(crate) struct Dialog(Mutex<Option<Surface>>);

impl Dialog {
    fn register(&self, dialog: &IFileDialog) -> bool {
        // SAFETY: Query IOleWindow only on the dialog STA. Crossing threads
        // uses a checked numeric identity, never an apartment-bound interface.
        unsafe {
            if let Ok(surface) = dialog.cast::<IOleWindow>()
                && let Ok(window) = surface.GetWindow()
                && !window.0.is_null()
            {
                let mut active = self.0.lock().unwrap_or_else(|e| e.into_inner());
                if active.is_some_and(|view| view.confirming) {
                    return false;
                }
                *active = Some(Surface {
                    hwnd: window.0 as isize,
                    thread: GetCurrentThreadId(),
                    confirming: false,
                });
            }
        }
        true
    }

    fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    pub(crate) fn close(&self) {
        let entry = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(surface) = *entry else { return };
        let dialog = surface.hwnd as _;
        let mut pid = 0;
        // SAFETY: Validate the dedicated thread and process. Post only to
        // this dialog and its own possible overwrite prompt. Do not wait on
        // or re-activate the panel from a cancellation callback.
        unsafe {
            if GetWindowThreadProcessId(dialog, &mut pid) != surface.thread
                || pid != std::process::id()
            {
                return;
            }
            if surface.confirming {
                // The STA closes the file dialog only after the confirmation
                // has actually issued TDN_DESTROYED.
                PostMessageW(dialog, TDM_CLICK_BUTTON as u32, IDNO as usize, 0);
            } else {
                PostMessageW(dialog, WM_CLOSE, 0, 0);
            }
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Each successful STA initialization is balanced on its thread.
        unsafe { CoUninitialize() };
    }
}

struct Subscription<'a>(&'a IFileSaveDialog, u32);
impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        // SAFETY: The dialog and cookie belong to this STA.
        unsafe {
            let _ = self.0.Unadvise(self.1);
        }
    }
}

fn take(value: PWSTR) -> PathBuf {
    if value.is_null() {
        return PathBuf::new();
    }
    // SAFETY: Both callers transfer a shell-allocated, NUL-terminated string.
    unsafe {
        let owned = OsString::from_wide(value.as_wide());
        CoTaskMemFree(Some(value.0.cast()));
        owned.into()
    }
}

fn path(item: &IShellItem) -> ComResult<PathBuf> {
    // SAFETY: The native item is borrowed on the current STA.
    unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).map(take) }
}

type Approval = (PathBuf, Result<file::Stamp, Error>);

#[derive(Default)]
struct Decisions {
    overwrite: Mutex<Option<Approval>>,
    accepted: Mutex<Option<PathBuf>>,
}

#[implement(IFileDialogEvents)]
struct Events {
    decisions: Arc<Decisions>,
    root: Option<PathBuf>,
    cancel: Cancellation,
    chinese: bool,
}

impl Events_Impl {
    fn observe(&self, dialog: &IFileDialog) {
        if self.cancel.0.dialog.register(dialog) && self.cancel.is_cancelled() {
            // SAFETY: A shell callback on the dialog's own STA.
            unsafe {
                let _ = dialog.Close(USER_CANCELLED);
            }
        }
    }

    fn accepts(&self, dialog: &IFileDialog, result: &Path) -> ComResult<bool> {
        // SAFETY: The shell owns the dialog until this callback returns.
        unsafe {
            let typed = take(dialog.GetFileName()?);
            let scoped = self
                .root
                .as_deref()
                .is_none_or(|root| result.parent() == Some(root));
            if scoped && result.is_absolute() && png_name(result, false) && png_name(&typed, true) {
                return Ok(true);
            }
            let controls: IFileDialogCustomize = dialog.cast()?;
            let note = match (scoped, self.chinese) {
                (true, true) => w!("请使用 .png 扩展名。"),
                (true, false) => w!("Use the .png file extension."),
                (false, true) => w!("请选择本次测试目录。"),
                (false, false) => w!("Choose the current test directory."),
            };
            controls.SetControlLabel(NOTE, note)?;
            controls.SetControlState(NOTE, CDCS_ENABLEDVISIBLE)?;
        }
        Ok(false)
    }
}

impl IFileDialogEvents_Impl for Events_Impl {
    fn OnFileOk(&self, dialog: Ref<IFileDialog>) -> ComResult<()> {
        let dialog = dialog.ok()?;
        self.observe(dialog);
        // SAFETY: GetResult is valid during OnFileOk.
        let chosen = path(&unsafe { dialog.GetResult()? })?;
        if self.cancel.is_cancelled() || !self.accepts(dialog, &chosen)? {
            return Err(windows::core::Error::from_hresult(S_FALSE));
        }
        *self
            .decisions
            .accepted
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(chosen);
        Ok(())
    }

    fn OnOverwrite(
        &self,
        dialog: Ref<IFileDialog>,
        item: Ref<IShellItem>,
    ) -> ComResult<FDE_OVERWRITE_RESPONSE> {
        let dialog = dialog.ok()?;
        let existing = path(item.ok()?)?;
        if self.cancel.is_cancelled() || !self.accepts(dialog, &existing)? {
            return Ok(FDEOR_REFUSE);
        }
        let stamp = file::observe(&existing);
        let confirmed = confirm::ask(dialog, &existing, self.chinese, &self.cancel);
        self.observe(dialog);
        if self.cancel.is_cancelled() {
            return Ok(FDEOR_REFUSE);
        }
        match confirmed {
            Ok(true) => {}
            Ok(false) => return Ok(FDEOR_REFUSE),
            Err(_) => {
                // SAFETY: The prompt's modal loop has terminated. Fail closed
                // if the system cannot show a trustworthy confirmation.
                unsafe { dialog.Close(E_FAIL)? };
                return Ok(FDEOR_REFUSE);
            }
        }
        *self
            .decisions
            .overwrite
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some((existing, stamp));
        Ok(FDEOR_ACCEPT)
    }

    fn OnFolderChanging(&self, dialog: Ref<IFileDialog>, _: Ref<IShellItem>) -> ComResult<()> {
        self.observe(dialog.ok()?);
        Ok(())
    }
    fn OnFolderChange(&self, dialog: Ref<IFileDialog>) -> ComResult<()> {
        self.observe(dialog.ok()?);
        Ok(())
    }
    fn OnSelectionChange(&self, dialog: Ref<IFileDialog>) -> ComResult<()> {
        self.observe(dialog.ok()?);
        Ok(())
    }
    fn OnTypeChange(&self, _: Ref<IFileDialog>) -> ComResult<()> {
        Ok(())
    }
    fn OnShareViolation(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> ComResult<FDE_SHAREVIOLATION_RESPONSE> {
        // The final filesystem transaction independently requires a write-safe
        // destination. Surface its retryable error to the original panel.
        Ok(FDESVR_ACCEPT)
    }
}

fn configure(dialog: &IFileSaveDialog, scope: &Scope, chinese: bool) -> ComResult<()> {
    // SAFETY: All argument storage remains live for these synchronous calls.
    unsafe {
        let guid = if scope.directory.is_some() {
            GUID::from_u128(0x9f2a69af_16cb_469d_bfba_6eac7d42dc5c)
        } else {
            GUID::from_u128(0xa4974cc4_8ebc_4c39_a824_48cc4282c715)
        };
        dialog.SetClientGuid(&guid)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_OVERWRITEPROMPT
                | FOS_STRICTFILETYPES
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NOTESTFILECREATE
                | FOS_DONTADDTORECENT
                | FOS_NODEREFERENCELINKS
                | FOS_NOCHANGEDIR
                | FOS_SHAREAWARE,
        )?;
        dialog.SetTitle(if chinese {
            w!("另存为 PNG")
        } else {
            w!("Save as PNG")
        })?;
        dialog.SetOkButtonLabel(if chinese { w!("保存") } else { w!("Save") })?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: if chinese {
                w!("PNG 图像 (*.png)")
            } else {
                w!("PNG image (*.png)")
            },
            pszSpec: w!("*.png"),
        }])?;
        dialog.SetFileTypeIndex(1)?;
        dialog.SetDefaultExtension(w!("png"))?;
        dialog.SetFileName(w!("Lexift.png"))?;
        if let Some(folder) = &scope.directory {
            let value: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(value.as_ptr()), None)?;
            dialog.SetFolder(&item)?;
        }
        let controls: IFileDialogCustomize = dialog.cast()?;
        controls.AddText(NOTE, w!(""))?;
        controls.SetControlState(NOTE, CDCS_INACTIVE)?;
    }
    Ok(())
}

pub(super) fn choose(owner: SaveOwner, chinese: bool) -> Result<Option<Destination>, Error> {
    let check = || {
        if owner.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if !alive(&owner) || Foreground::capture() != Some(owner.panel) {
            return Err(Error::Stale);
        }
        Ok(())
    };
    check()?;
    let scope = Scope::new(&owner)?;
    let decisions = Arc::new(Decisions::default());
    let unavailable = |_| Error::Unavailable;
    // SAFETY: No COM object leaves this dedicated STA. Subscription and
    // dialog are dropped before Apartment, including error and cancel paths.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(unavailable)?;
        let _apartment = Apartment;
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).map_err(unavailable)?;
        configure(&dialog, &scope, chinese).map_err(unavailable)?;
        let events: IFileDialogEvents = Events {
            decisions: decisions.clone(),
            root: scope.directory.clone(),
            cancel: owner.cancel.clone(),
            chinese,
        }
        .into();
        let _subscription = Subscription(&dialog, dialog.Advise(&events).map_err(unavailable)?);
        check()?;
        let result = dialog.Show(Some(HWND(owner.panel.identity().0 as _)));
        owner.cancel.0.dialog.clear();
        if scope.directory.is_some() {
            let _ = dialog.ClearClientData();
        }
        if owner.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Err(error) = result {
            return if error.code() == USER_CANCELLED {
                Ok(None)
            } else {
                Err(Error::Unavailable)
            };
        }
        if !alive(&owner) {
            return Err(Error::Stale);
        }
        let chosen = path(&dialog.GetResult().map_err(unavailable)?).map_err(unavailable)?;
        if decisions
            .accepted
            .lock()
            .map_err(|_| Error::Unavailable)?
            .take()
            .as_ref()
            != Some(&chosen)
        {
            return Err(Error::Conflict);
        }
        let approval = decisions
            .overwrite
            .lock()
            .map_err(|_| Error::Unavailable)?
            .take();
        let approved = match approval {
            Some((path, stamp)) if path == chosen => Some(stamp?),
            _ => None,
        };
        let target = file::Target::new(chosen, approved)?;
        Ok(Some(Destination {
            file: Selection {
                owner,
                target,
                _scope: scope,
            },
        }))
    }
}

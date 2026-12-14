//! The built-in catalog pins the exact ONNX Runtime bytes. Its ABI remains
//! resident for the process lifetime, but individual sessions can retire.
use crate::{Error, Pack, Result, cancelled, files};
use ort::sys::{OrtEnv, OrtLoggingLevel, OrtStatusPtr};
use std::{
    ffi::{CStr, c_char, c_void},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::{Mutex, OnceLock, atomic::AtomicBool},
};
use windows_sys::Win32::{
    Foundation::{ERROR_DLL_NOT_FOUND, ERROR_MOD_NOT_FOUND, FreeLibrary, HMODULE},
    Storage::FileSystem::{FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW, VOLUME_NAME_DOS},
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};

static ROOT: OnceLock<PathBuf> = OnceLock::new();
static INIT: Mutex<()> = Mutex::new(());
static READY: OnceLock<()> = OnceLock::new();

pub(crate) fn loaded(root: &Path) -> bool {
    ROOT.get()
        .is_some_and(|p| p == root || root.canonicalize().is_ok_and(|v| v == *p))
}

struct Library(HMODULE);

/// ort rc.10 stores a pointer to its movable EnvironmentBuilder logger.
/// Use a stateless function with process lifetime instead, with no captures,
/// no path-bearing diagnostics and no retained Rust callback context.
unsafe extern "system" fn silent_environment(
    _: OrtLoggingLevel,
    name: *const c_char,
    out: *mut *mut OrtEnv,
) -> OrtStatusPtr {
    unsafe extern "system" fn discard(
        _: *mut c_void,
        _: OrtLoggingLevel,
        _: *const c_char,
        _: *const c_char,
        _: *const c_char,
        _: *const c_char,
    ) {
    }
    // SAFETY: Same CreateEnv arguments and ORT version. The stateless
    // callback is permanent. The table is published before environment init.
    unsafe {
        (ort::api().CreateEnvWithCustomLogger)(
            discard,
            null_mut(),
            OrtLoggingLevel::ORT_LOGGING_LEVEL_FATAL,
            name,
            out,
        )
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: Only uncommitted owned modules reach this destructor.
        unsafe { FreeLibrary(self.0) };
    }
}

fn bind(root: &Path, cancel: &AtomicBool) -> Result<()> {
    let m = Pack::Base.manifest();
    let entry = m.entry("onnxruntime.dll")?;
    let folder = root.join(&m.version);
    let _root = files::protect(root)?;
    let _folder = files::protect(&folder)?;
    let mut f = files::open(&folder.join(&entry.name))?;
    files::matches(&mut f, entry, cancel)?;
    cancelled(cancel)?;
    let mut path = vec![0u16; 32768];
    // SAFETY: File remains open with exclusive write/delete denial while the
    // exact validated module is loaded. Only system directories supply imports.
    unsafe {
        let length = GetFinalPathNameByHandleW(
            f.as_raw_handle(),
            path.as_mut_ptr(),
            path.len() as u32,
            FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
        );
        if length == 0 || length as usize >= path.len() {
            return Err(Error::Storage);
        }
        let module = LoadLibraryExW(path.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            if let Some(code) = std::io::Error::last_os_error().raw_os_error()
                && matches!(code as u32, ERROR_MOD_NOT_FOUND | ERROR_DLL_NOT_FOUND)
            {
                return Err(Error::MissingRuntime);
            }
            return Err(Error::Runtime);
        }
        let library = Library(module);
        type GetBase = unsafe extern "system" fn() -> *const ort::sys::OrtApiBase;
        let symbol =
            GetProcAddress(library.0, c"OrtGetApiBase".as_ptr().cast()).ok_or(Error::Runtime)?;
        // SAFETY: OrtGetApiBase's ABI is fixed by the pinned ORT headers.
        let get: GetBase = std::mem::transmute(symbol);
        let base = get().as_ref().ok_or(Error::Runtime)?;
        let version = (base.GetVersionString)();
        if version.is_null() || CStr::from_ptr(version).to_bytes() != m.runtime_version.as_bytes() {
            return Err(Error::Incompatible);
        }
        let api = (base.GetApi)(ort::sys::ORT_API_VERSION)
            .as_ref()
            .ok_or(Error::Incompatible)?;
        let mut api = *api;
        api.CreateEnv = silent_environment;
        if !ort::set_api(api) {
            return Err(Error::Incompatible);
        }
        // ort::set_api has process lifetime and cannot be unset.
        std::mem::forget(library);
    }
    ROOT.set(root.to_owned()).map_err(|_| Error::Runtime)
}

pub fn initialize(root: &Path, cancel: &AtomicBool) -> Result<()> {
    let _guard = INIT.lock().map_err(|_| Error::Runtime)?;
    cancelled(cancel)?;
    let root = root.canonicalize().map_err(files::io_error)?;
    if ROOT.get().is_none() {
        bind(&root, cancel)?;
    }
    if READY.get().is_none() {
        if !ort::init()
            .with_name("Lexift Next OCR")
            .with_telemetry(false)
            .commit()
            .map_err(|_| Error::Runtime)?
        {
            return Err(Error::Runtime);
        }
        READY.set(()).map_err(|_| Error::Runtime)?;
    }
    Ok(())
}

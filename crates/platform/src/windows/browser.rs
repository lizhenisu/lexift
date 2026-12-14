//! Hand a fixed HTTPS target to the registered browser, without a command
//! interpreter, extra parameters, shell error dialogs or a retained process.

use std::{
    io::{Error, Result},
    ptr::null,
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        },
        UI::{
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::w,
};

pub(crate) fn open_link(link: crate::ProjectLink) -> Result<()> {
    let url = link.url();
    match launch(url) {
        Err(error) if error.raw_os_error() == Some(RPC_E_CHANGED_MODE) => {
            // A host worker may already be in a multithreaded apartment.
            // Use one short-lived STA in that case, joined before returning.
            thread::Builder::new()
                .name("lexift-link".into())
                .spawn(move || launch(url))?
                .join()
                .map_err(|_| Error::other("browser launcher failed"))?
        }
        result => result,
    }
}

fn launch(url: &'static str) -> Result<()> {
    let target: Vec<_> = url.encode_utf16().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: target.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: The verb and target remain valid through synchronous handoff.
    // Every successful COM initialization (including S_FALSE) is balanced
    // on this same thread. A failure never invokes a browser.
    unsafe {
        let flags = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
        let hr = CoInitializeEx(null(), flags);
        if hr < 0 {
            return Err(Error::from_raw_os_error(hr));
        }
        let result = super::check(ShellExecuteExW(&mut info));
        CoUninitialize();
        result
    }
}

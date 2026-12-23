//! Only a production profile can subscribe to the system clipboard.
use super::{pump::Source, read::Observer};
use crate::{Error, Result, gate::Gate};
use lexift_history::EventOrder;
use lexift_platform::clipboard;
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::HWND,
    System::DataExchange::{
        AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener,
    },
    UI::WindowsAndMessaging::{GetWindowThreadProcessId, WM_CLIPBOARDUPDATE},
};

fn owner_of(sequence: u32) -> Option<u32> {
    super::read::stable_owner(sequence, clipboard::version, || {
        let mut pid = 0;
        // SAFETY: Read only the scalar owner identity. The HWND never
        // leaves this function and an unavailable owner grants nothing.
        unsafe {
            let hwnd = GetClipboardOwner();
            if hwnd.is_null()
                || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                || GetClipboardOwner() != hwnd
            {
                return None;
            }
        }
        Some(pid)
    })
}

pub(crate) fn current_owner() -> Option<(u32, Option<u32>)> {
    let sequence = clipboard::version()?;
    Some((sequence, owner_of(sequence)))
}

#[derive(Default)]
pub(super) struct Clipboard(Observer);
impl Source for Clipboard {
    const UPDATE: u32 = WM_CLIPBOARDUPDATE;
    fn register(&mut self, hwnd: HWND) -> Result<()> {
        // SAFETY: The pump created this message-only window on this thread.
        if unsafe { AddClipboardFormatListener(hwnd) } == 0 {
            Err(Error::Monitoring)
        } else {
            Ok(())
        }
    }
    fn unregister(&mut self, hwnd: HWND) {
        // SAFETY: This registration still owns its live window.
        unsafe {
            RemoveClipboardFormatListener(hwnd);
        }
    }
    fn read(
        &mut self,
        gate: &Gate,
        epoch: u64,
        request: Option<(EventOrder, Instant)>,
    ) -> Result<()> {
        self.0.read_at(
            gate,
            epoch,
            request,
            clipboard::version,
            owner_of,
            clipboard::history_text,
        )
    }
}

use crate::{Error, Result, gate::Gate};
use lexift_history::clipboard::MAX_ENTRY_BYTES;
use lexift_platform::clipboard;
use std::{
    ptr::{null, null_mut},
    sync::{Arc, mpsc},
    thread,
};
use windows_sys::{
    Win32::{
        System::{
            DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

pub(crate) struct Watch {
    owner: u32,
    task: Option<thread::JoinHandle<()>>,
}

fn sample(gate: &Gate, last: &mut Option<u32>) {
    let Some(epoch) = gate.receiving_epoch() else {
        return;
    };
    let Some(seq) = clipboard::version() else {
        return;
    };
    if clipboard::version_matches(seq, *last) || gate.receiving_epoch() != Some(epoch) {
        return;
    }
    let status = match clipboard::history_text(seq, MAX_ENTRY_BYTES) {
        Ok(Some(text)) => gate.deliver(epoch, seq, text),
        Ok(None) | Err(clipboard::Error::Sensitive | clipboard::Error::Changed) => Ok(()),
        Err(clipboard::Error::TooLarge) => Err(Error::TooLarge),
        Err(_) => Err(Error::Monitoring),
    };
    match status {
        Ok(()) => *last = Some(seq),
        Err(error) => gate.report(epoch, error),
    }
}

impl Watch {
    pub fn start(gate: Arc<Gate>) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let task = thread::Builder::new()
            .name("Lexift history notifications".into())
            .spawn(move || {
                // SAFETY: A built-in window class is owned by this single thread,
                // has no client callbacks, and is destroyed before the thread exits.
                unsafe {
                    let hwnd = CreateWindowExW(
                        0,
                        w!("STATIC"),
                        null(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        null_mut(),
                        null_mut(),
                        null(),
                    );
                    if hwnd.is_null() {
                        return;
                    }
                    if AddClipboardFormatListener(hwnd) == 0 {
                        DestroyWindow(hwnd);
                        return;
                    }
                    if tx.send(GetCurrentThreadId()).is_ok() {
                        let mut last = None;
                        sample(&gate, &mut last);
                        let mut message = MSG::default();
                        while gate.receiving_epoch().is_some()
                            && GetMessageW(&mut message, null_mut(), 0, 0) > 0
                        {
                            if message.hwnd == hwnd && message.message == WM_CLIPBOARDUPDATE {
                                sample(&gate, &mut last);
                            } else {
                                DispatchMessageW(&message);
                            }
                        }
                    }
                    RemoveClipboardFormatListener(hwnd);
                    DestroyWindow(hwnd);
                }
            })
            .map_err(|_| Error::Monitoring)?;
        match rx.recv() {
            Ok(owner) => Ok(Self {
                owner,
                task: Some(task),
            }),
            Err(_) => {
                let _ = task.join();
                Err(Error::Monitoring)
            }
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            if !task.is_finished() {
                // SAFETY: The queue exists before thread ID publication and
                // the owning service has already revoked sample permission.
                unsafe {
                    PostThreadMessageW(self.owner, WM_QUIT, 0, 0);
                }
            }
            let _ = task.join();
        }
    }
}

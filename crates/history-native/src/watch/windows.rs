use super::read::Observer;
use crate::{Error, Result, gate::Gate};
use lexift_history::EventOrder;
use lexift_platform::clipboard;
use std::{
    ptr::{null, null_mut},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        System::{
            DataExchange::{
                AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener,
            },
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

pub(crate) struct Watch {
    owner: u32,
    task: Option<thread::JoinHandle<()>>,
    retry: Arc<Mutex<Option<Retry>>>,
}

const RETRY: u32 = WM_APP + 0x32;
struct Retry {
    id: EventOrder,
    deadline: Instant,
    reply: mpsc::SyncSender<Result<()>>,
}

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

fn sample(gate: &Gate, observer: &mut Observer) {
    let Some(epoch) = gate.receiving_epoch() else {
        return;
    };
    let prior = gate.retry(epoch);
    match observer.read_with_owner(
        gate,
        None,
        clipboard::version,
        owner_of,
        clipboard::history_text,
    ) {
        Err(error) if error != Error::Cancelled => gate.report(epoch, error),
        // Empty, protected or superseded data may resolve a previous error
        // without ever sending a text sample to the writer.
        _ if prior.is_some() && gate.retry(epoch).is_none() => gate.notify_monitor(epoch, None),
        _ => {}
    }
}

impl Watch {
    pub fn start(gate: Arc<Gate>) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let retry = Arc::new(Mutex::new(None::<Retry>));
        let pending = retry.clone();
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
                        let mut observer = Observer::default();
                        sample(&gate, &mut observer);
                        let mut message = MSG::default();
                        while gate.receiving_epoch().is_some()
                            && GetMessageW(&mut message, null_mut(), 0, 0) > 0
                        {
                            if message.hwnd == hwnd && message.message == WM_CLIPBOARDUPDATE {
                                sample(&gate, &mut observer);
                            } else if message.hwnd.is_null() && message.message == RETRY {
                                // A wakeup carries no authority or pointer. Take only a
                                // verified in-process request, once, outside the lock.
                                let request =
                                    pending.lock().unwrap_or_else(|e| e.into_inner()).take();
                                if let Some(request) = request {
                                    let result = observer.read_with_owner(
                                        &gate,
                                        Some((request.id, request.deadline)),
                                        clipboard::version,
                                        owner_of,
                                        clipboard::history_text,
                                    );
                                    let _ = request.reply.send(result);
                                }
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
                retry,
            }),
            Err(_) => {
                let _ = task.join();
                Err(Error::Monitoring)
            }
        }
    }

    /// Run the single retry on the observer rather than blocking the writer
    /// indefinitely on a third-party delayed renderer.
    pub fn retry(&self, id: EventOrder) -> Result<()> {
        if self.task.as_ref().is_none_or(|task| task.is_finished()) {
            return Err(Error::Monitoring);
        }
        let (reply, answer) = mpsc::sync_channel(1);
        let deadline = Instant::now() + Duration::from_secs(1);
        {
            let mut slot = self.retry.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_some() {
                return Err(Error::Busy);
            }
            *slot = Some(Retry {
                id,
                deadline,
                reply,
            });
        }
        // SAFETY: Signal the dedicated observer's queue with a payload-free
        // private message. The request itself stays in the bounded slot.
        let posted = unsafe { PostThreadMessageW(self.owner, RETRY, 0, 0) };
        if posted != 0
            && let Ok(result) = answer.recv_timeout(Duration::from_millis(1200))
        {
            return result;
        }
        self.retry.lock().unwrap_or_else(|e| e.into_inner()).take();
        Err(Error::ReadFailed(id))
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

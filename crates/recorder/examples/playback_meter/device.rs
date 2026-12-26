//! Windows application loopback constrained to *this* test process. There
//! is no path to a whole endpoint, microphone or caller-supplied target.
use crate::pulses::Meter;
use std::{
    mem::ManuallyDrop,
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::Audio::*,
        System::{
            Com::{BLOB, StructuredStorage::*},
            Threading::{CreateEventW, WaitForSingleObject},
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, IUnknown, Interface, Ref, implement},
};

type Check<T> = std::result::Result<T, &'static str>;
pub(super) fn native(stage: &'static str) -> impl FnOnce(windows::core::Error) -> &'static str {
    move |error| {
        eprintln!("audio-error {stage} {:08X}", error.code().0);
        stage
    }
}

pub(super) struct Event(pub(super) HANDLE);
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: This process owns this auto-reset event.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(SyncSender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(
        &self,
        _operation: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.try_send(());
        Ok(())
    }
}
fn open_self() -> Check<IAudioClient> {
    let mut request = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: std::process::id(),
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // A borrowed, typed activation blob. Never let PropVariantClear free it.
    let args = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: ptr::from_mut(&mut request).cast(),
                    },
                },
                ..Default::default()
            }),
        },
    });
    let (tx, rx) = sync_channel(1);
    let cb: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
    // SAFETY: The MTA owns all inputs and the callback remains alive until
    // notification. Windows retains its own reference while dispatching.
    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*args),
            &cb,
        )
    }
    .map_err(native("activation"))?;
    rx.recv_timeout(Duration::from_secs(6))
        .map_err(|_| "activation-timeout")?;
    let mut code = HRESULT(0);
    let mut result: Option<IUnknown> = None;
    // SAFETY: GetActivateResult is used once, after completion.
    unsafe { operation.GetActivateResult(&mut code, &mut result) }.map_err(native("interface"))?;
    code.ok().map_err(native("activate-status"))?;
    result
        .ok_or("null-interface")?
        .cast()
        .map_err(native("client"))
}

pub(super) fn pcm() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 2,
        nSamplesPerSec: 48000,
        nAvgBytesPerSec: 192000,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

pub(super) struct Started(pub(super) IAudioClient);
impl Drop for Started {
    fn drop(&mut self) {
        // SAFETY: The stream belongs to this MTA.
        unsafe {
            let _ = self.0.Stop();
        }
    }
}

fn listen(stop: &AtomicBool, ready: SyncSender<()>) -> Check<Meter> {
    let _runtime = lexift_media::codec::Runtime::start().map_err(|_| "mta")?;
    // SAFETY: Private, unnamed event and negotiated shared-mode PCM format.
    let event = Event(unsafe { CreateEventW(None, false, false, None) }.map_err(native("event"))?);
    let client = open_self()?;
    let format = pcm();
    let mut result = Meter::default();
    let silent = vec![[0i16; 2]; 48000];
    let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
        | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
    // SAFETY: This specific virtual process loopback client is the sole data source.
    let capture: IAudioCaptureClient = unsafe {
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &format, None)
            .map_err(native("init"))?;
        client.SetEventHandle(event.0).map_err(native("notify"))?;
        client.GetService().map_err(native("capture"))?
    };
    // SAFETY: Successful initialization and notification registration.
    unsafe { client.Start() }.map_err(native("start"))?;
    let _stream = Started(client);
    ready.send(()).map_err(|_| "start-interrupted")?;
    let deadline = Instant::now() + Duration::from_secs(635);
    while !stop.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err("listen-timeout");
        }
        // SAFETY: Event outlives both service and stream.
        match unsafe { WaitForSingleObject(event.0, 80) } {
            WAIT_TIMEOUT => continue,
            WAIT_OBJECT_0 => (),
            _ => return Err("audio-wait"),
        }
        for _ in 0..32 {
            // SAFETY: Packet queries and buffer ownership stay on this thread.
            if unsafe { capture.GetNextPacketSize() }.map_err(native("size"))? == 0 {
                break;
            }
            let (mut ptr, mut n, mut flags, mut qpc) = (ptr::null_mut(), 0, 0, 0);
            unsafe { capture.GetBuffer(&mut ptr, &mut n, &mut flags, None, Some(&mut qpc)) }
                .map_err(native("read"))?;
            if n == 0 {
                break;
            }
            let gap = flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0;
            let measured = if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 || n > 48000
            {
                Err("audio-timestamp")
            } else if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                result.packet(qpc, gap, &silent[..n as usize])
            } else if ptr.is_null() || !ptr.cast::<[i16; 2]>().is_aligned() {
                Err("unaligned-buffer")
            } else {
                // SAFETY: Initialized as two 16-bit samples per frame.
                // The temporary slice is fully consumed before releasing it.
                let data =
                    unsafe { std::slice::from_raw_parts(ptr.cast::<[i16; 2]>(), n as usize) };
                result.packet(qpc, gap, data)
            };
            // SAFETY: Release each successful nonempty packet exactly once.
            unsafe { capture.ReleaseBuffer(n) }.map_err(native("release"))?;
            measured?;
        }
    }
    if !result.complete() {
        return Err("unfinished-pulse");
    }
    Ok(result)
}

pub struct Watch {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<Check<Meter>>>,
}
impl Watch {
    pub fn start() -> Check<Self> {
        let (tx, rx) = sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let token = stop.clone();
        let worker = thread::Builder::new()
            .name("preview-self-loopback".into())
            .spawn(move || listen(&token, tx))
            .map_err(|_| "thread")?;
        let mut watch = Self {
            stop,
            worker: Some(worker),
        };
        if rx.recv_timeout(Duration::from_secs(9)).is_err() {
            watch.join()?;
            return Err("not-ready");
        }
        Ok(watch)
    }
    pub fn join(&mut self) -> Check<Meter> {
        self.stop.store(true, Ordering::Release);
        self.worker
            .take()
            .ok_or("retired")?
            .join()
            .map_err(|_| "meter-thread")?
    }
    pub fn running(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.join();
        }
    }
}

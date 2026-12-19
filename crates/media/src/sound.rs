//! Only the production path can open a render endpoint, on an explicit
//! unmuted Play request after the initial video frame has been presented.
//! The reader already owns the MTA and MF startup on this worker.
use crate::{Artifact, AudioMode, Error, Result, preview::View};
use std::{
    os::windows::ffi::OsStrExt,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{BSTR, Interface, implement},
};

#[implement(IMFMediaEngineNotify)]
struct Callback(SyncSender<u32>);
impl IMFMediaEngineNotify_Impl for Callback_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> windows::core::Result<()> {
        if [
            MF_MEDIA_ENGINE_EVENT_ERROR,
            MF_MEDIA_ENGINE_EVENT_CANPLAY,
            MF_MEDIA_ENGINE_EVENT_SEEKED,
            MF_MEDIA_ENGINE_EVENT_ENDED,
            MF_MEDIA_ENGINE_EVENT_TIMELINE_MARKER,
            MF_MEDIA_ENGINE_EVENT_PLAYING,
        ]
        .iter()
        .any(|k| k.0 as u32 == event)
        {
            let _ = self.0.try_send(event);
        }
        Ok(())
    }
}

fn failed(_: windows::core::Error) -> Error {
    Error::Audio
}

pub struct Sound {
    engine: IMFMediaEngine,
    events: Receiver<u32>,
    origin: f64,
    end: f64,
    speed: f64,
    ended: std::cell::Cell<bool>,
}

impl Drop for Sound {
    fn drop(&mut self) {
        // SAFETY: Stop playback before retiring its apartment-owned engine.
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.Shutdown();
        }
    }
}

impl Sound {
    pub fn start(source: &Artifact, view: View, cancel: &AtomicBool) -> Result<Option<Self>> {
        if !view.playing
            || view.muted
            || source.info().audio == AudioMode::Silent
            || view.edit.audio.gain() == 0.
        {
            return Ok(None);
        }
        crate::export::check(cancel)?;
        let fps = f64::from(source.info().video.frame_rate.get());
        let path: Vec<_> = source.path()?.as_os_str().encode_wide().collect();
        let url = BSTR::from_wide(&path);
        let (send, events) = sync_channel(16);
        // SAFETY: A private local MP4, audio stream only, no auto-play or
        // loop. Callback owns only a bounded sender, never the engine.
        unsafe {
            let callback: IMFMediaEngineNotify = Callback(send).into();
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 2).map_err(failed)?;
            let attrs = attrs.ok_or(Error::Audio)?;
            attrs
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &callback)
                .map_err(failed)?;
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(failed)?;
            let engine = factory
                .CreateInstance(MF_MEDIA_ENGINE_AUDIOONLY.0 as u32, &attrs)
                .map_err(failed)?;
            let sound = Self {
                engine,
                events,
                origin: view.index as f64 / fps,
                end: view.edit.range.end as f64 / fps,
                speed: view.edit.speed.multiplier(),
                ended: std::cell::Cell::new(false),
            };
            sound.engine.SetAutoPlay(false).map_err(failed)?;
            sound.engine.SetLoop(false).map_err(failed)?;
            sound
                .engine
                .SetVolume(f64::from(view.edit.audio.gain()))
                .map_err(failed)?;
            sound.engine.SetSource(&url).map_err(failed)?;
            sound.engine.Load().map_err(failed)?;
            sound.wait_for(MF_MEDIA_ENGINE_EVENT_CANPLAY, cancel)?;
            let extras: IMFMediaEngineEx = sound.engine.cast().map_err(failed)?;
            if view.index != 0 {
                extras
                    .SetCurrentTimeEx(sound.origin, MF_MEDIA_ENGINE_SEEK_MODE_NORMAL)
                    .map_err(failed)?;
                sound.wait_for(MF_MEDIA_ENGINE_EVENT_SEEKED, cancel)?;
            }
            sound.engine.SetPlaybackRate(sound.speed).map_err(failed)?;
            if view.edit.range.end < source.info().frames {
                extras.SetTimelineMarkerTimer(sound.end).map_err(failed)?;
            }
            crate::export::check(cancel)?;
            sound.engine.Play().map_err(failed)?;
            sound.wait_for(MF_MEDIA_ENGINE_EVENT_PLAYING, cancel)?;
            Ok(Some(sound))
        }
    }
    fn wait_for(&self, event: MF_MEDIA_ENGINE_EVENT, cancel: &AtomicBool) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(5);
        while !cancel.load(Ordering::Acquire) && Instant::now() < end {
            match self.events.recv_timeout(Duration::from_millis(20)) {
                Ok(v) if v == event.0 as u32 => return Ok(()),
                Ok(v) if v == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 => return Err(Error::Audio),
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Audio),
                _ => {}
            }
        }
        crate::export::check(cancel)?;
        Err(Error::Audio)
    }
    pub fn until_end(&self) -> Result<Option<Duration>> {
        let elapsed = self.elapsed()?;
        if self.ended.get() {
            return Ok(None);
        }
        let length = Duration::try_from_secs_f64((self.end - self.origin) / self.speed)
            .map_err(|_| Error::Audio)?;
        Ok(Some(
            length.saturating_sub(elapsed).max(Duration::from_millis(1)),
        ))
    }
    pub fn elapsed(&self) -> Result<Duration> {
        if self.ended.get() {
            return Ok(Duration::MAX);
        }
        let mut ended = false;
        while let Ok(event) = self.events.try_recv() {
            if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
                return Err(Error::Audio);
            }
            ended |= event == MF_MEDIA_ENGINE_EVENT_ENDED.0 as u32
                || event == MF_MEDIA_ENGINE_EVENT_TIMELINE_MARKER.0 as u32;
        }
        // SAFETY: Shared clock is queried only on the owning playback MTA.
        let position = unsafe { self.engine.GetCurrentTime() };
        if !position.is_finite() {
            return Err(Error::Audio);
        }
        if ended || position >= self.end {
            self.ended.set(true);
            unsafe { self.engine.Pause() }.map_err(failed)?;
            return Ok(Duration::MAX);
        }
        Duration::try_from_secs_f64((position - self.origin).max(0.) / self.speed)
            .map_err(|_| Error::Audio)
    }
}

//! One decoder, one replaceable request and one presentation token. Every
//! view is a complete snapshot, so coalescing a drag cannot lose a mute,
//! speed, range, or crop change. No clock runs while a paused frame is held.
use crate::{Artifact, DecodedFrame, Edit, Error, Result};
use std::sync::Arc;

#[cfg(all(windows, feature = "native-tests"))]
pub(crate) mod delay;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub request: u64,
    pub index: u64,
    pub edit: Edit,
    pub playing: bool,
    pub muted: bool,
}
impl View {
    pub fn initial(artifact: &Artifact) -> Self {
        Self {
            request: 1,
            index: 0,
            edit: artifact.edit(),
            playing: false,
            muted: false,
        }
    }
}

#[derive(Debug)]
pub enum PreviewNotice {
    Frame {
        request: u64,
        serial: u64,
        frame: DecodedFrame,
    },
    Presented {
        request: u64,
        index: u64,
        playing: bool,
    },
    Ended {
        request: u64,
        index: u64,
    },
    Failed {
        request: u64,
        error: Error,
    },
    Retired,
}
pub type PreviewListener = Arc<dyn Fn(PreviewNotice) + Send + Sync>;

#[cfg(windows)]
pub use worker::Preview;
#[cfg(not(windows))]
pub struct Preview(std::convert::Infallible);
#[cfg(not(windows))]
impl Preview {
    pub fn new(_: Artifact, _: PreviewListener) -> Result<Self> {
        Err(Error::Unsupported)
    }
    pub fn request(&self, _: View) -> Result<()> {
        match self.0 {}
    }
    pub fn presented(&self, _: u64) -> Result<()> {
        match self.0 {}
    }
    pub fn discard(&self, _: u64) -> Result<()> {
        match self.0 {}
    }
    pub fn close(&self) {
        match self.0 {}
    }
}

#[cfg(windows)]
mod worker {
    use super::*;
    use crate::{ArtifactInfo, FrameCrop, Range, reader::Reader};
    use std::{
        sync::{
            Condvar, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    struct InFlight {
        serial: u64,
        accepted: Option<bool>,
    }
    #[derive(Default)]
    struct State {
        desired: Option<(View, Arc<AtomicBool>)>,
        latest: u64,
        cancel: Option<Arc<AtomicBool>>,
        closed: bool,
        flight: Option<InFlight>,
        serial: u64,
    }

    #[derive(Default)]
    struct Shared {
        state: Mutex<State>,
        changed: Condvar,
    }
    pub struct Preview {
        info: ArtifactInfo,
        shared: Arc<Shared>,
    }
    impl Preview {
        pub fn new(artifact: Artifact, listener: PreviewListener) -> Result<Self> {
            let shared = Arc::new(Shared::default());
            let owner = shared.clone();
            let info = artifact.info();
            thread::Builder::new()
                .name("lexift-preview".into())
                .spawn(move || {
                    serve(&owner, &artifact, &listener);
                    drop(artifact);
                    listener(PreviewNotice::Retired)
                })?;
            Ok(Self { info, shared })
        }
        pub fn request(&self, view: View) -> Result<()> {
            self.info.validate(view.edit)?;
            if !(view.edit.range.start..view.edit.range.end).contains(&view.index) {
                return Err(Error::new("Preview position outside selection"));
            }
            let mut state = self.shared.state.lock().unwrap();
            if state.closed || view.request <= state.latest {
                return Err(Error::Stale);
            }
            state.latest = view.request;
            let cancel = Arc::new(AtomicBool::new(false));
            if let Some(old) = state.cancel.replace(cancel.clone()) {
                old.store(true, Ordering::Release);
            }
            state.desired = Some((view, cancel));
            self.shared.changed.notify_one();
            Ok(())
        }
        /// Acknowledge after actual presentation. Never acknowledge merely
        /// obtaining a frame from a background message channel.
        pub fn presented(&self, serial: u64) -> Result<()> {
            self.reply(serial, true)
        }
        /// Release an obsolete frame without issuing a Presented notice.
        pub fn discard(&self, serial: u64) -> Result<()> {
            self.reply(serial, false)
        }
        fn reply(&self, serial: u64, accepted: bool) -> Result<()> {
            let mut state = self.shared.state.lock().unwrap();
            if state.closed {
                return Err(Error::Stale);
            }
            let pending = state.flight.as_mut().ok_or(Error::Stale)?;
            if pending.serial != serial || pending.accepted.is_some() {
                return Err(Error::Stale);
            }
            pending.accepted = Some(accepted);
            self.shared.changed.notify_one();
            Ok(())
        }
        pub fn close(&self) {
            let mut state = self.shared.state.lock().unwrap();
            state.closed = true;
            state.desired = None;
            if let Some(active) = state.cancel.take() {
                active.store(true, Ordering::Release);
            }
            self.shared.changed.notify_all();
        }
    }
    impl Drop for Preview {
        fn drop(&mut self) {
            self.close()
        }
    }

    impl Shared {
        fn take(&self) -> Option<(View, Arc<AtomicBool>)> {
            let mut state = self.state.lock().unwrap();
            loop {
                if state.closed {
                    return None;
                }
                if state.flight.as_ref().is_some_and(|p| p.accepted.is_some()) {
                    state.flight = None
                }
                if state.flight.is_none()
                    && let Some(desired) = state.desired.take()
                {
                    return Some(desired);
                }
                state = self.changed.wait(state).unwrap();
            }
        }
        fn wait(&self, delay: Duration, cancel: &AtomicBool) -> Result<()> {
            let state = self.state.lock().unwrap();
            let _result = self
                .changed
                .wait_timeout_while(state, delay, |s| {
                    !s.closed && !cancel.load(Ordering::Acquire)
                })
                .unwrap();
            crate::export::check(cancel)
        }
        fn present(
            &self,
            view: View,
            frame: DecodedFrame,
            cancel: &AtomicBool,
            listener: &PreviewListener,
            clock: Option<&Clock>,
        ) -> Result<()> {
            let mut state = self.state.lock().unwrap();
            crate::export::check(cancel)?;
            state.serial = state.serial.checked_add(1).ok_or(Error::Stale)?;
            let serial = state.serial;
            state.flight = Some(InFlight {
                serial,
                accepted: None,
            });
            drop(state);
            listener(PreviewNotice::Frame {
                request: view.request,
                serial,
                frame,
            });
            let mut state = self.state.lock().unwrap();
            loop {
                crate::export::check(cancel)?;
                if let Some(answer) = state.flight.as_ref().and_then(|p| p.accepted) {
                    state.flight = None;
                    return if answer {
                        Ok(())
                    } else {
                        Err(Error::Cancelled)
                    };
                }
                // A minimized or saturated renderer can hold a presentation
                // ticket past the out point. The sound engine must still
                // honor that boundary. Never hold the command lock across
                // an MF call. Paused, silent and ended clips wait indefinitely.
                drop(state);
                let boundary = clock.map(Clock::wake_at_out_point).transpose()?.flatten();
                state = self.state.lock().unwrap();
                crate::export::check(cancel)?;
                if state.flight.as_ref().is_some_and(|p| p.accepted.is_some()) {
                    continue;
                }
                state = match boundary {
                    Some(delay) => self.changed.wait_timeout(state, delay).unwrap().0,
                    None => self.changed.wait(state).unwrap(),
                };
            }
        }
    }

    fn serve(shared: &Shared, artifact: &Artifact, listener: &PreviewListener) {
        let mut source = None;
        while let Some((view, cancel)) = shared.take() {
            let outcome = (|| {
                if source.is_none() {
                    source = Some(Reader::open(artifact.path()?, artifact.info())?)
                }
                let reader = source.as_mut().unwrap();
                render(shared, artifact, listener, reader, view, &cancel)
            })();
            if let Err(error) = outcome
                && error != Error::Cancelled
                && !cancel.load(Ordering::Acquire)
            {
                source = None;
                listener(PreviewNotice::Failed {
                    request: view.request,
                    error,
                });
            }
        }
    }

    struct Clock {
        started: Instant,
        #[cfg(not(feature = "native-tests"))]
        sound: Option<crate::sound::Sound>,
    }
    impl Clock {
        fn wake_at_out_point(&self) -> Result<Option<Duration>> {
            #[cfg(not(feature = "native-tests"))]
            if let Some(sound) = &self.sound {
                return sound.until_end();
            }
            Ok(None)
        }
        fn start(artifact: &Artifact, view: View, cancel: &AtomicBool) -> Result<Self> {
            #[cfg(feature = "native-tests")]
            let _ = (artifact, view, cancel);
            #[cfg(not(feature = "native-tests"))]
            let sound = crate::sound::Sound::start(artifact, view, cancel)?;
            Ok(Self {
                started: Instant::now(),
                #[cfg(not(feature = "native-tests"))]
                sound,
            })
        }
        fn elapsed(&self) -> Result<Duration> {
            #[cfg(not(feature = "native-tests"))]
            if let Some(sound) = &self.sound {
                return sound.elapsed();
            }
            Ok(self.started.elapsed())
        }
        fn until(&self, shared: &Shared, target: Duration, cancel: &AtomicBool) -> Result<()> {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let remaining = target.saturating_sub(self.elapsed()?);
                if remaining <= Duration::from_micros(500) {
                    return Ok(());
                }
                if Instant::now() > deadline {
                    return Err(Error::Audio);
                }
                shared.wait(remaining.min(Duration::from_millis(45)), cancel)?;
            }
        }
    }
    fn render(
        shared: &Shared,
        artifact: &Artifact,
        listener: &PreviewListener,
        reader: &mut Reader,
        view: View,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let info = artifact.info();
        let crop = view
            .edit
            .crop
            .unwrap_or(FrameCrop::full(info.width, info.height));
        let active = Range {
            start: view.index,
            end: view.edit.range.end,
        };
        let count = view.edit.speed.output_frames(active.len());
        let fps = info.video.frame_rate.get();
        let mut clock: Option<Clock> = None;
        let mut output = 0;
        loop {
            let index = view
                .edit
                .speed
                .source_frame(active, output)
                .ok_or(Error::Decode)?;
            let frame = reader.read(index, crop, cancel)?;
            #[cfg(feature = "native-tests")]
            if output == 0
                && let Some(source) = artifact.preview_fixture.as_deref()
            {
                source.before_first_frame(artifact, view, cancel, |d| shared.wait(d, cancel))?;
            }
            if let Some(ref time) = clock {
                time.until(shared, Range::time(output, fps), cancel)?;
            }
            shared.present(view, frame, cancel, listener, clock.as_ref())?;
            listener(PreviewNotice::Presented {
                request: view.request,
                index,
                playing: view.playing,
            });
            if !view.playing {
                return Ok(());
            }
            if clock.is_none() {
                clock = Some(Clock::start(artifact, view, cancel)?)
            }
            let time = clock.as_ref().unwrap();
            if output + 1 == count {
                time.until(shared, Range::time(count, fps), cancel)?;
                #[cfg(not(feature = "native-tests"))]
                drop(clock);
                listener(PreviewNotice::Ended {
                    request: view.request,
                    index,
                });
                return Ok(());
            }
            let elapsed = time.elapsed()?.as_nanos() * u128::from(fps) / 1_000_000_000;
            output = (output + 1)
                .max(u64::try_from(elapsed).unwrap_or(u64::MAX))
                .min(count - 1);
        }
    }
}

//! WinRT voices are installed Microsoft speech packs. Explicitly select
//! one by language for every job. Never set a system or account preference.
use super::{Bus, Failure, Outcome, Signal, SpeechState, Token};
use crate::speech::policy::rank;
use windows::{
    Media::SpeechSynthesis::{SpeechSynthesisStream, SpeechSynthesizer},
    core::{HSTRING, RuntimeType},
};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

pub(super) struct Voice(SpeechSynthesizer);
impl Drop for Voice {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
impl Voice {
    pub fn select(language: &str) -> Outcome<Self> {
        let voices = SpeechSynthesizer::AllVoices().map_err(|_| Failure::Unavailable)?;
        let count = voices.Size().map_err(|_| Failure::Unavailable)?;
        let mut best = None;
        for i in 0..count {
            let item = voices.GetAt(i).map_err(|_| Failure::Unavailable)?;
            let tag = item
                .Language()
                .map_err(|_| Failure::Unavailable)?
                .to_string_lossy();
            if let Some(score) = rank(language, &tag)
                && best.as_ref().is_none_or(|(prior, _)| score < *prior)
            {
                best = Some((score, item));
                if score == 0 {
                    break;
                }
            }
        }
        let (_, selected) = best.ok_or(Failure::NoVoice)?;
        let voice = Self(SpeechSynthesizer::new().map_err(|_| Failure::Unavailable)?);
        voice.0.SetVoice(&selected).map_err(|_| Failure::NoVoice)?;
        let actual = voice
            .0
            .Voice()
            .and_then(|v| v.Language())
            .map_err(|_| Failure::NoVoice)?;
        rank(language, &actual.to_string_lossy()).ok_or(Failure::NoVoice)?;
        Ok(voice)
    }

    pub fn play(&self, text: &str, bus: &Bus, t: Token, first: bool) -> Outcome<()> {
        let synthesis = self
            .0
            .SynthesizeTextToStreamAsync(&HSTRING::from(text))
            .map_err(|_| Failure::Synthesis)?;
        let stream = complete(synthesis, bus, t)?;
        let result = consume(&stream, bus, t, first);
        let _ = stream.Close();
        result
    }
}

fn complete<T: RuntimeType + 'static>(
    operation: IAsyncOperation<T>,
    bus: &Bus,
    t: Token,
) -> Outcome<T> {
    let finished = Signal::new().map_err(|_| Failure::Unavailable)?;
    let notify = finished.clone();
    let handler = AsyncOperationCompletedHandler::<T>::new(move |_, _| {
        notify.fire();
        Ok(())
    });
    let result = operation
        .SetCompleted(&handler)
        .map_err(|_| Failure::Synthesis)
        .and_then(|_| bus.wait(t, finished.raw()))
        .and_then(|_| operation.GetResults().map_err(|_| Failure::Synthesis));
    if result.is_err() {
        let _ = operation.Cancel();
    }
    let _ = operation.Close();
    result
}

#[cfg(not(feature = "native-tests"))]
fn consume(stream: &SpeechSynthesisStream, bus: &Bus, t: Token, first: bool) -> Outcome<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use windows::{
        Foundation::TypedEventHandler,
        Media::{
            Core::MediaSource,
            Playback::{MediaPlayer, MediaPlayerFailedEventArgs},
        },
        core::IInspectable,
    };

    let source = MediaSource::CreateFromStream(
        stream,
        &stream.ContentType().map_err(|_| Failure::Synthesis)?,
    )
    .map_err(|_| Failure::Playback)?;
    let player = MediaPlayer::new().map_err(|_| Failure::Playback)?;
    let run = || {
        let gate = Signal::new().map_err(|_| Failure::Unavailable)?;
        let error = Arc::new(AtomicBool::new(false));
        let done = gate.clone();
        let fail = gate.clone();
        let failed = error.clone();
        // Callbacks own only the completion event and a failure bit. No
        // controller, document, media source or GPUI window is retained.
        let ended = TypedEventHandler::<MediaPlayer, IInspectable>::new(move |_, _| {
            done.fire();
            Ok(())
        });
        let failure =
            TypedEventHandler::<MediaPlayer, MediaPlayerFailedEventArgs>::new(move |_, _| {
                failed.store(true, Ordering::Release);
                fail.fire();
                Ok(())
            });
        let token = player.MediaEnded(&ended).map_err(|_| Failure::Playback)?;
        let fail_token = player
            .MediaFailed(&failure)
            .map_err(|_| Failure::Playback)?;
        let play = || {
            player
                .CommandManager()
                .and_then(|manager| manager.SetIsEnabled(false))
                .map_err(|_| Failure::Playback)?;
            player.SetAutoPlay(false).map_err(|_| Failure::Playback)?;
            player.SetSource(&source).map_err(|_| Failure::Playback)?;
            bus.check(t)?;
            player.Play().map_err(|_| Failure::Playback)?;
            if first {
                bus.publish(t, SpeechState::Speaking);
            }
            bus.wait(t, gate.raw())?;
            if error.load(Ordering::Acquire) {
                return Err(Failure::Playback);
            }
            Ok(())
        };
        let result = play();
        let _ = player.Pause();
        let _ = player.RemoveMediaEnded(token);
        let _ = player.RemoveMediaFailed(fail_token);
        result
    };
    let result = run();
    let _ = player.Close();
    let _ = source.Close();
    result
}

/// In native-tests there is no compiled WinRT playback branch. Independently
/// inspect the actual PCM frame bytes without creating any audio output.
#[cfg(feature = "native-tests")]
fn consume(stream: &SpeechSynthesisStream, bus: &Bus, t: Token, first: bool) -> Outcome<()> {
    use windows::Storage::Streams::DataReader;
    let n = stream.Size().map_err(|_| Failure::Synthesis)?;
    if n == 0 || n > 64 * 1024 * 1024 {
        return Err(Failure::Synthesis);
    }
    let input = stream.GetInputStreamAt(0).map_err(|_| Failure::Synthesis)?;
    let reader = DataReader::CreateDataReader(&input).map_err(|_| Failure::Synthesis)?;
    let loaded = reader.LoadAsync(n as u32).map_err(|_| Failure::Synthesis)?;
    if complete(loaded, bus, t)? != n as u32 {
        return Err(Failure::Synthesis);
    }
    let mut bytes = zeroize::Zeroizing::new(vec![0; n as usize]);
    reader
        .ReadBytes(&mut bytes)
        .map_err(|_| Failure::Synthesis)?;
    let _ = reader.Close();
    bus.verified.runtime(&bytes)?;
    if first {
        bus.publish(t, SpeechState::Speaking);
    }
    Ok(())
}

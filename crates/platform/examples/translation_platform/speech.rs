use super::{Checked, require, wait};
use lexift_platform::{Speech, SpeechError, SpeechEvent, SpeechSide, SpeechState};

fn observed(speech: &Speech, id: u64) -> Checked<SpeechState> {
    let event = wait(speech.events().recv())?.map_err(|_| "events-closed")?;
    require(
        matches!(event, SpeechEvent{ request,side:SpeechSide::Source,session:71,.. } if request==id),
        "speech-token",
    )?;
    Ok(event.state)
}

fn next(speech: &Speech, lang: &str, text: &str) -> Checked<u64> {
    speech
        .speak(71, SpeechSide::Source, lang, text)
        .map_err(|_| "speech-command")
}

pub fn run() -> Checked<()> {
    let mut available = false;
    for desktop in [false, true] {
        let mode = if desktop { "sapi" } else { "auto" };
        let speaker = if desktop {
            Speech::start_desktop_for_test()
        } else {
            Speech::start()
        }
        .map_err(|_| "speech-init")?;
        let unknown = next(&speaker, "zz-ZZ", "Synthetic test.")?;
        require(
            observed(&speaker, unknown)? == SpeechState::Failed(SpeechError::NoVoice),
            "missing-language",
        )?;
        require(
            speaker.verified_samples_for_test() == (0, 0),
            "unexpected-language-output",
        )?;
        println!("passed {mode} missing-language");
        let mut first = None;
        for (tag, sample) in [("en-US", "One. Two. Three."), ("zh-CN", "一，二，三。")] {
            let prior = speaker.verified_samples_for_test();
            let id = next(&speaker, tag, sample)?;
            speaker.stop(70);
            match observed(&speaker, id)? {
                SpeechState::Failed(SpeechError::NoVoice) => {
                    println!("unavailable {mode} {tag}");
                    continue;
                }
                SpeechState::Speaking => {}
                SpeechState::Failed(SpeechError::Unavailable) => return Err("speech-engine"),
                SpeechState::Failed(SpeechError::Synthesis) => return Err("speech-synthesis"),
                _ => return Err("speech-state"),
            }
            require(
                observed(&speaker, id)? == SpeechState::Stopped,
                "speech-end",
            )?;
            let current = speaker.verified_samples_for_test();
            let winrt = current.0 - prior.0;
            let sapi = current.1 - prior.1;
            require(
                (winrt > 0) ^ (sapi > 0) && (!desktop || winrt == 0),
                "unverified-audio",
            )?;
            println!("passed {mode} {tag} winrt={winrt} sapi={sapi}");
            first.get_or_insert((tag, sample));
            available = true;
        }
        if let Some((lang, sample)) = first {
            let id = next(&speaker, lang, &sample.repeat(512))?;
            require(
                observed(&speaker, id)? == SpeechState::Speaking,
                "cancel-start",
            )?;
            speaker.stop(71);
            require(
                observed(&speaker, id)? == SpeechState::Stopped,
                "cancel-finish",
            )?;
            println!("passed {mode} cancellation");
        }
        speaker.shutdown();
        require(speaker.events().is_closed(), "leaked-speech-events")?;
    }
    require(available, "no-installed-test-language")
}

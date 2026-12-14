//! Compatibility for installed desktop voices missing from WinRT. Never
//! reuse an earlier voice or read text as XML. Language matching is required.
use super::{Bus, Failure, Outcome, SpeechState, Token};
use windows::{
    Win32::{
        Media::Speech::{
            ISpObjectToken, ISpVoice, ISpeechObjectToken, ISpeechVoice, SPF_ASYNC, SPF_IS_NOT_XML,
            SPF_PURGEBEFORESPEAK, SPVOICESTATUS, SpVoice,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{BSTR, IUnknown, Interface, PCWSTR},
};
use windows_sys::Win32::Globalization::{LCIDToLocaleName, LocaleNameToLCID};
use zeroize::Zeroizing;

pub(super) struct Voice(ISpVoice);
impl Voice {
    pub fn select(lang: &str) -> Outcome<Self> {
        let name: Vec<_> = lang.encode_utf16().chain([0]).collect();
        // SAFETY: The locale is a validated, terminated language tag. The
        // result is used only as a Voice token filter, never a global default.
        let id = unsafe { LocaleNameToLCID(name.as_ptr(), 0) };
        let lcid = id & 0xffff;
        if matches!(lcid, 0 | 0x1000 | 0x0c00 | 0x1400) {
            return Err(Failure::NoVoice);
        }
        let mut locale = [0u16; 85];
        // SAFETY: LCIDToLocaleName writes at most the declared buffer length.
        let length = unsafe { LCIDToLocaleName(id, locale.as_mut_ptr(), locale.len() as i32, 0) };
        if length < 2
            || crate::speech::policy::rank(
                lang,
                &String::from_utf16_lossy(&locale[..length as usize - 1]),
            )
            .is_none()
        {
            return Err(Failure::NoVoice);
        }
        // SAFETY: All COM objects live and die on the speech apartment.
        unsafe {
            let voice: ISpVoice =
                CoCreateInstance(&SpVoice, None::<&IUnknown>, CLSCTX_INPROC_SERVER)
                    .map_err(|_| Failure::Unavailable)?;
            let automation = voice
                .cast::<ISpeechVoice>()
                .map_err(|_| Failure::Unavailable)?;
            let required = BSTR::from(format!("Language={lcid:x}"));
            let choices = automation
                .GetVoices(&required, &BSTR::new())
                .map_err(|_| Failure::Unavailable)?;
            if choices.Count().map_err(|_| Failure::Unavailable)? <= 0 {
                return Err(Failure::NoVoice);
            }
            let token = choices
                .Item(0)
                .and_then(|v| v.cast::<ISpObjectToken>())
                .map_err(|_| Failure::NoVoice)?;
            voice.SetVoice(&token).map_err(|_| Failure::NoVoice)?;
            let actual = voice
                .GetVoice()
                .and_then(|v| v.cast::<ISpeechObjectToken>())
                .and_then(|v| v.GetAttribute(&BSTR::from("Language")))
                .map_err(|_| Failure::NoVoice)?;
            if !actual
                .to_string()
                .split(';')
                .any(|v| u32::from_str_radix(v.trim(), 16) == Ok(lcid))
            {
                return Err(Failure::NoVoice);
            }
            Ok(Self(voice))
        }
    }
    pub fn play(&self, text: &str, bus: &Bus, t: Token, first: bool) -> Outcome<()> {
        // All diagnostic builds must establish a memory sink BEFORE Speak.
        // If that cannot be done, fail without a default audio fallback.
        #[cfg(feature = "native-tests")]
        let sink = super::verification::memory_output(&self.0)?;
        let wide = Zeroizing::new(text.encode_utf16().chain([0]).collect::<Vec<_>>());
        let flags = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0 | SPF_PURGEBEFORESPEAK.0) as u32;
        bus.check(t)?;
        // SAFETY: The text is valid UTF-16 and NUL terminated. Its buffer
        // and the borrowed completion event stay live through completion.
        unsafe {
            self.0
                .Speak(PCWSTR(wide.as_ptr()), flags, None)
                .map_err(|_| Failure::Playback)?;
            let completion = self.0.SpeakCompleteEvent();
            if first {
                bus.publish(t, SpeechState::Speaking);
            }
            if let Err(e) = bus.wait(t, completion.0) {
                let _ = self.0.Speak(
                    PCWSTR::null(),
                    (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32,
                    None,
                );
                return Err(e);
            }
            let mut status = SPVOICESTATUS::default();
            self.0
                .GetStatus(&mut status, std::ptr::null_mut())
                .map_err(|_| Failure::Synthesis)?;
            status.hrLastResult.ok().map_err(|_| Failure::Synthesis)?;
        }
        #[cfg(feature = "native-tests")]
        bus.verified.desktop_stream(&sink)?;
        Ok(())
    }
}

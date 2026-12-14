//! Local speech. Callers keep one shared controller, identify each window
//! session and accept only events matching the request returned by speak().
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpeechSide {
    Source,
    Translation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SpeechError {
    InvalidText,
    InvalidLanguage,
    TooLarge,
    NoVoice,
    Unavailable,
    Synthesis,
    Playback,
    Busy,
}

impl std::error::Error for SpeechError {}
impl fmt::Display for SpeechError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidText => "empty or invalid speech text",
            Self::InvalidLanguage => "invalid speech language",
            Self::TooLarge => "speech input exceeds the limit",
            Self::NoVoice => "no installed voice for the requested language",
            Self::Unavailable => "local speech unavailable",
            Self::Synthesis => "local synthesis failed",
            Self::Playback => "local playback failed",
            Self::Busy => "local speech busy",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpeechState {
    Speaking,
    Stopped,
    Failed(SpeechError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeechEvent {
    pub session: u64,
    pub side: SpeechSide,
    pub request: u64,
    pub state: SpeechState,
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Speech;

#[cfg(not(windows))]
#[derive(Clone)]
pub struct Speech(std::convert::Infallible);
#[cfg(not(windows))]
impl Speech {
    pub fn start() -> std::io::Result<Self> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    pub fn speak(&self, _: u64, _: SpeechSide, _: &str, _: &str) -> Result<u64, SpeechError> {
        match self.0 {}
    }
    pub fn events(&self) -> async_channel::Receiver<SpeechEvent> {
        match self.0 {}
    }
    pub fn stop(&self, _: u64) {
        match self.0 {}
    }
    pub fn shutdown(&self) {
        match self.0 {}
    }
}

#[cfg(any(windows, test))]
mod policy {
    use super::*;
    use zeroize::Zeroizing;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) struct Token {
        pub session: u64,
        pub side: SpeechSide,
        pub request: u64,
    }
    impl Token {
        pub fn event(self, state: SpeechState) -> SpeechEvent {
            SpeechEvent {
                session: self.session,
                side: self.side,
                request: self.request,
                state,
            }
        }
    }
    pub(super) struct Job {
        pub token: Token,
        pub text: Zeroizing<String>,
        pub language: String,
    }

    pub(super) fn language(input: &str) -> Result<String, SpeechError> {
        if input.len() > 63 {
            return Err(SpeechError::InvalidLanguage);
        }
        let lower = input.to_ascii_lowercase();
        let mut parts = lower.split('-');
        let first = parts.next().unwrap_or_default();
        if !(2..=3).contains(&first.len())
            || !first.bytes().all(|c| c.is_ascii_alphabetic())
            || parts.any(|p| {
                !(1..=8).contains(&p.len()) || !p.bytes().all(|c| c.is_ascii_alphanumeric())
            })
        {
            return Err(SpeechError::InvalidLanguage);
        }
        Ok(match lower.as_str() {
            "zh-hans" | "zh-hans-cn" => "zh-cn".into(),
            "zh-hant" | "zh-hant-tw" => "zh-tw".into(),
            "zh-hant-hk" => "zh-hk".into(),
            _ => lower,
        })
    }

    pub(super) fn rank(requested: &str, available: &str) -> Option<u8> {
        let tag = language(available).ok()?;
        if tag == requested {
            return Some(0);
        }
        // Never substitute a different requested script or country.
        if requested.contains('-') || tag.split('-').next() != Some(requested) {
            return None;
        }
        Some(
            if matches!(
                tag.as_str(),
                "en-us" | "zh-cn" | "pt-br" | "es-es" | "fr-fr" | "de-de" | "ja-jp" | "ko-kr"
            ) {
                1
            } else {
                2
            },
        )
    }

    /// One queued job replaces the previous draft. It cannot accumulate a
    /// collection of source documents between utterances.
    #[derive(Default)]
    pub(super) struct Mailbox {
        pub desired: Option<Token>,
        pub next: Option<Job>,
        pub closed: bool,
        counter: u64,
    }

    impl Mailbox {
        pub fn put(
            &mut self,
            session: u64,
            side: SpeechSide,
            lang: &str,
            text: &str,
        ) -> Result<(u64, Option<Token>), SpeechError> {
            if self.closed {
                return Err(SpeechError::Unavailable);
            }
            if text.len() > 8 * 1024 * 1024 {
                return Err(SpeechError::TooLarge);
            }
            if text.trim().is_empty() || text.contains('\0') {
                return Err(SpeechError::InvalidText);
            }
            let language = language(lang)?;
            self.counter = self.counter.checked_add(1).ok_or(SpeechError::Busy)?;
            let token = Token {
                session,
                side,
                request: self.counter,
            };
            let old = self.next.replace(Job {
                token,
                text: Zeroizing::new(text.to_owned()),
                language,
            });
            self.desired = Some(token);
            Ok((token.request, old.map(|x| x.token)))
        }
        pub fn stop(&mut self, session: u64) -> Option<Token> {
            if self.desired.is_some_and(|t| t.session == session) {
                self.desired = None;
                return self.next.take().map(|x| x.token);
            }
            None
        }
    }

    /// Bound each audio buffer. Prefer sentence breaks and never split a
    /// scalar or omit punctuation, whitespace, or a final fragment.
    pub(super) fn segment(text: &str) -> (&str, &str) {
        let mut natural = 0;
        let mut count = 0;
        for (i, c) in text.char_indices() {
            if count + c.len_utf16() > 512 {
                return text.split_at(if natural > 0 { natural } else { i });
            }
            count += c.len_utf16();
            if count >= 200
                && (c.is_whitespace()
                    || matches!(c, '。' | '！' | '？' | '，' | '.' | '!' | '?' | ','))
            {
                natural = i + c.len_utf8();
            }
        }
        (text, "")
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn explicit_language_never_inherits_an_unrelated_voice() {
            assert_eq!(rank("zh-tw", "zh-Hant-TW"), Some(0));
            assert_eq!(rank("zh-cn", "zh-TW"), None);
            assert_eq!(rank("en-gb", "en-US"), None);
            assert_eq!(rank("en", "en-US"), Some(1));
            assert_eq!(rank("en", "en-AU"), Some(2));
            assert_eq!(rank("fr", "de-DE"), None);
            for invalid in ["auto", "--", "en-US;", "en--us", "e", "zh 中文", "fr\0"] {
                assert!(language(invalid).is_err());
            }
        }
        #[test]
        fn superseded_or_closed_sessions_cannot_stop_a_newer_request() {
            let mut q = Mailbox::default();
            let (first, old) = q.put(1, SpeechSide::Source, "zh-CN", "fixture").unwrap();
            assert!(old.is_none());
            let (second, old) = q
                .put(2, SpeechSide::Translation, "en-US", "fixture")
                .unwrap();
            assert_eq!(old.unwrap().request, first);
            assert_eq!(old.unwrap().event(SpeechState::Stopped).session, 1);
            assert!(q.stop(1).is_none());
            assert_eq!(q.desired.unwrap().request, second);
            let job = q.next.take().unwrap();
            assert!(job.text.as_str() == "fixture" && job.language == "en-us");
            assert!(q.stop(2).is_none() && q.desired.is_none());
            q.closed = true;
            assert!(matches!(
                q.put(1, SpeechSide::Source, "en", "x"),
                Err(SpeechError::Unavailable)
            ));
        }
        #[test]
        fn segments_preserve_multilingual_boundaries_and_plain_text() {
            let input = "示例 text. 🚀 <tag> \r\n".repeat(120);
            let mut part = input.as_str();
            let mut combined = String::new();
            while !part.is_empty() {
                let (head, tail) = segment(part);
                assert!(!head.is_empty() && head.encode_utf16().count() <= 512);
                combined.push_str(head);
                part = tail;
            }
            assert!(combined == input);
        }
    }
}

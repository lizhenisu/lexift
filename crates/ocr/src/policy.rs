use crate::{Error, Result};

pub const LANGUAGES: &[&str] = &[
    "zh-CN", "zh-TW", "en-US", "en-GB", "ja", "ko", "de", "fr", "es", "it", "pt-BR", "pt-PT",
];

/// A validated, canonical recognition language independent of translation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Language(&'static str);
impl Language {
    pub fn code(self) -> &'static str {
        self.0
    }
}
impl std::str::FromStr for Language {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        LANGUAGES
            .iter()
            .copied()
            .find(|code| code.eq_ignore_ascii_case(s))
            .map(Self)
            .ok_or(Error::Language)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Strategy {
    #[default]
    Automatic,
    AutomaticKorean,
    Language(Language),
}
impl Strategy {
    /// None follows the interface. Explicit auto only runs the second reader
    /// when the Korean extension was enabled for the current request.
    pub fn from_settings(
        language: Option<&str>,
        interface: &str,
        korean_auto: bool,
    ) -> Result<Self> {
        match language {
            Some("auto") if korean_auto => Ok(Self::AutomaticKorean),
            Some("auto") => Ok(Self::Automatic),
            _ => Ok(Self::Language(language.unwrap_or(interface).parse()?)),
        }
    }
    pub fn requires_korean(self) -> bool {
        matches!(self, Self::AutomaticKorean | Self::Language(Language("ko")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_selection_is_frozen_and_independent_of_the_destination() {
        assert_eq!(LANGUAGES.len(), 12);
        for &code in LANGUAGES {
            for flag in [false, true] {
                let selected = Strategy::from_settings(Some(code), "en-US", flag).unwrap();
                assert_eq!(selected, Strategy::from_settings(None, code, flag).unwrap());
                assert_eq!(selected.requires_korean(), code == "ko");
            }
        }
        for flag in [false, true] {
            assert_eq!(
                Strategy::from_settings(Some("auto"), "ko", flag)
                    .unwrap()
                    .requires_korean(),
                flag
            );
        }
        assert!(Strategy::from_settings(None, "unsupported", false).is_err());
        assert!(
            "zh-cn"
                .parse::<Language>()
                .is_ok_and(|s| s.code() == "zh-CN")
        );
    }
}

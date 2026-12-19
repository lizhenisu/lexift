//! Immutable text pins with exact native line endings and safe UTF-8 selections.
use crate::{Error, Result};
use std::{ops::Range, sync::Arc};

pub const MAX_TEXT_PINS: usize = 20;
pub const MAX_TEXT_PIN_BYTES: usize = 64 * 1024;
#[derive(Clone)]
pub struct PinnedText {
    original: Arc<str>,
    display: Arc<str>,
    collapsed: Arc<[u32]>,
}
impl PinnedText {
    pub fn new(text: String) -> Result<Self> {
        if text.len() > MAX_TEXT_PIN_BYTES {
            return Err(Error::TooLarge);
        }
        if text.trim().is_empty() || text.contains('\0') {
            return Err(Error::InvalidSource);
        }
        let original: Arc<str> = Arc::from(text);
        let mut collapsed = Vec::new();
        let display = if original.contains('\r') {
            let mut visible = String::with_capacity(original.len());
            let mut chars = original.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\r' {
                    if chars.next_if_eq(&'\n').is_some() {
                        collapsed.push(visible.len() as u32);
                    }
                    visible.push('\n');
                } else {
                    visible.push(c);
                }
            }
            Arc::from(visible)
        } else {
            original.clone()
        };
        Ok(Self {
            original,
            display,
            collapsed: collapsed.into(),
        })
    }
    pub fn display(&self) -> &str {
        &self.display
    }
    pub fn original(&self) -> Arc<str> {
        self.original.clone()
    }
    pub fn selection(&self, bytes: Range<usize>) -> Option<Arc<str>> {
        if bytes.is_empty() || self.display.get(bytes.clone()).is_none() {
            return None;
        }
        let boundary = |at: usize| at + self.collapsed.partition_point(|p| (*p as usize) < at);
        self.original
            .get(boundary(bytes.start)..boundary(bytes.end))
            .map(Arc::from)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_utf8_preserves_original_crlf_and_whitespace() {
        let source = PinnedText::new("  中\r\n🚀\ra\nβ  ".into()).unwrap();
        assert_eq!(source.display(), "  中\n🚀\na\nβ  ");
        assert_eq!(source.selection(5..6).unwrap().as_ref(), "\r\n");
        assert_eq!(source.selection(5..11).unwrap().as_ref(), "\r\n🚀\r");
        assert_eq!(
            source.selection(0..source.display().len()).unwrap(),
            source.original()
        );
        assert!(source.selection(2..3).is_none());
        assert!(source.selection(5..5).is_none());
        assert!(source.selection(6..usize::MAX).is_none());
    }
    #[test]
    fn reject_empty_or_unrepresentable_text_without_shortening() {
        assert!(PinnedText::new("\r\n \t　".into()).is_err());
        assert!(PinnedText::new("a\0b".into()).is_err());
        assert!(PinnedText::new("🚀".repeat(16384)).is_ok());
        assert!(PinnedText::new("🚀".repeat(16385)).is_err());
    }

    #[test]
    fn large_selection_preserves_logical_lines_and_utf8_boundaries_after_earlier_crlf() {
        let body = format!(
            "  https://lexift.invalid/{}/🧭?view=α\r\n\r\n终点  ",
            "wrap-required/".repeat(4200)
        );
        let prefix = "前\r\n序\r\n";
        let pin = PinnedText::new(format!("{prefix}{body}\r\n尾")).unwrap();
        let start = "前\n序\n".len();
        let end = pin.display().len() - "\n尾".len();
        assert_eq!(pin.selection(start..end).as_deref(), Some(body.as_str()));
        let symbol = pin.display().find('🧭').unwrap();
        assert_eq!(pin.selection(symbol..symbol + 4).as_deref(), Some("🧭"));
        for interior in 1..4 {
            assert!(pin.selection(start..symbol + interior).is_none());
            assert!(pin.selection(symbol + interior..end).is_none());
        }
        assert!(pin.selection(end..start).is_none());
    }
}

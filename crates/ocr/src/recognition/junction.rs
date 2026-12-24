//! Preserve a coherent English/Korean reading when both the script choice
//! and the reliable primary characters support it.
use super::{Recognition, calibration, hangul, score};

fn syllable(ch: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&ch)
}

pub(super) fn mixed(base: &Recognition, korean: &Recognition, combined: &[(f32, &str)]) -> bool {
    let joined = || combined.iter().flat_map(|(_, t)| t.chars());
    let read = || korean.tokens.iter().flat_map(|t| t.text.chars());
    // Only consider rows with matching Hangul decisions. Preserve
    // the calibrated rejection of spurious and repetitive Hangul tokens.
    if joined().filter(|&c| syllable(c)).take(2).count() < 2
        || base.tokens.is_empty()
        || korean
            .tokens
            .first()
            .is_none_or(|t| t.text.trim().is_empty())
        || korean
            .tokens
            .last()
            .is_none_or(|t| t.text.trim().is_empty())
        || read().filter(char::is_ascii_alphabetic).take(2).count() < 2
    {
        return false;
    }
    let c = calibration();
    let minimum = c.minimum;
    if korean.tokens.iter().any(|t| {
        !t.text
            .chars()
            .all(|c| c == ' ' || c.is_ascii_alphanumeric() || syllable(c))
            || (!t.text.trim().is_empty() && score(korean.model, t.probability) < minimum)
    }) {
        return false;
    }
    // Never silently remove or introduce digits between supported words.
    if !read()
        .filter(char::is_ascii_digit)
        .eq(joined().filter(char::is_ascii_digit))
    {
        return false;
    }
    if !read()
        .filter(|&c| syllable(c))
        .eq(joined().filter(|&c| syllable(c)))
    {
        return false;
    }
    // Keep every strongly supported primary character in reading order.
    let mut letters = read();
    for t in &base.tokens {
        if t.text.trim().is_empty()
            || hangul(&t.text)
            || score(base.model, t.probability) < minimum - c.margin
        {
            continue;
        }
        if !t
            .text
            .chars()
            .all(|ch| letters.any(|candidate| candidate == ch))
        {
            return false;
        }
    }
    // Preserve existing word boundaries when only whitespace differs.
    if read()
        .filter(|c| !c.is_whitespace())
        .eq(joined().filter(|c| !c.is_whitespace()))
    {
        let mut candidate = read();
        let mut extra = false;
        for ch in joined() {
            if ch.is_whitespace() {
                if !candidate.next().is_some_and(char::is_whitespace) {
                    return false;
                }
                continue;
            }
            loop {
                match candidate.next() {
                    Some(next) if next.is_whitespace() => extra = true,
                    Some(next) if next == ch => break,
                    _ => return false,
                }
            }
        }
        return extra;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recognition::Token;

    fn row(text: &str, p: f32, model: &'static str) -> Recognition {
        let count = text.chars().count() as f32;
        Recognition {
            model,
            tokens: text
                .chars()
                .enumerate()
                .map(|(i, ch)| Token {
                    text: ch.into(),
                    center: (i as f32 + 0.5) / count,
                    probability: p,
                })
                .collect(),
        }
    }

    #[test]
    fn adding_a_space_must_preserve_existing_boundaries() {
        let initial = [(0.13, "AB"), (0.2, " "), (0.5, "한국"), (0.91, "CD")];
        let base = row("ABCD", 0.999, "universal");
        for text in ["A B한국 CD", " AB 한국CD", "AB 한국CD ", "AB한국 CD"] {
            assert!(!mixed(&base, &row(text, 0.999, "korean"), &initial));
        }
        assert!(mixed(&base, &row("AB 한국 CD", 0.999, "korean"), &initial));
    }

    #[test]
    fn preserve_confirmed_language_numbers_and_symbols() {
        let combined = [(0.15, "AB"), (0.5, "한국")];
        for text in [
            "한국",
            "AB 1한국",
            "AB 한글",
            "XY 한국",
            "AB 한국!",
            "AB 한국語",
            "AB 한",
        ] {
            assert!(!mixed(
                &row("AB", 0.999, "universal"),
                &row(text, 0.999, "korean"),
                &combined
            ));
        }
        let candidate = row("AB 한국", 0.999, "korean");
        for text in ["AB文", "AB!", "AB1", "ÄB", "ba", ""] {
            assert!(!mixed(
                &row(text, 0.999, "universal"),
                &candidate,
                &combined
            ));
        }
        assert!(!mixed(
            &row("AB", 0.999, "universal"),
            &row("AB 한국", 0.1, "korean"),
            &combined
        ));
        assert!(mixed(&row("AB", 0.999, "universal"), &candidate, &combined));
    }
}

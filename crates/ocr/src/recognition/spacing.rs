//! Infer missing spaces only across accepted script boundaries with a
//! high-contrast vertical gutter. A textured background is inconclusive.
use super::{Recognition, Token, calibration, hangul, score};
use image::RgbImage;
use std::cell::OnceCell;

fn boundary(a: &str, b: &str) -> bool {
    let word = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || ('\u{3400}'..='\u{9fff}').contains(&c))
    };
    (hangul(a) && word(b)) || (word(a) && hangul(b))
}

/// At most one projection per row, also caching an inconclusive result.
/// Neither the image nor its geometry is retained by the OCR service.
pub(super) struct Layout<'a> {
    image: &'a RgbImage,
    ink: OnceCell<Option<Ink>>,
}

impl<'a> Layout<'a> {
    pub(super) fn new(image: &'a RgbImage) -> Self {
        Self {
            image,
            ink: OnceCell::new(),
        }
    }

    fn ink(&self) -> Option<&Ink> {
        self.ink.get_or_init(|| Ink::measure(self.image)).as_ref()
    }
}

struct Ink {
    first: usize,
    width: usize,
    height: usize,
    gaps: Vec<(usize, usize)>,
}

impl Ink {
    fn measure(image: &RgbImage) -> Option<Self> {
        let (w, h) = (image.width() as usize, image.height() as usize);
        if !(8..=3200).contains(&w) || !(10..=128).contains(&h) {
            return None;
        }
        // Require substantial text/background contrast and at least 75%
        // agreement on the perimeter. Thick strokes may occupy the majority.
        let luma = |p: &image::Rgb<u8>| (p[0] as u16 * 3 + p[1] as u16 * 6 + p[2] as u16) / 10;
        let mut min = 255;
        let mut max = 0;
        for px in image.pixels() {
            let v = luma(px);
            min = min.min(v);
            max = max.max(v);
        }
        if max - min < 96 {
            return None;
        }
        let threshold = (min + max) / 2;
        let mut white = 0;
        let mut edges = 0;
        let mut vote = |x, y| {
            white += usize::from(luma(image.get_pixel(x, y)) >= threshold);
            edges += 1;
        };
        for x in 0..image.width() {
            vote(x, 0);
            vote(x, image.height() - 1);
        }
        for y in 1..(image.height() - 1) {
            vote(0, y);
            vote(image.width() - 1, y);
        }
        if white.min(edges - white) * 4 > edges {
            return None;
        }
        let light_bg = white * 2 > edges;
        let mut top = h;
        let mut bottom = 0;
        let mut columns = vec![false; w];
        for (x, y, p) in image.enumerate_pixels() {
            if (luma(p) < threshold) == light_bg {
                columns[x as usize] = true;
                top = top.min(y as usize);
                bottom = bottom.max(y as usize + 1);
            }
        }
        // Measure spacing against actual ink, not the expanded detector box.
        let height = bottom.saturating_sub(top);
        if height < 8 || height * 2 < h {
            return None;
        }
        let first = columns.iter().position(|v| *v)?;
        let mut gaps = Vec::new();
        let mut edge = 0;
        for (x, &ink) in columns.iter().enumerate() {
            if !ink {
                continue;
            }
            if edge > 0 && (x - edge) * 3 >= height && x - edge <= height {
                gaps.push((edge, x));
            }
            edge = x + 1;
        }
        (!gaps.is_empty()).then_some(Self {
            first,
            width: w,
            height,
            gaps,
        })
    }
    fn separates(&self, a: f32, b: f32) -> bool {
        let x = a * self.width as f32;
        let y = b * self.width as f32;
        if x >= y {
            return false;
        }
        let mid = (x + y) * 0.5;
        let margin = self.height as f32 / 6.;
        let idx = self
            .gaps
            .partition_point(|(_, r)| (*r as f32) + margin < mid);
        self.gaps.get(idx).is_some_and(|&(l, r)| {
            let center = (l + r) as f32 * 0.5;
            center > x && center < y && l as f32 <= mid + margin
        })
    }
}

pub(super) fn compose(tokens: Vec<(f32, &str)>, layout: &Layout<'_>) -> String {
    let mut out = String::new();
    let mut prev = None;
    for (pos, text) in tokens {
        if let Some((left, prior)) = prev
            && boundary(prior, text)
            && layout.ink().is_some_and(|i| i.separates(left, pos))
        {
            out.push(' ');
        }
        out.push_str(text);
        prev = Some((pos, text));
    }
    out
}

/// Only consider a short leading word left unclaimed before a confidently
/// recognized Hangul run. A space with an empty background is required.
pub(super) fn leading(
    row: &str,
    layout: &Layout<'_>,
    primary: &Recognition,
    ko: &Recognition,
) -> Option<(u32, usize)> {
    let han = |c: char| ('\u{3400}'..='\u{9fff}').contains(&c);
    let korean = |c: char| ('\u{ac00}'..='\u{d7a3}').contains(&c);
    let boundary = row.find(korean)?;
    let head = row[..boundary].trim();
    let chars = head.chars().count();
    if chars > 2
        || !head.chars().all(han)
        || row[boundary..]
            .chars()
            .take_while(|&c| korean(c))
            .take(2)
            .count()
            < 2
    {
        return None;
    }
    let ink = layout.ink()?;
    let &(l, r) = ink.gaps.first()?;
    // A single space cannot be used to transcribe a whole missing line.
    // The isolated first run must span about 1.5 to 3.5 square glyphs.
    let w = l - ink.first;
    let h = ink.height;
    if ink.first * 2 > h || 2 * w < (2 * chars + 1).max(3) * h || 2 * w > 7 * h {
        return None;
    }
    let stop = (l + r) / 2;
    let inside = |t: &&Token| t.center * (ink.width as f32) < stop as f32;
    if ko.tokens.iter().filter(inside).any(|t| hangul(&t.text))
        || primary.tokens.iter().filter(inside).any(|t| {
            !t.text.trim().is_empty()
                && !t.text.chars().all(han)
                && score(primary.model, t.probability) >= calibration().minimum
        })
    {
        return None;
    }
    let first = ko.tokens.iter().find(|t| hangul(&t.text))?;
    if first.center * ink.width as f32 > (r + h) as f32 {
        return None;
    }
    Some((stop as u32, boundary))
}

pub(super) fn fill_initial(row: String, split: usize, text: &Recognition) -> String {
    let head = row[..split].trim();
    let value = text.text();
    let word = value.trim();
    let n = word.chars().count();
    if !(2..=4).contains(&n)
        || n <= head.chars().count()
        || !word.contains(head)
        || !word.chars().all(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
        || text
            .tokens
            .iter()
            .any(|t| score(text.model, t.probability) < calibration().minimum)
    {
        return row;
    }
    format!("{word} {}", &row[split..])
}

#[cfg(test)]
mod leading_tests {
    use super::*;

    fn tokens(text: &str, start: f32, p: f32, model: &'static str) -> Recognition {
        Recognition {
            model,
            tokens: text
                .chars()
                .enumerate()
                .map(|(i, ch)| Token {
                    text: ch.into(),
                    center: start + 0.17 * i as f32,
                    probability: p,
                })
                .collect(),
        }
    }

    fn separated_words() -> RgbImage {
        image::RgbImage::from_fn(108, 28, |x, y| {
            let ink = (4..24).contains(&y)
                && ((4..22).contains(&x)
                    || (24..42).contains(&x)
                    || (54..72).contains(&x)
                    || (76..94).contains(&x));
            image::Rgb([if ink { 20 } else { 235 }; 3])
        })
    }

    #[test]
    fn shared_budget_caps_inference_across_rows_and_propagates_cancellation() {
        use super::super::{MAX_PREFIX_READS, row};
        let paper = separated_words();
        let primary = tokens("", 0.2, 0.3, "universal");
        let mixed = tokens("한글", 0.61, 0.999, "korean");
        let mut reads = MAX_PREFIX_READS;
        let mut calls = 0;
        for i in 0..MAX_PREFIX_READS + 3 {
            let text = row(&primary, &mixed, &paper, &mut reads, |stop| {
                calls += 1;
                assert_eq!(stop, 48);
                Ok(tokens("文字", 0.18, 0.999, "universal"))
            })
            .unwrap();
            assert_eq!(
                text,
                if i < MAX_PREFIX_READS {
                    "文字 한글"
                } else {
                    "한글"
                }
            );
        }
        assert_eq!(calls, 2);
        assert_eq!(reads, 0);
        let mut fresh = MAX_PREFIX_READS;
        let cancelled = row(&primary, &mixed, &paper, &mut fresh, |_| {
            Err(crate::Error::Cancelled)
        });
        assert!(matches!(cancelled, Err(crate::Error::Cancelled)));
        assert_eq!(fresh, MAX_PREFIX_READS - 1);
    }

    #[test]
    fn restrict_the_retry_to_unclaimed_ink_before_hangul() {
        let paper = separated_words();
        let missing = tokens("字", 0.22, 0.6, "universal");
        let read = tokens("한글", 0.61, 0.998, "korean");
        assert_eq!(
            leading("字한글", &Layout::new(&paper), &missing, &read),
            Some((48, 3))
        );
        for s in [
            "字样 한글",
            "字A한글",
            "한",
            "한 A",
            "字样",
            "3한국",
            "字。한글",
        ] {
            assert_eq!(leading(s, &Layout::new(&paper), &missing, &read), None);
        }
        assert_eq!(
            leading(
                "한글",
                &Layout::new(&paper),
                &missing,
                &tokens("한글", 0.12, 0.999, "korean")
            ),
            None
        );
        assert_eq!(
            leading(
                "한글",
                &Layout::new(&paper),
                &tokens("AB", 0.12, 0.999, "universal"),
                &read
            ),
            None
        );
        assert_eq!(
            leading(
                "한글",
                &Layout::new(&paper),
                &tokens("52", 0.12, 0.999, "universal"),
                &read
            ),
            None
        );
    }

    #[test]
    fn rejecting_a_retry_keeps_the_first_reading_exactly() {
        let origin = "字한글";
        for (s, p) in [
            ("字", 0.999),
            ("文字", 0.3),
            ("中文", 0.999),
            ("字1", 0.999),
            ("文字文本文", 0.999),
        ] {
            assert_eq!(
                fill_initial(origin.into(), 3, &tokens(s, 0., p, "universal")),
                origin
            );
        }
        assert_eq!(
            fill_initial(origin.into(), 3, &tokens("文字", 0., 0.999, "universal")),
            "文字 한글"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn row(gap: u32, light: bool) -> RgbImage {
        let ink = if light { 16 } else { 238 };
        RgbImage::from_fn(40, 24, |x, y| {
            let filled = (2..22).contains(&y)
                && ((2..20 - gap / 2).contains(&x) || (20 + gap / 2..38).contains(&x));
            Rgb([if filled { ink } else { 255 - ink }; 3])
        })
    }

    #[test]
    fn uses_ink_height_and_center_for_a_mixed_boundary() {
        for light in [false, true] {
            let separated = row(10, light);
            for (left, right) in [("字", "글"), ("한", "A"), ("7", "일")] {
                let tokens = vec![(0.25, left), (0.75, right)];
                assert_eq!(
                    compose(tokens.clone(), &Layout::new(&separated)),
                    format!("{left} {right}")
                );
                assert_eq!(
                    compose(tokens.clone(), &Layout::new(&row(4, light))),
                    format!("{left}{right}")
                );
                assert_eq!(
                    compose(tokens, &Layout::new(&RgbImage::new(0, 0))),
                    format!("{left}{right}")
                );
            }
        }
    }

    #[test]
    fn keep_model_spacing_and_reject_unrelated_gutters() {
        let sample = row(10, true);
        for (a, b) in [
            ("文", "字"),
            ("한", "글"),
            ("한", "?"),
            ("A", "B"),
            ("한", " "),
            ("字", "。"),
        ] {
            assert_eq!(
                compose(vec![(0.2, a), (0.8, b)], &Layout::new(&sample)),
                format!("{a}{b}")
            );
        }
        assert_eq!(
            compose(vec![(0.1, "한"), (0.21, "A")], &Layout::new(&sample)),
            "한A"
        );
        assert_eq!(
            compose(
                vec![(0.25, "한"), (0.5, " "), (0.75, "字")],
                &Layout::new(&sample)
            ),
            "한 字"
        );
        assert_eq!(
            compose(
                vec![(0.25, "한"), (0.75, "字")],
                &Layout::new(&RgbImage::new(42, 32))
            ),
            "한字"
        );
        assert!(Ink::measure(&RgbImage::new(3201, 20)).is_none());
        assert!(Ink::measure(&RgbImage::new(200, 129)).is_none());
    }
}

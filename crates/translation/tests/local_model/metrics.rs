//! Additional, line-local diagnostics. These do not modify either text.
use super::Sample;
use serde_json::{Value, json};

// Numeric lexemes are kept intact (including versions and decimals). Bind
// the unit adjacent to each number, rather than searching the whole answer
// for a bag of units. This is a closed vocabulary for the synthetic corpus.
fn unit(tail: &str) -> Option<&'static str> {
    let tail = tail.trim_start();
    for (name, spellings) in [
        ("seconds", &["seconds", "second", "秒钟", "秒"][..]),
        ("minutes", &["minutes", "minute", "分钟"]),
        ("files", &["files", "file", "个文件", "份文件", "文件"]),
        ("pages", &["pages", "page", "页"]),
        ("mb", &["mb", "兆字节"]),
        ("percent", &["%", "％"]),
    ] {
        if spellings.iter().any(|s| {
            tail.get(..s.len())
                .is_some_and(|part| part.eq_ignore_ascii_case(s))
                && (!s.is_ascii()
                    || !tail
                        .as_bytes()
                        .get(s.len())
                        .is_some_and(u8::is_ascii_alphabetic))
        }) {
            return Some(name);
        }
    }
    None
}

fn numbers(text: &str) -> Vec<(&str, Option<&'static str>)> {
    let bytes = text.as_bytes();
    let mut values = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < bytes.len()
            && (bytes[i].is_ascii_digit()
                || (bytes[i] == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
        {
            i += 1;
        }
        values.push((&text[start..i], unit(&text[i..])));
    }
    values
}

fn technical(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '+')
        .filter(|word| {
            word.bytes().filter(u8::is_ascii_uppercase).count() >= 2
                && (word.contains('+') || !word.bytes().any(|b| b.is_ascii_lowercase()))
        })
        .collect()
}

pub(super) fn measure(sample: &Sample, answer: &str) -> Value {
    let source: Vec<_> = sample.input.split('\n').collect();
    let output: Vec<_> = answer.split('\n').collect();
    let aligned = source
        .iter()
        .map(|line| line.trim().is_empty())
        .eq(output.iter().map(|line| line.trim().is_empty()));
    let mut terms = true;
    let mut script = true;
    let mut punctuation = true;
    let mut amounts = true;
    let mut pairs = true;
    let mut symbols = true;
    let mut ordered = true;
    if aligned {
        for ((line, actual), required) in source.iter().zip(&output).zip(sample.required) {
            if line.trim().is_empty() {
                continue;
            }
            let lower = actual.to_lowercase();
            terms &= required.iter().all(|word| lower.contains(word));
            let han = actual.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}'));
            script &= if sample.english {
                !han && actual.bytes().any(|b| b.is_ascii_alphabetic())
            } else {
                han
            };
            punctuation &= actual.trim_end().ends_with(sample.punctuation);
            let mut before = numbers(line);
            let mut after = numbers(actual);
            ordered &= before.iter().map(|x| x.0).eq(after.iter().map(|x| x.0));
            before.sort_unstable();
            after.sort_unstable();
            amounts &= before.iter().map(|x| x.0).eq(after.iter().map(|x| x.0));
            pairs &= before == after;
            symbols &= technical(line) == technical(actual);
        }
    }
    let source_counts = numbers(sample.input);
    json!({
        "source_lines":source.len(), "output_lines":output.len(),
        "source_blanks":source.iter().filter(|s|s.trim().is_empty()).count(),
        "output_blanks":output.iter().filter(|s|s.trim().is_empty()).count(),
        "number_count":source_counts.len(),
        "unit_count":source_counts.iter().filter(|x|x.1.is_some()).count(),
        "technical_count":technical(sample.input).len(),
        "row_terms":aligned.then_some(terms), "row_script":aligned.then_some(script),
        "row_ends":aligned.then_some(punctuation), "row_numbers":aligned.then_some(amounts),
        "row_units":aligned.then_some(pairs), "row_technical":aligned.then_some(symbols),
        "row_order":aligned.then_some(ordered),
    })
}

#[test]
fn lines_are_matched_by_position_and_quantity_pairs_not_word_bags() {
    let example = Sample {
        id: "controls",
        english: true,
        input: "下载 CSV 用时 9 秒，处理 3 页。\n\nGPU 占用 2.5 MB。",
        required: &[&["download"], &[], &["gpu"]],
        punctuation: ".",
    };
    let good = "Download CSV in 9 seconds for 3 pages.\n\nGPU uses 2.5 MB.";
    let evaluate = |s: &str| measure(&example, s);
    let ok = evaluate(good);
    for key in [
        "row_terms",
        "row_script",
        "row_ends",
        "row_numbers",
        "row_units",
        "row_technical",
        "row_order",
    ] {
        assert_eq!(ok[key], true);
    }
    assert_eq!(ok["number_count"], 3);
    assert_eq!(ok["unit_count"], 3);
    assert_eq!(ok["technical_count"], 3);
    for separator in [" ", "\n", "\n\n\n"] {
        let changed = good.replace("\n\n", separator);
        assert!(evaluate(&changed)["row_terms"].is_null());
        assert_eq!(example.measure(&changed)["layout"], false);
    }
    let swapped = evaluate("GPU uses 2.5 MB.\n\nDownload CSV in 9 seconds for 3 pages.");
    assert_eq!(swapped["row_terms"], false);
    assert_eq!(swapped["row_numbers"], false);
    let bad = evaluate(&good.replace("9 seconds for 3 pages", "9 pages for 3 seconds"));
    assert_eq!(bad["row_numbers"], true);
    assert_eq!(bad["row_units"], false);
    let natural = evaluate(&good.replace("9 seconds for 3 pages", "3 pages in 9 seconds"));
    assert_eq!(natural["row_units"], true);
    assert_eq!(natural["row_order"], false);
    for (from, to, key) in [
        ("CSV", "XCSV", "row_technical"),
        ("GPU", "GPU GPU", "row_technical"),
        ("2.5", "2 5", "row_numbers"),
        ("2.5", "2.5 2.5", "row_numbers"),
        ("seconds", "secondsx", "row_units"),
        ("pages.", "pages?", "row_ends"),
        ("Download", "Upload", "row_terms"),
        ("uses", "使用", "row_script"),
    ] {
        assert_eq!(evaluate(&good.replace(from, to))[key], false, "{key}");
    }
}

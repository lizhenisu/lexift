use super::*;
use lexift_commands::Target;

#[test]
fn allowed_sources_and_outcomes_match_the_commands() {
    let mut catalog = Catalog::builtins();
    register(&mut catalog).unwrap();
    assert!(matches!(
        register(&mut catalog),
        Err(RegistrationError::DuplicateId)
    ));
    for (id, s, t, i, intent) in [
        (COPY_PLAIN, true, true, false, Intent::CloseOnSuccess),
        (TRIM, false, true, false, Intent::CloseOnSuccess),
        (SAVE_PNG, false, false, true, Intent::CloseOnSuccess),
        (COUNT, true, false, false, Intent::KeepPanel),
    ] {
        let entry = catalog.get(id).unwrap();
        assert_eq!(entry.intent(), intent);
        for (source, expected) in [
            (Source::Selection(2), s),
            (Source::ClipboardText(5), t),
            (Source::ClipboardImage(6), i),
            (Source::App, false),
            (Source::SelectionRequest(1), false),
        ] {
            assert_eq!(entry.is_available(source), expected);
        }
    }
}

#[test]
fn search_handles_pinyin_aliases_and_homonymous_targets() {
    let mut catalog = Catalog::builtins();
    register(&mut catalog).unwrap();
    let selection = Source::Selection(5);
    let text = Source::ClipboardText(1);
    let image = Source::ClipboardImage(1);
    for (id, source, aliases) in [
        (
            COUNT,
            selection,
            &["tjzs", "tong ji zi shu", "统计字数", "stats"][..],
        ),
        (
            COPY_PLAIN,
            text,
            &["fzwcwb", "copy", "纯文本", "remove formatting"],
        ),
        (TRIM, text, &["trim", "strip", "qckb", "首尾空格"]),
        (
            SAVE_PNG,
            image,
            &["PNG", "导出图片", "lingcunwei", "save png"],
        ),
    ] {
        for alias in aliases {
            let hits = catalog.search_targets(
                alias,
                &[Source::App, text, selection, image],
                Some(source),
                &[],
            );
            assert_eq!(hits.first(), Some(&Target::new(id, source)), "{alias}");
        }
    }
    assert_eq!(
        catalog.search_targets("copy as plain text", &[selection, text], None, &[]),
        [
            Target::new(COPY_PLAIN, selection),
            Target::new(COPY_PLAIN, text)
        ]
    );
}

#[test]
fn transformations_are_lossless_except_explicit_outer_trimming() {
    for raw in [
        "   A\r\n\tB  ",
        "　a\u{301} 👩‍💻 你好\u{a0}",
        "\n\u{2002}末尾\u{200b}   ",
        "\t\t",
    ] {
        assert_eq!(transform(COPY_PLAIN, Source::Selection(1), raw), Ok(raw));
        assert_eq!(
            transform(COPY_PLAIN, Source::ClipboardText(1), raw),
            Ok(raw)
        );
        assert_eq!(
            transform(TRIM, Source::Selection(1), raw),
            Err(TextError::InvalidCommand)
        );
        if raw.trim().is_empty() {
            assert_eq!(
                transform(TRIM, Source::ClipboardText(1), raw),
                Err(TextError::EmptyResult)
            );
        } else {
            assert_eq!(
                transform(TRIM, Source::ClipboardText(1), raw),
                Ok(raw.trim())
            );
        }
    }
    assert_eq!(
        transform(COPY_PLAIN, Source::ClipboardText(1), "A\0B"),
        Err(TextError::InvalidText)
    );
}

#[test]
fn statistics_preserve_graphemes_and_line_endings() {
    assert_eq!(statistics(""), Statistics::default());
    assert_eq!(
        statistics("SEL-7K3-ABCD"),
        Statistics {
            words: 3,
            characters: 12,
            nonspace: 12,
            lines: 1
        }
    );
    assert_eq!(
        statistics("中英\r\nA\u{301} 👩‍💻　\n"),
        Statistics {
            words: 3,
            characters: 8,
            nonspace: 4,
            lines: 3
        }
    );
    assert_eq!(statistics("a\rb\u{85}c\u{2028}d\u{2029}").lines, 5);
    assert_eq!(characters("🇨🇳🏃🏻‍♀️"), 2);
}

#[test]
fn png_round_trips_translucent_and_invisible_rgb() {
    let pixels: Vec<u8> = (0..=255).flat_map(|alpha| [212, 76, 124, alpha]).collect();
    let png = png_rgba(16, 16, &pixels).unwrap();
    let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .unwrap()
        .into_rgba8();
    assert_eq!(image.dimensions(), (16, 16));
    assert_eq!(image.as_raw(), &pixels);
    for (width, height) in [
        (0, 16),
        (16, 0),
        (15, 16),
        (17, 16),
        (u32::MAX, u32::MAX),
        (32769, 1),
    ] {
        assert_eq!(
            png_rgba(width, height, &pixels),
            Err(PngError::InvalidFrame)
        );
    }
}

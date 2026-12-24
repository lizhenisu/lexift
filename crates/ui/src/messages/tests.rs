use super::{ALL_MESSAGES, Language, Msg};
use crate::Receipt;

#[test]
fn image_feedback_distinguishes_partial_success_from_a_completed_action() {
    let partial = [
        Msg::AutoSaveFailed,
        Msg::PinCopyFailed,
        Msg::PinAutoSaveFailed,
        Msg::PinRecoveryPartial,
    ];
    for key in partial.into_iter().chain([
        Msg::CaptureFailed,
        Msg::CaptureChanged,
        Msg::SettingsSaveFailed,
        Msg::SaveFailed,
        Msg::ClipboardUnavailable,
        Msg::ClipboardNoImage,
        Msg::ImageOpenFailed,
        Msg::ImageBusy,
        Msg::PictureNoText,
        Msg::PictureOcrResources,
    ]) {
        assert!(Receipt(key).is_warning());
    }
    for key in [
        Msg::CopySucceeded,
        Msg::ImageCopySucceeded,
        Msg::PinThroughEnabled,
        Msg::SaveSucceeded,
        Msg::TrimSucceeded,
    ] {
        assert!(!Receipt(key).is_warning());
    }
    for lang in Language::ALL {
        let labels = partial.map(|key| lang.label(key));
        assert!(labels.iter().all(|s| *s != lang.label(Msg::SaveFailed)));
        assert_ne!(labels[0], labels[1]);
        assert_ne!(labels[1], labels[2]);
        assert_ne!(labels[0], labels[2]);
        assert_ne!(labels[3], lang.label(Msg::ActionFailed));
        assert_ne!(lang.label(Msg::PictureNoText), lang.label(Msg::OcrNoText));
        assert_ne!(
            lang.label(Msg::PictureOcrResources),
            lang.label(Msg::OcrFailed)
        );
        assert_ne!(
            lang.label(Msg::ImageCopySucceeded),
            lang.label(Msg::CopySucceeded)
        );
    }
}

#[test]
fn all_embedded_messages_are_complete_and_non_parametric() {
    for language in Language::ALL {
        for &message in ALL_MESSAGES {
            let label = language.label(message);
            assert!(!label.is_empty(), "{language:?} {message:?}");
            assert_eq!(label, label.trim(), "{language:?} {message:?}");
            assert!(
                !label.contains(['{', '}', '\0']),
                "{language:?} {message:?}"
            );
            assert!(!label.contains("..."), "{language:?} {message:?}");
            if language == Language::English {
                assert!(
                    !label
                        .chars()
                        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                    "{message:?}"
                );
            }
        }
    }
}

#[test]
fn locale_picker_preserves_native_names_order_and_distinct_tags() {
    assert_eq!(
        Language::ALL.map(|lang| lang.label(Msg::LanguageName)),
        ["简体中文", "English"]
    );
    assert_eq!(Language::ALL.map(Language::tag), ["zh-CN", "en"]);
    for language in Language::ALL {
        assert_eq!(Language::from_locale(language.tag()), language);
    }
}

#[test]
fn opening_the_panel_is_distinct_from_navigating_to_its_settings() {
    for language in Language::ALL {
        let action = language.label(Msg::OpenPanelButton);
        assert_ne!(action, language.label(Msg::PagePanelShort));
        assert_ne!(action, language.label(Msg::CommandPanel));
    }
}

#[test]
fn counts_are_localized_and_do_not_confuse_unavailable_with_empty() {
    for (count, zh, en) in [
        (None, "暂时无法读取记录", "Recent commands unavailable"),
        (Some(0), "暂无记录", "No recent commands"),
        (Some(1), "已记录 1 条命令", "1 recorded command"),
        (Some(3), "已记录 3 条命令", "3 recorded commands"),
        (Some(6), "已记录 6 条命令", "6 recorded commands"),
        (Some(100), "已记录 100 条命令", "100 recorded commands"),
    ] {
        assert_eq!(Language::SimplifiedChinese.recent_count(count), zh);
        assert_eq!(Language::English.recent_count(count), en);
    }
}

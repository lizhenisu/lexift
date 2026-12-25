//! The guide observes published bindings and pending edit failures. It does not create the OCR,
//! translator, capture or picture pages or ask the platform to register keys.
use super::{
    FeatureStatus, Page, PageLayout, Settings, ShortcutStatus, caption, description, icon,
};
use crate::shortcuts::ShortcutError;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    assets::IconName,
    component::{ActiveTheme as _, h_flex, kbd::Kbd, v_flex},
    prelude::FluentBuilder as _,
};
use lexift_commands::Feature;
use lexift_ui::{Language, Msg};

fn hint(s: ShortcutStatus, lang: Language, disabled: bool) -> Option<&'static str> {
    if disabled {
        return Some(lang.label(Msg::GuideOcrDisabled));
    }
    if s.active().is_some() {
        return s.hotkey_error().map(|_| {
            lang.text(
                "改键失败，原快捷键仍有效",
                "Change failed. The previous shortcut still works.",
            )
        });
    }
    Some(match s.hotkey_error() {
        Some(ShortcutError::Conflict) => lang.text("快捷键已被占用", "Shortcut in use"),
        Some(ShortcutError::Storage) => lang.text("无法保存快捷键", "Couldn’t save this shortcut"),
        Some(ShortcutError::Registration) => {
            lang.text("快捷键注册失败", "Shortcut registration failed")
        }
        _ => lang.text("快捷键不可用", "Shortcut unavailable"),
    })
}

fn binding_row(
    id: &'static str,
    feature: Feature,
    status: ShortcutStatus,
    lang: Language,
    disabled: bool,
    cx: &App,
) -> impl IntoElement {
    let key = status
        .active()
        .filter(|_| !disabled)
        .map(|key| key.to_string());
    let detail = hint(status, lang, disabled);
    let title = lang.label(match feature {
        Feature::Translation => Msg::TranslateSelection,
        Feature::Ocr => Msg::TranslateRegion,
        Feature::Capture => Msg::CaptureScreen,
        Feature::Annotate => Msg::AnnotateScreen,
        Feature::CustomCapture => Msg::CustomCapture,
        Feature::RecordPause => Msg::PauseRecording,
        Feature::RecordStop => Msg::StopRecording,
    });
    let mut name = title.to_owned();
    for part in [key.as_deref(), detail].into_iter().flatten() {
        name.push(' ');
        name.push_str(part);
    }
    v_flex()
        .id(id)
        .test_support()
        .role(Role::Status)
        .accessibility_id(id)
        .aria_label(name)
        .gap_1()
        .min_w_0()
        .child(
            h_flex()
                .flex_wrap()
                .gap_2()
                .justify_between()
                .text_sm()
                .child(title)
                .when_some(key, |row, key| row.child(Kbd::label(key))),
        )
        .when_some(detail, |col, text| {
            col.child(caption(text, cx).text_color(if disabled {
                cx.theme().muted_foreground
            } else {
                cx.theme().danger
            }))
        })
}

fn section(name: &'static str, icon_id: IconName, cx: &App) -> gpui_kit::Div {
    v_flex()
        .min_w_0()
        .flex_1()
        .gap_2p5()
        .p_4()
        .rounded(cx.theme().radius_lg)
        .border_1()
        .border_color(cx.theme().border)
        .child(
            h_flex()
                .gap_2()
                .child(icon(icon_id).size_4().text_color(cx.theme().primary))
                .child(super::heading(name)),
        )
}

pub(super) fn topics(
    settings: &Settings,
    lang: Language,
    layout: PageLayout,
    cx: &App,
) -> impl IntoElement {
    let binding = |id: &'static str, feature: Feature, disabled| {
        let status = settings.feature_shortcuts[feature as usize]
            .read(cx)
            .guide_status(cx);
        binding_row(id, feature, status, lang, disabled, cx)
    };
    let disabled = cx
        .try_global::<lexift_ocr_settings::OcrStatus>()
        .is_some_and(|state| !state.enabled());
    // Ctrl+K belongs to this settings window. It remains usable when a
    // global hotkey or the tray is unavailable, even during recovery.
    let translation_help = if cx
        .global::<FeatureStatus>()
        .get(Feature::Translation)
        .active()
        .is_some()
    {
        lang.label(Msg::GuideTranslation)
    } else {
        lang.text(
            "在“翻译”中选择服务。按 Ctrl+K 搜索“打开翻译窗口”，输入文字后按 Ctrl+Enter。",
            "Choose a service in Translation. Press Ctrl+K here and search for “Open translator”. Enter text and press Ctrl+Enter.",
        )
    };
    let image_help = if cx.global::<ShortcutStatus>().tray_error().is_none() {
        lang.text(
            "从托盘菜单或快捷面板打开图片、查看图片历史，或将剪贴板内容贴到桌面。",
            "Open images, browse image history or pin clipboard content from the tray menu or command panel.",
        )
    } else {
        lang.text(
            "在设置中按 Ctrl+K，可打开图片、查看图片历史或将剪贴板内容贴到桌面。",
            "Press Ctrl+K in Settings to open images, browse image history or pin clipboard content.",
        )
    };
    let translation = section(
        lang.text("文字翻译", "Translation"),
        IconName::Languages,
        cx,
    )
    .child(binding(
        "guide-key-translation",
        Feature::Translation,
        false,
    ))
    .child(description(
        "guide-translation",
        Role::Group,
        translation_help,
        cx,
    ));
    let recognition = section(
        lang.text("屏幕文字识别", "Screen text"),
        IconName::ScanText,
        cx,
    )
    .child(binding("guide-key-ocr", Feature::Ocr, disabled))
    .child(description(
        "guide-ocr",
        Role::Group,
        lang.ocr_instructions(Page::Ocr.navigation_label(lang, layout.narrow)),
        cx,
    ));
    let capture=section(lang.text("截图与标注","Capture and annotate"),IconName::SquareDashed,cx)
        .child(binding("guide-key-capture",Feature::Capture,false))
        .child(binding("guide-key-annotation",Feature::Annotate,false))
        .child(binding("guide-key-custom",Feature::CustomCapture,false))
        .child(description("guide-capture",Role::Group,lang.text(
            "拖选区域后绘制，按 Enter 复制。屏幕标注可直接在桌面上绘制。","Drag to select an area, draw, then press Enter to copy. Annotate screen lets you draw on the desktop."),cx));
    let pictures=section(lang.text("长截图与图片处理","Scrolling and images"),IconName::Images,cx)
        .child(description("guide-scroll",Role::Group,lang.text(
            "截图框选后按 L 滚动截图，按 G 录屏。停止后可预览和剪辑。","Select an area, then press L for scrolling capture or G to record. Stop recording to preview and trim."),cx))
        .child(description("guide-images",Role::Group,image_help,cx));
    let pair = || {
        if layout.available >= layout.rem * 38. {
            h_flex().items_stretch().gap_3()
        } else {
            v_flex().gap_3()
        }
    };
    v_flex()
        .w_full()
        .gap_3()
        .child(pair().child(translation).child(recognition))
        .child(pair().child(capture).child(pictures))
}

#[cfg(test)]
mod tests {
    use super::{Language, ShortcutError, ShortcutStatus, hint};
    #[test]
    fn descriptions_keep_the_active_binding_separate_from_draft_conflicts() {
        for lang in [Language::English, Language::SimplifiedChinese] {
            let live =
                ShortcutStatus::new(Default::default(), Some(Default::default()), None, None);
            let error = Some(ShortcutError::Conflict);
            let unavailable = ShortcutStatus::new(Default::default(), None, error, None);
            let unchanged = ShortcutStatus::new(Default::default(), live.active(), error, None);
            assert_eq!(hint(live, lang, false), None);
            assert!(hint(live, lang, true).is_some());
            assert_ne!(hint(unchanged, lang, false), hint(unavailable, lang, false));
            assert_eq!(hint(unchanged, lang, true), hint(live, lang, true));
        }
    }
}

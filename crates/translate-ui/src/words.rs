use super::{Language, Notice, Provider, SharedString};

pub(super) fn translate_with(provider: Provider, language: Language) -> SharedString {
    let name = provider.name();
    match language {
        Language::SimplifiedChinese => format!("用 {name} 翻译"),
        Language::English => format!("Translate with {name}"),
    }
    .into()
}

macro_rules! labels {
    ($($id:ident, $zh:literal, $en:literal;)*) => {
        pub(super) enum Label { $($id,)* }
        impl Label {
            pub(super) fn get(self, lang:Language)->&'static str{
                match self { $(Self::$id=>lang.text($zh,$en),)* }
            }
        }
    }
}

labels! {
    Title,"翻译","Translate";
    OpenSettings,"翻译设置","Translation settings";
    Close,"关闭","Close";
    Pin,"固定窗口","Keep on top";
    Unpin,"取消固定","Unpin";
    TypeText,"输入要翻译的文字","Enter text to translate";
    Source,"原文","Source text";
    Output,"译文","Translation";
    From,"源语言","Source language";
    Into,"目标语言","Target language";
    CopySource,"复制原文","Copy source";
    History,"剪贴板历史","Clipboard history";
    CopyOutput,"复制译文","Copy translation";
    ReadSource,"朗读原文","Read source aloud";
    ReadOutput,"朗读译文","Read translation aloud";
    StopReading,"停止朗读","Stop reading";
    Copied,"已复制","Copied";
    Working,"翻译中…","Translating…";
    Retry,"重试","Retry";
    SettingsChanged,"翻译设置已更改。请确认服务后重试。","Translation settings changed. Check the service and retry.";
    Stop,"停止","Stop";
    Configure,"设置服务","Set up service";
}

impl Notice {
    pub(super) fn label(self, lang: Language) -> &'static str {
        match self {
            Self::ReadFailed => lang.text(
                "未能读取选区，可以手动输入。",
                "Could not read the selection. Enter text here.",
            ),
            Self::Protected => lang.text("此处的选区受保护。", "The selection is protected."),
            Self::FailedCopy => lang.text(
                "无法安全复制，请重试。",
                "Unable to copy safely. Try again.",
            ),
            Self::ClipboardChanged => lang.text(
                "剪贴板已变化，请重新复制。",
                "Clipboard changed. Copy again.",
            ),
            Self::NoVoice => lang.text(
                "没有适用的语音，请检查语言设置。",
                "No matching voice. Check the language settings.",
            ),
            Self::SpeechFailed => {
                lang.text("无法朗读，请重试。", "Could not play speech. Try again.")
            }
            Self::WindowLimit => {
                lang.text("请先关闭一个固定窗口。", "Close a pinned window first.")
            }
            Self::History => lang.text("未能保存最近命令。", "Could not save the recent command."),
        }
    }
}

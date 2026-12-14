use super::*;

pub(super) enum Label {
    Title,
    Body,
    Close,
    Cancel,
    Settings,
    Working,
    CopyAll,
    CopySelection,
    SelectAll,
    Translate,
    TranslateSelection,
    Retry,
    Copied,
    FailedCopy,
    ClipboardChanged,
}

impl Label {
    pub(super) fn get(self, cx: &App) -> &'static str {
        let (zh, en) = match self {
            Self::Title => ("识别结果", "Recognized text"),
            Self::Body => ("识别出的文字", "Recognized text"),
            Self::Close => ("关闭", "Close"),
            Self::Cancel => ("取消识别", "Cancel recognition"),
            Self::Settings => ("识别设置", "OCR settings"),
            Self::Working => ("正在识别文字…", "Recognizing text…"),
            Self::CopyAll => ("复制全文", "Copy all"),
            Self::CopySelection => ("复制选区", "Copy selection"),
            Self::SelectAll => ("全选", "Select all"),
            Self::Translate => ("翻译", "Translate"),
            Self::TranslateSelection => ("翻译选区", "Translate selection"),
            Self::Retry => ("重试", "Retry"),
            Self::Copied => ("已复制", "Copied"),
            Self::FailedCopy => ("无法复制，请重试。", "Couldn’t copy. Try again."),
            Self::ClipboardChanged => ("剪贴板已更改，请重试。", "Clipboard changed. Try again."),
        };
        cx.global::<Appearance>().language().text(zh, en)
    }
}

pub(super) fn explain(issue: Error, cx: &App) -> &'static str {
    let (zh, en) = match issue {
        Error::Required(lexift_ocr::Pack::Base) => (
            "需要先安装基础包。",
            "Install the base package to recognize text.",
        ),
        Error::Required(lexift_ocr::Pack::Korean) => (
            "当前识别语言需要韩文扩展。",
            "The current language requires the Korean extension.",
        ),
        Error::MissingRuntime => (
            "请检查 Windows 系统组件和 Microsoft Visual C++ x64 运行库。",
            "Check Windows components and the Microsoft Visual C++ x64 runtime.",
        ),
        Error::PendingRemoval => (
            "资源将在重启 Lexift Next 后移除。",
            "Restart Lexift Next to finish removing OCR resources.",
        ),
        Error::Busy => (
            "请等当前识别或资源操作完成后重试。",
            "Wait for the current OCR task to finish and try again.",
        ),
        Error::Integrity | Error::Model | Error::Incompatible => (
            "识别资源不可用，请在设置中检查本地资源。",
            "Check the local packages in OCR settings.",
        ),
        Error::Storage | Error::UnsafePath => (
            "无法安全读取本地资源，请检查资源目录和权限。",
            "Can’t access local resources. Check the package folder and permissions.",
        ),
        Error::Unsupported => (
            "当前设备不支持本地文字识别。",
            "Local recognition isn’t supported on this device.",
        ),
        Error::Language => (
            "请在识别设置中选择可用的语言。",
            "Choose a supported language in OCR settings.",
        ),
        Error::TooLarge => (
            "图片过大，请选择较小的区域。",
            "The image is too large. Select a smaller area.",
        ),
        Error::NoText => (
            "未识别到文字，请选择文字更清晰的区域。",
            "No text found. Select an area with clearer text.",
        ),
        Error::InvalidImage => (
            "无法读取图片，请重新选择。",
            "Can’t read the image. Select another area.",
        ),
        Error::Incomplete => (
            "未能完整识别文字，请缩小选区后重试。",
            "Some lines were incomplete. Try a smaller area.",
        ),
        Error::Cancelled => ("识别已取消。", "Recognition cancelled."),
        _ => ("识别失败，请重试。", "Couldn’t recognize text. Try again."),
    };
    cx.global::<Appearance>().language().text(zh, en)
}

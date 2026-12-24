//! Reserved for evaluating the frozen prompt alternatives. Every nonempty
//! row has its own target-language anchors. No responses are embedded here.
use super::Sample;

pub(super) const CASES: &[Sample] = &[
    Sample {
        id: "archive",
        english: true,
        input: "压缩已完成。\n请检查归档文件。",
        required: &[&["compress"], &["archive"]],
        punctuation: ".",
    },
    Sample {
        id: "preview",
        english: false,
        input: "Print the preview.\nClose the window.",
        required: &[&["打印"], &["关闭", "窗口"]],
        punctuation: "。",
    },
    Sample {
        id: "queue",
        english: true,
        input: "队列中有 18 个文件。\n预计需要 45 秒。\n已完成 60%。",
        required: &[&["file"], &["second"], &["60%"]],
        punctuation: ".",
    },
    Sample {
        id: "timer",
        english: false,
        input: "Wait 7 seconds.\nRecord for 2 minutes.\nSave 3 files.",
        required: &[&["秒"], &["分钟"], &["保存", "文件"]],
        punctuation: "。",
    },
    Sample {
        id: "export",
        english: true,
        input: "选择 CSV 格式。\n\n导出 PDF 文件。",
        required: &[&["csv"], &[], &["pdf", "export"]],
        punctuation: ".",
    },
    Sample {
        id: "devices",
        english: false,
        input: "Check the USB cable.\n\nRestart the GPU driver.",
        required: &[&["usb", "线"], &[], &["gpu", "驱动"]],
        punctuation: "。",
    },
    Sample {
        id: "ranges",
        english: true,
        input: "扫描了 6 页。\n跳过了 2 页。\n还剩 6 页。",
        required: &[&["scan"], &["skip"], &["page"]],
        punctuation: ".",
    },
    Sample {
        id: "cache",
        english: false,
        input: "The cache uses 2.5 MB.\nThe RAM limit is 256 MB.",
        required: &[&["缓存"], &["ram", "限制"]],
        punctuation: "。",
    },
];

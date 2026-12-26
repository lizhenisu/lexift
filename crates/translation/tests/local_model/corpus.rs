use lexift_translation::{Request, SourceLanguage as FromLang, TargetLanguage as ToLang};
use serde_json::{Value, json};

pub(crate) struct Sample {
    pub(crate) id: &'static str,
    pub(crate) english: bool,
    pub(crate) input: &'static str,
    /// The old corpus check uses all anchors together. The additional
    /// experiment also requires each group to stay on its own line.
    pub(crate) required: &'static [&'static [&'static str]],
    pub(crate) punctuation: &'static str,
}

impl Sample {
    pub(crate) fn request(&self) -> Request {
        let (source, target) = if self.english {
            (FromLang::Chinese, ToLang::EnglishUs)
        } else {
            (FromLang::English, ToLang::SimplifiedChinese)
        };
        Request {
            text: self.input.into(),
            source,
            target,
        }
    }

    pub(crate) fn measure(&self, output: &str) -> Value {
        let lower = output.to_lowercase();
        let terms = self
            .required
            .iter()
            .copied()
            .flatten()
            .all(|word| lower.contains(word));
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let numbers = |s: &str| {
            let mut values: Vec<_> = s
                .split(|c: char| !c.is_ascii_digit())
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect();
            values.sort_unstable();
            values
        };
        let layout = |s: &str| {
            s.split('\n')
                .map(|line| line.trim().is_empty())
                .collect::<Vec<_>>()
        };
        let units = if self.id == "count" {
            let compact: String = output.chars().filter(|c| !c.is_whitespace()).collect();
            Some(
                compact.contains("30秒")
                    && (compact.contains("12个文件")
                        || compact.contains("12份文件")
                        || compact.contains("12文件")),
            )
        } else {
            None
        };
        let chinese = output.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}'));
        let ascii = output.chars().any(|c| c.is_ascii_alphabetic());
        json!({
            "source_chars":self.input.chars().count(),"output_chars":output.chars().count(),
            "terms":terms, "digit_order":digits(output)==digits(self.input),
            "numbers":numbers(output)==numbers(self.input),"units":units,
            "layout":layout(output)==layout(self.input),
            "line_count":output.lines().count()==self.input.lines().count(),
            "punctuation":self.punctuation.chars().all(|c|output.contains(c)),
            "script":if self.english {ascii && !chinese}else{chinese},
        })
    }
}

pub(crate) const SAMPLES: &[Sample] = &[
    Sample {
        id: "open",
        english: true,
        input: "打开设置。",
        required: &[&["open", "setting"]],
        punctuation: ".",
    },
    Sample {
        id: "copy",
        english: false,
        input: "Copy the text.",
        required: &[&["复制", "文"]],
        punctuation: "。",
    },
    Sample {
        id: "count",
        english: false,
        input: "Save 12 files in 30 seconds.",
        required: &[&["保存", "文件", "秒"]],
        punctuation: "。",
    },
    Sample {
        id: "version",
        english: true,
        input: "版本 2.5.0 已发布。",
        required: &[&["version", "2.5.0"]],
        punctuation: ".",
    },
    Sample {
        id: "two-lines",
        english: true,
        input: "打开文件。\n保存图片。",
        required: &[&["open", "file"], &["save"]],
        punctuation: ".",
    },
    Sample {
        id: "question",
        english: false,
        input: "Are you ready?",
        required: &[&["准备"]],
        punctuation: "？",
    },
    Sample {
        id: "technical",
        english: false,
        input: "Restart the HTTP server on port 8080.",
        required: &[&["http", "端口", "服务器"]],
        punctuation: "。",
    },
    Sample {
        id: "empty-space",
        english: true,
        input: "总计 24 页。\n\n已打印 12 页。",
        required: &[&["page"], &[], &["print"]],
        punctuation: ".",
    },
    Sample {
        id: "editor",
        english: false,
        input: "Close the editor without saving.",
        required: &[&["关闭", "编辑", "保存"]],
        punctuation: "。",
    },
    Sample {
        id: "delay",
        english: true,
        input: "下载将在 15 秒后开始。",
        required: &[&["download", "second"]],
        punctuation: ".",
    },
    Sample {
        id: "shortcut",
        english: false,
        input: "Press Ctrl+S to save changes.",
        required: &[&["ctrl+s", "保存"]],
        punctuation: "。",
    },
    Sample {
        id: "progress",
        english: true,
        input: "已完成 75%。",
        required: &[&["75%"]],
        punctuation: ".",
    },
    Sample {
        id: "server",
        english: true,
        input: "无法连接到服务器。\n请稍后重试。",
        required: &[&["server"], &["again"]],
        punctuation: ".",
    },
    Sample {
        id: "tomorrow",
        english: false,
        input: "See you tomorrow!",
        required: &[&["明天"]],
        punctuation: "！",
    },
    Sample {
        id: "warning",
        english: false,
        input: "Do not delete this folder.",
        required: &[&["删除", "文件夹"]],
        punctuation: "。",
    },
    Sample {
        id: "pause",
        english: true,
        input: "如何暂停录制？",
        required: &[&["pause", "record"]],
        punctuation: "?",
    },
];

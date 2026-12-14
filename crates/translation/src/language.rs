use serde::{Deserialize, Serialize};

macro_rules! languages {
    ($name:ident, $default:ident, $( $variant:ident => ($tag:literal, $api:literal, $zh:literal, $en:literal) ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $tag)] $variant),+
        }
        impl Default for $name {
            fn default() -> Self { Self::$default }
        }
        impl $name {
            pub const ALL: [Self; [$(Self::$variant),+].len()] = [$(Self::$variant),+];
            pub const fn code(self) -> &'static str {
                match self { $(Self::$variant => $tag),+ }
            }
            pub const fn zh(self) -> &'static str {
                match self { $(Self::$variant => $zh),+ }
            }
            pub const fn en(self) -> &'static str {
                match self { $(Self::$variant => $en),+ }
            }
            pub const fn deepl_code(self) -> &'static str {
                match self { $(Self::$variant => $api),+ }
            }
        }
    }
}

languages!(SourceLanguage, Auto,
    Auto => ("auto", "", "自动检测", "Detect language"),
    English => ("en-US", "EN", "英语", "English"),
    Chinese => ("zh-CN", "ZH", "中文", "Chinese"),
    Japanese => ("ja", "JA", "日语", "Japanese"),
    Korean => ("ko", "KO", "韩语", "Korean"),
    German => ("de", "DE", "德语", "German"),
    French => ("fr", "FR", "法语", "French"),
    Spanish => ("es", "ES", "西班牙语", "Spanish"),
    Italian => ("it", "IT", "意大利语", "Italian"),
    Portuguese => ("pt-PT", "PT", "葡萄牙语", "Portuguese"),
);

languages!(TargetLanguage, SimplifiedChinese,
    SimplifiedChinese => ("zh-CN", "ZH-HANS", "简体中文", "Simplified Chinese"),
    TraditionalChinese => ("zh-TW", "ZH-HANT", "繁体中文", "Traditional Chinese"),
    EnglishUs => ("en-US", "EN-US", "英语（美国）", "English (US)"),
    EnglishUk => ("en-GB", "EN-GB", "英语（英国）", "English (UK)"),
    Japanese => ("ja", "JA", "日语", "Japanese"),
    Korean => ("ko", "KO", "韩语", "Korean"),
    German => ("de", "DE", "德语", "German"),
    French => ("fr", "FR", "法语", "French"),
    Spanish => ("es", "ES", "西班牙语", "Spanish"),
    Italian => ("it", "IT", "意大利语", "Italian"),
    PortuguesePortugal => ("pt-PT", "PT-PT", "葡萄牙语（葡萄牙）", "Portuguese (Portugal)"),
    PortugueseBrazil => ("pt-BR", "PT-BR", "葡萄牙语（巴西）", "Portuguese (Brazil)"),
);

impl SourceLanguage {
    pub fn detected(tag: &str) -> Option<Self> {
        let head = tag.split(['-', '_']).next()?;
        Self::ALL.into_iter().find(|language| {
            *language != Self::Auto && language.deepl_code().eq_ignore_ascii_case(head)
        })
    }
}

use std::fmt;

macro_rules! errors {
    ($( $case:ident => ($zh:literal, $en:literal) ),+ $(,)?) => {
        /// Never include a request body, URL, service response or credential in an error.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum Error { $( $case ),+ }
        impl Error {
            pub const fn zh(self) -> &'static str { match self { $(Self::$case => $zh),+ } }
            pub const fn en(self) -> &'static str { match self { $(Self::$case => $en),+ } }
        }
    }
}

errors! {
    Cancelled => ("已取消。","Canceled."),
    Busy => ("服务正忙，请稍后重试。","The service is busy. Try again later."),
    EmptyInput => ("请输入要翻译的内容。","Enter text to translate."),
    TooLarge => ("内容过长，请分段翻译。","The text is too long. Translate it in smaller parts."),
    Disabled => ("翻译服务已停用。","This translation service is disabled."),
    MissingKey => ("请先设置 API 密钥。","Set an API key first."),
    InvalidSecret => ("密钥或请求头值无效。","The key or header value is invalid."),
    Credentials => ("无法访问凭据管理器，请重试。","Could not access stored credentials. Try again."),
    Cleanup => ("无法清理旧凭据，请重试。","Could not remove an old credential. Try again."),
    InvalidAddress => ("请输入有效的服务地址。","Enter a valid service URL."),
    Insecure => ("远程服务需要安全的 HTTPS 连接。","Use HTTPS for remote services."),
    Restricted => ("隔离模式只允许本机回环服务。","Only loopback services are allowed in this profile."),
    InvalidHeader => ("请求头名称或值无效。","Invalid request header name or value."),
    DuplicateHeader => ("请求头名称重复。","Duplicate header name."),
    AuthenticationConflict => ("请选择一种认证方式。","Choose one authentication method."),
    InvalidParameters => ("请检查温度和 Top-P 的范围。","Check the temperature and top-p ranges."),
    Reasoning => ("该模型不支持所选思考模式。","This thinking mode is not supported by the model."),
    InvalidPrompt => ("提示词须包含 {target_language}，且不能超过 32 KiB。","Include {target_language} in the prompt and keep it within 32 KiB."),
    InvalidConfig => ("翻译设置已损坏，原文件已保留。","Translation settings are invalid. The original file was kept."),
    FutureVersion => ("此翻译设置来自更新版本。","These translation settings require a newer version."),
    Storage => ("无法读写翻译设置，请重试。","Could not access translation settings. Try again."),
    Conflict => ("翻译设置已有变更，请重新加载。","Translation settings changed. Reload before saving."),
    NoModel => ("请先选择翻译模型。","Select a translation model first."),
    Unavailable => ("模型不可用，请重新同步或选择其他模型。","Model unavailable. Sync again or choose another model."),
    InvalidCatalog => ("无法读取模型目录。","Could not read the model list."),
    TooManyModels => ("模型数量超过上限。","The model list is too large."),
    Unsupported => ("当前服务不支持此操作。","This operation is not supported by the service."),
    Connect => ("无法连接服务，请检查地址和网络。","Could not connect. Check the service address and network."),
    Timeout => ("请求超时，请重试。","The request timed out. Try again."),
    Redirect => ("服务请求发生重定向，请检查地址。","The service attempted to redirect. Check its URL."),
    BadRequest => ("服务拒绝了请求，请检查设置。","The request was rejected. Check the service settings."),
    Unauthorized => ("认证失败，请检查密钥或请求头。","Authentication failed. Check the key or headers."),
    NotFound => ("未找到服务或模型，请检查地址。","Service or model not found. Check the URL."),
    RateLimited => ("请求过于频繁，请稍后重试。","Request limit reached. Try again later."),
    Quota => ("服务额度已用完。","The service quota is exhausted."),
    Service => ("服务暂时不可用，请稍后重试。","The service is unavailable. Try again later."),
    InvalidResponse => ("服务返回了无效数据。","The service returned an invalid response."),
    ResponseTooLarge => ("服务响应超过大小上限。","The response exceeds the size limit."),
    Incomplete => ("服务未返回完整译文。","The translation was incomplete."),
    EmptyResult => ("服务未返回译文。","No translation was returned."),
    Network => ("连接已中断，请检查网络。","The connection was interrupted. Check your network.")
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.en())
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

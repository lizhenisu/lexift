use super::*;

macro_rules! labels {
    ($($key:ident=>($zh:literal,$en:literal)),+ $(,)?)=>{
        #[derive(Clone, Copy)]
        pub(super) enum Label { $($key),+ }
        impl Label {
            pub(super) const fn get(self,lang:Language)->&'static str {
                match (self,lang) {
                    $((Self::$key, Language::English)=>$en,
                      (Self::$key, Language::SimplifiedChinese)=>$zh),+
                }
            }
        }
    }
}

labels! {
    Page=>("文字识别","Text recognition"),
    Enabled=>("启用文字识别","Enable text recognition"),
    Privacy=>("在本机识别文字。翻译时，原文会发送给所选服务。","Recognition runs on this device. Translation sends recognized text to your chosen service."),
    Language=>("识别语言","Recognition language"),
    Automatic=>("自动检测","Detect automatically"),
    Interface=>("跟随界面语言","Use app language"),
    KoreanAuto=>("自动检测时包含韩文","Include Korean in auto-detection"),
    KoreanHint=>("可改善韩文混排识别，耗时和内存用量会增加。","Improves mixed Korean text recognition and uses more time and memory."),
    Resources=>("本地资源","Local resources"),
    Base=>("基础包","Base package"),
    Korean=>("韩文扩展","Korean extension"),
    DownloadSize=>("下载大小","Download size"),
    OnDisk=>("磁盘占用","On disk"),
    Detection=>("文字检测模型","Text detection"),
    Reading=>("多语言识别模型和字典","Multilingual model and dictionary"),
    Runtime=>("运行库和许可","Runtime and licenses"),
    KoreanReading=>("韩文识别模型和字典","Korean model and dictionary"),
    License=>("许可","Licenses"),
    Details=>("查看组成","Package contents"),
    Ready=>("可用","Ready"),
    Missing=>("未安装","Not installed"),
    Damaged=>("已损坏","Damaged"),
    Pending=>("等待重启","Restart required"),
    Checking=>("正在检查本地资源…","Checking local resources…"),
    Verifying=>("正在校验…","Verifying…"),
    Installing=>("正在安装…","Installing…"),
    Removing=>("正在移除…","Removing…"),
    Download=>("下载…","Download…"),
    Install=>("安装…","Install…"),
    Remove=>("移除…","Remove…"),
    Repair=>("修复…","Repair…"),
    Retry=>("重试","Retry"),
    Refresh=>("刷新","Refresh"),
    Cancel=>("取消","Cancel"),
    Cancelling=>("正在取消…","Cancelling…"),
    AgreeRemove=>("移除","Remove"),
    AgreeDownload=>("下载","Download"),
    AgreeInstall=>("安装","Install"),
    RemoveBaseTitle=>("移除基础包和韩文扩展？","Remove both OCR packages?"),
    RemoveBaseNote=>("依赖此包的韩文扩展也会移除。若运行库仍在使用，重启 Lexift Next 后会完成清理。","This also removes the Korean extension. If the runtime is in use, removal finishes when Lexift Next restarts."),
    RemoveKoreanTitle=>("移除韩文扩展？","Remove the Korean extension?"),
    RemoveKoreanNote=>("基础包会保留。要继续识别韩文，需重新安装此扩展。","The base package stays installed. Reinstall this extension to recognize Korean again."),
    PendingNote=>("重启 Lexift Next 即可完成移除。","Restart Lexift Next to finish removal."),
    NeedBase=>("请先安装基础包。","Install the base package first."),
    NeedKorean=>("当前识别语言需要韩文扩展。","The current language setting requires the Korean extension."),
    CaptureBusy=>("识别结束后可管理本地资源。","Finish recognition before changing local resources."),
    SaveFailed=>("偏好未保存，请检查写入权限后重试。","The setting wasn’t saved. Check write permissions and retry."),
    Unavailable=>("暂时无法使用文字识别设置。","Text recognition settings are unavailable."),
    Network=>("下载失败，请检查网络连接后重试。","Download failed. Check your connection and retry."),
    Timeout=>("下载超时，请重试。","Download timed out. Try again."),
    Integrity=>("资源校验失败，请重新安装。","Package verification failed. Install it again."),
    Incompatible=>("此资源与当前版本不兼容。","This package is incompatible with this version."),
    Unsafe=>("资源目录含无法确认归属的文件或链接，已停止操作。","The resource folder contains an unknown file or link. The operation stopped."),
    Storage=>("无法访问本地资源，请检查磁盘空间和权限。","Can’t access local resources. Check disk space and permissions."),
    Unsupported=>("此设备不支持本地识别。","Local recognition isn’t supported on this device."),
    MissingRuntime=>("请检查 Windows 系统组件和 Microsoft Visual C++ x64 运行库。","Check Windows components and the Microsoft Visual C++ x64 runtime."),
    Error=>("操作失败，请刷新后重试。","Couldn’t complete the operation. Refresh and try again."),
}

pub(super) fn lang(cx: &App) -> Language {
    cx.global::<Appearance>().language()
}
pub(super) fn text(cx: &App, label: Label) -> &'static str {
    label.get(lang(cx))
}

pub(super) fn failure(error: Error) -> Label {
    match error {
        Error::Busy => Label::CaptureBusy,
        Error::PendingRemoval => Label::PendingNote,
        Error::Required(Pack::Korean) => Label::NeedKorean,
        Error::Required(Pack::Base) => Label::NeedBase,
        Error::Network => Label::Network,
        Error::Timeout => Label::Timeout,
        Error::Integrity => Label::Integrity,
        Error::Incompatible => Label::Incompatible,
        Error::UnsafePath => Label::Unsafe,
        Error::Storage => Label::Storage,
        Error::Unsupported => Label::Unsupported,
        Error::MissingRuntime => Label::MissingRuntime,
        _ => Label::Error,
    }
}

pub(super) const fn package(pack: Pack) -> Label {
    match pack {
        Pack::Base => Label::Base,
        Pack::Korean => Label::Korean,
    }
}

pub(super) fn mib(bytes: u64) -> String {
    if bytes == 0 {
        return "0 MiB".into();
    }
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 104858 {
        return format!("{:.1} KiB", bytes as f64 / 1024.);
    }
    format!("{:.1} MiB", bytes as f64 / 1048576.)
}

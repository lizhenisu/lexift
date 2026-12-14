use super::*;

macro_rules! labels {
    ($($key:ident=>($zh:literal,$en:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Eq, PartialEq)]
        pub(super) enum Label { $($key),+ }
        impl Label {
            pub(super) const fn get(self,language:Language)->&'static str {
                match (self,language) {
                    $((Self::$key, Language::English)=>$en,
                      (Self::$key, Language::SimplifiedChinese)=>$zh),+
                }
            }
        }
    };
}
labels! {
    Page=>("截图","Screenshots"),
    Saving=>("复制与保存","Copy & save"),
    Selection=>("选区","Selection"),
    Scrolling=>("长截图","Scrolling"),
    PinCopy=>("贴图时同时复制","Copy when pinning"),
    AutoSave=>("复制截图后自动保存 PNG","Auto-save copied screenshots as PNG"),
    Directory=>("快速保存目录","Quick save folder"),
    NoDirectory=>("首次快速保存时选择","Choose on first quick save"),
    Choose=>("选择文件夹…","Choose folder…"),
    Change=>("更改…","Change…"),
    Prefix=>("文件名前缀","File name prefix"),
    Invalid=>("请输入 1 至 32 个可用于 Windows 文件名的字符。","Enter 1 to 32 characters valid in a Windows file name."),
    Example=>("示例","Example"),
    Restore=>("恢复默认","Restore default"),
    Save=>("保存","Save"),
    DefaultMode=>("默认选区模式","Default selection mode"),
    Rectangle=>("矩形","Rectangle"),
    Freehand=>("自由手绘","Freehand"),
    Polygon=>("多边形","Polygon"),
    Windows=>("多窗口","Multiple windows"),
    AskMode=>("询问是否记住本次模式","Ask to remember the current mode"),
    ConfirmSmallPin=>("小尺寸贴图前确认","Confirm before pinning a small image"),
    Radius=>("多边形圆角","Polygon corner radius"),
    Entry=>("进入长截图时","When starting a scrolling capture"),
    Manual=>("等待开始","Wait to start"),
    StartStop=>("显示开始和停止按钮","Show start and stop button"),
    Vertical=>("纵向开始","Start vertically"),
    Horizontal=>("横向开始","Start horizontally"),
    AutoTrim=>("反向滚动时自动裁剪","Trim when scrolling back"),
    Shortcuts=>("响应长截图快捷键","Use scrolling capture shortcuts"),
    ShortcutsOff=>("包括 Esc 和 Ctrl+W 在内的快捷键已停用，可用鼠标操作工具栏。","Use the toolbar with your mouse. Shortcuts including Esc and Ctrl+W are off."),
    ConfirmClearLong=>("清空长截图前确认","Confirm before clearing a scrolling capture"),
    Retry=>("重试","Retry"),
    Failed=>("未能保存更改，请重试。","Couldn’t save this change. Try again."),
    ChooseFailed=>("无法使用该文件夹，请重新选择。","Can’t use this folder. Choose another one."),
    Unavailable=>("暂时无法读取截图设置。","Screenshot settings are unavailable."),
}
pub(super) fn language(cx: &App) -> Language {
    cx.global::<Appearance>().language()
}
pub(super) fn text(cx: &App, label: Label) -> &'static str {
    label.get(language(cx))
}

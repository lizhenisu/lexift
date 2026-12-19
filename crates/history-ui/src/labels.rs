use super::*;

macro_rules! labels {
    ($($key:ident=>($zh:literal,$en:literal)),+ $(,)?) => {
        #[derive(Clone,Copy,Eq,PartialEq)]
        pub(super) enum Label { $($key),+ }
        impl Label {
            pub(super) fn get(self,cx:&App)->&'static str {
                let language=cx.global::<Appearance>().language();
                match (self,language) {
                    $((Self::$key, Language::English)=>$en,
                      (Self::$key, Language::SimplifiedChinese)=>$zh),+
                }
            }
        }
    };
}
labels! {
    Clipboard=>("剪贴板历史","Clipboard history"),
    Enable=>("启用剪贴板历史","Enable clipboard history"),
    Consent=>("启用后会读取当前及之后复制的文字，在本机加密保存。可在设置中暂停记录。","Save the current clipboard text and future copies, encrypted on this device. Pause recording in Settings at any time."),
    Record=>("记录剪贴板文字","Record clipboard text"),
    Recording=>("正在记录","Recording"),
    Paused=>("已暂停","Paused"),
    Off=>("未启用","Off"),
    Empty=>("还没有记录","No entries yet"),
    CopyText=>("复制文字后会显示在这里。","Text you copy will appear here."),
    PauseNote=>("暂停后保留已有记录，不再读取新内容。","Pausing keeps saved entries and stops reading new copies."),
    Limit=>("保留条数","Entries to keep"),
    Range=>("请输入 10 至 200 的整数。","Enter a whole number from 10 to 200."),
    Apply=>("应用","Apply"),
    ClearText=>("清空剪贴板历史","Clear clipboard history"),
    ClearTextQuestion=>("清空剪贴板历史？","Clear clipboard history?"),
    ClearTextWarning=>("将删除本机保存的所有剪贴板文字。此操作无法撤销。","All clipboard text saved on this device will be deleted. This cannot be undone."),
    Settings=>("历史设置","History settings"),
    Paste=>("粘贴","Paste"),
    ClickPaste=>("单击记录粘贴到当前输入框","Click an entry to paste into the active field"),
    ShortPaste=>("单击记录粘贴","Click to paste"),
    Copy=>("复制","Copy"),
    Copied=>("已复制","Copied"),
    Copying=>("正在复制","Copying"),
    Pasting=>("正在粘贴","Pasting"),
    Delete=>("删除","Delete"),
    ConfirmDelete=>("再次单击以删除","Click again to delete"),
    Retry=>("重试","Retry"),
    PinWindow=>("固定窗口","Pin window"),
    UnpinWindow=>("取消固定","Unpin window"),
    Close=>("关闭","Close"),
    Cancel=>("取消","Cancel"),
    Clear=>("清空","Clear"),
    Dismiss=>("关闭提示","Dismiss message"),
    Corrupt=>("无法解密历史文件。原件已保留，清空后可重新记录。","Can’t read the encrypted history. The original file is intact. Clear it to resume recording."),
    Storage=>("历史记录未能保存，请重试。","Couldn’t save history. Try again."),
    ClearFailed=>("未能清空历史，请再次确认。","Couldn’t clear history. Confirm again to retry."),
    DeleteFailed=>("未能删除记录，请再次确认。","Couldn’t delete this entry. Confirm again to retry."),
    CompactDeleteFailed=>("未能删除记录，请再次确认。","Couldn’t delete. Confirm to retry."),
    EnableRecording=>("未能启用记录，请重试。","Couldn’t start recording. Try again."),
    PauseRecording=>("未能暂停记录，请重试。","Couldn’t pause recording. Try again."),
    RetentionLimit=>("保留条数未保存，请重新应用。","Couldn’t save the limit. Select Apply to try again."),
    Changed=>("内容已更改，请重试。","The contents changed. Try again."),
    Monitoring=>("暂时无法记录剪贴板文字。","Clipboard recording is unavailable."),
    ReadFailed=>("未能读取本次复制的文字。","Couldn’t read the copied text."),
    UnsupportedTarget=>("请先单击一个可编辑的输入框。","Click an editable text field first."),
    ClipboardError=>("无法写入剪贴板，请稍后重试。","Can’t write to the clipboard. Try again later."),
    PasteError=>("无法粘贴到当前输入框。","Can’t paste into the active field."),
    TooLarge=>("内容过大，未加入历史记录。","This item is too large for history."),
    Busy=>("操作尚未结束，请稍候。","An operation is still in progress."),
    Unavailable=>("历史记录暂时不可用。","History is unavailable."),
    ImageError=>("图片操作失败，请重试。","Couldn’t complete this image action. Try again."),
    ImageHistoryFull=>("图片已保存。历史容量不足，已保留原记录。","Image saved. History is full, so the previous entry was kept."),
    ImageHistoryUpdate=>("图片已保存。未能更新历史，已保留原记录。","Image saved. History couldn’t update, so the previous entry was kept."),
    Images=>("图片历史","Image history"),
    ImageEmpty=>("还没有图片","No images yet"),
    ImageHint=>("本次运行中复制、保存或贴出的图片会显示在这里。","Images you copy, save or pin during this session will appear here."),
    Session=>("仅本次运行","This session"),
    ClearImages=>("清空图片历史","Clear image history"),
    ClearImagesQuestion=>("清空图片历史？","Clear image history?"),
    ClearImagesWarning=>("将清空本次图片历史，已保存的文件和贴图会保留。","Saved files and pinned images will stay."),
    Edit=>("编辑","Edit"),
    Save=>("保存图片…","Save image…"),
    PinImage=>("贴图","Pin image"),
    Screenshot=>("截图","Screenshot"),
    Scrolling=>("长截图","Scrolling capture"),
    CompactScrolling=>("长截图","Long image"),
    Imported=>("导入图片","Imported image"),
    Editing=>("请先结束当前编辑，再操作历史图片。","Finish the current edit to use this image."),
    Preview=>("图片预览","Image preview"),
}

impl Failure {
    pub(super) fn label(self) -> Label {
        match self {
            Self::Corrupt => Label::Corrupt,
            Self::Storage => Label::Storage,
            Self::ClearFailed => Label::ClearFailed,
            Self::DeleteFailed => Label::DeleteFailed,
            Self::EnableRecording => Label::EnableRecording,
            Self::PauseRecording => Label::PauseRecording,
            Self::RetentionLimit => Label::RetentionLimit,
            Self::Monitoring => Label::Monitoring,
            Self::ReadFailed(_) => Label::ReadFailed,
            Self::Clipboard => Label::ClipboardError,
            Self::Paste => Label::PasteError,
            Self::UnsupportedTarget => Label::UnsupportedTarget,
            Self::TooLarge => Label::TooLarge,
            Self::Busy => Label::Busy,
            Self::Unavailable => Label::Unavailable,
            Self::Changed => Label::Changed,
            Self::Image => Label::ImageError,
            Self::ImageHistoryFull => Label::ImageHistoryFull,
            Self::ImageHistoryUpdate => Label::ImageHistoryUpdate,
        }
    }
}

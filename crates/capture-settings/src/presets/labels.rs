use super::*;

macro_rules! copy {
    ($($key:ident: $zh:literal,$en:literal;)*)=> {
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub(super) enum L { $($key,)* }
        impl L {
            pub(super) fn get(self,cx:&App)->&'static str {
                let (zh,en)=match self {$(Self::$key=>($zh,$en),)*};
                cx.global::<Appearance>().language().text(zh,en)
            }
        }
    };
}

copy! {
    Title:"截图预设","Capture presets";
    Add:"新建预设","New preset";
    New:"新建","New";
    Done:"完成","Done";
    Save:"保存","Save";
    Name:"名称","Name";
    Description:"描述（可选）","Description (optional)";
    Size:"固定尺寸","Fixed size";
    Position:"固定位置","Fixed position";
    Delay:"截图延迟","Capture delay";
    None:"无延迟","No delay";
    Width:"宽度","Width";
    Height:"高度","Height";
    Lock:"锁定比例","Lock aspect ratio";
    Unlock:"解除比例锁定","Unlock aspect ratio";
    X:"横坐标","X coordinate";
    Y:"纵坐标","Y coordinate";
    Remove:"删除","Delete";
    Reset:"重置预设","Reset presets";
    DeleteTitle:"删除此预设？","Delete this preset?";
    ResetTitle:"重置全部截图预设？","Reset all capture presets?";
    ResetBody:"将移除所有自定义参数。已保存的区域不受影响。","This removes all custom capture parameters. Saved regions are unaffected.";
    DiscardTitle:"放弃未保存的更改？","Discard unsaved changes?";
    Discard:"放弃更改","Discard";
    Cancel:"取消","Cancel";
    Duplicate:"复制预设","Duplicate";
    CopySuffix:"副本","copy";
    Empty:"还没有预设","No presets yet";
    EmptyHint:"填写右侧参数并保存，便可在截图和保存时选用。","Save a preset here to use it when capturing or saving an image.";
    NameInvalid:"请输入 1 至 64 个字符的名称。","Enter a name with 1 to 64 characters.";
    DescriptionInvalid:"描述请控制在 256 个字符内。","Keep the description to 256 characters.";
    DuplicateName:"名称已被占用，请换一个名称。","This name is already in use.";
    BadSize:"请输入有效的正整数宽高。","Enter positive whole numbers for both dimensions.";
    BadPosition:"请输入有效的整数坐标。","Enter whole numbers for both coordinates.";
    LocationOrSize:"请固定尺寸或位置。","Set a fixed size or position.";
    Full:"最多可保存 100 个预设。","You can save up to 100 presets.";
    Invalid:"无法应用预设，请检查参数。","Check the preset values and try again.";
    Failed:"未能保存预设，请重试。","Couldn’t save the presets. Try again.";
    Saving:"正在保存…","Saving…";
}

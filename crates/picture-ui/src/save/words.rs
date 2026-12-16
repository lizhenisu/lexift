use super::*;

macro_rules! labels {
    ($($key:ident: $zh:literal,$en:literal;)*)=> {
        #[derive(Clone,Copy)]
        pub(super) enum Text{ $($key,)* }
        impl Text {
            pub(super) fn get(self,cx:&App)->&'static str{
                let (zh,en)=match self {$(Self::$key=>($zh,$en),)*};
                cx.global::<Appearance>().language().text(zh,en)
            }
        }
    };
}

labels! {
    Preview:"输出预览","Output preview";
    Size:"输出尺寸","Output size";
    UsePixels:"使用像素","Use pixels";
    Percent:"使用百分比","Use percentages";
    Original:"原始尺寸","Original size";
    Custom:"自定义","Custom";
    Last:"上次截图区域","Last capture area";
    Presets:"选择尺寸预设","Choose a size preset";
    Manage:"管理截图预设","Manage capture presets";
    AddPreset:"添加到截图预设","Add to capture presets";
    Lock:"锁定比例","Lock aspect ratio";
    Unlock:"解除比例锁定","Unlock aspect ratio";
    Restore:"恢复原始尺寸","Restore original size";
    InvalidSize:"宽高必须大于零，总像素不能超过 4000 万。","Use positive dimensions up to 40 million pixels total.";
    Location:"保存位置","Save location";
    Folder:"选择文件夹…","Choose a folder…";
    Directory:"更改保存位置","Change save location";
    Output:"输出目录","Output folder";
    Tags:"常用目录","Saved folders";
    AddTag:"添加常用目录","Add a saved folder";
    EditTag:"编辑常用目录","Edit saved folder";
    Tag:"目录名称（可选）","Folder label (optional)";
    Delete:"移除目录标签","Remove folder shortcut";
    DeleteTitle:"移除此目录标签？","Remove this shortcut?";
    DeleteBody:"文件夹和其中的文件会保留在原处。","The folder and its files will stay where they are.";
    Remove:"移除","Remove";
    Duplicate:"此目录已在列表中。","This folder is already saved.";
    TagsFull:"最多可保存 32 个常用目录。","You can save up to 32 folders.";
    TagsFailed:"未能保存常用目录，请重试。","Couldn’t update saved folders. Try again.";
    BadTag:"名称请控制在 64 个字符内。","Use up to 64 characters for the label.";
    BadDirectory:"无法使用此目录，请选择本地文件夹。","Choose an available local folder.";
    BadPaste:"请粘贴单个本地文件的完整路径或有效文件名。","Paste a single local file path or a valid file name.";
    Busy:"正在更新…","Updating…";
    Offline:"无法读取已保存的参数，仍可导出图片。","Saved preferences are unavailable. You can still export.";
    OnlyPng:"异形选区使用透明 PNG","Shaped selections use transparent PNG";
}

use gpui_kit::App;
use lexift_picture::Error;
use lexift_ui::Appearance;

macro_rules! labels {
    ($($id:ident: $zh:literal,$en:literal;)*)=>{
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        pub(crate) enum Label{ $($id,)* }
        impl Label{
            pub fn get(self,cx:&App)->&'static str{
                let (zh,en)=match self{$(Self::$id=>($zh,$en),)*};
                cx.global::<Appearance>().language().text(zh,en)
            }
        }
    }
}
labels! {
    Title:"图片编辑器","Image editor";
    PinTitle:"图片贴图","Pinned image";
    WindowSettings:"窗口设置","Window settings";
    Canvas:"图片画布","Image canvas";
    Annotate:"标注","Annotate";
    Browse:"浏览","Browse";
    Close:"关闭","Close";
    Done:"完成","Done";
    Save:"保存","Save";
    SaveAs:"另存为…","Save as…";
    SaveImage:"保存图片","Save image";
    FileName:"文件名","File name";
    Format:"保存格式","File format";
    Transparent:"保留透明度","Preserves transparency";
    Flattened:"白色背景 · 质量 95%","White background · 95% quality";
    NameError:"请输入有效文件名，并检查格式与扩展名是否一致。","Enter a valid name with the matching extension.";
    Replace:"替换文件","Replace file";
    Exists:"同名文件已存在，要替换它吗？","A file with this name exists. Replace it?";
    Back:"返回","Back";
    Copy:"复制图片","Copy image";
    Pin:"贴到屏幕","Pin to screen";
    Ocr:"识别并复制","Recognize and copy";
    ViewText:"识别并查看","Recognize and view";
    StopOcr:"取消识别","Cancel recognition";
    Reading:"正在识别文字…","Recognizing text…";
    Edit:"编辑图片","Edit image";
    StopEditing:"完成编辑","Finish editing";
    More:"更多操作","More actions";
    Undo:"撤销","Undo";
    Redo:"重做","Redo";
    Crop:"裁剪","Crop";
    ApplyCrop:"应用裁剪","Apply crop";
    RotateLeft:"向左旋转","Rotate left";
    RotateRight:"向右旋转","Rotate right";
    FlipHorizontal:"水平翻转","Flip horizontally";
    FlipVertical:"垂直翻转","Flip vertically";
    Resize:"调整图片大小…","Resize image…";
    ResizeTitle:"调整图片大小","Resize image";
    ImageWidth:"宽度","Width";
    ImageHeight:"高度","Height";
    Original:"恢复原始比例","Reset scale";
    Actual:"实际像素","Actual size";
    Fit:"适应窗口","Fit to window";
    ZoomIn:"放大","Zoom in";
    ZoomOut:"缩小","Zoom out";
    Zoom:"缩放","Zoom";
    FitWork:"适应工作区","Fit to work area";
    Color:"调整颜色","Adjust colors";
    Grayscale:"灰度","Grayscale";
    Invert:"反色","Invert colors";
    Brightness:"亮度","Brightness";
    Contrast:"对比度","Contrast";
    ResetColor:"恢复原色","Reset color";
    ResetCrop:"选择整图","Select full image";
    Direction:"旋转与翻转","Rotate and flip";
    ShowMarks:"显示标注","Show annotations";
    HideMarks:"隐藏标注","Hide annotations";
    Topmost:"置顶","Always on top";
    Shadow:"窗口阴影","Window shadow";
    Locked:"锁定位置和大小","Lock position and size";
    PassThrough:"鼠标穿透","Click through";
    Opacity:"不透明度","Opacity";
    Hide:"隐藏贴图","Hide pin";
    Confirm:"是否保存更改？","Save changes?";
    Unsaved:"关闭后，未保存的更改将丢失。","Closing will discard unsaved changes.";
    Discard:"放弃更改","Discard";
    Apply:"应用","Apply";
    Cancel:"取消","Cancel";
    Text:"编辑文字","Edit text";
    Processing:"正在处理图片…","Processing image…";
    Saving:"正在保存图片…","Saving image…";
    Retry:"重试","Retry";
    Limit:"图片超出尺寸或内存限制","Image exceeds the size or memory limit";
    InvalidSize:"请输入有效的像素尺寸","Enter valid pixel dimensions";
    PixelCount:"请输入正整数像素值","Enter a positive whole number of pixels.";
    PasteSize:"无法粘贴，请输入一个像素值","Couldn’t paste. Enter one pixel value.";
    Busy:"请等待当前操作完成","Wait for the current operation";
    Conflict:"目标文件已更改，请另存为新文件","File changed. Save a new copy.";
    Read:"无法读取图片","Couldn’t read the image";
    Write:"无法保存图片","Couldn’t save the image";
    Render:"无法生成图片预览","Couldn’t render the image";
    Unavailable:"此操作当前不可用","This action is unavailable";
}
pub fn issue(value: Error) -> Label {
    match value {
        Error::OutOfMemory | Error::TooLarge | Error::Limit => Label::Limit,
        Error::InvalidSize => Label::InvalidSize,
        Error::Conflict => Label::Conflict,
        Error::Read | Error::Unsupported | Error::InvalidSource | Error::Corrupt => Label::Read,
        Error::Write | Error::InvalidName => Label::Write,
        Error::Busy => Label::Busy,
        Error::Render => Label::Render,
        _ => Label::Unavailable,
    }
}

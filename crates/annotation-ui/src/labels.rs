//! Paired semantic labels for the canvas and its controls.
use gpui_kit::{App, assets::IconName};
use lexift_annotation::{Endpoint, Tool};
use lexift_ui::Appearance;

macro_rules! labels {
    ($($id:ident: $zh:literal,$en:literal;)*)=>{
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        pub(crate) enum Label{$($id,)*}
        impl Label{
            pub(crate) fn get(self,cx:&App)->&'static str{
                let (zh,en)=match self{$(Self::$id=>($zh,$en),)*};
                cx.global::<Appearance>().language().text(zh,en)
            }
        }
    }
}

labels! {
    Tools:"标注工具","Annotation tools";
    Properties:"工具属性","Tool settings";
    Move:"移动工具条","Move toolbar";
    Collapse:"收起工具条","Collapse toolbar";
    Expand:"展开工具条","Expand toolbar";
    Close:"关闭标注","Close annotations";
    Capture:"截图","Take screenshot";
    CaptureOptions:"截图选项","Capture options";
    DelayThree:"3 秒后截图","Capture after 3 seconds";
    DelayFive:"5 秒后截图","Capture after 5 seconds";
    DelayTen:"10 秒后截图","Capture after 10 seconds";
    CustomCapture:"自定义截图…","Custom screenshot…";
    SavedRegions:"区域预设…","Saved regions…";
    ImageHistory:"图片历史","Image history";
    MultipleRegions:"多区域截图","Capture multiple regions";
    Save:"保存图片…","Save image…";
    OpenImage:"打开图片…","Open image…";
    ClipboardPin:"从剪贴板贴图","Pin from clipboard";
    Ocr:"识别文字","Recognize text";
    LongCapture:"滚动截图","Scrolling capture";
    Record:"录制屏幕","Record screen";
    OutputOptions:"输出选项","Output options";
    More:"更多操作","More actions";
    Copy:"复制图片","Copy image";
    Pin:"贴到屏幕","Pin to screen";
    Back:"返回选区","Back to selection";
    Cancel:"取消","Cancel";
    Apply:"应用","Apply";
    Done:"完成","Done";
    Previous:"上一页","Previous";
    Next:"下一页","Next";
    Retry:"重试","Retry";
    Undo:"撤销","Undo";
    Redo:"重做","Redo";
    Delete:"删除对象","Delete object";
    Clear:"清空标注","Clear annotations";
    Select:"鼠标模式","Pointer";
    Rectangle:"矩形","Rectangle";
    Ellipse:"椭圆","Ellipse";
    SpotRect:"矩形聚光灯","Rectangular spotlight";
    SpotEllipse:"椭圆聚光灯","Oval spotlight";
    Pencil:"铅笔","Pencil";
    Line:"荧光线","Highlighter";
    Block:"荧光矩形","Highlight box";
    Arrow:"箭头","Arrow";
    Polyline:"折线","Polyline";
    Magnifier:"放大镜","Magnifier";
    Text:"文字","Text";
    Sequence:"序号","Number";
    MosaicArea:"区域马赛克","Mosaic area";
    MosaicBrush:"马赛克笔刷","Mosaic brush";
    StickerArea:"区域贴纸","Texture area";
    StickerBrush:"贴纸笔刷","Texture brush";
    EraserBrush:"橡皮擦笔刷","Brush eraser";
    EraserRect:"矩形橡皮擦","Box eraser";
    Watermark:"水印","Watermark";
    Radius:"圆角","Corners";
    Color:"颜色","Color";
    Fill:"填充","Fill";
    Border:"边框","Border";
    Width:"线宽","Width";
    Diameter:"直径","Diameter";
    Dash:"线型","Line";
    Solid:"实线","Solid";
    LongDash:"长划线","Long dash";
    Dotted:"点线","Dotted";
    Dot:"点","Dot";
    DashDot:"点划线","Dash-dot";
    DashDotDot:"双点划线","Dash-dot-dot";
    Curve:"曲线","Curve";
    Head:"箭头样式","Arrowhead";
    Start:"起点","Start";
    End:"终点","End";
    Empty:"无","None";
    OpenArrow:"开口箭头","Open arrow";
    FilledArrow:"实心箭头","Filled arrow";
    Circle:"实心圆","Circle";
    OpenCircle:"空心圆","Open circle";
    Diamond:"实心菱形","Diamond";
    OpenDiamond:"空心菱形","Open diamond";
    Bar:"横端","Bar";
    Opacity:"不透明度","Opacity";
    Strength:"强度","Strength";
    Effect:"效果","Effect";
    Pixelate:"马赛克","Pixelate";
    Blur:"模糊","Blur";
    Texture:"纹理","Texture";
    Glass:"方格玻璃","Glass";
    Frost:"磨砂","Frost";
    TextureSize:"纹理大小","Tile size";
    Zoom:"倍率","Zoom";
    Connector:"连接线","Connector";
    Normal:"普通","Plain";
    Box:"方框","Frame";
    Include:"包含标注","Include ink";
    Antialias:"抗锯齿","Smooth";
    Shadow:"阴影","Shadow";
    Font:"字体","Font";
    SearchFonts:"搜索字体","Find a font";
    NoMatchingFonts:"没有匹配的字体","No matching fonts";
    LoadingFonts:"正在载入字体…","Loading fonts…";
    FontError:"无法读取系统字体","Couldn’t load fonts";
    Size:"字号","Size";
    Bold:"粗体","Bold";
    Italic:"斜体","Italic";
    Outline:"文字描边","Outline";
    OutlineColor:"描边颜色","Outline color";
    OutlineWidth:"描边宽度","Outline width";
    Background:"文字底色","Background";
    BackgroundColor:"底色","Fill color";
    Inset:"内边距","Padding";
    Rotate:"旋转文字","Rotate text";
    Resize:"调整字号","Resize text";
    Link:"连接箭头","Link arrow";
    Caption:"序号说明","Caption";
    CaptionSize:"说明字号","Caption size";
    CaptionColor:"说明颜色","Caption color";
    Inherit:"跟随序号颜色","Match number";
    Guide:"引导线","Guide";
    Shape:"形状","Shape";
    Format:"格式","Style";
    Increment:"增大序号","Increment number";
    Decrement:"减小序号","Decrement number";
    Increase:"增大数值","Increase value";
    Decrease:"减小数值","Decrease value";
    Number:"起始序号","Start at";
    CurrentNumber:"当前序号","Number";
    Ring:"白边圆","White rim";
    Plain:"纯数字","Number only";
    Position:"位置","Position";
    Tile:"平铺","Tile";
    TopLeft:"左上","Top left";
    TopCenter:"上中","Top";
    TopRight:"右上","Top right";
    Center:"居中","Center";
    BottomLeft:"左下","Bottom left";
    BottomCenter:"下中","Bottom";
    BottomRight:"右下","Bottom right";
    Template:"水印内容","Watermark text";
    Hue:"色相","Hue";
    Saturation:"饱和度","Saturation";
    Brightness:"亮度","Brightness";
    Hex:"十六进制颜色","Hex color";
    Invalid:"请检查输入值","Check the value";
    TextLimit:"文字超过 64 KiB，请缩短后重试。","Text exceeds 64 KiB. Shorten it to continue.";
    TextError:"无法应用文字，请检查格式。","Check the text formatting and try again.";
    EditText:"编辑文字","Edit text";
}

pub(crate) fn tool_meta(tool: Tool) -> (&'static str, Label, IconName) {
    use IconName as I;
    use Label as L;
    use Tool::*;
    match tool {
        Select => ("pointer", L::Select, I::MousePointer2),
        Rectangle => ("rectangle", L::Rectangle, I::Square),
        Ellipse => ("ellipse", L::Ellipse, I::Circle),
        SpotlightRectangle => ("spot-rect", L::SpotRect, I::Spotlight),
        SpotlightEllipse => ("spot-ellipse", L::SpotEllipse, I::Spotlight),
        Pencil => ("pencil", L::Pencil, I::Pencil),
        HighlightLine => ("highlight-line", L::Line, I::Highlighter),
        HighlightRectangle => ("highlight-box", L::Block, I::Highlighter),
        Arrow => ("arrow", L::Arrow, I::ArrowUpRight),
        Polyline => ("polyline", L::Polyline, I::Spline),
        Magnifier => ("lens", L::Magnifier, I::ZoomIn),
        Text => ("text", L::Text, I::Type),
        Sequence => ("number", L::Sequence, I::Hash),
        MosaicArea => ("mosaic-area", L::MosaicArea, I::Grid2x2),
        MosaicBrush => ("mosaic-brush", L::MosaicBrush, I::Grid2x2),
        StickerArea => ("texture-area", L::StickerArea, I::Sticker),
        StickerBrush => ("texture-brush", L::StickerBrush, I::Sticker),
        EraserBrush => ("eraser", L::EraserBrush, I::Eraser),
        EraserRectangle => ("eraser-box", L::EraserRect, I::Eraser),
        Watermark => ("watermark", L::Watermark, I::Stamp),
    }
}

pub(crate) fn endpoint(e: Endpoint) -> Label {
    match e {
        Endpoint::None => Label::Empty,
        Endpoint::OpenArrow => Label::OpenArrow,
        Endpoint::Arrow => Label::Arrow,
        Endpoint::FilledArrow => Label::FilledArrow,
        Endpoint::Circle => Label::Circle,
        Endpoint::OpenCircle => Label::OpenCircle,
        Endpoint::Diamond => Label::Diamond,
        Endpoint::OpenDiamond => Label::OpenDiamond,
        Endpoint::Bar => Label::Bar,
    }
}

# 截图模式入口与异形选区验证

参照 PixPin 3.6.6.0 原生操作。参考版本的操作序列和差异见[异形截图入口实机对照](../planning/pixpin-shape-entry-research.md)。Lexift 的入口和快捷键见[框选期间切换截图模式](../features/screenshot-mode.md#框选期间切换截图模式)。脚本、原始日志及合成图片证据存于忽略目录 `target/screenshot-interaction-rework/`。

| 项目 | 核对方式与结果 |
| --- | --- |
| 模式入口 | PixPin Windows 实测，首次框选前按住 Ctrl 按 Tab，底部按矩形、自由、折线、多窗口顺序切换。Ctrl 未松开时鼠标仅改变高亮，松开 Ctrl 才应用 |
| 折线关闭 | Lexift Windows Release，100%／125% 两屏各执行右键和双击闭合，按 Enter 复制，成品与冻结夹具像素相符 |
| 选区减选 | Lexift Windows Release，两屏均用尺寸旁的减号测试折线和手绘。读取实际剪贴板的 CF_DIBV5，透明孔洞、尺寸和原始像素逐字节相符 |
| 模式记忆 | 上述两屏折线输出均实际出现模式选择提示，验证 Escape 可关闭。自动化覆盖保存成功后更新默认模式、配置往返读取及保存失败回退 |
| 普通键盘输出 | 初次 Release 在前台画布收到了 Enter 和 Ctrl+C，接纳条件错误拒绝了空闲画布。保留首轮日志。修复后两屏分别验证 Enter 和 Ctrl+C，实际剪贴板尺寸与冻结选区一致，RGB 对照通过 |
| 快捷键发现 | 最终 Release 在 100%／125% 首次框选显示 Ctrl+Tab 和下一模式。原生截图保留于 `native-contour-enter/` |
| 鼠标选择模式 | 100%／125% 两屏在按住 Ctrl 时单击折线卡。选择器保留到松开 Ctrl，随后允许落点和闭合。输出与模式提示均通过，见 `native-pointer-picker/` |
| 多窗口候选稳定性 | 原生脚本发现远离三个夹具窗口的第二屏任务栏正在自动隐藏，足以让原先的全局窗口栈检查拒绝多窗口模式。保留 `native-window-stacks/` 中的原始日志。Core 现在只比较有可能遮住可选窗口的层，同时拒绝涉及可选窗口的实际遮挡变化 |
| 多窗口输出 | 最终 Release 在两屏从 Ctrl+Shift+Tab 进入多窗口模式，先选一个窗口，再使用尺寸旁的加号选择第二个。实际剪贴板保留两个选中窗口，未选前景遮挡和窗口间隔为零 RGBA，见 `native-contour-windows/` |
| 多窗口预览接缝 | 修复前在未遮挡的绿色窗口中读到蓝色内线。更改为按确认遮罩绘制外轮廓后，两屏相同探针位置颜色一致，外轮廓和遮挡透明区保留。原始失败见 `native-contour-baseline/` |
| 渲染与检查 | Slint 1.19.1 编译，Core 407、Config 26、UI 570 项测试通过，UI 13 项按原测试配置忽略。App 冻结窗口证据回归与五个相关 crate 的严格 Clippy 通过 |

方向键原生对照测得 Ctrl+方向键移动对应外边缘。当前 Lexift 保留已有 Shift 10px 微调。PixPin 参考机与手册在 Shift 收缩行为上存在差异。尺寸输入、富文本框和菜单优先处理自身键盘输入。

模式入口验证构建的 SHA256 为 `7243B46BBA1BD2E74DA2C13ABEE8B648EA305A42AE83938838B35C4B7778FE73`。

## 工具条显隐与异形输出补验

- 普通截图支持空格临时隐藏及恢复工具条。首轮双屏复测在第二次 Ctrl+C 后重开时发现，普通右方向键读取到上一窗口留下的 Ctrl 状态，剪贴板画幅从 500×300 变为 501×300。修复后，方向键从所属窗口的原生修饰状态执行。`native-space-key-state/` 是修复后 Debug 的双屏像素证据。
- 反引号复用现有的鼠标指针切换。Shift+C 接到异形选区识别并复制。旧版本在 125% 屏已正确写入两行文字，随后反馈窗在软件渲染器上因 360px 缓冲与 450px 布局不同步崩溃。截图反馈现复用事件驱动的原生尺寸准备，再呈现窗口。
- 异形 PNG 的取消后重试以及贴图复制均以透明孔洞同步核对 RGBA。连续贴图测试出现过菜单淡出混入下一张合成夹具的原生画面，脚本现以已知像素确认测试夹具无遮挡，再开始下一轮。保留原始失败画面及对照。

后续隔离验证关闭了研究时启动的 PixPin 实例。原始失败中的「保持截图模式」实际属于 PixPin 的确认窗，与 Lexift 同时出现在合成夹具上。隔离后，窗口显隐与方向键、异形 Shift+C、反引号、异形贴图均在 100%／125% 的 Release 运行通过，见 `native-isolated-*/`。

Ctrl+A 采用 PixPin 3.6.6.0 的本机实测顺序。在空白框选或普通矩形编辑中，交替选择鼠标所在屏与桌面外接范围，顺序在同一进程内跨次延续。双屏合成背景夹具的 Debug 剪贴板验证分别得到 2560×1440、4480×1440，并复核两屏色块。保留验证于 `native-display-debug/`。

补验构建的 SHA256 为 `51688AD5AE5EDEFABC1D6F644F001D7E92ECB6A068046B129DC66C2DF735A756`。实际 100%／125% 双屏结果如下。

| 操作 | 最终 Release 证据 |
| --- | --- |
| Ctrl+A 当前屏与全部屏幕交替 | 合成夹具的剪贴板分别为 2560×1440 和 4480×1440，色块位置正确。`native-final-display/` |
| 普通选区空格、方向键、F5 和复制 | 工具条隐藏时方向键只平移，F5 新底图实际采集成功，工具条维持隐藏，Ctrl+C 像素与参考一致。`native-final-space/`、`native-final-hidden-refresh/` |
| 异形工具条与尺寸显隐 | 折线确认后，空格隐藏两组控件，选区内部像素保持一致。再次显示位置不变，隐藏时 Enter 仍可复制。`native-final-mask-tools/` |
| 异形 Shift+C | 识别并复制夹具的两行文字，范围外文字未出现。反馈实际呈现，Esc 退出，程序未崩溃。`native-final-ocr/` |
| 异形保存和贴图 | 折线和自由手绘均验证减选后的透明孔洞。保存对话框取消后可重试，PNG 逐像素通过。真实贴图复制结果同样逐像素一致。`native-final-png/`、`native-final-pin/` |
| 多窗口回归 | 两个窗口的颜色、前景遮挡透明区、窗口间隔及无内部蓝线的预览复测通过。`native-final-windows/` |

本轮 Core 共 408 项通过，UI 共 571 项通过、13 项按原配置忽略。严格 Clippy、格式检查、Slint 编译及 Windows Release 构建通过。

## 双击复制与候选切换补验

首次框选高亮候选、普通矩形编辑区以及已确认的多边形、自由手绘和多窗口选区可双击复制。候选单击立即确认，双击的第二次按下可在选择宿主交接期间完成。固定判断窗口为 500ms，距离按目标屏幕的 4 个逻辑像素计算。系统自定义双击设置及异形进入标注后的双击行为待对照。

Windows Release 双击验证构建 SHA256 为 `20982839038746F3DF72DB1BB9DA1BEA00CE55365937846E2FAEE1B3B4B5AEE0`。在 100%／125% 两屏，矩形选区、相隔 73ms 和 260ms 的高亮候选以及带减选孔洞的多边形和自由手绘均通过剪贴板像素验证。异形透明孔洞双击不会复制。多窗口双击保留两个选中窗口及其位置，未选遮挡和窗口间隔透明。折线闭合和 Ctrl+A 双屏回归通过。原生证据见 `native-double-release-*/`。该构建对应 Core 408 项通过、UI 572 项通过及 13 项按原配置忽略。

普通矩形首次框选时，Tab 切换元素和顶层窗口高亮。再次按 Tab 恢复元素识别，取消后重新截图也从元素识别开始。Windows Debug 在 125% 屏验证原生按钮 220×66、窗口 642×454，在 100% 屏验证按钮 176×53、窗口 514×364。四次选择的物理范围和实际剪贴板像素均与夹具一致，见 `native-tab-debug-two-screens/`。保留首次夹具按钮动画未稳定和第二屏窗口未置前的失败记录。Rust 回归覆盖按住 Tab 时的重复事件及切换前在途的元素识别结果。

包含 Tab 的 Windows Release 构建 SHA256 为 `492AC63E8886AC70931DF979B55498258C4C3D767AA9F41C8B6973540451A077`。两屏复现按钮、窗口、按钮及取消重开的实际选区，复制尺寸和像素结果与 Debug 相同。候选快速双击、矩形双击与 Enter、带透明孔洞的多边形和手绘、多窗口双击均通过。异形脚本首轮误用了旧入口，按实际 Ctrl+Tab 流程重测后通过，保留两个日志。Core 408 项、UI 573 项及图片编辑 OCR 集成测试通过，UI 13 项按原配置忽略。严格 Clippy、格式检查和 Slint 编译通过。证据见 `native-tab-release-*/`。

## 矩形选区调整补验

使用横纵坐标均不同的合成像素夹具，Windows Debug 在 100% 和 125% 屏实际验证 Shift 限轴移动、Shift 拖角成正方形、Alt 对称调整、控制点拖动中用空格切换平移、松开空格继续调整、Escape 回退拖动、滚轮四边各 1px 放大和缩小。两屏各八份剪贴板成品的尺寸和原图位置均与参考一致，选区外滚轮输入未改变选区。Core 另覆盖负坐标和滚轮极限。证据见 `native-rect-gestures-debug-extended/`。

Windows Release 构建 SHA256 为 `CC880E0F51A8E6896E75D000405DFBD00E8689BD13DF63D11AA041B783C073D0`。Debug 和 Release 各 16 张实际剪贴板成品的 RGB 与参考逐字节一致。Release 两屏同时回归空格显隐工具条、候选双击，以及折线和手绘透明孔洞的双击复制。证据见 `native-rect-release-*/`。Core 410 项、UI 573 项及图片编辑 OCR 集成测试通过，UI 13 项按原配置忽略。严格 Clippy、格式检查、Slint 编译及 Windows Release 构建通过。

## WASD 像素定位

Windows Debug 在 100%／125% 两屏从首次框选和普通编辑发送真实 WASD，读取系统指针坐标验证四键分别移动 1 个物理像素。保持鼠标按下时用 D、S 改变首次框选及后续调整的实际端点，最终复制像素和坐标夹具一致。带修饰键及退出截图后保持指针位置。UI 单元测试覆盖负坐标及相邻屏幕间无像素覆盖时的边界。证据见 `native-pixel-position-debug/`。

Windows Release 构建 SHA256 为 `6C1EC0B155C3D29CA01D10C525AFC3B2A03552C2B39E0C65A3EB746E290DCC2B`。同一双屏脚本通过，Debug 和 Release 的四张实际剪贴板成品均逐字节匹配 RGB 参考。Tab 候选切换及八项矩形调整手势完成双屏回归。Core 410 项、UI 574 项、图片编辑 OCR 集成测试，以及筛选的 App 26 项和 Platform 43 项通过。严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。证据见 `native-pixel-position-release-*/`。

## 异形截图直接标注

确认后直接点箭头工具，旧选区在编辑器就绪后交接。Debug 在 100%／125% 各从折线、自由手绘确认带孔洞选区，单击箭头后连续绘制并按 Ctrl+C。实际 CF_DIBV5 尺寸为 500×300，孔洞内未绘制像素为零 RGBA，穿过孔洞的笔画及旁边的底图像素符合参考。对应 PNG 取消对话框后可重试，四组实际文件与剪贴板逐字节一致。两屏另测试多窗口直接点箭头，笔画经过未选窗口及间隙时保留，未绘制位置透明。较早一轮发现原有快捷键范围排除了异形编辑，修复后复测通过。测试脚本在系统辅助功能查询未定位到该控件时，通过检测实机工具条位置发送鼠标输入。证据见 `native-direct-mask-tool-debug-keyboard/`、`native-direct-mask-debug-png/`、`native-direct-mask-debug-windows-arrow-offset/`。

Windows Release SHA256 为 `69B346EDF87534C1D4A1768E56895A0272C03E073C7941889A631FF99F51D18E`。两屏折线、手绘的四组 PNG 与剪贴板逐字节一致，多窗口间隙的直接标注及复制通过，未标注的异形双击复制保持原始 RGBA。Core 410 项、UI 574 项、图片编辑 OCR 和 App 遮罩 OCR 回归通过，严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。证据见 `native-direct-mask-release-*/`。带着现有标注再次加减选区仍需对齐，系统辅助功能树的箭头入口未由脚本确认。

## 标注后原位加减异形选区

尺寸旁的加减按钮与草稿轮廓通过冻结画布的原生反馈帧呈现。首次原生测试发现只寄存在 Slint 控件的按钮没有出现在画面里，修正呈现路径后，以实际安装帧的控件位置命中。异常证据见 `native-annotated-mask-adjust-debug.log`。按钮和草稿仅用于反馈，已确认文档和遮罩由所属截图会话在后台准备完成后交接。

Windows Debug 在 100% 屏验证折线和自由手绘均可先画箭头，再减选、加回、扩大范围、恢复原边界，以及取消草稿和撤销重做。编辑窗口保持原 HWND。实际剪贴板结果为 500×300，未绘制孔洞为零 RGBA，穿过孔洞的箭头保留。多窗口实测绘制后移除再恢复第二个窗口，实际剪贴板中仍有原箭头，未选前景窗口遮挡处和窗口间隙保持透明。证据见 `native-annotated-mask-presented/` 和 `native-annotated-mask-windows-debug/`。

Core 411 项、UI 574 项和图片编辑 OCR 集成测试通过，UI 13 项按原配置忽略。回归覆盖候选取消、迟到结果、失败保留和有效提交。严格 Clippy、格式、差异检查和 Slint 编译通过。此轮只枚举到 100% 显示器，125% 实机和新增原生加减按钮的系统辅助功能树未核验。

Windows Release SHA256 为 `4626A57D3E267FB36656A02B962BEE247F0B38C0FD3B6AD028471DF8A6DE9043`。100% 屏实际复测折线和手绘的范围加减、剪贴板、PNG 取消后重新保存和未标注双击复制。撤销使箭头从冻结画面消失，重做逐像素恢复箭头所在的反馈区。两个 500×300 成品分别从实际 CF_DIBV5 和保存的 PNG 解码，四个通道逐字节一致。多窗口原位移除及恢复第二个窗口在同一 Release 上复测通过。App 截图回归 26 项、Platform 截图回归 4 项通过。证据见 `native-annotated-mask-release-*/` 及 `native-annotated-mask-release-pixel-comparison.log`。

折线落点后单击右键取消减选，手绘减选模式待绘时单击右键返回标注，两种操作均在同一 Release 上实测撤销、重做及复制。证据见 `native-annotated-mask-release-right/`。

## Alt 定位辅助线

在 Windows 100% 屏复测 PixPin 3.6.6.0 的首次框选和确认选区。按住 Alt 时探针像素保持一致，松开后出现鼠标十字线和选区边缘延长线。确认选区后可见中心线。原始读数见 `pixpin-locating-recheck.log`，F1 仍未观察到可见变化。

Lexift 共用物理坐标计算两种截图画布的辅助线。Debug 原生脚本验证首次框选和矩形编辑中的按住、松开、再次切换。辅助线开启时实际剪贴板 260×160，逐像素等于无辅助线参考图。几何回归按负坐标和多屏裁切检查中心线的位置。

在同一截图会话内，PixPin 和 Lexift 都在选区交接后保留辅助线，退出并重新截图后都恢复初始关闭状态。PixPin 在同一 140px 垂直探针内依次测得 0、136、140、0、136 个变化行。证据见 `pixpin-guide-lifetime-repeat.log` 和 `native-guides-lifetime-debug/`。

快速冷启动框选在先前 Debug 两次提前退出。增加阶段诊断后复现，Slint 软件快照报告窗口尺寸无效。原生准备已完成时，隐藏画布的 Winit 尺寸事件可能尚未送达。修复后沿用画布现有有界准备流程，收到正确尺寸再准备输入树并呈现。修复版 Debug 的同一脚本完成八项矩形手势和实际剪贴板像素对照。原始失败与修复结果分别留在 `native-guides-debug-rect-regression.log`、`native-guides-debug-rect-repeat.log`、`native-guides-cold-diagnostic.log` 和 `native-guides-cold-fix-*/`。

修复前 Release 另一次在进入编辑时超时，原始脚本输出见 `native-guides-initial-release-screenshot-guides.log`。最终 Release SHA256 为 `13EEF2FF8F3D5FF85978547915D3D4810DC83EAE383E2D6B378797139A4CD02B`。在 100% 屏通过辅助线切换、跨阶段保留、重开复位、实际剪贴板排除以及八项矩形手势，见 `native-guides-final-*/`。最终 Debug 附加三个独立进程轮次通过。UI 575 项、图片编辑 OCR 集成测试、严格 Clippy、Slint 编译及格式检查通过，13 项沿用原忽略配置。当前仅枚举到 100% 屏，125% 原生交互未复测。编辑画面中工具条在特定位置可遮住放大镜部分内容，证据见 `native-guides-final-screenshot-guides/96-screenshot-guides/edit-on.png`。

## 矩形编辑放大镜与工具条

PixPin 3.6.6.0 本机测试中，放大镜在截图工具条上层。Lexift 采用位置避让，使取色内容和既有控件同时可见。旧 Release 在相同夹具中读到放大镜矩形 `(906, 482)–(1090, 666)`，与工具条 `(783, 564)–(1920, 618)` 相交。Debug 修复版在拖动工具条前后均读到完整且不相交的放大镜，实际 C 剪贴板为参考点 `#1386FA`。负原点、候选四角冲突、沿边放置和无完整空间由几何测试覆盖。证据见 `native-picker-before-avoid/` 和 `native-picker-avoid-debug/`。

最终 Release SHA256 为 `5D8926D1723FB116057358A32B65584CFDA969EC57A1A26E466425E107F487A3`。100% 屏原生复测通过，并回归 Alt 辅助线、进入编辑、重新打开和 260×160 剪贴板像素。UI 576 项、图片编辑 OCR 集成、严格 Clippy、格式及 Slint 编译通过。移除放大镜反馈后，移动工具条前后的冻结底图、选区和尺寸标签像素一致。保留原测试的失败记录及分离后结果。证据见 `native-picker-final-*/` 和 `test-picker-placement-full-ui-final.log`。当前仅实测 100% 屏，自动化覆盖 125% 放大镜渲染。

## 放大镜按键与剪贴板

沿用 PixPin 3.6.6.0 的实测键位。Shift 切换当前颜色格式，P 切换全局及选区相对坐标，C 和 Alt+C 分别复制当前颜色与坐标。剪贴板写入成功后结束当前截图，失败保留会话及失败反馈。格式和坐标模式在进程内保留。取色读取冻结像素，当前是否有绘制面板的空间只影响放大镜呈现。

原生 Debug 在 100%／125% 屏各完成五次输入及复制，实际读回 `rgb(19, 134, 250)`、`#1386fa`、相对 `(  90 ,   70)`、重开后保留的 HEX 和各屏物理全局坐标，十次复制后均检查截图窗口退役。首次 Debug 在三次复制后，重开时旧的 Slint 修饰状态路径未收到 C。接入窗口自身的原生按键路径后通过。相关证据见 `native-picker-keys-debug.log` 与 `native-picker-keys-native-route.log`。自动化覆盖失败后重试、在途丢弃、异步写入和恢复旧区域，十二种本地化和两种 DPI 的放大镜渲染沿用组件测试。

最终 Release SHA256 为 `61E3B49A16A03F37A58930A67889293AF874B2CF8AC596716AC443D2C3EC3D71`。两屏复测十次颜色与坐标复制，另用夹具窗口占用实际 Windows 剪贴板，确认失败时保留原截图，解锁后重试复制才退出。两屏回归八项矩形手势、Alt 辅助线、无辅助线输出像素和拖动工具条前后的放大镜避让。旧 125% 辅助线探针碰到加宽的尺寸标签，保留原失败截图，改采无遮挡的同一条物理线后通过。Core 411 项、UI 576 项、图片编辑 OCR 集成、App 剪贴板专项、严格 Clippy、格式及 Slint 编译通过，UI 13 项沿用原忽略配置。证据见 `native-picker-keys-verified-*/`、同名前缀日志与 `native-picker-edited-probe-screenshot-guides/`。

## 矩形选区圆角

在选区旁展开半径滑杆，复用冻结画布和尺寸字形。预览和成品使用同一份子像素覆盖率。预览的圆角外显示带遮罩的冻结桌面，成品的圆角外透明。矩形的输出尺寸与定位保持一致，半径随编辑内容留到贴图与图片历史。半径默认 0，应用上限为 256 物理像素及当前选区短边的一半。

原生 Debug 在 100%／125% 屏完成调节、直接复制、PNG 取消并重试、创建贴图再复制。各屏得到的三份 260×160 成品独立解码全部 RGBA 通道逐字节一致，四个角为零 RGBA，弧线存在分数 Alpha，中心与参考逐像素一致。保存资源见 `native-rounding-polished/`、`native-rounding-debug-rounded-png/`、`native-rounding-pin-owned-menu/` 和 `native-rounding-debug-compare.log`。96 DPI 初次贴图复制超时保留在 `native-rounding-debug-rounded-pin.log`。原生脚本确认菜单归属与实际命中后复测通过。组件复用十二种语言的「圆角半径」名称，当前原生 UI Automation 探针没有找到冻结画布的新控件，脚本仍通过真实指针和滑杆验证，见 `native-rounding-accessibility.log`。

窄工作区的 UI 回归发现圆角按钮覆盖尺寸标签，调整候选位置后通过。布局修复前的同功能 Release 还在 100%／125% 布局复测了折线、自由手绘和多窗口的直接标注、原位加减、取消草稿和透明像素。证据见 `native-rounded-shape-regression/`、`native-rounded-window-regression/`。

最终 Release SHA256 为 `0317BE221561A9AE99C541BDA0FD0D3F58AFFE06D249E46E56E4CDAD2F35A39C`。两屏均实测拖动滑杆、关闭滑杆、直接复制、PNG 保存取消重试及贴图再复制。三条输出 RGBA 逐字节一致。追加方向键调整在实际输出像素中改变了角部覆盖率。Core 412 项、UI 576 项、图片编辑 OCR 集成、严格 Clippy、格式和 Slint 编译通过，UI 13 项沿用原忽略配置。证据见 `native-rounded-layout-*/`、`native-rounded-layout-compare.log` 和 `release-rounded-layout-verified.log`。图片历史恢复后的圆角及跨屏单个选区未做原生复测。


## 矩形选区边框和阴影的像素基础

PixPin 3.6.6.0 的实测见 [选区侧操作研究](../planning/pixpin-shape-entry-research.md#阴影边框是否随输出)。Lexift Core 已实现负坐标下的物理像素外扩、预乘 RGBA 边框和渐淡阴影、圆角采样共享，以及 4000 万像素预算和逐行取消。预览只扫描效果所占的边缘及圆角，成品保留截图中央原像素。阴影采用 Lexift 的衰减曲线。

Core 416 项全量回归、严格 Clippy 和格式检查通过。新增检查覆盖不透明边框、透明阴影、边界及取消、圆角过渡和部分画布上预览与成品逐像素一致。日志见 `target/screenshot-interaction-rework/decoration-core-{test,clippy}.log`。

### 选区侧入口和实际输出

Lexift 的矩形编辑画布增加样式按钮，展开时暂时收起工具条，关闭时恢复。面板中的两项切换及滑动实时更新冻结预览，按方向键可微调。输出冻结原选区和本次效果，保留原选区尺寸标签。带效果的贴图及历史记录以最终成品作为新底图，原截图标注已合成进像素。

Windows Release `742A8CDFB4540A77679B14F3AEB586E05185911436194A81D05B568A91362959` 在 100%／125% 双屏验证阴影、关闭效果、滑杆点击后按键微调、实际 PNG 保存及从贴图菜单复制。260×160 的夹具加 50px 白边后为 360×260，真实 PNG 和贴图剪贴板逐像素等于参考。关闭面板时输出为 260×160。强度实测从 25 降至 22，输出为 304×204。中间 Debug 在 100% 屏从已出现的贴图菜单执行复制未写入剪贴板，保留初次失败和独立单屏复现。上述优化构建的实机原生菜单操作通过。证据见 `native-decoration-*-debug.log`、`native-decoration-*-release/`、`decoration-release-pixel-comparison.log`。

两屏各从历史列表进入编辑器，点击编辑工具条复制，所得 360×260 的 RGBA 与首次剪贴板逐字节相同。最初测试使用了不适用的编辑器快捷键和旧按钮位置，失败样本保留。跨屏夹具在相邻的 125%／100% 屏各铺设一种颜色，实际输出 370×240，两个区域及外围白边逐像素符合参考。证据见 `native-decoration-history-confirmed-release/`、`native-decoration-history-96-dpi-release/` 和 `native-decoration-cross-confirmed-release/`。

UI 577 项及 App 截图专项 23 项通过，UI 13 项沿用原忽略配置。自动化覆盖拖拽取消、关闭时去除当前效果及重新展开保留当前选项。这版构建使用内建颜色，每次截图从关闭样式开始。

效果输出后的 R 补验发现首次框选未收到复用请求。将无修饰 R 接入所属框选窗口的原生键盘路由，仍复用原有焦点、会话、显示器和请求守卫。最终 Windows Release `1136B0B312D087F087D5AD0043AD42100732C73DE1B3D4EA76A78BFB87F1343E` 两屏均通过“白边输出 360×260 → 新截图按 R → 复制 260×160 原选区”的实际剪贴板像素比对。保留初次失败及复测，见 `native-decoration-reuse-release.log`、`native-decoration-native-r-release/` 和 `build-decoration-region-reuse-release.log`。

同一最终 Release 复测双屏阴影、关闭面板、强度调整、PNG 保存取消重试、贴图复制、圆角及跨屏描边，结果与先前参考一致。证据见 `native-decoration-verified-{shadow,close}/` 和 `native-decoration-final-{amount,save,pin,cross,rounded}/`。严格 Clippy 和格式检查通过。

### 阴影和描边自定义颜色

选区侧面板的两个色块复用标注调色器，分别编辑本次截图中的阴影和描边颜色。确认后提交到预览及导出，取消仅销毁调色窗口。窗口沿用辅助身份及所属画布校验。PixPin 的入口对照见[基础截图手册](https://pixpin.cn/docs/screenshot/basics#圆角阴影与边框)。

首次原生测试发现 Enter 会在调色窗口关闭并返回焦点后触发截图复制。将确认移到按键释放，在实际键入流程中记录按住、松开和独立复制三个步骤。两屏 Debug 确认颜色时剪贴板序列保持不变，后续 Ctrl+C 输出正确的自定义描边。初次失败见 `native-decoration-color-accept-debug.log`，复测见 `native-decoration-color-keycycle-debug/`。中文输入法把测试脚本的字母按键作为正常音节输入，原样保留了非法 HEX 反馈。像素对照改用实际剪贴板粘贴合法 HEX。

最终 Windows Release `CDEAA3CF4E97A76BA0F84CCAF6FC4B5DA1921446E1549D8FE33A856CCFA7B19F` 在 100%／125% 双屏验证色块入口、辅助窗口身份、非法 HEX、Escape 回退、按键释放确认及鼠标应用。按 Enter 确认时截图仍然保留，剪贴板未提前变动。描边设为 `#125FA8` 后，直接复制、PNG 保存取消后重试、贴图后复制三路的 360×260 RGBA 完全一致。自定义阴影在两屏的导出像素一致，并保留透明外角和半透明边缘。UI 577 项通过，13 项沿用原忽略配置，Slint 编译、严格 Clippy 与格式检查通过。证据见 `native-decoration-color-final-*/` 及 `decoration-color-final-pixel-comparison.log`。颜色目前在本次截图内保留，每次截图自动应用尚未接入。

### 样式启停和自动应用

PixPin 3.6.6.0 的原生对照确认，已开启效果时移开指针会收起面板，成品仍带效果。再次悬停打开详情，点击按钮关闭效果。勾选「每次截图都设置」后，本次和下次复制结果均为 401×361。点击关闭效果后，两次结果均为原始的 301×261。参考程序正常退出后的持久化未核实，原生脚本没有找到托盘溢出按钮。对照证据见 `pixpin-decoration-hover-96/`、`pixpin-decoration-close-untouched-96/` 和 `pixpin-decoration-graceful-exit-96.log`。

Lexift 将面板显隐、效果启停和自动应用分开处理。仅启用自动应用时保存对应的启停、样式、强度和两种颜色。Windows Debug 首轮在启用悬停交互后发现，按下复选框后到达的移动事件会清除待处理的释放，导致点击没有提交。修复后 100% 屏用实际鼠标确认勾选及取消，检查移开指针、重新截图、重启、再次悬停、点击关闭效果和再次重启的剪贴板 RGBA。260×160 原选区带 50px 白边为 360×260。另测先勾选再调整为 25px、`#125FA8`，本次和重启后的 310×210 成品与参考逐字节一致。原始失败及复测见 `native-decoration-activation-debug-swatch.log`、`native-decoration-activation-debug-owned/` 和 `native-decoration-custom-auto-debug/`。

Windows Release `5FBDEE54DF6A4E4F4A2D763C624933FF85F8C45F97819F4976D5A2C28D67222E` 在 100% 屏复测上述操作。原生另存脚本起初只检查按钮句柄，发送输入时按钮尚未显示，普通截图对照也超时。改为每次检查当前按钮位置、命中 HWND 和实际呈现后，成功取消对话框并重新保存。独立解码的 310×210 PNG 与重启前后的剪贴板 RGBA 逐字节一致。证据见 `native-decoration-activation-final-release/`、`native-decoration-custom-auto-release-dialog-ready/` 及 `native-save-owner-probe/`。本轮系统仅枚举到 100% 屏，125% 实机未复测。

Core 417 项、Config 26 项、UI 578 项和 App 截图 23 项通过，UI 13 项按原配置忽略。十二种语言同步文案。格式检查、严格 Clippy、Slint 编译及 Windows Release 构建通过。

### 选区侧按钮与精确位置

根据 PixPin 3.6.6.0 实测，矩形选区侧依次放置圆角、比例锁定、阴影／描边和刷新。单击尺寸读数，可在同一面板修改宽高和物理 X／Y。手工输入支持负坐标，超出虚拟桌面边缘时整框夹紧。比例按钮按当前宽高切换锁定，不移动选区。工具条刷新入口继续供标注模式使用。

最初的 Debug 实测在 Enter 确认后提前写入剪贴板。将确认移到松开 Enter 后，按住期间仍由尺寸面板接收输入。侧边比例和刷新按钮同样在松手仍命中时执行。首轮 Release 脚本在 125% 屏的侧按钮尚未呈现时点击，导致宽高没有联动。复测先采样对应控件的实际画面，再点击并核对选中状态，保留两轮日志。

Windows Release `FB1731042FC57F003204B1CD7D7E56873E9E13EE0623BE85BA83CBDCC545F622` 在 100% 和 125% 屏分别通过：

- 点击侧边比例按钮，面板显示锁定，从 260×160 调整宽度为 208 时高度联动为 128。修改 X／Y 后用 Enter 确认和用 Ctrl+C 复制是两次独立操作。面板打开期间更换源夹具画面后，实际剪贴板的 208×128 RGBA 仍与原冻结图对应位置逐字节一致。
- 点击侧边刷新，等待新底图完整呈现后复制。260×160 的剪贴板像素与更新后的源夹具逐字节一致。
- 侧边阴影／描边完成定位调整后的回归，复测自动应用、收起面板、下次截图、关闭效果及重启，实际剪贴板尺寸和像素符合参考。125% 屏也完成此前仅在 100% 屏验证的启停流程。

正式证据见 `native-selection-geometry-painted-release/`、`native-position-frozen-release/`、`native-selection-refresh-painted-release/` 和 `native-selection-style-painted-release/`。Core 418 项、UI 580 项通过，UI 13 项按原配置忽略。尺寸面板覆盖十二语言、浅深主题和 100%／125% 组件渲染。Slint 编译、严格 Clippy、格式检查及 Windows Release 构建通过。PixPin 面板内的交换宽高、尺寸和位置开关及预设入口仍待对齐。

### 尺寸与位置开关、交换宽高和预设

补齐确认矩形后的尺寸面板操作。固定尺寸和固定位置均默认开启，可以分别应用草稿。单独改尺寸时保留原点，单独改位置时保留确认宽高与既有比例约束。交换时反转锁定比例。预设可填入上次成功截图区域、当前布局可用的已保存区域，以及五种常用尺寸。常用尺寸开启比例锁定，关闭位置应用。所有操作先修改面板字段，确认才修改原冻结画面的选区。

初次原生验证中，系统弹出的预设菜单使尺寸面板失焦并退役。改为复用同窗口的下拉列表。Escape 收起列表，Enter 选择一项时仍留在草稿中，再次 Enter 确认区域，后续 Ctrl+C 独立复制。管理和保存预设复用现有管理窗口，期间保留原尺寸面板和字段。再次展开同一面板的列表时，读取最新保存的预设。

100% 和 125% 屏的 Windows Debug 分别通过交换 260×160 得 160×260、只修改位置、只修改宽高、调用上次截图区域和管理窗口返回草稿。产物通过实际剪贴板 RGBA 对照。原始失败见 `native-custom-controls-debug.log`，修复复测见 `native-custom-controls-painted-debug/`。

Windows Release 在两屏各重复五项操作，实际剪贴板的尺寸及完整 RGBA 均符合参考。原生夹具在预设列表展开期间改变源画面，选择上次区域后复制仍获得该区域的原冻结像素。证据见 `native-custom-controls-final-release/`，二进制 SHA256 为 `984973b71893da8bc0d5dc72a5e318125b07cedc6f0666828110e9da115ceaca`。该版 Core 418 项及 UI 582 项通过，UI 13 项沿用原忽略配置，严格 Clippy、Slint 编译、格式检查及 Windows Release 构建通过。面板还覆盖十二语言、浅深主题和两种 DPI 的组件渲染。

后续版在 100% 和 125% 屏分别通过「填写 230px → 新建预设 → 返回同一面板 → 临时改为 280px → 从列表重新选择 → 复制」，实际 CF_DIBV5 的 230×160 RGBA 逐字节匹配。首轮的配置目录环境变量未覆盖 Windows 已知文件夹，脚本错误等待了另一份文件。本轮按 Windows 实际路径确认持久化，结束后只清理带夹具标识的记录并校验其余配置未变。原始证据见 `native-preset-refresh-debug.log`，Debug 与 Release 复测见 `native-preset-refresh-clean-debug/` 和 `native-preset-refresh-release/`。

### 确认选区后按中键贴图

Windows 被动画布的原生桥接转发鼠标中键按下。普通编辑画布按当前选区判断，异形选择按确认遮罩判断。使用既有贴图输出与会话检查。等待框选、点击选区外和存在编辑手势时不启动输出。

100% 和 125% 屏 Windows Release 的矩形、自由手绘、多边形三种流程分别通过。每种从真实 Alt+S 及鼠标输入开始，确认前和区域外均无贴图或剪贴板变化。中键在区域内建立一张贴图且不写剪贴板，之后通过实际贴图菜单读取 CF_DIBV5，与合成参考的 500×300 RGBA 逐字节一致。二进制 SHA256 为 `0367688202d032114cfeb5cc4b848d617b4e6fc21292e954d48588118befce89`，证据见 `native-middle-bridge-clean-release/`。

同版在两屏通过多窗口初选、加选另一窗口和中键贴图。两窗间的空隙不触发贴图。读回贴图核对了两个窗口的源色、未选窗口的遮挡和空隙的零 RGBA，见 `native-middle-windows-release/`。本轮 App 92 项、Platform 240 项、UI 582 项通过，随后用最终接线重跑 29 项截图 UI 回归，严格 Clippy、Slint 编译和格式检查通过。

多边形和自由手绘各自在两种 DPI 下通过尺寸旁减选、在确认孔洞内按中键以及在有效区域内中键贴图。孔洞内未触发输出，孔洞内外的完整 RGBA 匹配独立参考。见 `native-middle-subtract-release/`。

保留首次原生中键未接通的失败证据。原生桥接补齐后，测试源窗口人工置顶以及紧接上轮复制时残留的系统菜单淡出影响独立测试。前者通过恢复测试源窗口层级隔离，后者通过实际检测下一轮夹具底图已稳定后再触发。原始自由手绘成品中的菜单残影保存在 `native-middle-bridge-zorder-release/120-freehand/result.png`，快速重新截图的窗口交接需单独复现。

### 按住选区侧按钮连续刷新

Windows 原生夹具在两屏确认，设有完整捕获排除的窗口始终是鼠标命中目标，同时 CAPTUREBLT 能准确取得其下方的三次像素变化，清除排除后可重新读到覆盖层自身。见 `refresh-affinity-positioned-native/`。这允许同一画布保留鼠标捕获并连续刷新。后台仍沿用一次一帧事务与原有内存预算。完成两屏呈现及底图提交才采集下一张，松手使尚未呈现的后续帧失效，短按仍至少完成一次。

Debug 实测在两种 DPI 各改变三次源色，逐次等待画布完成新版本，期间原画布持续可见、同一 HWND 接收鼠标且前台不变。松手之后改变底图，屏上结果和实际 CF_DIBV5 仍是最后一次颜色，260×160，逐字节一致。另验侧按钮单击与 F5。首次脚本在侧栏反馈已画出、编辑器的完整反馈尚未安装时按下，未启动刷新。复测等待所属编辑器的完整反馈，日志和成品见 `native-held-refresh-ready-debug/`。

随后修复首个画面的交接。侧栏像素和相应命中区域在同一次初始呈现安装，已显示的刷新按钮可直接操作。带普通贴图的测试先后发现贴图反复显示时会盖住画布，以及窗口显示与桌面像素送达之间存在竞态。连续刷新复用同一批临时可见贴图，窗口排序器在会话期间维持画布在上。初次显示等待对应窗口重绘，采集线程再完成 DWM 交接。松手或捕获被取消时停止后续请求，并恢复截图编辑的显隐与层级。若短按松手时仍无画面完成，则沿用单次刷新路径。

最终接线的隔离 Debug 复测中，100% 和 125% 屏的短按、长按首帧和多帧均保留已有普通贴图，且 RGBA 全部匹配独立参考。原生鼠标命中未转给贴图。测试源位于截图区域内，预先读取真实桌面合成作为参考，包含贴图阴影。保留 `native-held-refresh-pin-first-release/` 中漏贴图的原始输出；修复后的三组结果见 `native-held-refresh-isolated-{click,first,held}-debug/`。两次并行试跑曾争用桌面输入，正式结果按独占测试进程与二进制哈希记录。

基于前一版 Release 的补验，125% 屏一次侧按钮单击、另一次 F5 已经更新像素，却未收到紧接的 Ctrl+C。日志确认隐藏画布后出现短暂无前台状态，复显时系统已把前台交给桌面。新实现让单击和 F5 也使用可见画布的捕获排除事务，消除这次前台移交。有效的捕获排除或新鲜采集无法确认时保留旧帧。原始记录见 `native-held-refresh-final-cross-release.log`、`native-held-refresh-final-loss-release.log` 及 `native-held-focus-probe-release.log`。普通贴图在同版 Release 的短按、长按首帧和持续三帧中都匹配参考。文字贴图初次 Debug 对比缺失 9,920 像素，隔离的同版 Release 两屏首帧均完整匹配，验证记录保留两组结果。

快速重截专项夹具复现了原生贴图菜单残影。关闭贴图后仅等待所属窗口退役，125% 屏从复制完成到下一次截图请求耗时约 149 毫秒。实际 CF_DIBV5 与参考相差 5,564 像素。见 `native-menu-quick-aligned-baseline/`。贴图菜单由 Slint 的 Windows 原生菜单实现交给系统，后续需针对菜单生命周期修复并用这份夹具复测。

统一可见刷新后的 Windows Release SHA256 为 `e41e380e832688dbf2ce59a01c8499d1cbafbac01dfb26ae43bbab0023182644`。100% 和 125% 屏实测跨屏松手、鼠标仍按住时由系统取消捕获、短按、F5，全部得到预期的 260×160 剪贴板 RGBA。短按和 F5 前后台画布 HWND 一致。每次测试等待两次完整采集和呈现以排除已在途的旧颜色，记录为 187–234 毫秒，单帧延迟另计。普通贴图和文字贴图均在两屏验证短按和长按，完整合成像素与参考一致。证据见 `native-visible-refresh-*-release/`。

补验发现过早安装侧栏的命中范围后，极窄工作区内原先的侧栏位置会覆盖选区手柄。侧栏优先选择与读数、选区均不相交的位置，只有没有外侧空间时才向屏内缩进。修正后 Core 419 项、App 93 项、UI 582 项和编辑器 OCR 集成测试通过，App 1 项及 UI 13 项按原配置忽略。严格 Clippy、Slint 编译和格式检查通过。

在原生菜单残影复测中，窗口枚举已确认 `#32768` 和贴图窗口均退役，成品仍留下刚选中的「复制图像」一行。该表现与 Windows 的菜单选中项淡出一致。测试过仅在诊断进程启用 Slint 自绘回退，菜单被现有贴图客户区裁切，无法完整操作。证据保存在 `native-menu-window-transitions/` 和 `native-menu-quick-slint-trial/`。[Windows 菜单选中项淡出](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow)

独立 Win32 夹具重放同一菜单项选择，对照默认选项、`TPM_NOANIMATION`、菜单 HWND 的 `WDA_EXCLUDEFROMCAPTURE` 以及两者组合。各组均实际收到菜单命令，后三组也出现选中项残影；捕获排除安装后回读为 `0x11`。在本机的采样间隔内，关闭后约 280–320 毫秒仍读到残影，约 360–380 毫秒后的样本恢复为原色。预热场景的底图受启动时机污染，原记录保留，不计入比较。见 `native-menu-animation-flags-verified/`。这些标志不足以修复此问题，测试没有修改系统的菜单动画配置。

侧栏修复后的 Windows Release SHA256 为 `534c828ee25f8d8826642e526f322f3491422ff68d32cbc132bc8dc7ee45a740`。两屏在屏幕右上角建立 102×200 选区，再直接拖右侧中点手柄缩窄 20px。两张 82×200 实际剪贴板成品均逐字节符合参考。使用同一构建重跑长按、跨屏松手、侧按钮短按、F5 与 Ctrl+C，两屏均通过。见 `native-screenshot-side-edge-release/` 和 `native-visible-refresh-edge-final-release/`。

### 贴图菜单关闭后立即重新截图

上一版在复制完成约 149 毫秒后启动截图，成品中有 5,564 个像素带入 Windows 的菜单选中项淡出。现在普通贴图和实时贴图的右键菜单共用单份独立的 Lexift 辅助窗口。菜单显示前配置捕获排除，用户选中命令后先退役菜单窗口，再执行原操作。菜单仍使用原来的翻译、选中状态及可用性条件。子项在同一菜单窗口中打开，点顶部返回行或按左方向键返回上一级。

Windows Debug 在两种 DPI 均实测键盘和鼠标选择复制图像，也用鼠标打开透明度选项后按左方向键返回。从复制完成到再次截图约 150–151 毫秒，六张实际成品均完整匹配 RGBA 参考。Windows 辅助窗口已取得前台并达到菜单尺寸后才派发输入。首轮夹具过早寻找操作项，保留失败证据。见 `native-menu-owned-{quick,focus,final-click,final-submenu}-debug/`。31 条已有消息在十二种语言均有条目，Slint 软件预览及相关 UI 回归通过。

Windows Release `76243ddde2037232551e3260a7107cd16ee769722a673844250d1fec55fdc793` 在 100% 和 125% 屏均通过鼠标、键盘选择「复制图像」后立即重截。四张剪贴板成品的差异像素均为 0，间隔 148–150 毫秒。透明度子项、左方向键返回、连续刷新、跨屏松手、短按及 F5 回归均通过。证据见 `native-menu-owned-quick-*-release/` 和 `native-menu-owned-refresh-release/`。严格 Clippy 与 17 项贴图专项测试通过。

### 独立自定义截图

接入 `Alt+1` 和截图箭头菜单。参数面板确认之前未创建截图选区宿主。沿用尺寸联动、已有区域预设、最近区域和常用尺寸。Core 确认时长和几何，App 继续使用已有采集与焦点交接。核心覆盖 500 毫秒、负坐标、超大固定尺寸等；无有效位置确认时由普通框选完成。

当前 Windows 枚举一台 1920×1080、96 DPI 屏。原生 Debug 通过同时固定尺寸和位置，立即开始复制 220×140；只固定位置进入待框选，拖框后得到预期 200×120；延迟 0.5 秒时，倒计时开始后把夹具换色，220×140 剪贴板的所有像素均是新色。该轮 500ms 的时钟回调迟约 2.7ms。证据见 `native-custom-entry-{first,immediate,position}-debug/`。

补充原生 Debug 证据：在已知物理坐标放置 220×140 的独立色块，周围使用另一种颜色。立即及半秒延迟输出逐字节匹配，证明实际使用了输入坐标和尺寸。仅固定尺寸的输出为 220×140，Escape 退出面板时没有采集且剪贴板不变。用实际工具条箭头打开面板并输出后恢复了原标注工具条。证据见 `native-custom-coordinate-*-debug/` 和 `native-custom-entry-{size,escape,toolbar-output}-debug/`。

同一 Debug 构建回归矩形、自由手绘、折线、多窗口及两种异形减选，通过鼠标中键贴图后，从新菜单复制并核对全部 RGBA。多窗口两窗之间的空隙保持透明，被未选窗口遮挡的区域仍清空。证据见 `native-custom-entry-{shape,windows,subtract}-regression-debug/`。Core 421 项和尺寸面板 22 项测试通过。尺寸面板渲染覆盖现有与独立两种模式、十二种语言、浅深主题及 100%／125% 缩放。

Windows Release `00dac277e5f67e47b17d92e5a0157471d3e88f5eaf09fc9013ce83e6f05fe20e` 在 100% 屏复测独立面板的立即开始、半秒延迟、只固定尺寸、只固定位置和 Escape 关闭。固定坐标夹具的真实 220×140 RGBA 逐字节正确，只固定位置后手动框选输出 200×120。工具条入口输出后恢复之前的标注工具条。快速重截的菜单回归在约 149 毫秒后取得差异为 0 的成品。截图 App 24 项测试、Windows 热键 2 项非交互测试、严格 Clippy、Slint 编译、格式及 Release 构建通过。125% 本轮只做组件渲染。证据见 `native-custom-entry-*-release/`。

同一 100% Release 构建复测矩形、自由手绘、折线和多窗口确认后的中键贴图，也复测折线与手绘减选后的孔洞和无效区。真实剪贴板与参考逐字节一致。多窗口保留两个选中窗体，未选窗口遮挡处和窗口间隙透明。工具条自定义入口也在同版实测。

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

#### 自定义截图参数跨重启恢复

配置 Schema 17 记住通过「开始」确认的宽高、位置、开关、比例锁定和延迟。Schema 16 读取时使用原默认值。取消面板不写入。测试覆盖旧配置、禁用字段往返、无效延迟回退、重复请求以及写入失败时继续执行当前截图。

Windows Release `35f1c8bcc53d80b91f746c8b40ae34c50c85e4d9fdb172fae25e247a12be02ea` 在 100% 屏通过 Alt+1 确认固定坐标的 220×140 区域和 500ms 延迟。确认后修改宽度并按 Escape，未采集且配置未变化。重启后未调整任何值，再次开始取得相同区域。两次输出均在倒计时启动后改变夹具颜色，实际 CF_DIBV5 的 30,800 个像素逐字节匹配各自的新颜色。倒计时回调分别比截止晚约 8.4ms 和 3.4ms。沿用同一配置再次开始没有重复写入。125% 本轮由尺寸面板渲染测试覆盖，未做原生重启验证。

Core 421 项、Config 27 项、App 截图相关 27 项、UI 截图相关 116 项通过，另有 3 项保持原先的忽略状态。格式、严格 Clippy、Slint 编译和 Windows Release 构建通过。夹具及证据见 `target/screenshot-interaction-rework/custom-entry-persistence-native.py` 与 `native-custom-entry-persistence-release-recheck/`。首次原生运行通过像素和重启断言，配置清理比对发现其他字段的序列化差异，随后只移除了测试参数。第二轮验证后逐字节还原该轮开始前的配置。

#### 自定义截图命名预设

独立自定义面板的预设菜单新增「添加到预设列表」和「管理截图预设」。命名预设保留宽高、位置、启用开关、比例锁定、延迟和可选描述。至少启用固定尺寸或固定位置。管理窗口关闭后，原面板及其草稿保留。成功写入配置后更新下拉菜单。编辑保留身份，复制分配新身份，删除和恢复默认需要确认。恢复默认清除命名预设，常用尺寸及原区域预设分别保留。

100% Windows 原生 Debug 用真实鼠标、键盘及剪贴板测试了添加、复制、修改标题和描述、删除、应用、重启及恢复默认。220×140 的固定区域在倒计时开始后换色，实际 CF_DIBV5 与参考图逐字节一致。夹具原始记录放在 `target/screenshot-interaction-rework/native-custom-preset-debug-full/`。首次脚本失败为变量遮蔽与按钮定位问题，保留 `native-custom-preset-debug-recheck/` 和 `native-custom-preset-debug-buttons/`。

Windows Release `1b88a893b09a2ccd31a443d5bcb84af528009d83af7e1082b284e03694cfada7` 在 100% 屏复测全部命名预设操作，以及延迟菜单的独立 Escape、方向键与 Enter 接纳。实际剪贴板 220×140 RGBA 与新鲜采集的夹具像素逐字节一致。外部窗口取得前台后关闭管理窗口，前台仍在外部窗口。原配置中的夹具字段已清理。相同构建复测了折线减选、手绘减选及多窗口，剪贴板像素和透明遮罩与参考一致。证据见 `native-custom-preset-final-release/`、`native-final-preset-shape-regression/` 和 `native-final-preset-window-regression/`。

十二种语言、浅深主题、100%／125% 与新建、管理两种组件共渲染 96 张，证据见 `custom-preset-render/`。本轮未做 125% 原生验证。App 27 项、UI 116 项截图回归通过，UI 另外 3 项保持原忽略状态。格式、严格 Clippy、Slint 编译和 Release 构建通过。

Core 422 项及 Config 28 项通过，覆盖名称校验、保存整套参数、编辑与复制身份、删除后的旧身份、恢复默认和磁盘往返。常用尺寸可在独立参数面板选用，当前管理窗口仅编辑命名自定义项。参考保存预设只将固定尺寸及比例锁定用于输出，位置和延迟属于截图采集。 [PixPin 保存手册](https://pixpin.cn/docs/settings/save)

#### 命名预设在冻结截图中复用

截图内尺寸面板和独立自定义截图使用同一份命名预设，复用保存与管理窗口。套用只改变草稿，应用后更新冻结画面的选区。由截图面板新建的预设初始延迟为零，管理时可调整供独立截图使用。原有区域预设仍可从截图选区保存。

Windows Release `50d81c3f86c2190cd218e06fd01937845fd6a38c8ea2cdd1a6dda0b023659f97` 在 100% 和 125% 两屏分别验证了双向添加和管理、关闭父窗口后退役子窗口、以及独立预设应用到冻结截图。冻结后改变合成源颜色，两屏输出仍逐字节匹配原色的 220×140 区域，应用时剪贴板未变化，也未触发倒计时或重新采集。同版独立参数面板回归覆盖复制、编辑、删除、恢复默认、延迟键盘菜单、重启恢复及外部前台保护。证据见 `native-custom-preset-selection-release/`、`native-custom-preset-selection-96-release/`、`native-custom-preset-standalone-shared-release/` 和 `native-custom-preset-standalone-shared-96-release/`。夹具清理了测试参数和预设。

尺寸面板 23 项测试通过，包含命名预设草稿取消和仅位置调整。UI 截图相关回归 118 项通过，3 项保持原忽略状态。严格 Clippy、格式检查和 Slint 编译随 Windows Release 构建通过。

同一 Release 在两屏回归了矩形、自由手绘、折线、多窗口，以及折线和手绘减选后的中键贴图。经过贴图菜单实际回读的 RGBA 与参考一致，未选窗口的遮挡区域和减选孔洞保留透明。输出前及轮廓外的中键不会生成贴图。证据见 `native-shared-preset-rectangle-shape-release/`、`native-shared-preset-subtract-release/` 和 `native-shared-preset-windows-release/`。

#### 手动保存复用尺寸预设

从普通截图或异形截图进入手动保存时，原生对话框在有可用尺寸时提供预设：原始大小、上次选区的宽高和带固定宽高的命名预设。选项随当前保存请求冻结。写入前按选中的确切宽高缩放合成结果，异形 Alpha 继续按预乘像素处理。图片历史保留实际输出的栅格，编辑源和 R 仍使用原选区。取消时返回原截图。独立预览、手填宽高、比例锁定编辑及在现代保存窗口内管理预设待接入。

Windows Release `00d58d1c3d69b3c0173f567244207e9d19eea2d451c578dc52d89d2209b26982` 在 100% 和 125% 两屏实际通过鼠标与键盘选择命名预设。80×60 的冻结区域写出 220×140 PNG，像素与参考逐字节一致。取消后重试仍可使用冻结截图。新截图再次打开保存时默认原始尺寸，60×40 原样保存，最近区域一行仍显示实际框选的 80×60。原生夹具复测见 `native-custom-preset-save-96-release-recheck/` 和 `native-custom-preset-save-125-release-recheck/`。100% 的首次脚本点击未选中组合框，复测改善了命中确认和按键顺序。

Core 423 项、UI 保存选项 2 项通过，覆盖混合方向缩放、透明度、取消、尺寸上限、位置型预设筛除和十二语言取值。严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。

相同构建在两屏回归了折线减选和自由手绘减选的保存取消、重试及透明 PNG，实际文件的每个 RGBA 通道均与参考一致。证据见 `native-custom-preset-mask-save-regression/`。参考程序对合成画面执行 Ctrl+S 后确实打开独立 Qt「保存图像」窗口，Escape 可关闭。该探查只记录窗口元数据，见 `pixpin-current-save-reference-window-recheck/window.json`。Lexift 当前在原生保存对话框提供尺寸选择。

#### 独立保存预览和共享预设

普通及异形截图手动保存后先显示独立预览。像素宽高可手填，支持比例锁定、恢复原大小、上次选区尺寸和命名预设。可以把当前宽高与锁定状态添加到已有预设列表，也可打开同一管理窗口。设置的截图位置和延迟不影响保存。确认预览后沿用原生文件名、路径和编码格式对话框。输出工作线程持有冻结图像，预览关闭、所属截图销毁或 UI 退出会释放等待。预览设置捕获排除，仅当所属截图仍拥有前台时请求激活。百分比输入及同窗文件路径与格式设置留待后续。

Windows Release `21596d19d4651add97d33416fee3c42c557256781876e468644a59110b658dd7` 在 100% 和 125% 两屏实测通过。先确认 Escape 返回冻结截图而未弹出文件对话框。重新进入后选用共享预设，手填 180×100，添加尺寸型预设，再打开管理窗口并返回。继续进入原生文件对话框，实际 180×100 PNG 的 RGBA 与参考逐字节一致。两屏读取到预览窗口的捕获排除标记。证据见 `native-screenshot-save-preview-96-release/` 和 `native-screenshot-save-preview-125-release/`。

App 27 项、UI 119 项截图回归通过，UI 3 项保持原忽略状态。Slint 编译、严格 Clippy 和 Windows Release 构建通过。

同一构建在 100% 和 125% 回归了带透明孔洞的折线和自由手绘，取消预览后重试的 PNG 与冻结参考逐像素一致。125% 屏另复测了独立自定义截图与截图内尺寸面板的双向预设复用及管理窗口销毁。证据见 `native-screenshot-save-preview-mask-release/` 和 `native-screenshot-save-preview-shared-preset-release/`。

#### 保存预览的像素与百分比

宽高用原始截图各轴换算百分比，预览、尺寸预设和保存请求仍使用整数像素。切换单位不重新解析显示值。锁定比例时以已确认比例计算另一边，像素总量沿用 4000 万上限。输入接受点或逗号作为小数分隔符，最多六位小数。单位名称同步十二语言。行为参照 [PixPin 现代保存窗口说明](https://pixpin.cn/docs/settings/save#现代保存窗口的路径标签与尺寸)。

新增测试覆盖极端有效尺寸的百分比往返、半像素舍入、非法值和超限输入。UI 全量 588 项通过，13 项沿用原配置忽略。Slint 1.19.1 组件编译及亮色预览通过。深色最小窗口的含错误状态预览确认底部按钮完整可见。格式及 UI 严格 Clippy 通过。

Windows Release，SHA256 `99d6ff4b7c0f294ef502ddc88ee0a6247fda2afac7035bdc91e34182c9ac37c7`。在 100% 和 125% 屏上把宽度改为 21.25%，锁定比例下反复切换单位，核对实际保存的 17×13 PNG 与冻结源的预期 RGBA 逐字节一致。两屏均先验证 Escape 可返回当前冻结截图。证据见 `native-screenshot-save-percent-{96,120}-verified/`。早期夹具拼接错误曾遗留它启动的进程并导致下一轮的单实例冲突，该进程已按记录的测试 PID 关闭。

同一 Release 在 125% 复测了共享预设的新建、管理和应用，实际保存的 180×100 PNG 逐字节一致。100% 和 125% 都复测了折线和自由手绘减选，先取消后保存，透明孔洞和保留像素均一致。证据见 `native-screenshot-save-percent-preset-120/` 和 `native-screenshot-save-percent-masked/`。原生预览保持捕获排除，桌面抓图只记录底层夹具。组件布局以 Slint 渲染验证，保存交互以真实窗口输入及独立解码结果验证。

上述版本仍另开系统保存窗口。后续在同一预览中接入了文件名、目录、格式和确认保存。

#### 截图单窗保存

普通截图的手动保存支持在预览中完成 PNG／JPEG 切换、文件名和尺寸设置。异形截图使用 PNG。另选目录时只打开所属的 Windows 文件夹选择器。窗口准备不可用时保留系统保存对话框作为后备。

文件处理与原有截图输出同属一个后台任务。发布以目标目录中的临时文件为中转。首次尝试按原名原子发布，发现同名文件后在预览内提示。只有再次确认同一目标才允许覆盖。取消选择目录、文件名无效和写入失败均保留当前设置。成功后才沿用原有图片历史及 R 更新规则。后续路径标签验证见下文。

Core 424、Platform 241、UI 588、App 93 项通过，原配置分别忽略 0、139、13、1 项。Core 文件名测试覆盖中文、大小写扩展名、保留设备名称、路径分量及长度限制。Windows 原子发布测试确认未授权覆盖保留原字节，授权覆盖得到 PNG，临时文件在两条路径均清理。严格 Clippy、格式和 Slint 编译通过。浅色默认布局及深色最小窗口由组件渲染核对，十二语言目录核对新增文案。

最终 Windows Release SHA256 为 `e47b449f59b23abda19607e9b2b1d8ac38a65993efd6408419cef89352f5e177`。100% 实机通过预览取消、所属文件夹选择器取消及确认、中文目录及文件名、同名替换和失败重试。保留了目标为目录却被识别成同名文件的首轮失败。修正后，目录仍存在且临时文件清理，原窗口可继续保存。21.25% 宽度输出为 17×13 PNG，独立解码与冻结源逐字节一致。JPEG 以更新后的 `.jpg` 扩展名保存，独立解码为 80×60，色块误差在 3 个通道码值以内。折线和自由手绘减选均复测了取消预览后直接保存，透明区与参考逐像素一致。

证据见 `native-screenshot-save-direct-96-verified-final/` 和 `native-screenshot-save-direct-masks-release-verified/`。本机本轮只枚举到 96 DPI 显示器，125% 原生验证未覆盖。初版脚本的 Shell 导航和坐标失败保留在同目录下各次运行中，最终脚本核实了所属窗口和文件夹字段，并用键盘切换尺寸单位。

#### 保存路径标签

截图预览的「保存位置」下可以选择已保存的目录，或打开同一窗口内的标签编辑。新增默认使用当前目录，可另选，名称留空采用文件夹名。编辑保留已有名称，除非明确修改或清空。删除需要再次确认，只更新标签配置。标签失效时保留当前保存目录，并允许回到标签编辑更正。此交互参照 [PixPin 现代保存窗口说明](https://pixpin.cn/docs/settings/save#现代保存窗口的路径标签与尺寸)。

Schema 18 持久化路径标签，Schema 17 缺少该字段时读为空。标签改动经过定向设置写入，只发布成功确认的列表。手动保存目录选择留在当前输出会话，快速保存目录保持独立。标签和对应目录都不写入截图或运行时诊断正文。

Core 425、Config 29、UI 588、App 93 项通过，UI 13 项及 App 1 项沿用原配置忽略。测试覆盖空名采用文件夹名、修改目录时保留指定名称、重复目录、过期操作、重启往返及快速保存目录隔离。严格 Clippy 和 Slint 编译通过。检查了十二语言文案、浅色主窗口和深色最小宽度标签编辑面板的组件渲染。

Windows Release SHA256 `eeccc5f96dc7f316a00a66fddf269cca31316eb71220a9f8b6dc195199fcd890`。100% 屏原生脚本验证空名创建后显示中文文件夹名、重命名、另选目录时保留已有名称、重启后选中标签并直接保存，独立解码的 80×60 PNG 与参考逐像素一致。确认删除后配置移除标签，目录及文件保留。测试完成恢复原配置。相同构建通过单窗 PNG／JPEG、同名处理及写入失败重试，以及折线和自由手绘减选的透明 PNG 回归。

记录保存在 `native-screenshot-save-path-tags-96-release/`、`native-screenshot-save-path-tags-96-direct-regression/` 和 `native-screenshot-save-path-tags-96-masked-regression/`。Windows 本轮只枚举到 96 DPI 的活动显示器，125% 未实测。

#### 粘贴保存地址

在文件名输入框识别资源管理器复制的单一文件、带引号的本地盘符路径和 `file://` 地址。转义字符按路径分量解码，本地目录和文件名验证成功后一起提交到预览。普通文字留给 Slint 编辑器处理。目标目录核对及原生文件剪贴板读取在后台执行。此操作沿用已有的格式限制、原子保存及同名确认。参考 [PixPin 现代保存窗口说明](https://pixpin.cn/docs/settings/save#现代保存窗口的路径标签与尺寸)。

Windows Release `28bca41f12807abcb8a30a15a1070707431d2f7ae156cf52a73cc0e0782ad32b` 在 100% 屏通过普通文字插入、远程地址及缺失目录拒绝、Unicode 文件地址、Shift+Insert 带引号路径、资源管理器文件剪贴板及同名确认。独立解码验证 PNG 像素和 JPEG 类型。首次 Shift+Insert 夹具误发了非扩展按键，后续改为原生扩展 Insert。记录见 `native-screenshot-save-paste-96-extended-insert/`。

长文件名输入框按可用宽度换行并增加高度。Slint 1.19.1 在最小窗口宽度渲染出完整文件名及扩展名，保存和取消保持可见。文件名内松开 Enter 时提交，长按产生的重复按键不触发同名替换。

Windows Release `ebe32582a38941d61cce94ee611dab368346ce235d897a56244e417eac8c8745` 在 100% 和 125% 屏复测地址粘贴，长中文文件名以 Enter 保存，80×60 PNG 与参考逐像素一致。资源管理器剪贴板同名场景的重复 Enter 在松开之前保持原文件，之后仍需显式确认替换。125% 屏追加路径标签创建、重命名、改目录、重启使用及删除回归，已保存 PNG 保留。严格 Clippy、格式检查及 Windows Release 构建通过。证据见 `native-screenshot-save-long-name-{96,125}-release/` 和 `native-screenshot-save-path-tags-125-long-name/`。

#### 双击复制采用 Windows 双击时间

PixPin 3.6.6.0 的矩形实测中，650ms 点击间隔只在系统设为 900ms 时复制，设为 300ms 时保持选区。Lexift 的双击复制改为配对时读取系统当前间隔。此处涉及候选区域和确认后的选区，折线草稿闭合未改动。

Windows Release `056f1df6981ab862048d3b6b65940ebecd242634be1095353f4deaea45d6876e` 在 100% 和 125% 屏验证矩形、折线减选、手绘减选均在 300ms 下拒绝 650ms 点击对，在 900ms 下按预期复制。异形成品 RGBA 和透明孔洞与参考逐字节一致。双屏另验证 900ms 阈值下双击高亮窗口候选，实际剪贴板为参考的 600×400。窗体和系统双击时间已复原。针对性 UI 测试两项、严格 Clippy、格式检查及 Release 构建通过。脚本及像素证据见 `native-screenshot-system-click-{rect,mask,candidate}-release/`。

#### 折线双击闭合采用 Windows 双击时间

PixPin 3.6.6.0 首次折线及尺寸旁减选的原生画面显示，200ms 点击对均可闭合，650ms 点击对只在系统设为 900ms 时闭合。用旧版 Lexift 和 Ctrl 模式选择器复测，125% 屏上系统设为 900ms 时，间隔 650ms 仍保留草稿。Lexift 首次框选、确认选区后的折线增减，以及标注编辑中折线增减，现共用系统双击间隔查询。证据见 `pixpin-3.6.6.0/closure-*.png` 及 `native-polygon-closure-baseline-picker-056f/`。

Windows Release `77ce043b3e2f54a16c94d76fb51e1d0784c1c5aa68c5b55abe922f7699f1cec5` 在 100%／125% 双屏验证上述三个入口。650ms 点击对在系统设为 300ms 时均保留草稿，设为 900ms 时均闭合。首次折线复制匹配冻结画面，框选中减选复制的 RGBA 与参考逐字节一致，标注中减选保留了跨越透明孔洞的箭头。减选首轮脚本把仍可见的外轮廓尺寸误认成闭合，复测改用孔洞内部像素和实际剪贴板。证据见 `native-polygon-closure-{initial,selection-pixels,editor}-release/`。UI 测试 589 项通过，13 项沿用原配置忽略。严格 Clippy、Slint 编译、格式及 Windows Release 构建通过。

#### 折线圆角与边缘覆盖率

截图设置加入 0–10 的折线圆角，默认 5。每次截图冻结已保存值，用于首次闭合及后续折线加减。遮罩只为部分覆盖像素保留 8×8 子像素位图。加减对位图做并集或差集，复制、PNG、贴图及 OCR 共用遮罩。标注在冻结底图裁遮罩后合成，跨越透明孔洞的笔迹仍能保留。

首轮 Windows Release `f2a94f75c0af30312747b9bdf99be09393e390e6d788e8cd633715669604ed97` 在相同轮廓平移到第二块显示器后，5 和 10 两档各有一个 Alpha 相差 4 的边缘像素。改为在轮廓局部坐标计算后，`99cc2fbbf9f7b72e2ddaf05b0dd68f07420bb065a52fb17e51bbe70abe8def09` 的三档和减选孔洞在 100%／125% 两屏均得到逐字节相同的 Alpha。同一屏的剪贴板、实际 PNG 和贴图再复制逐字节匹配 RGBA。初轮减选、保存和贴图定位超时保留，复测脚本按实际尺寸栏、当前保存预览和所属贴图菜单操作。数据见 `native-polygon-alpha-release.log`、`native-polygon-alpha-fixture-v2.log`、`native-polygon-alpha-final-compare.log` 和对应场景目录。

PixPin 3.6.6.0 同一组物理顶点的 0、5、10 档成品依次为 155×152、154×151、152×151，Lexift 为 155×152、155×152、154×151。0 档边缘 Alpha 最大差值为 5。5／10 档主要差异位于斜边交角及最外列，当前仅确认可调圆角和透明输出链路，像素级对照仍有差异。候选曲线离线对照见 `pixpin-polygon-corner-models.log`。

最终 Release `24e3eb954fb41f18212beeb2801ec5a4e67ebae5a2af1555c3a3ae2ab549d7f7` 按夹角计算切点，短边限制在相邻边的一半。首次闭合时移除落点标记，保留确认轮廓。四点样本三档为 155×152、154×152、153×151，5／10 档与 PixPin 的尺寸各差一像素，最大 Alpha 差从 189／255 降到 64／96。凹角样本三档尺寸均与 PixPin 一致，最大 Alpha 差为 12／22／25。两屏都重跑了三档、减选及复制／PNG／贴图，Alpha 和各输出的 RGBA 一致性通过。证据见 `native-polygon-alpha-tangent*-compare.log`。

设置控件收敛为单一滑杆及数值读数。先前数字输入后返回鼠标滑杆存在交接失败，保留 `native-polygon-settings-track-detected.log`。最终 100%／125% 两屏均通过 End 设为 10、拖动期间保持原值、释放保存 0，以及随后用 End／Home 再调整。100% 轮次按 DPI 过渡完成后的实际客户区定位，首轮操作前滑杆还在视口下方。证据见 `native-polygon-settings-range/` 及 `native-polygon-settings-range-96-diagnostic/`。Slint 交互测试验证单次提交，浅深主题均完成组件渲染，十二种语言完成文案检查。Core 429、Config 29、UI 590、App 93 项回归通过，另有 1 项 UI 集成测试通过。UI 13 项、App 1 项沿用原忽略配置。格式、严格 Clippy、Slint 编译及 Windows Release 构建通过。

#### 加减选区的边界反馈

旧版在开始减选时撤下了外轮廓，实机证据见 `native-outline-baseline-visual/`。修复后，已确认轮廓独立于草稿绘制，减选草稿使用红色。合并后的边界沿确认遮罩的可见范围生成，共用边消除，相邻共线段合并。描边属于画布反馈。

Windows Release `e843940420a01764814151b6cdef7cd901ec7dabdf75eda8cb22eac78f888f73` 在 100%／125% 屏验证折线和自由手绘的红色减选草稿、取消前后画布逐字节一致、确认后的孔洞描边及加选恢复独立小块。实际剪贴板均为 500×300，同一模式跨 DPI 的 RGBA 逐字节一致，透明区全部为零 RGBA。多窗口两屏复测确认两个选中的窗口、未选前景遮挡及窗口间隙。见 `native-outline-release/`、`native-outline-release-pixels.log` 与 `native-outline-window-regression.log`。选区测试 21 项通过，UI 全量 591 项通过、13 项保持忽略，严格 Clippy、格式、Slint 编译和 Release 构建通过。

本次覆盖框选画布。PixPin 的自由手绘减选在松手前还会显示草稿填充，左键按住时的取消也有单独的实机行为，见[参考对照](../planning/pixpin-shape-entry-research.md)。

#### 自由手绘加减的实时填充

草稿围成的区域在拖动期间参与遮罩预览，加选显示绿色描边，减选显示红色。画布合并短时间内的连续输入，草稿扫描超出预算时仍保留描边和已确认画面。落笔前取消保留原选区，左键按住时用 Escape 或右键取消则清空选区并留在冻结画布。失去捕获时丢弃本次草稿。

Windows Release `db96bb814350b7afdc3b855b13e3b422e567aad8234212b6f917097dcf57401d` 在 100%／125% 双屏验证草稿减选的采样亮度由 79 降至 49、草稿加选重新显出底图，以及两种取消时机。持笔期间 Ctrl+C 没有写入剪贴板，取消后的左键松开未重建轮廓。实际 500×300 DIBV5 成品在两屏逐像素匹配参考，孔洞为零 RGBA。首次 125% 夹具的快速转角少收了一个鼠标位置，保留差异；夹具在转角等待实际呈现后复测通过。证据见 `native-held-freehand-baseline.log`、`native-held-freehand-release/`、`native-held-freehand-release-corners/`、`native-held-freehand-release-corners-pixels.log` 和 `native-held-freehand-polygon-regression.log`。

首次自由手绘复用同一草稿反馈。在尚未确认任何选区时，持笔按 Escape 退出截图。Windows Release `504f630ca44ae04faa2ae6b1d9c9f62a3a0c245c4566984cb9f3106d2d3104be` 在两屏实测松手前的亮度由 49 恢复至 79，退出后的松手未重开截图或写入剪贴板。重新绘制后，500×300 的 DIBV5 全部像素与参考一致。对照版在等待松手前的亮区时超时，见 `native-first-freehand-baseline.log`；修复证据见 `native-first-freehand-release/` 与同名日志。

同一构建另做已有箭头后的手绘减选对照。进入减选并持笔时，同一点仍为 `(159,234,126)`，确认后实际剪贴板有透明孔洞且保留穿过孔洞的箭头。该轮原生测试只枚举到 96 DPI。标注编辑宿主的实时填充与控件收起仍有差异，见 `native-freehand-annotated-baseline/` 及对应的 [PixPin 实测](../planning/pixpin-shape-entry-research.md)。

#### 首次手绘右键取消与边缘透明度

绘制首次手绘轮廓时，右键撤下草稿并留在冻结画布，随后松开左键不会生成选区。自由手绘与折线共用有界子像素遮罩。手绘仍按奇偶规则判定交叉区域，8×8 子像素覆盖贯穿草稿、确认及加减。覆盖率和参考程序的具体平滑曲线仍有差异。

Windows Release `b31a5272d9b7dba914e29f2b7c93b7b2a173ef39bc53488a15c2c65462af6c49` 在 100% 屏复测首次右键、Escape、晚到的左键松开、加减以及折线回归。斜边手绘的实际 DIBV5 含 700 个部分覆盖像素，透明区全为零 RGBA。轴对齐的加减成品仍为 500×300，与参考逐字节一致。测试时另一个显示器已不在 Windows 的活动显示列表，最终构建的 125% 原生结果未覆盖。证据见 `native-first-freehand-right-release/`、`native-freehand-antialias-release/`、`native-held-freehand-antialias-release/`、`native-outline-polygon-antialias-release/` 及 `native-freehand-antialias-pixels.log`。

同一 500×300 斜边轨迹另外通过现代保存预览取消后重试 PNG，并从实际贴图菜单再次复制。独立解码后，PNG、初次 DIBV5 和贴图 DIBV5 的全部 RGBA 一致。首次夹具分别等待旧式保存对话框与 Win32 原生菜单而超时；后续复用当前保存预览和所属贴图菜单接线。证据见 `native-freehand-antialias-png-direct-release/`、`native-freehand-antialias-pin-owned-release/` 和 `native-freehand-antialias-output-compare.log`。

Core 432、UI 591、App 93、Platform 241 项通过。UI 13 项、App 1 项及 Platform 139 项沿用原有忽略配置。格式、严格 Clippy、Slint 编译和 Windows Release 构建通过。

#### 标注编辑中的手绘加减

手绘增减开始时暂收工具条、尺寸控件和标注，保持原轮廓。后台反馈复用原冻结桌面及确认遮罩，绘制期间更新临时填充，避免改写标注或重建成品。取消或确认后，编辑画面重新呈现再恢复工具条。

Windows Release `ca74535ff76b7f27e84626a5ab8d12732273b2d60d51c1d0a4fd843937794a89` 在 100% 屏复测已有箭头后的加减。减选时采样 RGB 从 `(159,234,126)` 变为 `(71,105,56)`，工具条和箭头暂收。Escape 恢复原选区和箭头，加选时可显出原选区外的冻结像素，右键取消后恢复。实际剪贴板同时保留零 RGBA 孔洞和跨越孔洞的箭头。证据见 `native-freehand-annotated-first-release/` 及同名日志。该构建的普通编辑画面在选区外仍有全黑区域，进入加减预览后可见冻结桌面，已另行调整正常画面使用相同的冻结底图。

最终 Windows Release `c0052e6882b5096bcd3f32f3e2664d4ad717f45525df95e7ee73c03cb08fcf5b` 在 100% 屏通过同一轮标注手绘加减。选区外同一点在普通编辑时为暗色 `(26,7,16)`，加选拖过后显出原冻结像素 `(58,16,36)`，且确认是绿色草稿线。持笔右键取消恢复暗区和箭头。另复测首次手绘、折线入标注及多窗口遮挡与透明间隙。证据见 `native-freehand-annotated-context-release/`、`native-freehand-context-regular-release/`、`native-freehand-context-polygon-release/` 及 `native-freehand-context-window-release/`。UI 单元回归、严格 Clippy、格式和 Windows Release 构建通过。最终版仍未实测 125% 屏。

#### 多窗口首次拖框与加减预览

PixPin 3.6.6.0 在多窗口模式允许直接拖出首个矩形，窗口之间只要属于真实显示器覆盖范围就保留冻结桌面像素。点选窗口仍按窗口可见区域输出。手持拖框时显示尺寸与实时填充，松开后出现工具条。加选和减选期间暂收工具条，因此可以从原工具条占用的位置起拖。参见[实测对照](../planning/pixpin-shape-entry-research.md)。

Lexift 对照 Release 在首拖时只显示暗色画面，松手后等待剪贴板超时。修复后，Debug 原生正向和反向拖框均输出 491×97，逐像素等于冻结桌面，窗口间隙保留原色。减选后再加选得到 491×173，孔洞和补入部分与参考逐字节一致。手持期间的复制未写入剪贴板，Escape 和右键取消保留原选区和像素。实际 PNG 取消后重试、原样贴图再复制分别通过。保留夹具误将屏幕下边界用作松手坐标、操控区挡住加选落点及编译并行时读取到未完成的预览这三种原始证据。对应路径见 `native-window-first-drag-baseline/`、`native-window-first-drag-debug-endpoints/`、`native-window-first-drag-debug-reverse/`、`native-window-rect-adjust-final-debug/`、`native-window-rect-cancel-debug-state/` 和 `native-window-rect-{save,pin-ready}-debug/`。

Windows Release `2109756d3c79288a86de9cacb1363b13cb0bdfbf0ee65862e0b8447c255ed13f` 在 100% 屏复测窗口悬停、首次正反拖框、收起工具条后的矩形加减、Escape、右键取消、保存取消重试及贴图再复制。实际输出分别与各自冻结参考逐字节一致。四轮原生在最后一次指针移动后 31–47ms 观察到最终草稿填充，此数据仅覆盖本次夹具。原窗口点选仍保留两窗可见区域、清除未选遮挡和未圈入的间隙，跨间隙箭头保留；首次手绘右键、Escape 和斜边 Alpha 回归通过。见 `native-window-drag-{adjust,reverse-save,cancel-pin,escape}-release/` 及 `native-window-drag-{click,freehand}-regression/`。Core 433 项、UI 591 项通过，原有 13 项 UI 测试维持忽略，严格 Clippy、Slint 编译、格式与 Windows Release 构建通过。原生脚本本轮只枚举到 96 DPI，125% 尚未覆盖。

将反向拖框的 PNG、按 Escape 取消减选后的剪贴板、右键取消减选后从贴图再复制的剪贴板独立解码。三个 491×97 成品的 RGBA 逐字节一致，见 `window-drag-release-pixels.log`。

同一源码的 App 截图回归 27 项、Platform 截图回归 4 项通过，见 `window-drag-app-platform.log`。

#### 矩形选区键盘微调

实测 PixPin 的剪贴板矩形后，采用方向键按物理像素平移、Ctrl 扩张对应边、Shift 收缩对应边。Ctrl+Shift 不调整。已锁定的比例供后续鼠标拖动使用，键盘仍只变动指定边。按住方向键时按 Escape 直接退出截图。焦点失效仍撤销未完成的按键调整。

旧 Release 实机对照中，8 次 Shift+右把整个矩形右移 80px，8 次 Ctrl+Shift+右把右边扩出 80px。新 Windows Release `f9f26515a51dd455feede4ddf5d9efa09305bddcedb66a232c874bd85fdfa625` 在 100%／125% 两屏覆盖普通移动、Ctrl 和 Shift 四方向、Ctrl+Shift 四方向、Alt+右及比例锁定。每次从相同 261×181 像素的起始矩形运行，独立读取 DIBV5，几何与全部 RGBA 匹配参考。两屏按住右方向键时按 Escape 均关闭截图编辑，无剪贴板写入，后续 R 仍读取上次成功区域。证据见 `native-rectangle-keys-baseline/` 及 `native-rectangle-{matrix,ratio-key,held-escape}-final-release/`。屏幕提示文案同步 12 种语言。Core 434 项、UI 591 项通过，UI 13 项沿用忽略配置，Slint 编译与 Windows Release 构建通过。

第二块显示器恢复后，同版在 100%／125% 补验早前欠缺的多窗口首拖和矩形加减、标注中手绘加减、首次手绘右键及斜边透明度。两屏多窗口剪贴板都与冻结参考的 491×173 RGBA 一致。标注手绘保留透明孔洞与交叉笔画，首次手绘两屏均取得 700 个部分覆盖像素。见 `native-window-drag-dual-dec/`、`native-freehand-editor-dual-dec/` 和 `native-freehand-first-dual-dec/`。

首次普通矩形框选的端点差异另有实机证据。两应用输入相同的 260×180 物理指针位移，PixPin 复制 261×181，当前 Lexift 复制 260×180。见 `pixpin-rectangle-keys-96-initial-endpoints/` 与 `native-rectangle-endpoint-dual/`。

最终源码的严格 Clippy、格式及差异检查通过，见 `rectangle-keys-final-clippy.log`。

#### 普通矩形首次框选

两屏以相同合成窗口复测参考行为。候选窗口上的两轴偏移都不超过 2 个物理像素时，松手仍确认候选窗口；任一轴超过阈值且两轴都有位移时，确认包含首尾物理像素的矩形。只沿一轴拖动继续确认候选窗口。证据见 `pixpin-rectangle-keys-fine-threshold/`、`pixpin-rectangle-keys-fine-threshold-secondary/`。这些条件用于普通截图首次框选。OCR 框选及其余截图模式沿用各自的手势规则。

跨屏基线复测使用两张贴合显示器接缝的合成窗口。从 125% 一侧拖到 100% 一侧，PixPin 的 261×181 剪贴板与合成参考逐像素一致，见 `pixpin-rectangle-seam-{pointer-inside,right-interior,left-exterior}/`。旧 Lexift Release 的 260×180 像素与参考的左上部分逐字节一致，缺少最后一行及一列。保留原始断言失败和两张图片于 `native-rectangle-seam-baseline/`。

最终 Windows Release `7f96b98723ff514381b5df356430ed081bfdfcc13e38334e63f4d0798ed4db5d` 在 100%／125% 两屏实测正向、反向与 2px 宽的细框。拖动期间尺寸显示 261×181，松手后实际 DIBV5 和取消原生目录后重试保存的 PNG 均为 261×181，跨屏成品的 RGBA 也与 PixPin 逐字节一致。单击、2px 斜拖及仅沿一轴拖动都确认原来 600×400 的客户区候选，并与合成窗口内部参考匹配。候选首轮在 100% 屏发现测试窗口客户区尺寸未固定，先使测试窗口达到指定物理大小后复测通过。比例锁定、方向键微调、按住方向键时退出及后续 `R` 亦在两屏复测。证据见 `native-rectangle-{first-frame,seam}-release/`、`native-rectangle-first-frame-{save,keyboard}-release/`、`native-rectangle-candidate-fallback-fixture-sized-release/` 和 `rectangle-endpoint-pixel-compare.log`。

折返是独立的差异。两屏上直接朝四个象限框选仍包含首尾。先向右下拖出大框，再越过起点一轴松手时，PixPin 输出 11×10 或 10×11，Lexift 输出 11×11。回到起点时 PixPin 保留 1×1，Lexift 留在首次框选且未写剪贴板。已有输出证据见 `pixpin-rectangle-keys-return-path-{125,100}/`、`pixpin-rectangle-keys-direct-quadrants-{125,100}/` 和 `native-rectangle-return-path-release/`。这组结果尚未确定参考的折返边界更新规则。

Core 436 项、UI 591 项、App 截图回归 27 项、Platform 截图回归 4 项通过，UI 13 项沿用原忽略配置。格式、严格 Clippy、Slint 编译和 Windows Release 构建通过。见 `rectangle-endpoint-{core,ui-verified,app,platform,clippy,build}.log`。

#### 普通矩形折返

首框确认前保存每次已显示的矩形。指针折入上一范围靠近起点的一半时，按该轴的边界更新矩形。折返允许单行、单列和 1×1。预览与松手用同一范围，重复坐标不使轮廓再次变化。首次仅接到一个有效拖动样本便回到起点时仍保留初始矩形，沿用 PixPin 的实测轨迹结果。

Windows Release `4111ec0e3f1184c1433e16ba1eb4ac55b133cc56460f1cebb232eb516e279c83` 在 100%／125% 两屏分别运行 13 条分段轨迹及 20 条固定随机种子轨迹。全部 DIBV5 尺寸和 RGBA 与 PixPin 冻结参考一致，包括跨回单轴、相同端点经不同路径、折返细框和 1×1。证据见 `native-rectangle-foldback-release/`、同名日志和 `pixpin-rectangle-foldback-random-100.log`。Core 437 项、UI 591 项通过，UI 13 项沿用原忽略配置。格式、严格 Clippy、Slint 编译和 Windows Release 构建通过。首次 Clippy 只报测试表类型写法复杂，调整写法后复检通过。见 `rectangle-foldback-{core,ui,clippy,clippy-final,build}.log`。

同版双屏复测直接框选、反向拖框、2px 宽选区、候选回退及跨屏剪贴板。直接拖和跨屏仍得到 261×181，实际像素匹配原参考。见 `native-rectangle-foldback-{first-frame,seam,window}-regression/`。

#### 自由手绘采样与曲线

手绘的初选与编辑加减共用连续采样、曲线描边及覆盖遮罩。保留共线采样，滤波以 65% 新点和 35% 前一过滤点更新。曲线以相邻过滤点中点为端点，松手推进一次滤波并自动封闭。确认后按曲线边界取整，再限制到显示器覆盖范围。填充使用非零环绕，同方向重复围绕的内区保留。手绘仍受原有采样点数和遮罩计算预算限制。依据见[原生调用及剪贴板对照](../planning/pixpin-shape-entry-research.md)。

Windows Release `d129d380ea516a51d44835e7442efd3b57794b06ad6654575a2f8f4f3c620576` 的原生夹具关闭测试注入的鼠标移动合并，逐点检查真实指针位置。在 100%／125% 双屏，稀疏直角、密集直角、稀疏斜边、密集斜边及提前释放分别输出 162×111、162×140、155×108、167×147、162×129。五项与 PixPin 参考尺寸匹配，Lexift 两屏输出的 RGBA 逐字节一致。与 PixPin 的平均 Alpha 误差为 0.0392–0.1622，最大单像素 Alpha 差为 24–31。反复围绕的中心保持不透明。见 `native-freehand-curve-nocoalesce/` 和 `freehand-curve-native-compare.log`。

同版完成真实 PNG 保存取消与重试、冻结贴图后通过菜单复制。两屏的 PNG 和贴图剪贴板与直接剪贴板逐字节相同。跨 125%／100% 的 155×108 成品与单屏遮罩逐字节一致，不透明像素匹配拼接测试桌面。已有箭头后实测加减的亮暗反馈、Escape／右键取消以及提交时的透明孔洞和跨孔箭头。普通矩形与多窗口拖框复测通过。见 `native-freehand-curve-{save-diagonal,pin-diagonal,seam,annotated-paced,rectangle-regression,window-regression}/`。

普通 `SetCursorPos` 密集注入的首轮在两屏得到 165×144 和 166×146，保留原始记录。标注首轮还有旧菜单和脚本编码不匹配，改用当前模式选择器和 UTF-8 后到达产品路径。对具备相同物理输入的场景另用非合并注入复测，通过结果仅证明该输入条件下的像素对照。见 `native-freehand-curve-release.log`、`native-freehand-curve-annotated.log`、`native-freehand-curve-annotated-direct.log`。

最终 Windows Release `483bad5653dcd253a16d6c617c1a24e261a04c779f2eea520e9d1d43b81a414f` 将实时轨迹和填充合并到同一次帧更新，仍逐点处理收到的移动。受控输入的五项尺寸、跨屏 Alpha、轮廓取消、原位标注增减和多窗口拖框复测通过。PNG 和贴图从真实输出再次核对 155×108 全部 RGBA。普通注入的密集斜边在两屏仍为 166×141 和 166×147，未达到该组参考的 167×147。Core 438 项、UI 591 项通过，UI 13 项沿用原忽略配置。严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。见 `native-freehand-curve-coalesced-*`、`native-freehand-curve-final-{save-diagonal,pin-diagonal}/` 及 `freehand-curve-coalesced-*`。

#### 折线圆角的物理边界

在路径分段时保留二次曲线的真实轴向极值，再将确认轮廓的四边取到最近物理像素。预览遮罩、选区加减和输出共用这一像素范围。零圆角保持直边，手绘沿用原来的边界规则。短边实机基线为 162×135，PixPin Windows 双屏均取得 161×135。保留基线及参考的路径调用证据于 `native-polygon-rounded-bounds-short-baseline/` 和 `pixpin-polygon-short-edge-trace-{100,125-ready}/`。

Windows Release `61d3f2120d7b889796ffdcdd55539c6439d1203cfd9ab2cbc4308319088626af` 在 100%／125% 双屏实测凸形和凹形的 0／5／10 档，以及六点短边的 5 档。七组实际成品尺寸均与 PixPin 一致，Lexift 两屏的 Alpha 逐字节一致。相对 PixPin，整图平均 Alpha 差为 0.0200–0.0687，最大单像素差为 5–25。两屏直接复制、取消保存后重试的 PNG 及贴图回读得到相同的 154×151 RGBA。减选结果保持同一外接尺寸，中心孔洞为零 RGBA。共用曲线代码的手绘跨屏回归得到同样的 155×108 及原 Alpha。见 `native-polygon-rounded-bounds-*` 和 `polygon-rounded-bounds-final-compare.log`。

Core 439 项、UI 591 项、App 截图 27 项通过，UI 13 项沿用原测试忽略配置。严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。Core 还用平移后的负原点复测七组物理矩形。见 `polygon-rounded-bounds-{core,ui,app,clippy,build}.log`。

独立 Qt 5.15.2 夹具补验了这七组参考图。按当前角度切点、短边夹紧、二次曲线和四边独立取整生成轮廓，再使用 Qt 抗锯齿绘制。共 168,657 个 Alpha 与 PixPin 剪贴板逐像素一致。Lexift 已将确认折线接入与手绘共用的定点栅格器，Core 对同样七组参考摘要逐项通过。夹具及样本摘要见 `qt-polygon-raster-replay.{py,log}` 和 `qt-polygon-reference-alpha-hashes.log`。

另从 PixPin 的尺寸栏实测两条带圆角折线交叉加减。5 像素档减选为 154×151，加选为 177×163。独立 Qt 先求差集或并集再栅格化，两张参考的 Alpha 均逐像素一致。当时 Lexift 已接入单条折线定点栅格，加减仍使用位置采样。证据见 `pixpin-polygon-cross-{add,remove}/` 和 `qt-polygon-cross-model.{py,log}`。

Windows Release `9e1cf3ce4eb50a7871b6372be11b22fe825690866e99cf10cecee9edb11647b1` 在 100% 屏通过七组实际折线复制，168,657 个 Alpha 均匹配 PixPin。另核对 5 像素档真实 PNG、贴图再次复制与直接复制的 RGBA 一致，减选样本有透明孔洞。首轮保存使用旧脚本在路径交接处超时，保留日志后用现有另存流程复跑通过。见 `polygon-area-native-compare-verified.log`、`native-polygon-area-convex-verified-5-save/` 和同名输出目录。125% 屏未参与本轮。

#### 手绘密集移动的采样补偿

初次手绘与编辑中的手绘加减向所属窗口桥接声明采样需求。Windows 在所属窗口持有左键捕获期间查询有界移动历史，以当前消息位置和上次已交付坐标为锚点，按原顺序补送被合并的点。窗口失去捕获、右键取消、退出手绘或关闭时清理笔画状态。历史断档、锚点歧义和坐标转换失败时继续使用当前原生消息。系统接口调用与时间戳边界集中在 Platform，Core 的曲线、遮罩和预算保持原实现。

基线 Release 用普通 `SetCursorPos` 每约 11ms 送入密集斜边采样，125%／100% 屏输出 162×133／164×144，逐点送达的基线为 167×147。保留对照 `native-freehand-motion-fast-baseline/` 和 `native-freehand-curve-coalesced-input/`。Windows 平台新单测覆盖重复坐标、计时回绕、历史断档和歧义锚点。

首轮接线 Release `06ecdb5f1ba99fb10288e03d47a3d2dfff1bcd7b6471741e93dcb39dcfe1f1aa` 恢复双屏高速输出尺寸。24 次原生输出对照中，23 次 RGBA 逐字节一致，125% 高速斜边仅起笔处 56 像素不同；另一轮高速跨屏在起笔处有 33 个不同的 Alpha。保留 `stroke-motion-compare.log` 和 `native-freehand-motion-fast-seam/`。进一步用真实 Windows 消息复现了按下和前几个采样共享时间刻度，接线按可识别的按下位置确定历史边界，遇不明确的时间只使用可验证的坐标。

最终 Windows Release `3cc5b200053fbbf2695dc1c5a96ccbd674a6ecfb2771d677bb74b9a9ea2e4ff4` 在 100%／125% 两屏分别以普通和高速注入运行六种轨迹，再各复测两次高速斜边，28 次实际剪贴板输出与逐点对照的 RGBA 均逐字节一致。原先异常的密集斜边均为 167×147。跨 125%／100% 接缝高速拖动时，遮罩与单屏对照一致，不透明像素来自接缝两侧正确的冻结底图。手绘 Escape、右键取消及标注中的加减、透明孔洞和跨孔箭头复测通过。边缘 Alpha 与 PixPin 的差异见自由手绘曲线对照。证据见 `native-freehand-motion-same-tick-*`、`stroke-motion-same-tick-compare.log`。

同一最终构建在双屏验证了真实 PNG 保存和贴图回读，155×108 成品与直接复制的 RGBA 逐字节一致。多窗口首次拖动在双屏均得到 491×97，包含窗口间隙在内的像素均与冻结底图一致。见 `native-freehand-motion-same-tick-{save-diagonal,pin-diagonal,window}.log`。

Platform 244 项、UI 591 项通过。Platform 139 项和 UI 13 项沿用原忽略配置。严格 Clippy、格式、Slint 编译及 Windows Release 构建通过。见 `stroke-motion-{ui,same-tick-platform,same-tick-clippy,same-tick-build}.log`。

#### 从确认选区进入长截图和录屏

PixPin 3.6.6.0 在矩形和折线确认后都接受 L／G，折线按外接矩形进入后续流程。Lexift 将两个局部快捷键接到现有采集入口。闭合轮廓仍在初选画布时，工具条入口和键盘共用遮罩编辑准备。原生画面交接前保留原选区，首帧就绪且本应用仍拥有前台才继续采集准备。长截图和录屏输出使用矩形区域，原遮罩用于取消后的恢复。取证见 `pixpin-long-record-keys/`、`pixpin-mask-long-record-keys/`。

第一轮矩形脚本发现取消长截图和录屏后可能回到外部前台。第二轮为恢复输入而两次点击相同位置，误触了正常的双击复制。改用选区内部两个相隔的物理点后，125% 屏取消两种任务后实际复制为 261×161，RGB 与原冻结夹具一致。该构建尚未从闭合轮廓直接启动。三轮原始结果见 `capture-shortcuts-native-release*.log`。

补上框选画布入口后，125% 屏折线直接启动长截图、取消后复制 226×131，RGBA 与直接复制一致。录屏早期证据先看到所属控件 HWND，但按钮实际点不到。等待录屏准备完成后复现同一失败，Windows 窗口日志显示迟到的普通截图工具条定位，将已放在录屏控制条右侧的标注工具条移回采集区域下方，两条重叠。录屏准备现在撤销旧工具条准备任务，录屏活动期间由录屏专用位置接线管理。原失败见 `capture-mask-entry-{output-native,final-hittest,prepared}.log`。

使用非置顶合成源后，用同一中间 Release 在 100%／125% 各实测了矩形 L／G、折线 L、手绘 L 和多窗口 L。取消后，按实际窗口命中重新点击画布，再复制原选区。折线、手绘及多窗口分别为 226×131、220×127、231×136，均与各自直接复制逐字节一致。两屏从折线直接启动长截图再复制，成品为完整不透明 226×131，原轮廓内像素与直接复制一致。最初的 100% 轮次启用了测试源置顶，遮住了恢复画布。另一次脚本误点了另存按钮，未写出文件。原证据见 `capture-mask-long-output*.log`，修正后的对照见 `capture-mask-long-normal-zorder-{96,120}.log`。

最终 Windows Release `8ac8a9c7e1e95597320d8217ae73699b3e39fd6390f955ddf977420e190f5a99` 通过双屏 16 次真实快捷键启动与取消。两屏均从矩形、折线、手绘、多窗口进入长截图和录屏准备，录屏控制条在实际命中检测后可以点击取消。12 个异形恢复成品与各自直接复制的 RGBA 逐字节一致，矩形恢复的两张成品与冻结源 RGB 一致。两屏再各完成一次折线起步的长截图复制，输出为完整 226×131。录屏验证到原生编码准备成功及取消退役，本轮未保存 MP4。证据见 `native-capture-mask-entry-placement-release/` 与 `capture-mask-entry-placement-native.log`。Core 440 项、UI 591 项通过，UI 原有 13 项忽略。格式、严格 Clippy、Slint 检查和 Windows Release 构建通过。

参考程序上点击长截图控制条的关闭按钮会退出截图。本轮保留 Lexift 取消后恢复原截图的行为。另确认参考程序 3.6.6.0 的 Ctrl+W 可以退出待框选、矩形和已闭合折线，三轮剪贴板均无变化。见 `pixpin-long-record-cancel-owned/`、`pixpin-screenshot-ctrl-w/`。

对照截图也显示 Lexift 长截图尺寸读数中的乘号误写为 `脳`。现有源码及控件夹具使用相同字符，像素验证不涉及这处文案。该显示问题单列，证据为 `native-capture-mask-entry-placement-release/120-capture-shortcuts/polygon-76-ready.png`。

#### 截图退出键与长截图关闭

PixPin 3.6.6.0 的 Ctrl+W 可取消首次待框选、左键仍按住的矩形或手绘草稿、未闭合和已闭合折线。尺寸输入窗口拥有焦点时，截图和面板均保持。长截图控制条的关闭按钮、Escape 及 Ctrl+W 都结束整次截图。参考原生窗口及剪贴板序列见 `pixpin-ctrl-w-drafts/`、`pixpin-long-close-keys/`。

Lexift 在所属冻结画布和编辑工具条接收 Ctrl+W，校验前台、会话、窗口及修饰键，并忽略重复输入。长截图控制条关闭走整次截图的退出和资源退役，确认窗口取消和准备失败沿用原截图编辑恢复。尺寸读数改回 `×`。原始乱码截图继续保留。

Windows Release `d101710db7a004bbf559cc206c58d59c81ff0788c35d8ccbb76689551a732312` 在 100% 屏通过 12 个原生用例，覆盖待框选、矩形和手绘按住左键、折线未闭合与已闭合、多窗口、编辑与拖动、尺寸面板优先级及长截图三种关闭入口。各用例的剪贴板序列保持不变，所属关闭窗口最终销毁。实际控制条显示 `261 × 161 px`。旧 Release 超时证据、首轮窗口归属误判及限定所属句柄后的结果分别保留在 `close-alignment-native-*.log`，成品证据见 `native-close-alignment-retired-96/`。复测时系统只枚举到一块 100% 屏，本轮未实测 125%。Core 440 项、UI 591 项、App 长截图取消专项、严格 Clippy、Slint 检查及 Windows Release 构建通过。

先成功复制 261×161，再框选不同范围进入长截图并关闭。重开后按 R 复用的剪贴板 RGBA 与先前 261×161 成品逐字节一致。首轮补验在编辑器取得焦点前发送 L，保留超时日志。复验等待实际焦点交接完成，见 `close-alignment-native-remember-focus-96.log`。

#### 自由手绘边缘覆盖率

以 PixPin 3.6.6.0 的四张实际剪贴板 PNG 为参考，回放同一轮记录的二次曲线。独立 Qt 5.15.2 使用预乘图像、抗锯齿及非零环绕填充。第二个夹具按曲线平坦度 0.25 离散，转换到 26.6 定点坐标，以 24.8 定点坐标按像素格累计有符号面积，量化后比较 Alpha。两个夹具均得到以下结果。

| 轨迹 | 参考尺寸 | Alpha 差异像素 |
| --- | --- | ---: |
| 稀疏直角 | 162 × 111 | 0 |
| 斜边 | 155 × 108 | 0 |
| 提前松手 | 162 × 129 | 0 |
| 两圈同向环绕 | 162 × 140 | 0 |

另外用固定种子生成 160 条曲线，覆盖简单轮廓、自交、近边缘、越界裁切、亚像素取整临界点。有符号面积模型与独立 Qt 的 267,520 个 Alpha 逐字节一致。此组覆盖模型的定点与裁切边界，实际使用链路仍须验证手绘加减的曲线组合及撤销，再比较预览、复制、保存和贴图。现有 Lexift 使用 8×8 子像素位集进行布尔加减，位集表达相交位置。单个 Alpha 无法保留该位置，直接替换会改变部分相交的加减结果。

离线夹具及原始结果位于 `target/screenshot-interaction-rework/qt-raster-replay.*`、`qt-coverage-area.*` 和 `qt-coverage-fractional.*`。[Qt 曲线离散](https://codebrowser.dev/qt5/qtbase/src/gui/painting/qoutlinemapper_p.h.html) · [Qt 灰度栅格](https://codebrowser.dev/qt5/qtbase/src/gui/painting/qgrayraster.c.html)

Lexift 已将定点有符号面积接入确认后的手绘遮罩。预览及输出读取同一份覆盖率。加减时保留未受影响的边缘，对与全覆盖区域相交的边缘使用准确覆盖率或其补值，两条分数边缘相交时仍根据 8×8 子像素位置计算。拖动草稿继续沿用既有有界栅格。Core 回归锁定上表四组实际剪贴板 Alpha 的摘要及尺寸，并验证重复加选、完全减去和手绘孔洞的互补覆盖。Core 441 项和严格 Clippy 通过。

Windows Release `b4b99810c47dd4cb20eab634860d2266b236ed1d168265c76c6d7f2d39453aa0` 在 100% 屏用原生鼠标和键盘逐组复现参考轨迹。四张实际 `CF_DIBV5` 的尺寸及 78,300 个 Alpha 均与上表 PixPin PNG 一致。斜边样本通过实际保存 PNG、贴图并回读，两份成品的 RGBA 均与直接复制逐字节一致。证据见 `native-freehand-area-{release,save,pin}/` 和 `freehand-area-release-{copy,save,pin}.log`。UI 截图专项 122 项通过，3 项沿用忽略配置。本轮系统只枚举到 100% 屏。重复加选与完全减去的最后一处防退化保护已经 Core 和 UI 回归验证，未包含在上述原生构建。

另使用真实尺寸栏减选入口，在手绘选择内部挖出封闭轮廓。500×300 的实际剪贴板与两条独立 Qt 曲线计算的有孔参考图逐 RGBA 像素一致。早期脚本一轮仍调用已移除的入口，另一轮把曲线孔洞当成直角矩形，两份失败日志均保留。修正检查后可重复运行，见 `native-freehand-area-subtract-final/` 及 `freehand-area-release-subtract-qt-final.log`。该检查覆盖内含孔洞，两条分数边缘交叉的 PixPin 实际行为仍待逐像素核对。

#### 自由手绘加减的交叉边缘

在 100% 屏从真实尺寸栏执行加选及减选，重复相同的原生移动序列。参考程序为 PixPin 3.6.6.0，Lexift 使用上一节的 Release。参考 Alpha 来自实际剪贴板 PNG，Lexift 来自实际 `CF_DIBV5`。

| 轮廓关系 | PixPin 成品尺寸 | Lexift 与参考的不同 Alpha 像素 | 独立矢量模型与参考的不同 Alpha 像素 |
| --- | --- | ---: | ---: |
| 跨过上边和左边减选 | 155 × 152 | 574，最大差 57 | 0 |
| 跨过上边和左边加选 | 180 × 162 | 365，最大差 32 | 0 |
| 完全内含减选 | 155 × 152 | 本轮未复测 | 0 |
| 完全内含加选 | 155 × 152 | 本轮未复测 | 0 |
| 分离加选 | 250 × 152 | 本轮未复测 | 0 |

五张参考成品共 137,840 个 Alpha。Qt 矢量并集／差集统一通过，另外用独立线段原型匹配了两张交叉样本。原型按曲线尺寸离散，拆分交点，仅保留分隔结果内外的线段，按同一方向闭合，合并共线边后栅格化。关闭共线合并时，交叉加选有 11 个不同像素。反向闭合也会产生舍入差异。[Qt 轮廓布尔实现](https://codebrowser.dev/qt5/qtbase/src/gui/painting/qpathclipper.cpp.html)

内含加选的区域没有扩大，PixPin 仍在原外缘改变了 294 个 Alpha；内含减选如果直接取覆盖率补值，会与 PixPin 相差 545 个 Alpha。分离加选实测保留两条曲线原有的边缘。由此可将重叠时的统一轮廓计算与分离时保留原曲线区分开。当前 Lexift 手绘加减仍沿用上一节的遮罩路径，本节没有变更产品代码。

证据见 `pixpin-freehand-cross-{add,remove}-verified/`、`pixpin-freehand-cross-{add,remove}-inside/`、`pixpin-freehand-cross-add-disjoint/`、`native-freehand-cross-{add,remove}-verified/` 以及 `qt-crossing-{freehand-model,arrangement,freehand-topology}.{py,log}`。早期原生脚本曾根据旧坐标误点尺寸栏，保留首次结果。正式比较仅使用已确认点中加减按钮的轮次。

#### 手绘矢量加减接入

确认手绘时保留下一次编辑需要的矢量轮廓。重叠加减按物理坐标拆分相交和共线的边，分类后闭合结果轮廓，再栅格化供确认预览及输出共用。外圈和孔洞在栅格阶段统一量化方向，计算后续几何时仍保留孔洞的相反环绕。分离的初始曲线按合并范围重新生成覆盖率，保留各自平滑边缘。画布拖动草稿继续使用有界采样路径。

Core 回归按尺寸及 Alpha 摘要匹配前述五张实际剪贴板，并增加一轮在 PixPin 中沿同一轨迹跨边减选后再加选的真实样本。六张参考共 167,000 个 Alpha，全部匹配。另覆盖内含孔洞重新加回。Core 442 项及严格 Clippy 通过。位置超出显示器的部分继续以原显示器像素覆盖范围裁切。

Windows Release `e4e072c36a39c553064e7d9cb9d9ce7d08706a5d6785d68acd0eb9febcbd9bd5` 在 100% 屏通过尺寸栏实际执行交叉减选、交叉加选和先减后加。实际剪贴板分别为 155×152、180×162 和 180×162，共 81,880 个 Alpha 与 PixPin 逐像素一致。交叉加选通过原生保存对话框写出的 PNG 以及贴图再次复制的 DIBV5 均与直接复制逐 RGBA 像素一致。UI 截图专项 122 项通过，3 项沿用忽略配置。格式及 Windows Release 构建通过。

最终脚本和证据见 `screenshot-freehand-cross-native.py`、`native-freehand-outline-{remove,add,roundtrip,png,pin}/`、`freehand-outline-release-*.log`、`pixpin-freehand-cross-remove-roundtrip/`。本轮仅枚举到 100% 屏。分离的已编辑轮廓与新曲线混合后，亚像素间隙和工作量上限仍需扩大原生覆盖。折线加减沿用原有路径。

#### 轮廓减选后追加分离区域

从 PixPin 3.6.6.0 的真实尺寸栏在已确认选区内部减去一块，再加上完全分离的手绘区域。100% 屏得到 250×152，透明孔洞和分离间隙均存在。旧版 Lexift 原生复制有 310 个 Alpha 差异，最大差 35。独立 Qt 交换两个轮廓的合并顺序仍与参考完全一致，先栅格化再合并则有 307 个差异。新确认链路保留已编辑部分，混合时只把独立的新曲线规范化到相同填充规则，再按合并后的范围栅格化。向分离区域减选保持原结果。[Qt 轮廓布尔实现](https://codebrowser.dev/qt5/qtbase/src/gui/painting/qpathclipper.cpp.html)

让分离的笔画连续绕两圈，参考仍得到相同的实际剪贴板 Alpha。初版候选把过近的线段一并跨过，无法闭合结果，导致本轮编辑被拒绝。现在依据最近的不同边缩小两侧探测距离。普通和重复绕行两张样本的 76,000 个 Alpha 已通过 Core 摘要回归。证据保留在 `pixpin-freehand-cross-remove-mixed/`、`pixpin-freehand-cross-remove-mixed-wrap-verified/`、`native-freehand-mixed-baseline/` 和 `qt-mixed-freehand-*.log`。

加入混合填充修复后的首个 Windows Release `a6c57015db2a47cb23061de7b3a847f8ef601fa2128317e4d658d81fb9a22017` 已验证普通分离加选，38,000 个 Alpha 全部匹配。这个构建早于双圈的探测距离修复。Core 443 项、UI 截图专项 122 项通过，3 项沿用忽略配置。严格 Clippy 和格式通过。

最终 Windows Release `9e1cf3ce4eb50a7871b6372be11b22fe825690866e99cf10cecee9edb11647b1` 在 100% 屏补齐两轮真实连续操作。普通分离加选和双圈分离加选各为 250×152，76,000 个实际剪贴板 Alpha 均匹配 PixPin。见 `freehand-mixed-final-native.log`、`freehand-mixed-wrap-final-native.log` 和对应输出目录。

#### 折线交叉加减和右键确认

折线确认后保留矢量轮廓，交叉加减复用手绘已经验证的轮廓布尔运算及定点栅格器。Core 从实际折线编辑事件构造选区，核对 5 像素圆角交叉加减两张 PixPin 参考图的尺寸及 Alpha 摘要，在正原点及负原点都通过。两张参考成品分别为 177×163 和 154×151，共 52,105 个 Alpha。

PixPin 3.6.6.0 在 100% 屏按尺寸栏加减后，不到三个点时右键放弃草稿，三个或更多有效顶点时闭合并应用，指针无需停在最后一个点。Lexift 上一版把四点右键减选也当作取消，实际剪贴板与参考相差 10,188 个 Alpha。现在框选画布将折线右键交给原有闭合事件，标注画布在有效点数足够时提交，点数不足时取消。PixPin 标注场景也实测同一行为，原箭头保留，移除区域的核对像素为零 RGBA。见 `pixpin-polygon-adjust-right-compare.log`、`pixpin-polygon-editor-right-verified/`、`native-polygon-cross-old-right.log`。

首个集成版右键准备测试保留了原尺寸栏与工具条，点击原栏上的第二个顶点被截获。三点草稿因此按两点取消，四点减选有 5,043 个 Alpha 差异，四点加选成品为 175×151。PixPin 分步骤截图表明开始加减即撤下尺寸栏和工具条，原栏上的点击会成为第二个顶点。Lexift 将这一交互用于冻结框选和标注中的折线及手绘加减。原生失败保留在 `polygon-cross-final-*.log`，参考画面见 `pixpin-polygon-bar-remove/armed-settled.png` 和 `point-two.png`。参考目录名沿用首次脚本的参数，画面中绿色轨迹和最终 177×163 成品确认该轮实际进入加选。

最终 Windows Release `62cb9914b8bbad2a61fc8ab715ef2bc1684a3a9bfdbd8a6558952691d72b2bcb` 在 100%／125% 两屏各通过五轮真实右键操作。四点加减和三点加减实际写入的 Alpha 与 PixPin 逐像素一致。两点减选右键取消，继续复制时原选区像素保持一致。专门检查了落下首点前旧尺寸栏已退出画面，以及落在旧尺寸栏位置的第二个点参与成品。真实另存 PNG、贴图回读和直接复制在每块屏上均逐 RGBA 像素一致。

两屏还各在标注中用右键提交四点减选、取消两点加选。原标注窗口保持前台，实际剪贴板有透明孔洞，跨孔箭头保留。复跑修正了首轮脚本在裁剪取证图之前就判断 125% 尺寸控件缺失的问题，保留失败日志。见 `polygon-bar-confirmed-*.log`、`polygon-bar-retire.log`、`polygon-bar-native-editor.log`、`freehand-bar-regression.log` 和对应输出目录。Core 444 项、UI 截图专项 122 项、严格 Clippy、格式、Slint 编译及 Windows Release 构建通过。两块屏的覆盖限于本节实际执行的链路。

#### 多窗口点选加减与取色

PixPin 3.6.6.0 在 125% 屏先拖出 491×97 矩形。以尺寸栏进入减选并点击前窗，实际剪贴板每行均保留两侧像素，中间 287 列透明。重新截图后从同一首框加选独立窗口，实际剪贴板为 705×264，超出首框及窗口的区域透明。减选候选上仍显示原色放大镜，P 切换相对及桌面坐标，Shift 切换颜色格式，C 写入色值并退出。见 `pixpin-window-candidate-coverage.log` 和 `pixpin-window-picker.log`。

Lexift 接回同一冻结取色链路。候选上的坐标以冻结窗口边界为原点，取色使用未叠加选区阴影的冻结像素。Windows Release `ac43fce62aeb168459d6b099828621a08f426a645c14fad728c0a3b0c963b006` 在 100%／125% 两屏确认放大镜显示原色，C 分别写入 RGB 和十六进制色值并退出，P 和 Alt+C 的组合写入预期的窗口相对及桌面坐标。见 `window-picker-native.log`、`window-picker-{relative,global}-final.log`。

同一构建的实际剪贴板逐 RGBA 像素通过两屏减选及固定背景夹具上的两屏加选。直接以桌面为背景时，100% 屏加选在独立窗口最末行同一像素两次出现绿色通道差 1，尺寸、透明边界及其余像素一致。固定背景复测保留原始证据。见 `window-candidate-lexift-{add,remove}-native.log`、`window-candidate-lexift-add-repeat.log` 和 `window-candidate-solid-v3-add.log`。相关 UI 回归 122 项通过，3 项沿用忽略配置。严格 Clippy、Slint 编译、格式及 Windows Release 构建通过。

#### 自由手绘取消后松手

在 PixPin 3.6.6.0 的 125% 屏，同一原生夹具依次核对四条路径。减选待落笔时右键、加选待落笔时 Escape 都保留原轮廓和原画面。持笔减选时 Escape、持笔加选时右键都清空选区，冻结画布仍可重画。四轮剪贴板均保持原样，持笔取消后的左键松开也未恢复轮廓。见 `pixpin-freehand-abort-native.log` 及对应截图。

Lexift Windows Release `ac43fce62aeb168459d6b099828621a08f426a645c14fad728c0a3b0c963b006` 在 100%／125% 两屏执行同样四条路径。持笔取消、晚到松手及确认之前的 Ctrl+C 均无剪贴板写入，原画布仍可重画。保留的选区以及重画后的 155×152 DIBV5 在每屏逐 RGBA 与初始结果一致。另复测首次手绘时 Escape 退出，右键取消后保留画布，两种路径松手均未写入。首轮脚本将合成 RGB 的亮度值误判为 80，修正亮度判断后通过，原始超时保留。见 `freehand-abort-{release,ready-release,initial-release}.log`。

#### 标注中的加减反馈与已确认异形右键重选

标注中进入折线或手绘加减会收起工具条和尺寸栏。之前的候选版从尺寸栏取草稿绘制数据，导致尺寸栏收起后，折线描边和手绘的亮暗预览一起消失，手绘加减中还会继续显示箭头。现在分别准备草稿反馈和控件。Windows Release `2c9991dd8f49d67bbebfd74e51919bbe11c7e04ec6d2e08e1165801c54e33cc6` 在 100%／125% 上确认持笔减选压暗、加选恢复冻结原色，Escape／右键取消后恢复箭头和工具条。实际剪贴板保留未绘制的透明孔洞及跨孔箭头。失败与通过证据分别见 `freehand-abort-annotated-current-release.log` 和 `freehand-annotation-feedback-native.log`。

PixPin 3.6.6.0 实测在已确认的自由手绘、多边形和多窗口选区内单击右键会清空选区，原截图画布保持前台，选区外单击右键保留已确认范围。Lexift Windows Release `a2609eb3b3fdcf05e22f50b3fb220086c48b95d5113ec1346d34a2d5d3475e87` 在双屏执行三种模式各两条路径。清空后 Ctrl+C 不写入剪贴板，可在同一冻结画面重选再复制。范围外右键后可直接复制原选区。此构建另在两屏确认标注中的折线草稿保持可见，四点右键减选提交，两点右键加选取消，箭头和孔洞的输出像素正确。见 `pixpin-confirmed-right-*.log`、`confirmed-right-*-final.log` 和 `polygon-editor-draft-final.log`。Core 截图专项 102 项、UI 截图专项 122 项通过，3 项沿用忽略配置。相关严格 Clippy、格式、Slint 编译及 Windows Release 构建通过。

#### 普通矩形右键重选

PixPin 3.6.6.0 在 100%／125% 屏的普通矩形复测中，从框内右键重选得到第二个 121×82 区域，框外右键仍复制原 181×131 区域，双方均核对真实剪贴板。旧版 Lexift 在框内右键后仍复制原 181×131 区域。见 `pixpin-rectangle-right-reselect*.log` 和 `rectangle-right-inside-baseline.log`。

普通矩形在鼠标模式且无标注时沿用截图会话和冻结像素重选。再次框选前保留与该冻结底图对应的窗口候选。F5 确认新底图后撤销旧候选，避免继续命中刷新前的窗口。Windows Release `64973562f2e05f2be44e00e8fcaf0dc5f0fb1c518f297bf0819023771dd378c6` 在两屏复测框内／外右键。另让源窗口在右键前滚动 100 行，校验重选期间未进入新截图准备，121×82 实际剪贴板仍与重选前的冻结参考逐像素一致。带标注时的右键规则另见参考探查。见 `rectangle-right-{inside,outside,source}-release.log`。Core 103 项、App 27 项、UI 122 项通过，UI 3 项沿用忽略配置。相关严格 Clippy、格式、Slint 1.19.1 及 Windows Release 构建通过。

同构建复测两屏长按刷新、侧按钮单击及 F5。六张 261×161 剪贴板成品与已知源色逐像素匹配。旧刷新脚本仍预期早期首框的 260×160，按当前包含首尾像素的规则修正参考后通过。原始和通过日志分别见 `rectangle-right-refresh-native.log` 与 `rectangle-right-refresh-endpoints-native.log`。

#### 标注箭头右键

在 PixPin 3.6.6.0 的 125% 屏，框内第一次右键撤下已选箭头的控制点，第二次保留箭头和截图，框外右键保留控制点。持笔右键在当前位置确认箭头，继续移动再松开左键不会延长。100% 屏复测持笔右键也得到与 125% 相同的 181×131 剪贴板变化范围。证据见 `pixpin-rectangle-annotation-right-*.log`。旧 Lexift 在已选箭头的框内右键后保留控制点，见 `rectangle-annotation-right-baseline-v2.log`。

Windows Release `50a89e4a71f0304f5729e3ee371983ad228accb41e2ad62bafe465fb36223562` 在两屏验证框内、框外及持笔右键。持笔右键后移开指针再松手，撤销一次清除唯一箭头，重做恢复。每块屏上三条路径的 286×182 实际剪贴板逐 RGBA 像素一致。UI 截图专项 122 项通过，3 项沿用原忽略配置。严格 Clippy、格式和 Windows Release 构建通过。验收使用实际复制按钮，另保存了 Ctrl+C 探查超时记录。此轮实现覆盖箭头持笔确认。参考程序的画笔及圆角框持笔右键已补采样，Lexift 对应拖动流程仍待接线。见 `rectangle-annotation-right-*-release.log` 和 `rectangle-annotation-right-outside-baseline-v2.log`。

#### 画笔和形状右键及参数栏快捷键

PixPin 125% 屏的画笔和圆角矩形均支持持笔右键确认。旧 Lexift 右键后继续移动时，笔画和框仍延长，真实剪贴板与普通松手参考不同。旧版 Ctrl+C 的原生日志显示画布收到按键，但已打开的参数栏令快捷键被拒绝。见 `pixpin-rectangle-annotation-right-{pencil-held,shape-held}.log`、`drawing-right-*-old-held.log` 和 `drawing-right-keyboard-baseline.log`。

Windows Release `3c22e2c20ef6209085be0008a94e04e5ab3927ee1dd9768611dcbc8c1361560e` 在 100%／125% 两屏确认画笔、矩形及椭圆后，右键之后移动并松手的实际剪贴板与普通松手逐 RGBA 像素一致。工具参数栏空闲时，两屏的 Ctrl+C 成功复制，Ctrl+S 打开保存窗口并可取消，Ctrl+T 生成贴图。取消保存再复制及贴图菜单读回的 286×182 像素均与直接复制一致。输入框、选择菜单及拖动占用仍受自动化回归约束。Ctrl+Shift+S 共用空闲参数栏判定，本轮未执行实际落盘。UI 截图专项 123 项、严格 Clippy、格式和 Windows Release 构建通过，3 项沿用原忽略配置。见 `drawing-right-*-final.log` 及 `drawing-right-pixels.log`。

参考程序在箭头仍未确认时允许 Ctrl+C，所复制的画面排除当前草稿。该行为已独立核对实际像素，Lexift 仍待对齐。见 `pixpin-rectangle-annotation-right-held-copy-probe.log`。

#### 持笔复制已确认画面

PixPin 125% 屏先完成一支箭头，再持笔绘制第二支时按 Ctrl+C。复制完成后原画布退出，实际剪贴板与独立仅绘制第一支箭头的结果逐 RGBA 一致。见 `pixpin-rectangle-prior-held-copy.log` 和 `pixpin-rectangle-keys-annotation-right-prior-held-copy/`。

Lexift Windows Release `092643520e4634e01a072abcd9b936d354984af1f07d3d2afb33a3db18800fc3` 在 100%／125%／150% 实测持笔复制。没有已确认标注时，286×182 成品逐 RGBA 匹配原冻结底图。已有第一支箭头时，成品逐 RGBA 匹配同屏直接复制确认箭头的基线。在三屏另用原生窗口持有剪贴板，写入失败会回到原编辑器，随后松手不提交草稿，释放剪贴板后重试仍只输出已确认的箭头。保留首次使用无所属 HWND 锁定剪贴板的夹具失败。见 `held-copy-{empty,prior-final,occupied,occupied-owner}.log`。UI 截图专项 124 项、严格 Clippy、格式及 Windows Release 构建通过，3 项沿用原忽略配置。本轮原生用箭头验证拖动中的 Ctrl+C，尚未覆盖等待落点的多段线及其他输出操作。

#### 多段线落点后直接复制

PixPin 125% 屏实测一个、两个、三个落点后按 Ctrl+C。仅一个落点时，实际成品与冻结底图一致。两个和三个落点时，实际成品含已落下的线段，跟随指针的预览段被排除。见 `pixpin-polyline-pending-{one-node,two-nodes,verified}.log`。

Lexift 复用多段线完成事务后复制。Windows Release `b4576e77fe5afe3d2fb9baab4b65d3f0a8621e4481bbb3e094d4dd6da28177f8` 在 100%／125%／150% 三屏实测，三个落点时各自的 286×182 实际剪贴板与同屏先按 Enter 完成再复制的基线逐 RGBA 相同。单点时各屏均匹配冻结底图。六轮均在复制前确认屏幕上确有跟随指针的预览段。首轮基线曾在工具菜单完成输入接管前点击，修正测试脚本后通过。UI 截图专项 125 项、严格 Clippy、格式及 Windows Release 构建通过，3 项沿用原忽略配置。此次仅验证 Ctrl+C。见 `polyline-copy-baseline-paced.log`、`polyline-copy-{placed,one-node}-final.log`。

#### 多段线落点后直接保存和贴图

PixPin 125% 屏的 Ctrl+S 保存预览和 Ctrl+T 屏幕贴图均与 Ctrl+C 成品逐 RGB 一致。关闭保存预览后，PixPin 回到原应用。Lexift 本轮沿用现有的取消后返回编辑并可重试流程。证据见 `pixpin-polyline-output-screen-compare.log` 及 `pixpin-polyline-pending-save-cancel-verified.log`。

Lexift 复用同一多段线完成操作准备保存和贴图。Windows Release `5465445149e7ab2c94db9579b45089ca0c58dd7c48bc66feb39e6c505ed9f438` 在 100%／125%／150% 三屏完成保存预览、取消并重试，三张实际写入的 286×182 PNG 均与同屏先完成再复制的成品逐 RGBA 一致。三张贴图也经实际菜单复制读回，逐像素一致。第一次贴图回读在 100% 屏过早将退役中的截图画布认作贴图菜单，重测等截图工具条关闭，再通过贴图键盘菜单读回。见 `polyline-save-final.log`、`polyline-pin-final.log`、`polyline-pin-ready-final.log`。UI 截图专项 127 项、严格 Clippy、格式及 Windows Release 构建通过，3 项沿用原忽略配置。

#### 关闭静态截图保存预览

PixPin 在 125% 屏使用普通矩形截图按 Ctrl+S 再按 Escape，实际前台恢复至原应用的 HWND，剪贴板序列保持不变。已等待落点的多段线也表现一致。旧版 Lexift 在同一类操作后重新进入编辑。第一版修正结束了 Lexift 截图，但 150% 屏的原应用未重新获得前台，保留 `save-dismiss-release.log`。

最终 Windows Release `01b871043d94f811ebda37aa72e069c1738c269e387062142858f8ce08acc29b` 在 100%／125%／150% 三屏实测，多段线保存预览按 Escape、确认多边形后的保存预览按 Alt+F4 均销毁预览及截图界面，前台回到原应用，剪贴板未变化。三屏在另一独立窗口获得前台后关闭后台保存预览，均保留了该窗口的前台身份。见 `pixpin-save-dismiss-reference-window-verified.log`、`save-dismiss-baseline-confirmed.log` 和 `save-dismiss-focus-release-matrix.log`。

三屏分别点击 Windows 文件夹选择器的「取消」，同一保存预览继续存活并能再次打开所属文件夹选择器。早期脚本把模态窗口刚隐藏的时点当成输入已恢复，并要求预览立即获得前台，保留当时的超时日志。最终三屏还分别实际保存了 286×182 PNG，与同屏确认线段的剪贴板基线逐 RGBA 一致。见 `save-dismiss-folder-{button,reopen}-{96,120,144}.log` 和 `save-dismiss-output-final.log`。

Core 覆盖普通和异形输出、重复和过期关闭通知、图片历史以及 R。Core 截图专项 36 项、UI 127 项、App 27 项通过，UI 原有 3 项沿用忽略配置。Windows Release、Slint 编译、严格 Clippy 和格式检查通过。

PixPin 的多边形原生补验发现，从矩形切换模式后打开保存预览时，位于前台的是「保持截图模式」提示。关闭提示会保留预览，再关闭预览才回到原应用。保留最初等待预览直接获得焦点的失败，以及分开验证两层窗口的成功记录。Lexift 目前在成功输出后提示，时机仍有差异。见 `pixpin-polygon-save-dismiss-window.log` 和 `pixpin-polygon-save-dismiss-mode-offer.log`。

#### 在保存预览中确认下次截图模式

后续使用同一 PixPin 版本在 125% 屏确认，保存自由手绘和多窗口时也先显示模式提示。旧版 Lexift 的原生对照已打开保存预览，等待模式提示超时。Windows Release `cfb31defb648e62c8a9ea99c49d69ea750196b16c4e1970df085f391e7d0e10a` 在 100%／125%／150% 三屏，对多边形、自由手绘、多窗口分别验证了窗口所属关系和两次 Escape。第一次只关闭提示并把焦点交给保存预览，第二次结束截图并回到原应用。全程核对剪贴板序列未变化。见 `save-mode-offer-baseline.log` 和 `save-mode-offer-release.log`。

Core、UI、App 截图专项分别通过 37、127、27 项，UI 原有 3 项继续忽略。严格 Clippy、格式、Slint 编译与 Windows Release 构建通过。Core 覆盖首次呈现、重复通知、过期会话、只取消提示、保存过程中确认及输出成功后不再询问。

三屏也实际执行了第一次 Escape 后直接保存，独立解码的多边形 PNG 与改前 Release 使用相同冻结夹具时逐像素 RGBA 一致。首轮夹具误把圆角的 40 个边缘像素视为不透明矩形，保留原结果，随后使用改前实际 PNG 对照，包括全部透明度。见 `save-mode-offer-publish.log`、`save-mode-offer-baseline-publish.log` 和 `save-mode-offer-publish-final.log`。

仍有一个窗口交接差异。PixPin 显示保存预览后，覆盖 7040×1600 桌面的原框选宿主已经不可见。Lexift 在相同阶段的框选宿主仍可见。对应证据为 `pixpin-polygon-save-capture-geometry.log` 和 `save-mode-offer-release.log`。

#### 保存预览接管后退役截图画布

在 125% 屏补验 PixPin 普通矩形。保存预览出现后，覆盖整个桌面的原框选宿主和原选区工具界面同时退出可见窗口列表。见 `pixpin-rectangle-save-capture-geometry.log`。

Lexift 在静态保存预览就绪后销毁框选宿主和标注窗口，将本次输出和焦点恢复交由所属保存流程。Windows Release `7faac9ff81fcc4a4d7691e1abd45f6cd890d6b1251a7ac9a4b9418bb9f3f8e13` 在 100%／125%／150% 三屏验证多边形、自由手绘、多窗口共九轮。每轮在预览继续可用时核对原宿主 HWND 已销毁，再逐层关闭模式提示和保存预览。三屏的矩形标注也在保存前退役画布和工具条，实际 286×182 PNG 与同屏基线逐 RGBA 一致。切到其他应用后关闭后台预览，三屏均保留外部前台。见 `save-canvas-handoff-matrix.log`、`save-canvas-handoff-static-publish.log` 和 `save-canvas-handoff-external-focus.log`。

三屏分别在保存期间改变合成源窗口的内容并临时移除测试保存目录。实际写入失败后保存预览保持可用，框选宿主未重建。恢复目录并重试，独立解码 PNG 与改前冻结基线逐像素 RGBA 一致。见 `save-canvas-handoff-publish.log` 和 `save-canvas-handoff-mutation-baseline.log`。Core、UI、App 截图专项分别通过 38、127、27 项，UI 3 项沿用既有忽略配置。Slint 编译、严格 Clippy、格式检查和 Windows Release 构建通过。长图保存窗口的交接本轮未做原生补验。

#### 跨屏位置下的手绘加减

对照构建 `7faac9ff81fcc4a4d7691e1abd45f6cd890d6b1251a7ac9a4b9418bb9f3f8e13` 用相同物理轨迹做交叉加选，在 100% 屏产生 4 个 Alpha 差异，最大为 1。150% 屏先减出孔洞，再加选分离的双圈轮廓，旧版未加入第二块，复制结果仍为 155×152。Core 收录同一套轨迹平移到各屏的位置，在 125% 屏对应偏移复现了复杂度错误。

确认轮廓使用局部坐标执行交点分类、闭合和栅格化。不同笔画先换算到同一物理像素原点，输出时再带回桌面坐标。共线合并按垂直距离判断。Core 在三屏对应位置、原参考位置和负原点复验已确认的交叉、内含、分离及重复绕行样本。全量 449 项通过，UI、App 截图专项各通过 127、27 项，严格 Clippy 和格式检查通过。

同一 PixPin 3.6.6.0 安装的原生复测中，交叉减选三屏均与存档 Alpha 一致。交叉加选保持 180×162，100% 和 150% 分别在两个重复轮次稳定出现 3 和 11 个不同的 Alpha 像素，125% 屏与存档一致。证据见 `pixpin-freehand-coordinate-*.log` 和实际剪贴板文件，后续比较同时保留存档和各屏新参考。

最终 Windows Release `3ef91b81f7653adefb9013c8742a398aca4644de6de8b5a3f30f22c1fd61c147` 在 100%／125%／150% 三屏分别执行交叉加选、交叉减选、减后加回、减出孔洞后追加分离曲线及其双圈变体。15 张实际剪贴板的尺寸与存档一致，所有 Alpha 逐像素匹配。旧版在 150% 屏漏掉的分离区域已进入 250×152 成品。三屏另实际保存交叉加选 PNG，独立解码与同屏剪贴板逐 RGBA 一致。与 PixPin 本轮各屏新采集的交叉加选比较，100% 和 150% 仍分别有 3 和 11 个边缘 Alpha 差，最大分别为 1 和 2。负坐标只覆盖 Core。

共享轮廓路径在 125% 屏补跑四点折线加选和减选，两个实际剪贴板 Alpha 与相应 PixPin 原始成品逐像素一致。脚本首次引用了不存在的四点加选目录，保留失败日志并换用已确认的参考后通过。见 `freehand-coordinate-final-*.log`、`freehand-coordinate-polygon-*.log`、`freehand-coordinate-presented-*.log` 和 `freehand-coordinate-baseline-mixed-wrap.log`。

#### 移动已确认的异形选区

PixPin 3.6.6.0 在 125% 屏支持从有效像素内移动已确认的自由手绘、多边形和多窗口选区。拖动多边形时，右键清空选区并保留冻结桌面，Escape 退出截图。原生对照证实旧版 Lexift 在同样拖动后仍复制原位置像素。见 `pixpin-confirmed-drag-mouse-*.log`、`pixpin-confirmed-drag-*-reference.log` 和 `masked-drag-baseline-unmoved.log`。

Windows Release `5b33424783017ee2fb3f06e764058b67abb41c1ab83b21b442a4082f7d5cdc38` 在 100%／125%／150% 三屏各验证三种选区。九轮实际剪贴板的不透明像素均对应移动后的冻结桌面，Alpha 与同屏未移动的双击复制逐像素一致。三屏的多边形右键清空均留在冻结桌面，后续松开左键未恢复原选区；Escape 退出且剪贴板序列不变。另验证 125% 到 100% 和 100% 到 150% 的跨屏拖动。最初的无 DPI 筛选调用选中了右侧没有相邻屏幕的 150% 屏，超出桌面边界而不满足跨屏夹具的预期，原始失败仍保留。见 `masked-drag-final-*.log`、`masked-drag-double-*.log` 和 `masked-drag-alpha.log`。

同一条 35×24 物理像素轨迹在 PixPin 多窗口模式中测得成品原点纵向多移动 1px。Lexift 按指针物理差值移动 35×24。Core 覆盖负原点、夹紧、过期请求及移动后继续减选；Core、UI、App 截图专项分别通过 99、127、27 项，UI 原有 3 项继续忽略。Windows Release、Slint 编译、严格 Clippy、格式和差异空白检查通过。原生移动验证覆盖未标注的矩形轮廓，带孔洞的移动与移动后减选由 Core 验证。

本节的构建在左键操作选区外时保留三种选区。后续逐阶段对照确认，PixPin 的自由手绘在松开左键时清空，多边形保留，多窗口模式下拖出的矩形则会调整边界。早期外部操作后的复制探针使用原工具条坐标，多窗口的无剪贴板结果无法证明选区已清空。见 `pixpin-mask-outside-phase-*.log` 和 `pixpin-window-outside-*.log`。

#### 收起手绘选区与异形范围命中

在 PixPin 3.6.6.0，确认手绘后从外接矩形外按下，轮廓保持到松手。松手后轮廓及工具条收起，也可在同一冻结画面重新绘制。新轮廓确认前，Enter 或 Ctrl+C 实际复制上一轮廓的外接矩形。100%／125%／150% 的参考剪贴板为 180×130 不透明 RGBA，和对应位置逐像素一致。125% 屏还确认 Ctrl+S 打开保存预览，Ctrl+T 创建贴图。普通多边形的外侧操作保留当前轮廓。见 `pixpin-freehand-cleared-*.log` 与 `pixpin-freehand-hidden-*.log`。

Windows Release `4bea52e86bb832665030e3f4ab7dec023db4e55302a2cb67266aa0fa19986f9a` 三屏验证了手绘外部点击、外部拖动、从外部按下再回到框内松手、捕获丢失、重新绘制和仍按住左键时复制。撤下后复制读取旧外接矩形，重新绘制复制新轮廓，仍按住左键时复制保留当时轮廓的 Alpha。多边形的外部单击继续保留原选区。自由手绘和多边形从三角形透明角落执行移动、双击复制、右键清除并重画，共 18 轮。移动后实际像素原点由 (100,80) 变为 (135,104)，六组移动及其余双击、重画成品的 Alpha 均与同屏基线一致。透明像素全为零 RGBA。见 `freehand-aligned-native-matrix.log`、`freehand-aligned-native-pixel-comparison.log`。

最终 Windows Release `08b9b41a7c27798bb010e0f1c72e5b188eeb8ce9b80177b0e894f71f4e97ba16` 三屏实际保存手绘收起后的 PNG，独立解码与 180×130 参考冻结像素逐 RGBA 一致。三屏也通过 Ctrl+T 创建贴图，再从所属菜单复制，剪贴板与同一参考逐 RGBA 一致。首次验证中的保存辅助脚本作用域错误、贴图菜单仍按系统菜单识别、位置探针采样不足均保留原失败日志。修正脚本后完成验证。见 `freehand-aligned-verified-save.log`、`freehand-aligned-verified-pin.log` 和 `freehand-aligned-native-pixel-comparison.log`。

#### 多窗口外侧调整

同一最终 Release 在 100%／125%／150% 三屏验证从选区外点按、调整单边、调整角、拖过固定角、模拟原生捕获丢失、带孔洞和分离块，共 21 轮。独立读取的剪贴板与预测范围逐 RGBA 一致。捕获丢失恢复旧范围。带孔洞和分离块的选区在按住时保留原反馈，松手后才回到外接矩形。12 次画面采样核对了按下前、按住和松手三个阶段。首次加减按钮探针没有从 UI Automation 取得点击位置，随后用原生呈现的尺寸条定位并实际点击。见 `window-outer-final-*.log`、`window-outer-aligned-*.log` 和 `window-outer-preview-pixels.log`。

125% 到 100% 和 100% 到 150% 各通过一轮跨屏调整，同一范围内的实际剪贴板与跨屏冻结像素逐 RGBA 一致。最终构建在三屏复查手绘收起后复制，仍逐 RGBA 匹配。见 `window-outer-seam-{120,96}.log` 和 `final-window-build-freehand-regression.log`。

Core 截图专项 101 项通过，覆盖过期请求、原范围校验、负坐标、显示器间隙和跨固定边。UI 127 项及 App 27 项通过，UI 原有 3 项继续忽略。Slint 编译、严格 Clippy、格式及 Windows Release 构建通过。这里验证的是进入异形标注编辑器之前的手势，带标注后的几何交接仍需独立对照。

#### 标注后的异形选区移动

100% 屏以 PixPin 3.6.6.0 验证自由手绘、多边形和多窗口。实测先画箭头，再点同一个工具退出绘图。随后拖动选区 36×25，箭头仍在原处，左侧超出选区的部分被裁掉。未关闭绘图工具时，空白处拖动会画第二个箭头。拖动中原工具条收起，尺寸跟随，右键和 Escape 的收尾分别回到冻结框选及退出。见 `pixpin-annotated-arrow-movement-*`、`pixpin-annotated-arrow-verified-*.log`。

Lexift 的对照 Release `08b9b41a7c27798bb010e0f1c72e5b188eeb8ce9b80177b0e894f71f4e97ba16` 在 125% 屏完成首笔箭头后，重复点击当前工具仍保留绘图工具，移动手势后预期的新位置像素未显出。另用调试构建复现右键与紧随的左键松手竞争。修复后先接纳终止输入，再向所属窗口队列调度清除或退出，迟到的松手不提交。初始超时和修复后的通过结果均保留。见 `edited-mask-move-baseline-native.log`、`edited-mask-move-debug-right.log` 和 `edited-mask-move-debug-final-{right,escape}.log`。

移动候选保留原图坐标的对象和撤销历史，后台只在首次准备移动画面时合成当前标注文档，随后用同一份底图和标注合成切换遮罩。Core 在候选准备后才提交，覆盖负原点、预算内夹紧、失败和过期请求。UI 用独立像素夹具核对缓存命中、扩入区域、遮罩外暗层和原位置标注。

Windows Release `5f085ed988c9519310e6a1ffa12607866612df158bcfb136210aebe0e6393761` 在 100%／125%／150% 三屏对自由手绘、多边形、多窗口各完成一轮移动并读取实际剪贴板。选区原点由 (50,50) 移至 (145,74)，箭头在拖动中和成品中均保留原来的物理行 205。首轮的 150% 工具定位图裁掉了工具条左端，点击未命中箭头。扩展采样到该屏左边界后，同一构建三屏均通过。见 `edited-mask-move-final-native-matrix.log`、`edited-mask-move-dock-native-matrix.log`。

125% 屏通过右键清除、Escape 退出、捕获丢失恢复、双击复制，以及移动后只撤销／重做箭头。实际保存 PNG 和贴图后再复制，分别与同一移动案例的实际剪贴板成品逐 RGBA 一致。见 `edited-mask-move-final-native-freehand-*.log`、`edited-mask-move-final-output-equality.log`。Core 截图专项 102 项、UI 128 项、App 27 项通过。UI 原有 3 项继续忽略。严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。

上述构建留下两处差异。PixPin 在左键仍按住时可用 Ctrl+C 复制当前移动范围，和松手后复制的实际 RGB 一致。上轮 Lexift 在 125% 屏忽略按住时的复制。另有标注的自由手绘选区在框外单击时，PixPin 收起轮廓并保留桌面上的标注反馈，上轮 Lexift 保留原轮廓。原始证据见 `pixpin-annotated-output-frame-differences.log`、`edited-mask-move-final-held-copy-gap.log`。

#### 左键按住时复制与标注手绘收起

Ctrl+C 在所属画布收到按键时固定移动位置。复制等待遮罩候选安装后沿用原有输出流程，后续左键松开不能再次改变范围。Windows Release `cdc40c9d1493eef16f5cec429d2a6af2c17af2dd5806542989a6f572782e8218` 在 100%／125%／150% 三屏各验证手绘、多边形及多窗口。九轮均在原生左键仍按住时读取到剪贴板，实际 RGBA 与同屏松手后复制的基线逐像素一致。见 `held-move-copy-round1-*.log`。

PixPin 3.6.6.0 的 100% 屏追加验证用同一箭头比较了框外点击、框外拖动、重画、撤销、右键和 Escape。收起时旧箭头留在暗下的冻结桌面。未重画时可复制旧外接矩形。重画后仍包含原位置的箭头。撤销只影响箭头。右键清除可输出的矩形，仍保留画面上的箭头。按 Escape 退出。证据见 `pixpin-annotated-arrow-movement-toggle-outside-*/`。

Lexift 保留当前标注文档和撤销历史，分别确认轮廓、收起后的矩形及右键清除后的状态。重画有效后才替换范围。中间 Windows Release `2fe50581e497d2528655826bb39fa68faa33f691b44a5ff4bd081e2a15c29c98` 在三屏验证收起后复制 400×300、重画后复制 400×220、收起后撤销再复制。独立对照只在箭头位置发现成品差异，撤销后成品与冻结参考逐 RGBA 一致。初次右键补验发现 Escape 会进入原有的放弃标注确认，保留失败证据并修正为直接退出。见 `annotated-freehand-dismiss-candidate-*.log` 和 `annotated-freehand-dismiss-native-debug-right-corrected.log`。

同一中间构建从收起后的矩形实际保存 PNG，并生成贴图再复制。两类输出分别与同屏直接复制逐 RGBA 一致。见 `annotated-freehand-dismiss-candidate-output-equality.log`。

#### 标注后调整多窗口外侧

PixPin 中已有箭头的多窗口选区从框外按下即能调整相应边或角。按住时可复制当前范围，箭头仍在原屏幕位置。旧版 Lexift 在 125% 屏同类操作后仍输出原 401×301 范围。证据见 `pixpin-annotated-window-outer-*.log` 和 `annotated-window-outer-lexift-gap.log`。

Windows Release `8dfed3e85b30f74d59d82b22a353d608f6a3f995349806b4ca3c82c78f1c5af4` 在 100%／125%／150% 三屏验证了点按右侧、按住复制、跨过固定边及捕获取消。点按与按住均输出 476×301，跨过固定边输出 22×301，捕获取消恢复 401×301。按每轮的实际范围独立对比 RGBA，扩大时像素差异只位于原箭头，跨过固定边后结果完全匹配对应的冻结底图。首次调试时已存在的其他窗口盖住合成夹具，导致预期像素比较超时。稳定脚本只调整由脚本创建的窗口，冻结前核对完整夹具。另保留捕获取消脚本遮蔽了 Win32 类型别名的失败日志。见 `annotated-outer-current-release-*.log` 和 `annotated-outer-native-debug-*.log`。

同一 Release 三屏复测手绘收起后的复制、撤销、重新绘制、右键清除、右键后重新绘制、Escape、保存及贴图。PNG、直接复制和贴图后再复制逐 RGBA 一致。标注后拖动未松手复制三种异形范围再次完成九轮，实际 RGBA 与同屏松手后复制逐字节一致。原始右键探针仅以工具条隐藏判定完成，读取了交接中的帧；加入冻结画面的暗层像素确认后通过。见 `annotated-freehand-current-release-*.log` 和 `held-move-copy-current-release-*.log`。

Core、App、UI 和 Platform 截图筛选测试分别通过 112、27、128 和 4 项，UI 原有 3 项仍忽略。严格 Clippy、Slint 编译、格式和差异空白检查通过。

窗口交接补验使用 Windows Release `b39c6ec5aaf435df90663e16e0985d428e2bbbaa14c873f1bbd0935253eaf353`。三屏复测了手绘右键清除、Escape、右键后重画，以及多窗口点按扩边、按住复制、跨固定边和捕获取消。见 `annotated-handoff-*.log`。

带孔洞的多窗口选区也实测了标注后的框外操作。PixPin 在按住时仍显示孔洞和原工具条，松手后转为原外接矩形 201×141。上述最终 Release 在三屏用 401×301 带孔洞夹具确认了相同的交接，松手前孔洞保持，松手后重新显出冻结像素。实际剪贴板全为不透明像素，差异只在原屏幕位置的箭头区域。原生夹具的首次失败发生在进入标注前，调整步骤改为进入标注后操作真实尺寸栏，并等待减选确认。见 `pixpin-annotated-window-outer-hole-native.log`、`annotated-handoff-window-hole.log` 和 `annotated-handoff-window-hole-confirmed-editor.log`。

#### 多窗口标注中的加减预览和末端像素

PixPin 3.6.6.0 在 100% 屏进入多窗口标注后的加减时会先收起原控件。候选窗口用虚线及亮暗反馈，拖框时显示物理尺寸和矩形内的标注。56×47 的指针位移显示 57×48。右键取消后恢复原箭头和范围。旧 Lexift 在 125% 屏持笔减选时采样 RGB 始终为 (159,234,126)，工具条仍可见。松手后，位于最后一列和最后一行交点的像素仍为不透明。见 `pixpin-annotated-arrow-movement-window-annotation-{subtract,add}-held-window/` 和 `annotated-window-subtract-held-baseline.log`。

标注中的多窗口加减复用冻结窗口的可见区域及蒙版合并规则。预览与提交使用同一物理矩形，并纳入手势两端的像素。拖动中只更新预览，原文档和历史在范围确认前保持原值。窗口候选与拖框沿用同一冻结底图，拖框内用已有标注合成结果。草稿期间隐藏原尺寸栏及工具条，矩形尺寸单独跟随草稿显示。

Windows Release `5a278f446058a9f3550d1b50e559791ef5dd9cbd33f6ca133203066dbb17370b` 在 100%／125%／150% 三屏分别执行矩形加选、矩形减选、持笔取消加选及持笔取消减选四条路径。十二轮在松手前均观察到预期亮暗变化，读取到的实际剪贴板逐 RGBA 核对了加减边缘、透明区和旧箭头。加选为 471×301，减选与取消为 401×301。两种取消在同屏的实际输出逐字节一致。保留首次脚本漏识别深色工具条，以及在无边框合成夹具上把未命中可选窗口当成悬停失败的日志。见 `window-annotation-adjust-release-*.log`、`window-annotation-adjust-final-native-*.log` 和 `window-annotation-adjust-final-native-pixels.log`。

同一构建在 125% 屏另用带标题栏的原生夹具验证可选窗口。加选悬停使同一点从 (71,105,56) 恢复为 (159,234,126)。减选悬停使它从 (159,234,126) 压暗至 (71,105,56)。右键恢复进入草稿前的像素及工具条，两轮随后实际复制得到原 401×301 范围。另实际点击加选候选并复制，输出为 602×439，与原生窗口物理边界一致，采样像素与悬停时显示的亮区一致。见 `window-annotation-adjust-candidate-only-*.log` 和 `window-annotation-adjust-candidate-selected.log`。

Core、App、UI 和 Platform 截图筛选测试分别通过 112、27、129 和 4 项，UI 原有 3 项仍忽略。严格 Clippy、Slint 编译、格式和 Windows Release 构建通过。

#### 多窗口加减草稿直接输出

PixPin 3.6.6.0 的 100% 原生夹具确认，拖动加减矩形时，Ctrl+C 或 Enter 会在松手前复制草稿矩形本身。减选和加选的同一轨迹都得到 57×48，已有箭头仍按桌面坐标进入成品。Ctrl+S 在松手前打开保存预览，Ctrl+T 创建相应的贴图。只悬停候选窗口时，Ctrl+C 输出该窗口的 642×454 范围。首次框选画布也复现了持笔直接复制。用两点及四点的未闭合折线加减草稿对照时，Ctrl+C 的剪贴板序列保持原样。见 `pixpin-window-adjust-key-*.log`、`pixpin-window-adjust-probe-*.log`、`pixpin-window-adjust-preeditor-copy-clean.log` 和 `pixpin-polygon-adjustment-output-*.log`。

旧版 Lexift `5a278f446058a9f3550d1b50e559791ef5dd9cbd33f6ca133203066dbb17370b` 在 125% 屏实测持笔 Ctrl+C 保持剪贴板序列。新流程在输入时固定所属草稿目标，复制、保存和贴图复用冻结底图输出。原标注文档保留在原图坐标。迟到的左键松开不会再应用加减。Core 测试覆盖过期请求、重复请求及两个画布的输出范围。见 `window-adjustment-target-baseline-held.log`。

Windows Release `515739ea65e4f12d6b4d1936165f8a99d155f56810cc54c2b9933e15fa7f4365` 在 100%／125%／150% 三屏验证标注中的 Ctrl+C、Enter、PNG 保存和贴图回读，四条输出均为 141×111，同屏逐 RGBA 一致。三屏也验证首次框选的持笔 Ctrl+C，输出与冻结夹具的对应矩形逐 RGBA 一致。在 125% 屏补验首次框选的持笔保存及贴图回读，两者同样与直接复制一致。另悬停可选窗口后直接按 Ctrl+C，得到 602×439，尺寸与原生窗口边界一致。测试在确认输出或目标窗口实际出现时读取原生左键状态。

125% 屏另对首次框选和标注中的加选拖框执行 Ctrl+C。两者均在松手前复制 145×111，包含原范围外的冻结像素。首次框选逐 RGBA 匹配合成夹具，标注成品的像素差异只位于原箭头区域。见 `window-adjustment-target-verified-add-*.log`。

首轮批量脚本把单个快捷键参数拆成字符，保留原日志后逐项传递参数复测。首次框选贴图回读时，测试源窗口仍被夹具置顶，随后仅降低夹具的置顶层级并确认指针实际命中贴图，再执行右键菜单。见 `window-adjustment-target-verified-*.log`、`window-adjustment-target-release-candidate.log` 和 `window-adjustment-target-verified-pixels.log`。

Core、App、UI、Platform 截图筛选测试分别通过 113、27、129、4 项。UI 原有 3 项保持忽略。严格 Clippy、Slint 编译、格式及 Windows Release 构建通过。

#### 贴图并复制到剪贴板

PixPin 3.6.6.0 可在「设置 → 截图设置」启用「贴图并复制到剪贴板」，默认关闭。在同一多窗口加减草稿上按 Ctrl+T，开启时得到 57×48 的贴图和剪贴板图片，关闭时得到贴图且剪贴板序列保持原样。见 `pixpin-window-adjust-probe-pin.log` 和 `pixpin-window-adjust-pin-copy-off.log`。[PixPin 截图设置](https://pixpin.cn/docs/settings/screenshot)

Lexift 在相同类别增加开关。旧配置缺少此字段时默认关闭。输出开始时使用已保存的值，贴图准备成功后把同一份成品交给串行剪贴板写入。写入失败时保留贴图并显示错误反馈。

Windows Release `ac6e789e48398f76b287707675a920b9199eb3176cf1090eb41f5e50578a939d` 在 125% 屏操作实际设置窗口，两个方向的切换均写入配置。100%／125%／150% 三屏验证普通矩形和折线，关闭开关时六轮贴图均保持剪贴板序列，开启时六轮实际 `CF_DIBV5` 与各自直接复制逐 RGBA 一致。矩形为 151×111，折线为 143×107，边缘覆盖率和透明区保留。见 `pin-copy-settings-release.log` 和 `pin-copy-release-matrix-corrected.log`。

125% 屏另验证多窗口框选阶段和标注阶段的加减草稿。持左键按 Ctrl+T，关闭开关时剪贴板序列保持原样，开启后均复制 141×111 的草稿。首次框选逐 RGBA 与冻结夹具一致，标注后的差异仅位于箭头区域。见 `pin-copy-draft-preeditor-release.log` 和 `pin-copy-draft-editor-release.log`。

150% 屏使用具有 HWND 的独立进程占用剪贴板，确认复制失败回调到达后原贴图仍可见，剪贴板序列保持原样。首次脚本检查后台进程时把 PowerShell 的空结果当成执行失败。另一次尝试用空 HWND 占用剪贴板，独立 Win32 对照发现其他进程仍可打开，修正夹具后通过。保留 `pin-copy-release-matrix.log`、`pin-copy-release-matrix-corrected.log` 和 `pin-copy-owned-lock-release.log`。

Core、Config 测试分别通过 457 和 29 项，App、UI、Platform 截图筛选通过 27、129 和 4 项，UI 原有 3 项继续忽略。严格 Clippy、Slint 编译、格式和 Windows Release 构建通过。十二语言文案随构建检查。

手绘在 100%／125%／150% 三屏补测。关闭时三轮均只创建贴图，开启时三个 144×107 的成品与直接复制逐 RGBA 一致。见 `pin-copy-freehand-release.log`。长截图输出复用同一截图贴图接线。本节原生像素矩阵覆盖静态截图。

#### 长截图控制条的输出快捷键

PixPin 3.6.6.0 实测 `Ctrl+T` 在长截图拼接期间创建贴图。关闭「贴图并复制到剪贴板」时剪贴板序列保持原样。开启时得到 416×441 的剪贴板图片，与非周期行号夹具的对应区域逐 RGBA 一致。独立直接复制轮次只取得首帧，保留该次结果，像素结论采用独立原图。见 `pixpin-long-pin-copy-ready-clock.log`、`pixpin-long-pin-copy-nonperiodic.log` 和 `pixpin-long-pin-pixel-check.json`。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#完成后的操作)

旧版 Lexift `ac6e789e48398f76b287707675a920b9199eb3176cf1090eb41f5e50578a939d` 的 150% 屏上，已确认真实控制条取得前台，`Ctrl+T` 后未生成贴图。首轮测试夹具遮住尺寸区，降低夹具的置顶状态后复现。见 `long-output-shortcuts-baseline-native.log` 和 `long-output-shortcuts-baseline-fixture.log`。

现在可点击尺寸区，把焦点交给控制条。E、Ctrl+C、Ctrl+S、Ctrl+Shift+S、Ctrl+T 分别走既有编辑、复制、保存、快速保存、贴图路径。按键重复和忙碌提交受现有状态限制。Slint 单项测试验证按键与按钮结果映射、修饰键及就绪状态。UI 截图筛选 98 项通过，3 项保持原有忽略状态，严格 Clippy、格式及 Slint 编译通过。

参考程序的焦点探针记录到，按 L 进入长截图后前台仍属于 PixPin。选区中央的命中窗口是合成源，点击后源窗口正常取得前台，此时按 E 没有打开图片编辑器。见 `pixpin-long-output-focus-native.log`。

首轮接通快捷键后，125% 屏从控制条按 Ctrl+S 成功打开保存预览，但旧控制条提前隐藏，预览没有取得前台，直接按 Escape 无效。补充诊断中手动点击预览后可以取消，证据保留在 `long-output-shortcuts-final-native.log` 和 `long-output-shortcuts-save-focus.log`。现由所属保存预览接管后再隐藏忙碌控制条。控制条失去前台时仍沿用原有的外部应用保护。Core 回归验证迟到呈现被丢弃，取消或失败后保留冻结长图。

最终 Windows Release `7b0716a7aa12e2bdfd72f93a0fdd23f887bb455c31600e90d73604f261d7e79a` 在 100%／125%／150% 三屏实测，关闭贴图附带复制时 Ctrl+T 创建贴图且剪贴板序列保持原样。打开后 Ctrl+T 与 Ctrl+C 得到的实际 416×441 像素都与原图逐 RGBA 一致。三屏切回合成源窗口时，Ctrl+T 均不会触发长截图输出。125% 屏的 Ctrl+Shift+S 生成等像素 PNG，Ctrl+S 使保存预览直接取得焦点，按 Escape 返回后仍可复制原冻结长图。E 实际打开长图编辑器。全程证据见 `long-output-shortcuts-handoff-native.log`。Core 458 项、Config 29 项、UI 专项 98 项及严格 Clippy、格式和 Release 构建通过，UI 原有 3 项保持忽略。

上述构建的三屏基线中，Lexift 刚进入长截图时的前台是合成源。此时须先点击控制条的尺寸区才能使用快捷键。PixPin 参考流程在进入时仍拥有前台。

#### 进入长截图时的焦点交接

Lexift 记录实际发出长截图请求的所属窗口。控制条按原辅助窗口流程准备并显示后，若请求窗口仍拥有前台，将键盘焦点交给控制条，再退役旧画布或确认窗口。启动期间用户切到外部应用时放弃交接。自动化覆盖外部前台、过期呈现代次和同一请求只交接一次。

Windows Release `89e7c6cc8a70ebc820adf838b7318360dc59bd8b626f0466b04d8a965cbe47b7` 在 100%／125%／150% 三屏验证矩形选区按 L 后，控制条立即接收快捷键，期间没有点击控制条。实际 Ctrl+C 和开启附带复制后的 Ctrl+T 均得到与独立夹具逐 RGBA 一致的 416×441 完整长图。关闭附带复制时，Ctrl+T 创建贴图且剪贴板序列保持不变。125% 屏另验证 Ctrl+Shift+S 的 PNG、Ctrl+S 的预览焦点与 Escape 取消、E 进入编辑器，以及用户点击源窗口后源窗口实际接收到 Ctrl+T 并继续拥有前台。见 `long-entry-focus-native.log`。

125% 屏从多边形确认选区，以及从已有矩形标注的清空确认窗口继续，两条入口均将前台交给控制条。后续直接按 Ctrl+T 的图片与各自的 416×441 原图逐 RGBA 一致。首次标注夹具未创建对象，保留 `long-entry-focus-confirm-pin.log`，补验改为实际创建可见几何标注。见 `long-entry-focus-polygon-pin.log` 和 `long-entry-focus-confirm-geometry.log`。

UI 长截图专项 14 项通过，截图筛选 99 项通过并保留原有 3 项忽略。严格 Clippy、Slint 编译、格式检查和 Windows Release 构建通过。准备中切换外部前台由可控时序测试覆盖，原生验证了交接后点击源窗口的输入归属。

#### 长截图的 A 自动滚动快捷键

PixPin 3.6.6.0 的真实 Chrome 夹具在控制条仍拥有前台时，将指针放在选区内按 A，浏览器收到 12 次纵向滚轮。再按 A 后计数稳定为 12。点击 Chrome、它取得前台后按 A，前台和滚轮计数保持原样。见 `pixpin-long-auto-a-chrome-native.log`。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#滚动内容)

Lexift 的 A 复用按钮的自动滚动请求、代次和单步确认。在 Windows 按指针位置路由滚轮时，Platform 除原本的源窗口前台路径外，也接受本次长截图控制条的确切窗口身份。每档发送前重新校验所属前台、当前命中窗口、物理选区和系统路由。用户切换前台后停止原次自动滚动。系统只向焦点窗口投递滚轮时，仍沿用源窗口取得前台的路径。[Windows 滚轮路由契约](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfoa#spi_getmousewheelrouting-0x201c)

旧 Release `89e7c6cc8a70ebc820adf838b7318360dc59bd8b626f0466b04d8a965cbe47b7` 同一 Chrome 路径按 A 后未产生滚轮。中间构建在 100% 和 125% 屏的纵向夹具验证了等待阶段的取消、Ctrl+A 不启动、A 开始和再按 A 停止，以及切回 Chrome 后停止原任务并保留 Chrome 前台。实际成品分别为 511×533 和 511×708，均与独立夹具逐 RGBA 一致。见 `long-auto-key-baseline.log` 和 `long-auto-key-vertical-routing.log`。

范围边界仍有差异。单次参考试验中，指针仍在同一 Chrome 滚动区且距选区左边界外 6px，PixPin 继续发送滚轮。Lexift 继续按确认选区内的物理坐标限制注入。另从已有拼接内容的参考界面再按 L，实测打开清空当前截图的确认窗口。这条操作与 Lexift 当前的暂停入口仍有差异。见 `pixpin-long-auto-a-hover-native.log` 和 `pixpin-long-second-l-probe.log`。

最终 Windows Release `58e23839ee4d518f73e164e93f06481856d521cbf9329f02edb6260752e85f3d` 在 100%／125% 屏分别实测纵向、横向。控制条保持前台时，真实 Chrome 浏览器收到两档对应方向的滚轮，再按 A 停止。纵向输出为 511×533／511×708，横向为 800×400／850×400，逐 RGBA 匹配独立参考图。125% 屏重启自动滚动后点击浏览器，停滚且 Chrome 保持前台。两屏也验证了从控制条按钮启动后将前台交给浏览器的原入口，均得到 1320×400 的完整横向输出。等待提示同步十二种语言。见 `long-auto-key-vertical-final.log`、`long-auto-key-horizontal-final.log` 与对应原始证据目录。

横向首轮诊断确认，保持控制条前台时 Chrome 收到一档真实横向滚轮。沿用旧夹具的拖框多纳入一行一列，进而触发可靠重叠校验。修正实际物理选区后，两屏复测通过。原始失败见 `long-auto-key-horizontal-wheel-diagnostic.log`，中间复测见 `long-auto-key-horizontal-exact-viewport.log`。本机系统使用按指针路由滚轮，本轮未修改全局设置来复现其他路由模式。

Core 长截图 29 项、UI 长截图 15 项、App 长截图 6 项及 Platform 滚轮编码 1 项通过。格式、严格 Clippy、Slint 编译及最终 Windows Release 构建通过。

#### 长截图的 L 清空与重新开始

PixPin 3.6.6.0 在真实 Chrome 夹具中完成多次滚动后，按 L 显示清空确认。确认后原预览消失，选区和控制条保留。再按 L 显示当前单帧，控制条从 511×645 更新为 511×333。前台始终属于 PixPin。原始证据见 `pixpin-long-l-reset-confirm.log` 及同名目录内的 `clear-prompt.png`、`confirmed-clear.png` 和 `one-l-after-clear.png`。首次未命中确认按钮的探针保留在 `pixpin-long-l-reset-reference.log`。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#开始停止与重新截取)

Lexift 的 L 和控制条开始／停止按钮共用状态转换。确认后采集 worker 释放当前拼接和捕获帧，收到退役确认才清空预览。再次开始以当前视口的新鲜帧初始化，保留原选区及方向。取消确认保留原拼接并恢复此前的暂停状态。确认窗口只在控制条仍拥有前台时接管焦点。

PixPin 清空后按 Ctrl+C 未修改剪贴板，见 `pixpin-long-l-stopped-copy.log`。参考确认还提供「不再询问」，参考控制条在停止期间暂留上次尺寸。Lexift 每次清空均确认，停止期间显示 0×0，仍保留独立的暂停按钮。

勾选「不再询问」后，同一次 PixPin 采集中重新开始再清空，确认窗口未再出现。跨进程是否记忆尚未验证。见 `pixpin-long-l-skip-check.log`。

125% 屏的旧 Release 对照中，控制条已接收首次 L 并完成拼接，再按 L 未打开清空确认。见 `long-reset-baseline-native.log`。

Windows Release `5baf7cfdfd3fd8710c148f1705f2fb1f99e55af98dc98e9db78fed3df59e983b` 在 100%／125% 屏均通过按 L 进入确认、Escape 恢复焦点、确认清空、停止期间禁止复制及再次按 L。停止期间将夹具滚到另一位置，实际剪贴板得到与新视口逐 RGBA 一致的 416×241 图片。125% 屏另从工具条按钮打开确认，按 Escape 后实际复制仍为原 416×441 拼接成品。见 `long-reset-native-r3.log` 与 `long-shortcuts-release-true-l-reset-native-r3/`。

首轮用桌面预览窗口截图直接比较取消前后，波动导致断言失败。复测改读真实剪贴板验证文档保留。第二轮脚本未从 UI Automation 定位按钮，最终用实际命中窗口及控件坐标完成点击。保留 `long-reset-final-native.log`、`long-reset-native-r2.log`。Core 长截图 30 项、App 长截图 7 项、UI 长截图 15 项和 Platform 滚轮编码 1 项通过，包含十二语言和浅深主题的软件渲染。第三块显示器未纳入此次原生复测。

截图筛选回归 Core 115 项、UI 132 项通过，UI 保留原有 3 项忽略。严格 Clippy、格式、Slint 编译及 Windows Release 构建通过。截图筛选日志见 `long-reset-screenshot-regressions.log`。

#### 长截图清空确认的记忆与尺寸

PixPin 的独立进程复测验证，勾选「不再询问」后重启，按 L 清空时直接撤下旧预览，下一次 L 开始新采集。单独观察确认窗口时，勾选后窗口仍打开期间偏好尚未写入。点击取消或按 Escape 后，当前预览保留，但再次按 L 已跳过确认。见 `pixpin-long-l-skip-cold.log`、`pixpin-long-l-checkbox-cancel.log` 与 `pixpin-long-l-checkbox-escape.log`。探针结束后还原了所测参考偏好。

Lexift 沿用同一时序。只有所属清空确认完成交互后才提交偏好，取消会保留当次拼接，旧会话回调和配置保存失败不会启用直接清空。清空期间只让尺寸区保留上一次的读数，真正的结果已释放，下一张确认帧安装后更新读数。沿用现有十二语文案和配置缺省值。

清空后直接在 PixPin 控制条按 A，预览重新出现，同一 Chrome 夹具收到 9 次新滚轮。Lexift 已让 A 从停止态进入等待首帧，再沿用现有的自动滚动规则。见 `pixpin-long-a-while-cleared.log`。

后续对照定位了选区外的滚轮差异。125% 屏上，启动 A 前指针位于同一 Chrome 窗口的独立滚动区，物理位置为 (2250, 341)。启动后系统指针到了选区中心 (1884, 432)，Chrome 的轮事件坐标与中心一致，实际目标是选区内的图像。第二次按 A 停止时指针仍在中心。运行中主动将指针移回相邻区域后，停发滚轮，指针保留在新位置。Lexift 目前仍按指针所在位置验证目标，未接入启动时移位。见 `pixpin-long-a-wheel-destination.log`、`pixpin-long-a-cursor-stop.log`、`pixpin-long-a-move-while-running.log`。

从选区内的非中心位置 (1664, 321) 启动，也会移到相同中心 (1884, 432)。该动作并非只在指针位于选区外时发生。见 `pixpin-long-a-cursor-from-inside-corrected.log`。

十二种语言的清空确认按浅深两套主题及 100%／125% 分别渲染。初版检查发现德语和日语的主按钮右侧被裁掉，改为直接读取共享按钮的实际首选宽度，逐语言检查右侧边距。修复前后渲染证据分别见 `long-clear-parity-render/` 和 `long-clear-parity-render-final/`。

Chrome 自动重开脚本的首轮故障来自用于定位原文行号的桌面合成截图，其通道值相对夹具出现 1 级舍入差。保留 `long-clear-auto-native.log`。复测仅在定位起始行时容许该差异，最终剪贴板仍与独立参考逐 RGBA 比较。

最终 Windows Release `4eb3e6679ee4b03a77971f629c5fe9c4d5f9d3a66550bca0c1789a820827f0ca` 在 125% 屏实测勾选后按 Escape，保留并复制 416×441 原拼接，同时保存偏好。125% 屏重开采集、100% 屏重启进程后均直接清空，停止期间读数逐像素保持，按 L 重开后复制得到与当前视口逐 RGBA 一致的 416×241。100%／125% 屏分别从清空状态按 A，Chrome 各收到两次有效滚轮，重新得到与独立参考逐 RGBA 一致的 511×533／511×583。见 `long-clear-preference-release-final.log`、`long-clear-auto-release-final.log` 及含最终构建哈希的对应证据目录。

Core 长截图 32 项、截图 116 项，Config 29 项，App 长截图 7 项，最终 UI 截图 132 项通过。UI 保留原有 3 项忽略。严格 Clippy、格式、Slint 编译与 Windows Release 构建通过。

#### 自动滚动的启动位置与选区内移动

PixPin 3.6.6.0 从选区内或同一 Chrome 窗口的相邻区域按 A，都把指针定位到选区中心。点击控制条按钮同样定位到中心。运行时，将指针从中心移到选区内相距一百余物理像素的位置，后续六次滚轮仍进入同一正文。移出选区则停发滚轮。可见证据见 `pixpin-long-auto-button-center.log`、`pixpin-long-a-move-within.log` 以及前述指针定位记录。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#滚动内容)

Lexift 在所属自动滚动请求仍有效时校验中心位置的命中窗口和前台，再由采集 worker 通过 Windows 物理坐标接口定位一次。准备或运行期间指针在选区内移动且目标身份保持时，使用当前位置继续投递滚轮。指针离开选区、命中窗口变化或前台切换会停止当前请求。应用不重新移动指针，键盘和按钮共用相同的请求代次。[Windows 物理指针位置接口](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setphysicalcursorpos)

旧 Release 在 100% 屏从选区外按 A 后不定位，预期 (3451, 499)，实际停在 (3188, 408)，Chrome 无轮事件。见 `long-auto-center-baseline-native-stage.log` 及其中的原始位置记录。

滚轮幅度与频率仍有差异。PixPin 在 125% 屏同一 Chrome 夹具中，128／224／333px 高的选区前六轮均约为 20.83 CSS px，376px 高时约为 29.17 CSS px。改变高度复测，125% 屏在 374→375 物理像素、100% 屏在 299→300 物理像素处均从约 20.83 切换到约 29.17 CSS px，对应 300 逻辑像素。实际事件间隔大多约 110ms。Lexift 仍按每步一档和拼接确认推进。此次证据不足以推导参考程序的完整步长规则，原始时间戳见 `pixpin-long-wheel-cadence-range-native.log`、`pixpin-long-wheel-cadence-dpi-threshold.log` 与对应目录。

最终 Windows Release `df21607eeed3ba401d11d2a5810978e2f0505f6686615d4553741891907032bb` 在 100%／125% 屏通过真实 A 和工具条按钮启动。选区内、外按 A 都定位到相同选区中心。等待时再按 A 可在第一档前停止。运行中在选区内移动仍有后续滚轮，移出即停止，指针保留在新位置。真实滚轮均进入原 Chrome 正文，纵向复制得到 511×833／511×958，横向得到 800×400／850×400。清空后按 A 的复制结果为 511×533／511×583。所有成品与各自独立参考逐 RGBA 一致。见 `long-auto-center-native-final.log`、`long-auto-center-horizontal-final.log` 和 `long-auto-center-cleared-final.log`。

实测 Lexift 在 125% 屏的纵向夹具使用一档时 Chrome 接收 100 CSS px。负坐标及极值由物理几何测试覆盖；本轮原生试验使用该机按指针路由的系统设置。

100%／125% 屏另补验等待时点回源 Chrome。Chrome 持有前台，指针保持在实际点击位置，期间无滚轮。待用户主动点击 Lexift 后可再次启动。首轮脚本的 Chrome 夹具强制置顶，导致后续点击 Lexift 的点被遮挡。撤销脚本置顶后完整复测通过。见 `long-auto-center-focus-final.log`、`long-auto-center-focus-corrected.log` 和两屏的 `physical-pointer.json`。

Platform 2 项、App 长截图 7 项、Core 长截图 32 项和 UI 截图 132 项通过，UI 原有 3 项继续忽略。十二语言等待文案同步，相关控件渲染、Slint 编译、严格 Clippy、格式及 Windows Release 构建通过。见 `long-auto-center-automated.log`。

#### 自动滚动的五档步幅

对 PixPin 3.6.6.0 的 Chrome 夹具做实际滚轮采集，并用 Win32 夹具读取 `WM_MOUSEWHEEL` 和 `WM_MOUSEHWHEEL` 的原始值。安装版本的 PE 导入交叉引用显示，输入量由垂直时的确认高度或水平时的确认宽度决定，先换算逻辑像素，再以 300／500／700／900 为边界分别使用 25／35／45／55／65 个 Windows 滚轮单位。原始事件与静态证据见 `pixpin-wheel-tiers-vertical.log`、`pixpin-wheel-raw-reference-final.log`、`pixpin-wheel-static.log` 及 `pixpin-wheel-helper-static.log`。当前 REA CLI 发行版要求的 Node.js 版本高于本机版本，本轮静态定位采用本地 PE 解析、反汇编和独立实测。[Windows 滚轮输入契约](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-mouseinput)

125% 屏的横向原始输入在宽度 624→625 物理像素时从 +35 切换至 +45。100% 屏首次测试高档时，选区尾端被显示器边界夹紧，测到 −55。移到工作区内后，899→900 物理像素的原始输入从 −55 切换至 −65。保留两个探针和窗口截图，见 `pixpin-wheel-raw-high-confirm.log`、`pixpin-wheel-raw-high-in-workarea.log`。

Lexift 使用实测步幅和 110ms 最小间隔，并继续以拼接确认推进。无像素变化时只允许累计到一档所需的细粒度输入。确认追加后旧累计量归零。无法匹配或达到等待上限时停止，同一会话的指针和窗口校验继续生效。

旧 Release 的 100% 屏原生窗口收到连续三次 −120，299px 选区与参考的 −25 不一致。早期 Tk 对照在第一步后触发目标变化，改用无子控件的 Win32 绘制窗口复现并保留两轮证据。见 `long-wheel-tiers-native-baseline.log` 和 `long-wheel-tiers-native-baseline-gdi.log`。

最终 Windows Release `73984453e89bb75f4148e60c6c7e6cf91991d84cb99e4e97d6b1703fd5832f64` 的 100%／125% 原生矩阵共 11 轮，覆盖五档、只响应整档和静止画面。125% 的 374px 静止选区仅收到五次 −25，随后超时回到手动模式。两轮只响应整档的夹具分别用 −35 和 −25 连续走完两档，均能继续拼接。原生消息间隔约 109–140ms。各轮通过实际剪贴板逐 RGBA 核对。见 `long-wheel-tiers-96-verified.log`、`long-wheel-tiers-125-separate.log`。

100% 屏的 900px 首轮与原位复测有两行底边进入了实际桌面任务栏，受遮挡后画面变化导致滚动在第一档前停止。保留 511×900 的原剪贴板对照，并在复现时记录 `Shell_SecondaryTrayWnd` 的上边界 y=1032 和夹具选区的下边界 y=1034。将整个 900px 夹具选区放在任务栏之外后，收到连续三次 −65 并得到逐 RGBA 一致的 511×1095。见 `long-wheel-tiers-retained-check.log`、`long-wheel-tiers-edge-observer.log` 和夹具目录中的 `bottom-windows.json`。

同一最终构建双屏通过 Chrome 纵向、横向、工具条与 A 启动、切回源应用、移出选区和清空后重开。成品均与独立图逐 RGBA 一致。Core 长截图 34 项、Platform 2 项、App 长截图 7 项、UI 截图 132 项通过，UI 保留原有 3 项忽略。严格 Clippy、格式、Slint 编译及 Windows Release 构建通过。见 `long-wheel-tiers-automated.log`、`long-wheel-tiers-vertical-chrome-final.log`、`long-wheel-tiers-horizontal-chrome-final.log` 和 `long-wheel-tiers-cleared-final.log`。

#### 长截图识别并复制

PixPin 3.6.6.0 原生 Chrome 夹具从控制条点击文字识别按钮或按 Shift+C，均复制三行，含进入长截图时选区外的第三行。两种操作均关闭长截图，前台恢复 Chrome。无文字时关闭长截图，剪贴板序列保持。Chrome 拥有前台时按 Shift+C 不触发识别，长截图窗口保持。相关控件、窗口身份和合成夹具见 `pixpin-long-ocr-native/`、`pixpin-long-ocr-button-native/`、`pixpin-long-ocr-empty-native/`、`pixpin-long-ocr-source-native/`。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#完成后的操作)

Lexift 的按钮紧邻长图编辑入口，复用现有 SVG、十二语言文案和一秒提示。Core 停止继续采集并接纳最后确认的整张拼接图。App 复用截图 OCR、语言策略和串行剪贴板写入。识别结束后恢复截图前界面，失败和空结果不写剪贴板。

Windows Release `fee05c9939fb9df6d82ef3db784d6e3bbe7b564fe70d926dc3fd778784dc0741` 通过 100% 屏的 Shift+C 和 125% 屏的实际按钮点击，两轮真实剪贴板均为三行，包含首帧范围之外的第三行且排除未拼接行。125% 屏也确认 Chrome 持有前台时按键未提交 OCR。100% 屏无文字、125% 屏原生窗口独占剪贴板时均退出采集并恢复源窗口前台，剪贴板序列保持，分别显示「未识别到文字」和「识别文字复制失败」。证据见 `long-ocr-native-matrix.log` 和 `long-ocr-release-false-ocr-native-matrix/`。

首轮 125% 按钮检查中，夹具 Chrome 的强制置顶使鼠标未命中长截图窗口。取消夹具置顶后重新完成整套矩阵。剪贴板故障脚本改用自有 HWND 持锁。保留 `long-ocr-native-r1.log` 和 `long-ocr-native-lock.log`。

Core 长截图 34 项、App 截图 28 项、Platform 246 项及 UI 长截图 15 项通过。UI 专项覆盖十二语言、浅深主题、两种 DPI、按键重复和忙碌屏蔽。全量 UI 初跑的按钮坐标断言已修正并通过专项复测；画布替换回调与多边形圆角滑条两个失败在本轮修改前的 UI 测试二进制中同样复现。格式、严格 Clippy、Slint 编译及 Windows Release 构建通过。原生未覆盖其他 OCR 语言及横向采集，横纵拼接共用冻结图交接。

#### 长截图反向滚动自动裁剪

PixPin 3.6.6.0 在长截图裁剪按钮中提供「自动裁剪」勾选项。当前环境点击后出现 Pro 说明，未进入会员功能的执行路径。官方文档确认默认关闭，可在截图设置与裁剪面板开启，并在沿原方向拼接后反向滚动时裁掉多截部分。原生入口截图见 `pixpin-long-auto-trim-entry-native/` 和 `pixpin-long-auto-trim-access-native/`。[PixPin 长截图手册](https://pixpin.cn/docs/screenshot/long-screenshot#滚动方向改变时自动裁剪) [PixPin 截图设置](https://pixpin.cn/docs/settings/screenshot)

Lexift 的裁剪菜单与截图设置共用确认后的配置值。自动裁剪复用原分辨率匹配和已有像素块裁剪，只在能确认回滚到已拼接内容时收短增长端。超出保留范围或匹配不唯一时保留已确认结果。Core 逐像素核对固定栏、纵横两个轴、从两端增长和再次向前拼接。配置验证覆盖默认关闭、写入失败时保留原值和过期会话拒绝。

Windows Release `9a96115edd3fe5506fd6a3953b3ccc5c7aaf4df4a7052726c3f9c0164a1e1a7c` 使用真实控制条与裁剪菜单验证两个 DPI。100% 屏勾选后反向裁剪、继续向前、再次反向，真实剪贴板为 416×356。125% 屏打开时沿用已确认设置，从菜单关闭后回滚，剪贴板保持 416×441。125% 屏横向启用时向右追加两步、反向一步，剪贴板为 681×339。三个结果与独立像素参考逐 RGBA 一致，工具条的输出尺寸同步更新。见 `long-auto-trim-native-r2.log` 和 `long-auto-trim-release-false-native-r2/`。首轮横向脚本的置顶夹具挡住控制条，第二轮取消夹具置顶后完成鼠标命中和输出验证。见 `long-auto-trim-native-r1.log`。菜单的选中态由 Slint 软件渲染核查。固定栏的像素核对由 Core 夹具覆盖。当前环境尚未对照 PixPin Pro 实际裁剪的像素边界。

Core 468 项、Config 29 项、App 长截图 7 项、UI 长截图 15 项和截图设置渲染回归通过。UI 检查覆盖十二种语言、浅深主题及两种 DPI。格式、严格 Clippy、Slint 编译和 Windows Release 构建通过。截图设置页在本轮由软件渲染验证，现场原生输入走裁剪菜单。

#### 长截图快捷键响应开关

PixPin 3.6.6.0 设置页原生探针确认，取消「响应快捷键」后，长截图控制条持有前台时按 A、J、K、L、E、Shift+C、Ctrl+C、Ctrl+S、Ctrl+T、Ctrl+W 和 Escape 均保持该采集。裁剪面板打开时前台仍为控制条，J 和 Escape 保留面板和结果。点击 Chrome 源页面后收到了实际 A 键事件，再点击控制条的复制按钮，原生剪贴板得到 511×458 拼接图。证据见 `pixpin-long-shortcut-keys-off/`、`pixpin-long-shortcuts-off-menu-focus.log`、`pixpin-long-shortcuts-off-menu-focus/`。[PixPin 截图设置](https://pixpin.cn/docs/settings/screenshot#长截图)

Lexift 在截图设置的长截图分组保存此值，旧配置缺省开启。采集控制条和所属裁剪菜单读取同一个已确认值。关闭后控制条忽略采集快捷键，裁剪菜单由鼠标打开时保留控制条焦点。直接点击工具栏按钮仍可操作。矩形或异形截图进入长截图的 L 与长图结果编辑器各自沿用原输入规则。

上一轮 Windows Release 对照在 100% 屏读取带关闭偏好的测试配置，长截图仍响应 Ctrl+C 并复制 416×441。该构建尚未识别此设置，原始像素及日志见 `long-shortcut-preference-release-false-baseline-off/` 和 `long-shortcut-switch-native-baseline.log`。

Windows Release `0fc6ee78a82a30391a2ed4a4441db4c7e7f20b80e8186a7bca380aed475cb85f` 在 100%／125% 屏分别用持久化配置值冷启动。关闭时测试了单键、Shift+C、复制、保存、快速保存、贴图和关闭两种组合。裁剪菜单打开时控制条仍拥有前台，J、K 和 Escape 保留菜单。点回源窗口后真实 Ctrl+T 到达源应用，长截图继续。100% 屏用鼠标裁上方并复制得到 416×241，125% 屏直接点复制得到 416×441。重新以开启值启动，两屏真实 Ctrl+C 均得到 416×441。四份实际剪贴板与独立参考逐 RGBA 一致。见 `long-shortcuts-switch-native-r1.log` 与 `long-shortcut-preference-release-*-switch-native-r1/`。

Core 469 项、Config 29 项、UI 长截图 15 项及十二语言浅深主题截图设置渲染通过。严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。现场输入验证从已保存的配置启动，设置开关接线由 Core 保存测试与 UI 渲染覆盖。

#### 进入长截图后的四种开始方式

在 PixPin 3.6.6.0 的真实设置下拉框逐项选择，证据见 `pixpin-long-entry-mode-native/choices.png`。垂直和水平方向在首次进入时显示预览，工具条使用对应方向，省略等待模式专用的开始／停止按钮。两个等待选项先显示范围、尺寸和开始按钮，尚无预览；Ctrl+C 和 E 留在等待状态，L 产生首帧，A 从首帧开始实际滚动。见 `pixpin-long-entry-mode-native.log` 和 `pixpin-long-entry-secondary-actions-r2.log`。[PixPin 截图设置](https://pixpin.cn/docs/settings/screenshot#长截图)

Lexift 保留四个独立配置值，缺省纵向。开始方式在进入会话时确定。等待模式保留准备好的控制条和捕获排除信息，直到用户开始才调度采集 worker。横向模式在首帧规范化物理轴，预览和拼接使用同一方向。等待时忽略尚无成品的输出按键。

此前的 Windows Release 读取带「不自动开始截图」的测试配置时仍直接采集，Ctrl+C 先于任何开始操作便得到 416×241。见 `long-entry-baseline-native.log`。另补验 PixPin 的等待期选区调整。拖动控制条尺寸旁的四向移动图标 46×22 物理像素，采集框随之移动约 45×21，同时仍未创建预览。Lexift 本轮的等待模式沿用进入时的选区，该移动手势仍需对齐。见 `pixpin-long-entry-moving-range-r2.log`。

Windows Release `080ac0afd6b5b4510c0f4ad6c1dadab2bddd2fd4d7f210549b5a3baf7beca148` 在 100%／125% 屏各完成四个配置的冷启动测试。两个等待选项在改变源画面后仍保持无预览和无法复制。随后分别以 L、真实开始按钮及 A 开始，结果从移动后的当前画面起算，均为 416×301。纵向和横向选择分别直接拼接为 416×321 与 496×241。八份真实剪贴板均与独立参考逐 RGBA 一致。见 `long-entry-native-r1-*.log` 与 `long-entry-modes-release-false-entry-r1-*/`。

Core 470 项、Config 29 项、App 长截图 7 项、UI 长截图 15 项和截图设置渲染通过。UI 检查覆盖十二语言、浅深主题和两种 DPI，另检查等待控制条和直接横向控制条的 Slint 渲染。严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。现场验证从已保存的模式启动，设置下拉框由配置往返、Slint 编译和设置页渲染覆盖。

#### 等待开始时移动采集框

继续对照 PixPin 3.6.6.0。确认清空当前拼接后，四向手柄重新出现。拖动后，原生范围窗口与控制条同时平移，画面仍未开始拼接。再次按 L 开始采集，前台仍是原长截图控制条。见 `pixpin-long-cleared-move-native.log`。

Lexift 在两种等待入口和清空后的停止状态提供四向手柄。草稿跟随指针，保持物理尺寸并夹在原显示器内。松手提交新范围，捕获取消恢复拖动前的位置。正常开始使用已提交范围。清空后重开拒收旧范围的迟到帧。Core 专项覆盖边缘夹紧、过期请求及回退原静态选区时的坐标恢复。

中间 Windows Release `8cbda765c9ca6ad5e5b9af100c811c298deca69433e6e5c228110f4e9f079ae8` 在 100%／125% 屏分别验证「不自动开始截图」「显示开始／停止按钮」及纵向采集后清空。鼠标拖动时工具条和采集框平移。该版本的 Escape 和原生 `WM_CANCELMODE` 都恢复拖动前的位置。松手后继续等待，Ctrl+C 不写入剪贴板。按 L 开始后，六份实际剪贴板均为 416×241，与移动后的独立参考图逐 RGBA 一致。

前三轮原生脚本按工具条右缘的旧偏移找手柄，窗口尺寸尚在切换时落点错误。保留 `long-source-move-native-r1-*.log` 至 `long-source-move-native-r3-*.log`。稳定后从左侧命中尺寸旁的手柄，结果见 `long-source-move-native-r4-*.log` 及对应场景的等待界面、窗口几何、实际剪贴板和参考图。

PixPin 在左键仍按住时按 Escape 已关闭采集范围和控制条，前台回到 Chrome。Lexift 保留原本的整次截图退出操作，使其在持左键拖动时同样生效。此前夹具分别误等回到静态工具条、误等特定 Win32 HWND 取得前台。保留 `long-source-move-original-r1.log`、`long-source-move-original-r2.log`。松手后退出，再主动开始新的静态截图，双屏均取得原 416×241 区域的精确像素。见 `pixpin-long-move-escape-native.log` 和 `long-source-move-original-r3.log`。

跨屏对照是剩余差异。PixPin 的采集框可从 125% 屏整体移至 100% 屏，也可横跨接缝后按 L 开始。另用横跨接缝的合成网页实际复制得到 292×267。接缝两侧的像素均匹配采集前桌面，最右一列的 229 个像素有至多一级的通道差异，保留原始严格比较失败。Lexift 本次移动仍受原显示器物理范围约束。见 `pixpin-long-move-monitor-boundary-native.log`、`pixpin-long-move-seam-native.log`、`pixpin-long-move-seam-pixels-native-r2.log` 和 `pixpin-long-move-seam-pixel-analysis.log`。

最终 Windows Release `f65209fd607101e63b3d6aff7eedba48bfe8a3b1ad2d7dea70469be29fdae7bc` 在 100%／125% 屏重跑六组移动和真实复制，用 `WM_CANCELMODE` 验证捕获撤销也恢复原位置。两屏持左键按 Escape 均结束截图，随后主动重新截图得到准确的 416×241 原位置像素。退出后的 Win32 前台落到外部 HWND，未验证同一 Chrome 夹具的退出前台对照。见 `long-source-move-native-final-*.log`。Core 38 项、App 7 项、UI 15 项、Platform 25 项通过，Platform 保留原有 11 项忽略。UI 包括十二语言、浅深主题和两种 DPI 的等待工具条渲染。Slint 编译、格式、严格 Clippy 与 Windows Release 构建通过。

额外验证移动后按 A。两屏均从新位置采集首帧，真实滚轮追加 60 行，416×301 剪贴板图片与独立参考逐 RGBA 一致。见 `long-source-move-auto-final.log`。

#### 跨屏长截图采集框

上一版 Windows Release `f65209fd607101e63b3d6aff7eedba48bfe8a3b1ad2d7dea70469be29fdae7bc` 的实机对照中，从 125% 屏拖向 100% 屏时只有原屏的范围窗口。保留旧采集框位置和脚本断言记录，见 `long-cross-screen-native-baseline.log`。

补测 PixPin 直接框选跨屏范围并按 L。实际取得 200×200 剪贴板图片，逐像素匹配框选前的合成网页。见 `pixpin-long-direct-seam-native.log`。

当前选区和拖动都使用实屏布局的物理覆盖范围。同一矩形可以穿过接缝，保持宽高。松手落在无屏幕覆盖的空隙时，恢复这次拖动前的范围。每个相交显示器绘制同一个矩形在本屏的部分，内部接缝不增加边界，原捕获实例按同一范围交付完整像素。清空后重启仍校验采集请求版本。

用与 PixPin 对照相同的 Chrome 合成网页夹具复查前台。上一版 Release 在 100% 和 125% 屏持鼠标拖动时按 Escape，两个流程均退出截图并回到源 Chrome HWND。此前 Win32 合成夹具的退出前台记录保留。见 `long-cross-screen-focus-baseline.log`。

Windows Release `09b29ceb63ada4f5aca92b08e9972c7da5f8dde4b01cff9b47c3cc442b231dd0` 在 125%／100% 接缝和两侧完成九轮。包含两种方向的移过接缝、整体移到相邻屏、清空后移动及直接跨屏框选。跨接缝的结果继续追加 60 行，得到 200×260。整体跨屏的结果为 200×200。九份实际剪贴板均与合成源逐 RGBA 一致。退出焦点的 Chrome 对照也在同一构建复测通过。

前三轮的命中停在 Windows 更新提示的系统遮罩，尚未进入截图流程。第四轮对可见接缝的桌面合成图使用逐字节断言，RGB 每通道最多相差一级，Alpha 一致。第五轮只在可见接缝探针计入该差值，实际剪贴板仍逐字节核对。保留 `long-cross-screen-native-final*.log` 和场景图。

长图压力测试实际追加 1120 行并得到与参考逐 RGBA 一致的 200×1320 成品。移到 100% 屏后，前一版预览窗口的底边在 y=1332，超过该屏的 y=1080。保留 `long-cross-screen-native-final-r5-tall.log`。当前预览在目标工作区超限时按相同比例缩小，命中标记随预览一起缩放。

修复后 Windows Debug `9e8b78ed784cfc3dae801b49a211cd2b22713ade13cead47ab55dbaeb5fa0259` 原生重测。预览位于 `[2878, 8, 3041, 1072]`，完整落在目标工作区 `[2560, 0, 4480, 1080]` 内。剪贴板成品仍为 200×1320，逐像素一致。见 `long-cross-screen-fit-debug-workarea.log`。

同一 Debug 构建重跑九轮跨屏矩阵，真实剪贴板全部匹配，控制条在画面完成时的位移等于输入位移。首次 Debug 接缝采样发生在新范围窗口已显示而合成图仍在途的阶段。复测等到接缝上的实际画面到达后再核对。保留 `long-cross-screen-fit-debug-matrix-*.log`。脚本退出时的本机编码告警发生在输出检查之后，相关窗口退出和用户配置字节恢复仍由夹具核对。

Core 长截图 39 项、截图 118 项，App 长截图 7 项、UI 截图 101 项及 Platform 采集 25 项通过。UI 与 Platform 原有忽略项分别保留 3 项及 11 项。预览修复后再跑 UI 长截图 17 项和受影响 crate 的严格 Clippy。Windows Release 重测与前述修复前 Release 及修复后 Debug 分开记录。

Windows 更新于 06:17 重启，打断了预览修复后的第一次 Release 链接。重启后核对产物时间，重新构建。第一次构建日志保留在 `long-cross-screen-fit-release.log`。

最终 Windows Release `748e602a504d5dea16b645e9eae46ed1732958060c5986de600d447a886e51e4` 通过九轮跨屏图像核对和两屏 Chrome 前台恢复。长图压力用例中，预览底边为 y=1072，完整落在目标工作区内。200×1320 剪贴板逐 RGBA 匹配参考图。见 `long-cross-screen-after-restart-{manual,vertical,focus,tall}.log`。不连续的显示器布局由 Core 夹具验证。

#### 自动滚动移出选区再移回的参考行为

在 125% 屏用同一个 Chrome 正文逐步探测 PixPin。指针在选区左边界时，0.52 秒内收到五次滚轮。向左移出 1px 后停止接收。继续移到边界外 4、6、10、14、19px 均未收到新滚轮。前台一直是采集控制条。随后直接把指针移回正文，在相同采样时长内收到五次滚轮。这轮全程只在开头按了一次 A。见 `pixpin-long-auto-edge-margin-after-restart.log`。

同一动作在 Lexift 最终跨屏 Release 的 100% 和 125% 屏各执行一次。两屏都在移出后停止发送滚轮，直接移回后仍为零次。控制条始终保有前台。见 `lexift-long-auto-edge-return-baseline-after-restart.log`。

100% 屏重复同一 PixPin 探针，也在移出 1px 时暂停，移回时自行继续。见 `pixpin-long-auto-edge-margin-96.log`。Lexift 的原生滚轮检查区分指针移出和目标失效。移出期间保留自动滚动代次并冻结当前步骤的计时，移回时重新验证目标身份。实际发送前再次检查指针和前台。

Windows Debug `4029090d4b44034d5efc027cd6fef6fcde20f741aa5d993c7a8776ad5bb3708e` 在 100%／125% 屏验证了移出后超过 4 秒无滚轮，移回后自动继续。移出时按 A 显式停止，以及移出时切换前台，两种情况都在移回后保持停止。两屏的 511×596 和 511×593 剪贴板图片分别与参考逐 RGBA 一致。见 `long-auto-edge-return-native-debug.log`。

同一 Debug 构建还从横向开始模式实测。两屏均在指针越过上边界后暂停，超过步骤超时再移回仍能继续发出横向滚轮。实际 750×400 和 709×400 剪贴板图片与参考逐 RGBA 一致。早期脚本在旧方向菜单定位处超时，保留 `long-auto-edge-return-horizontal-debug*.log`。通过结果见 `long-auto-edge-return-horizontal-debug-r3.log`。Core 长截图 39 项、App 长截图 7 项、Platform 采集 25 项通过，Platform 沿用 11 项忽略。严格 Clippy 通过。

最终 Windows Release `86859b44c738c0575be2d98bb72d686bc2330eac466d0e9df6449b1587357990` 在 100%／125% 两屏验证纵向和横向的越界暂停、移回续滚及实际剪贴板成品。纵向两屏在移出 1px 后暂停，移回分别收到两次新滚轮。移出时按 A 或切换前台，移回后均保持停止。纵向成品为 511×625、511×593，横向成品为 713×400、709×400，均逐 RGBA 匹配独立参考。横向使用 Lexift 横向夹具验证，PixPin 此节的原生对照为纵向。见 `long-auto-edge-return-native-release.log` 和 `long-auto-edge-return-horizontal-release.log`。格式与 Windows Release 构建通过。

#### 同一自动滚动目标内跨过 DPI 接缝

在 125%／100% 屏的接缝处，用同一个跨屏 Chrome 窗口、同一个命中 HWND 和同一纵向选区对照。PixPin 从接缝左侧移到右侧再移回，三个观测窗口分别收到 7、6、6 条滚轮事件。此前 Lexift 的三个窗口分别收到 3、0、0 条，前台均保持采集控制条。见 `pixpin-long-auto-seam-reference.log` 和 `long-auto-seam-native-baseline.log`。

Lexift 现在按命中窗口、根窗口、前台、进程及线程识别滚轮目标。跨过接缝时继续使用启动时的 DPI 来换算本次滚动步幅。原生发送入口保留同样的目标检查和物理选区边界。

Windows Debug `256260676eca04a1abfc38aa819dde975ba46c526d965297e61c916222447e8a` 分别从 100% 和 125% 屏启动后，在同一目标中来回过接缝。每段都继续收到指向 Chrome 正文的滚轮。将帧高改为 326px 后，两组启动位置落在不同步幅档，Chrome 分别收到恒定的约 29.17 和 20.83 CSS 像素滚轮值。四份成品均逐 RGBA 匹配独立参考。见 `long-auto-seam-native-debug.log` 和 `long-auto-seam-tiers-debug.log`。Platform 采集测试 26 项通过，保留 11 项原有忽略。Platform 和 App 严格 Clippy 通过。

最终 Windows Release `fc5fbc7fe5ecfc2a916eda8e600c95f03ce1ed717534ae7d6532edb6a33a0f1a` 复测两个启动屏和两组帧高。每次均确认指针从预期的显示器启动，再向两个方向过接缝。四份剪贴板分别为 311×518、341×518、311×645 和 341×555，逐 RGBA 匹配参考。不同档位的滚轮值在跨屏后保持稳定。见 `long-auto-seam-native-release.log` 和 `long-auto-seam-tiers-release.log`。格式与 Release 构建通过。

#### 画面静止时继续自动滚动

PixPin 原生 Win32 夹具在 100%／125% 屏各保持像素静止十秒，均收到 92 次滚轮，间隔大多为 109 至 110ms。夹具开始响应后的第一秒接着收到九次滚轮，实际位移分别为 315px 和 225px。期间只在开头按一次 A。Chrome 短文档到底后滚动位置保持不动，其页面事件有间歇，原始证据单独保留。见 `pixpin-long-auto-static-recovery-96.log`、`pixpin-long-auto-static-recovery.log` 和 `pixpin-long-auto-end-native.log`。

上一版 Lexift 在 100%／125% 的同类 Win32 夹具分别发送四次和五次，随后以画面不变为由结束自动滚动。恢复响应后均无位移，原成品仍逐 RGBA 匹配。见 `long-auto-static-recovery-baseline.log`。

Lexift 改为在确认仍位于拼接末端时逐步发送滚轮。可靠匹配丢失后停止发送，并保留已有的恢复时限。Windows 每次成功采样更新单调时间，即使像素未变也无需生成新版本。超过 1.5 秒没有完成采样，或者采样仍属于旧的捕获请求时，禁止继续发送滚轮。用户结束自动滚动后，最后一次滚轮的结算有单独的时间上限。

Windows Debug 在 100%／125% 两屏各收到 22 次静止滚轮。恢复响应后分别追加 105px 和 75px，按 A 后没有新的滚轮，实际剪贴板分别为 511×405 和 511×449，与独立参考逐 RGBA 一致。Chrome 补验先让短页面滚到底并保持原位 2.3 秒，再延长同一段正文。两屏均无需重按 A 即继续拼接，实际复制 511×589 和 511×599，逐 RGBA 匹配参考。保留首轮网页夹具延长后出现灰色底色的失败，最终夹具使用固定尺寸的背景图，让原有和新增正文在同一背景中呈现。见 `long-auto-static-recovery-native-debug.log`、`long-auto-extend-browser-debug.log` 与 `long-auto-extend-browser-background-debug.log`。

Core 长截图 39 项、App 长截图 7 项、UI 长截图 17 项、Windows Platform 采集 27 项通过。Platform 保留 11 项原有忽略，并自动验证静止采样、捕获超时及请求版本切换。UI 覆盖十二语言、两种主题和两种 DPI。格式、Slint 编译及严格 Clippy 通过。

最终 Windows Release `5f82014c2ebcf81b7396b538da1f3545baaca39c0c74c75cfd2f14e9bf0fa973` 在 100%／125% 屏各等待十秒，均记录到 85 次静止滚轮。恢复响应后分别追加 105px 和 75px；按 A 停止后没有新的滚轮。实际剪贴板 511×405 和 511×449 均逐 RGBA 匹配参考。Lexift 这两轮的静止滚轮间隔大多为 125ms，PixPin 对照为约 110ms。见 `long-auto-sample-native-release.log`。

同一 Release 双屏复测 Chrome 到底后延长正文，实际剪贴板 511×589 和 511×573，与各自的参考逐 RGBA 一致。两屏移出选区 1px 后均暂停发送，移回后均重新收到滚轮，控制条保持前台。见 `long-auto-sample-browser-release.log` 和 `long-auto-sample-edge-release.log`。实机复测为纵向，采集超时及旧采集版本由 Platform 自动化覆盖。

#### 按滚轮截止时间调度

旧采集 worker 按 30ms 间隔检查滚轮是否到期，通常在第四次检查才达到 110ms。自动滚动现在根据上一次实际发送时间及拼接稳定时间计算下一次截止时间。有可靠尾部时等待至下一次采样或滚轮截止时间，以先到者为准。Windows 复用截图反馈已有的高精度等待计时器能力，由当次采集实例按需创建并释放。每次实际发送仍复核采样、指针与前台，错过一次截止也只允许发送一档。常规手动采样沿用原来的周期。

旧原生夹具的 Python `monotonic_ns` 底层是 `GetTickCount64`，粒度为 15.625ms。新的取样使用同一轮 Win32 滚轮处理处的 `perf_counter_ns`，底层为 QPC，静止样本从首条滚轮统计到夹具开始接收位移前。原始证据单独保留。

最终 Windows Release `470f440f973f917dcf9623f07faa858755ff924b6c81c89ea2d63ff28f93daf9` 的静止滚轮间隔如下，单位为 ms。旧版二进制使用前一节的 SHA256。三版均以同样的原生滚轮夹具和 QPC 核对。

| 构建 | 100% P50／P95 | 125% P50／P95 |
| --- | --- | --- |
| PixPin 3.6.6.0 | 109.98／112.04 | 110.20／112.03 |
| 旧 Lexift | 122.28／123.59 | 122.46／123.21 |
| 最终 Lexift | 110.95／111.35 | 110.92／111.73 |

两屏各在超过十秒的静止观测中收到 94 次滚轮。恢复响应后分别追加 105px 和 75px。按 A 停止后无新增滚轮，实际剪贴板 511×405 及 511×449 均逐 RGBA 匹配参考。见 `pixpin-long-auto-static-cadence-qpc.log`、`long-auto-cadence-baseline-qpc.log`、`long-auto-cadence-owned-native.log` 和 `long-auto-cadence-qpc-summary.log`。

最终 Release 在双屏复测 Chrome 到底后延长正文、鼠标越过边界后暂停、重新进入后继续、主动停止后不再继续，以及外部应用置前后停止。四份实际剪贴板的 RGBA 均逐像素匹配参考。中间构建的第二屏回归曾在外部应用置前并确认停滚之后，无法命中工具条的复焦点击点。最终脚本在点击前校验实际命中窗口，并记录遮挡来源。见 `long-auto-cadence-browser-release.log`、`long-auto-cadence-edge-release.log`、`long-auto-cadence-owned-browser.log` 和 `long-auto-cadence-owned-edge.log`。

最终 Release 同一进程四次实际开始并取消，原生 Timer 句柄各轮从空闲 1 个增至 41／42 个，取消后回到相同的空闲句柄。系统只提供句柄值，日志不把运行中的全部 Timer 归属给 Lexift 的滚轮调度器。首轮把资源和动态拼接合在一起，第四次收到一条非预期 −300 的滚轮消息，保留原始记录。取消测试独立复测资源退役。见 `long-auto-cadence-timers-final.log` 和 `long-auto-cadence-timers-cancel-final.log`。

首个滚轮单独采样，两屏每款程序各四次。PixPin 为 56.2–120.2ms，Lexift 中间 Release 为 341.9–354.3ms。此处保留当前 300ms 的目标稳定等待。见 `pixpin-long-auto-start-qpc.log` 和 `lexift-long-auto-start-only.log`。较早的启动测试混入了页面恢复阶段，并收到合并的滚轮消息，未用于首档统计。见 `lexift-long-auto-start-qpc.log`。

Core 长截图 39 项、App 长截图 7 项、Platform 屏幕采集 27 项和共用等待计时器 7 项通过。Platform 屏幕采集的 11 项既有忽略保持原配置。Slint 编译、格式、严格 Clippy 和 Windows Release 构建通过。

#### 第一档滚轮的启动交接

指针成功定位后，用已有的精确等待能力计算首档截止时间，启动间隔为 65ms。到期且仍命中原目标时，采集 worker 先提交 Core 的运行确认，再用同一轮校验确认范围、采样和请求仍有效，避免等下一轮常规采样。首档发出前移出选区会暂停发送，回到原窗口后才继续。再次按 A 或切换前台会取消，已经接受的取消使该请求永久失效。

PixPin 早期输入对照在两屏都使用约 20ms 内的实际鼠标或按键。选区内移动后仍滚动。提前移出时无滚轮，移回后恢复。第二次按 A 后一屏收到一条已到达的滚轮，另一屏未收到。点击另一个测试窗口后两屏均未收到滚轮，125% 屏的参考前台随后变化。Lexift 保留现有的外部前台保护。见 `pixpin-scroll-start-routing-r2.log` 和 `pixpin-scroll-start-foreground-{96,120}-r2.log`。

双屏分别改变按 L 进入后按 A 的时刻，各取 12 个样本。PixPin 的第一档在长截图启动后的约 0.80、0.92、1.02、1.13 秒成组出现，按 A 的时刻在组内移动时，等待时间随之改变。现象与启动后已有周期检查一致，具体计时起点尚未从原生证据确定。当前 65ms 按目标定位计算，因此首档的时间分布仍有差异。见 `pixpin-scroll-start-phase.log` 和 `pixpin-scroll-start-phase-125.log`。

最终 Windows Release `6bce375b2f5342ce24d399948945ed4fa9d01046db4d255906107d6e740937a3` 的实测按 A 至第一档滚轮，单位为毫秒。每个程序、每个屏幕各 4 轮。复测 PixPin 使用相同的按键持续时间和夹具尺寸矩阵。

| 构建 | 100% 中位数及范围 | 125% 中位数及范围 |
| --- | --- | --- |
| PixPin | 42.10，9.70–75.30 | 38.55，19.00–58.80 |
| 改动前 Lexift | 342.90，341.87–354.30 | 349.56，348.20–351.33 |
| 最终 Lexift | 75.86，72.02–86.66 | 80.80，79.85–81.15 |

见 `pixpin-scroll-start-matrix-same-input.log`、`lexift-long-auto-start-only.log`、`long-auto-first-native-release.log` 和 `long-auto-first-qpc-summary.log`。

最终 Release 双屏分别执行首档前再次按 A、在选区内移动、提前移出后移回、点击源窗口使其取得前台，共八次。取消及源窗口取得前台均无滚轮，选区内移动继续，移出期间不发送输入，回到原目标后重新收到滚轮。两屏静止期间的稳态中位数为 111.07／110.91ms。页面恢复后继续拼接的实际剪贴板 511×405 与 511×449 逐 RGBA 匹配参考。见 `long-auto-first-routing-release.log`、`long-auto-first-cadence-release.log` 和 `long-auto-first-steady-summary.log`。

同一构建在双屏回归 Chrome 边界和前台返回，实际剪贴板 511×654 及 511×593 逐 RGBA 匹配参考。首轮 125% 屏在测试源已取得前台后，Chrome 覆盖了用于返回的工具条点击点。复测先验证外部前台得以保留且没有继续滚动，必要时再移动合成夹具以确保后续实际点击命中。见 `long-auto-first-edge-release.log` 和 `long-auto-first-edge-move-fixture-release.log`。

Core 长截图 39 项、App 长截图 7 项、严格 Clippy、格式、Slint 编译和 Windows Release 构建通过。

#### 停止再启动时沿用采集会话的滚轮节拍

PixPin 在同一长截图窗口中，用不等长的间隔停止再启动。100%／125% 各执行初次启动和六次重启。以同一次采集的第一档为基准，后续重启的第一档仍集中在同一组约 110ms 的周期点。脱离选区时停止发轮，移回原目标时继续等该周期的可用时点。见 `pixpin-scroll-phase-on-restart.log`。

Lexift 以所属采集 worker 首次提交捕获请求为起点，用单调时钟计算 110ms 的周期点。启动及指针移回时以这个周期安排输入，不从每次按 A 重新计时。手动状态只保留起点，不新增周期唤醒。相邻滚轮仍受原有的拼接、采样和有效授权约束。可靠尾部静止时，上一档轮间隔已经结束即可重启其自动滚动，裁剪及切换方向仍沿用完整的结算条件。

PixPin 在清空前后各自保留组内节拍，但两组的周期位置在两屏上分别移动约 46ms 和 49ms。Lexift 因此在确认清空、重新请求第一帧时建立新起点，保留常规停止或暂时离开选区时的原起点。参考证据见 `pixpin-scroll-phase-cleared.log`。

改动前 Release 同一静止夹具六次重启中位数为 1138／1148ms，初次启动为 98／90ms。原始证据及构建哈希保存在 `long-auto-phase-restart-baseline.log` 和 `phase-baseline-binary/sha256.txt`。

最终 Windows Release `4242a9e7f049235f1f6df59bdb860d09d11f9dfec0a40c8aab3062f7576586a8` 在同一夹具上的六次重启中位数为 **77.81／62.48ms**，PixPin 为 **33.07／64.21ms**。以各自会话的周期点拟合，最终 Lexift 两屏各次首档的最大偏差分别为 0.30／0.46ms。它证明同一采集内的周期延续，两个程序从按 L 到真正建立采集的时序仍有差异。见 `long-auto-phase-restart-release.log` 和 `long-auto-phase-summary-release.log`。

两屏测试首档前取消、指针在选区内移动、移出再移回及外部窗口取得前台。取消和外部应用取得前台均无滚轮。移出期间停滚，移回后收到新滚轮。静止十秒后恢复响应，实际剪贴板 511×405 和 511×449 均逐 RGBA 匹配参考。见 `long-auto-phase-routing-release.log` 和 `long-auto-phase-static-release.log`。

清空后直接按 A，两屏的 Chrome 成品 511×392、511×385 均匹配重新采集的参考像素。在独立静止夹具中，清空后的单次启动到实际首档，PixPin 分别约为 233／236ms，Lexift 约为 347／350ms；此处仍有约 114ms 的差距。见 `long-auto-phase-cleared-release.log` 和 `long-auto-phase-cleared-pixels-release.log`。

改变清空后等待再按 A 的时间，终版在两屏分别测到约 20／40ms 的新旧相位差，清空前、清空后各组内部仍保持约 110ms 的周期。见 `long-auto-phase-cleared-shifted.log` 和 `long-auto-phase-clear-summary-release.log`。

Release 双屏横向模式使用实际 A、移出移回及复制。两屏移出后均未继续发送滚轮，移回后收到新的横向滚轮，实际剪贴板 713×400、709×400 均与参考逐 RGBA 一致。初轮调用漏传夹具参数，补传横向键盘场景后通过。见 `long-auto-phase-horizontal-release.log` 和 `long-auto-phase-horizontal-keyboard.log`。

Core 长截图 40 项、App 长截图 7 项、严格 Clippy、Slint 编译、格式及 Windows Release 构建通过。

### 异形截图工具条与左下角提示

左下角的模式切换说明与框选操作使用同一块提示。异形截图的主工具条使用一排 SVG 图标。加选和减选与标注、输出共用这排工具条，尺寸只读显示。按钮释义复用独立的一秒悬停提示，输出状态显示于工具条外。

用 Slint 预览对照 640 逻辑像素宽的工具条和保存状态，保存反馈的像素变化全部位于工具条外。Windows 原生组件夹具在 100% 浅色及 125% 深色屏分别绘制相同视图，用真实鼠标点击加选、减选和取消，各收到一次所属操作。悬停光标按钮仅更新自身高亮并发出提示请求。夹具未调用整应用的单实例启动、实际采集或剪贴板流程。截图和日志在 `target/screenshot-interaction-rework/compact-toolbar-native/`。原生夹具首次未等原生尺寸应用完成，紧接光标移动发送点击也有两次命中上一按钮，保留初轮证据用于区分测试输入交接。

同步读取合并提示的高度时，首轮读到了模式变化前的旧值。将快捷键行纳入独立测量后，新回归覆盖首次加入及拖动时收起该行的高度变化。最终截图、选区及悬停提示相关 UI 测试共 116 项通过，严格 Clippy、格式检查与 Slint 编译通过。

使用最终 Release 的 UI 库重新链接原生夹具。两屏均在同一次同步读取中测得提示高度由 126 增至 154 逻辑像素，工具条交互和外部反馈像素对照复测通过。证据见 `target/screenshot-interaction-rework/compact-toolbar-native-final/`。

最终 Windows Release 已完成链接，SHA256 为 `792D5BA278CDA0F9AF822920350584256F79246ADA3DE115923A68AF37457A89`。现有 Lexift 进程占用了默认路径，构建产物从链接输出另存到 `target/screenshot-interaction-rework/compact-toolbar-native/lexift.exe`，本轮原生验证覆盖实际组件呈现及点击。

### 异形选区进入标注后的工具条

标注编辑器原先在画布尺寸标签旁独立绘制并命中加减按钮。现在主标注工具条接管这两项操作，画布只绘制尺寸。草稿需要收起工具条时，仅当该工具条仍拥有前台才把输入交给所属截图画布，随后按原有的帧确认规则恢复工具条。

使用 Release UI 库构建的原生夹具在 100% 浅色及 125% 深色屏各测试两种状态。空闲时加选、减选各收到一次点击，忙碌时不接受点击。按钮提示均通过已有悬停入口请求。渲染矩阵包含十二种语言、浅深主题和两种 DPI。117 项相关 UI 测试通过，包含画布焦点交接与外部前台保护，严格 Clippy、格式和 Slint 编译通过。原生夹具验证的是工具条呈现与点击，完整采集和输出未在本轮重跑。证据见 `target/screenshot-interaction-rework/masked-editor-toolbar/`。

Windows Release 已完成链接，SHA256 为 `F4AA6CFF5D2D427EB6331D0563C6FA076B739A0F01ACA6FE8C788A0179FE3460`。默认可执行文件由运行中的实例持有，新构建另存为证据目录中的 `lexift.exe`。

### 窄工作区工具条

将上一版标注工具条的原生窗口限制为 800 逻辑像素，双屏均只能看到保存及更靠左的操作，复制和关闭被裁掉。新版按实际窗口宽度调整同一排按钮、菜单箭头及间距。1155×54 的异形工具条在默认宽度下与改动前的 Slint 渲染逐像素一致。

用最终 Release UI 库编译的原生夹具，分别在 100% 浅色屏及 125% 深色屏验证 640／800 逻辑像素，覆盖普通矩形与异形选区标注。八轮实际点击中，保存、复制、关闭和工具条收起各触发一次，异形两项加减也各触发一次。夹具向组件收集动作，完整采集、文件写入和剪贴板未在本轮重跑。117 项相关 UI 回归、严格 Clippy、格式及 Slint 编译通过。证据见 `target/screenshot-interaction-rework/compact-editor-width/`。

最终 Windows Release 链接产物的 SHA256 为 `D83D4296071A5D0E5219E0570179D047F49E2D7BF8632E440B59F96CAF4B51F3`。默认路径正被运行中的实例占用，产物另存为证据目录内的 `lexift.exe`。

### 异形标注与保存的原生全链路复测

在 `target/screenshot-isolated-app/` 构建独立的 Windows Debug 夹具。它沿用当前源码的应用组装、真实采集、框选、标注、遮罩及 PNG 保存路径，启动侧使用内存设置和 Ctrl+Alt+Shift+F11，省去单实例占用、托盘和剪贴板监听。原实例继续运行。夹具构建 SHA256 为 `A444D89A0017FE8B7896774B8E660425B031BD25CFA5CAB39C4968690F8CAF93`。

100%／125% 各执行自由手绘、多边形、多窗口三轮。每轮从快捷键进入框选，用 Ctrl+Tab 切换模式，确认后点击图标工具条建立箭头标注，从标注工具条减选，再经保存预览与原生文件夹对话框写入 PNG。独立解码确认手绘和多边形为 360×230，多窗口为 361×231。底图采样位置均匹配同一冻结窗口，孔洞中未标注区域为零 RGBA，原位箭头跨孔洞保留。首次脚本在保存预览获得前台后提前操作，另一次检查确认保存预览的捕获排除值为 17。复测分别等待「保持截图模式」的前台和退役，再实际保存。六份 PNG、日志和窗口截图见 `target/screenshot-isolated-app/isolated-png-all/`。

双屏成品比较发现，三种模式各有 520 个不同的 RGBA 像素，差异范围只落在箭头。相同箭头杆在 100% 屏覆盖 4 个物理像素行，125% 屏覆盖 4 个全覆盖行及上下各一个半覆盖行。此前保存的 PixPin 双屏箭头样本逐 RGBA 一致。此次记录此项差异，未修改产品线宽规则。

同一夹具另在双屏分别复测三种模式的取消流程。第一次 Escape 关闭模式提示并保留保存预览，第二次关闭预览并回到合成源窗口。六轮均未生成 PNG，剪贴板序列保持原样。证据见 `target/screenshot-isolated-app/isolated-png-cancel/` 和同名日志。

### 截图标注的双屏像素回归

新截图按冻结画面的物理像素记录线宽。绘图光标、擦除和后台合成使用同一比例，原生窗口与选区反馈仍使用所属显示器的 DPI。截图开始前已有的桌面标注沿用原比例单独冻结。

用独立 Windows Debug 夹具在 100% 和 125% 屏各保存自由手绘、多边形、多窗口和普通矩形成品。前三种经过真实标注、减选、模式提示及原生目录选择。每种模式双屏 PNG 逐 RGBA 一致。原有每组 520 个差异像素降为 0，100% 成品与修复前也逐 RGBA 一致，箭杆均为四行。普通矩形输出均为 361×231，逐 RGBA 一致。夹具 SHA256 为 `D8F621A620668DA6DE982458C5828F3959CDB50FAC4E80F04B31AB325AA1DE12`。原生脚本、八份 PNG 和像素比较日志存于 `target/screenshot-isolated-app/`。该原生矩阵测量的是箭头和实际 PNG 输出，文字及剪贴板未在此矩阵测量。

### 悬停提示与原生工具条的间距

原生全链路检查发现，即使工具条高度不变，悬停提示仍可能覆盖工具条自身的边缘。100% 屏首次测到提示与工具条重叠 4 个物理像素。定位时保留按钮的横向位置，纵向改用工具条外缘。工作区下方空间不足时仍可翻到上方。

同一独立 Windows 夹具在双屏从真实框选进入自由手绘、多边形和多窗口标注。悬停后六轮工具条尺寸均保持 1155×54 或 1444×68 物理像素。提示与工具条之间均为 4 个物理像素，前台窗口保持原样，移开鼠标后提示退役。125% 初轮采样过早，先读到窗口显示时的 1443×67，后读到实际应用的 1444×68。复测取原生尺寸交接后的矩形作为悬停前基准。原始失败和最终截图见 `target/screenshot-isolated-app/toolbar-hover.log`、`toolbar-hover-final.log` 及 `isolated-toolbar-hover-verified/`。

用 SHA256 为 `E51940D23EAFFC55B48D013FEFC8556934C460B3A2A6D292788192A18B652830` 的夹具重新保存八份 PNG，四种截图模式各自的双屏成品与提示定位调整前逐 RGBA 一致。见 `target/screenshot-isolated-app/toolbar-final-comparison.log`。

从后台启动截图，在双屏各用合成桌面检查左下角。模式切换、鼠标、滚轮和 Escape 都在同一个连续面板内，未出现第二块提示。实际截图见 `target/screenshot-isolated-app/isolated-corner-help/`。

127 项相关 UI 回归、28 项 App 截图回归、Slint 编译、严格 Clippy 和格式检查通过。UI 测试包含新增的桌面 DPI 与截图物理像素比例断言。

Windows Release 成功链接，SHA256 为 `05211C7AD74C78096758E235ADC5B62A9306A59E67B1F1E9DF80FBAD29265958`。正在运行的实例占用默认可执行文件，Cargo 发布到默认路径时返回拒绝访问。新产物已从链接输出另存至 `target/screenshot-isolated-app/lexift-release-toolbar-placement.exe`，未替换运行实例。上述原生操作和像素对照使用独立 Debug 夹具。

### 异形选区确认后的工具条提示

标注前的工具条直接绘制在冻结画布上。另用原生夹具复现了此阶段在 100% 屏上悬停箭头时，提示覆盖工具条底边 4 个物理像素。此阶段使用确认工具条的实际布局边界来放置提示，并且只在原按钮仍位于可见工具条时显示。布局测试覆盖工具条放在选区上方和下方。

独立 Debug 夹具 `EADFFC4D3252F739C81B18B63D3A455A5A0C2D998A6DDACFCC22F136BB40F69B` 在 100%／125% 屏，从自由手绘、多边形和多窗口分别悬停、移开并确认夹具所属画布仍拥有焦点。六轮提示均位于工具条外。另在两屏的自由手绘中用空格隐藏工具条，等待中的旧提示没有出现，恢复后新悬停可以正常显示。

双屏各从上述三种模式直接用主工具条减选并保存 PNG。六份输出均保留冻结画面及透明孔洞，每种模式的双屏成品逐 RGBA 一致。原始遮挡、复测坐标、窗口状态和成品分别见 `target/screenshot-isolated-app/selection-hover-baseline-metrics.log`、`selection-hover-fixed.log`、`selection-dock-retirement.log` 和 `selection-dock-actions-fixed/`。原生框选宿主受捕获排除保护，提示间距使用真实提示窗口的矩形及已通过命中测试验证的控件布局测量。界面布局另用 Slint 预览核对。

在三种模式各追加双屏加选后减选的保存验证。最终尺寸分别为 400×230、400×230、401×231，同一模式两个 DPI 逐 RGBA 一致。首轮 Debug 手绘密集注入的加选少了一侧轮廓，保留原 PNG 及 `selection-dock-both-actions.log`。Release 构建结束后，用同一 Debug 夹具和密集轨迹在 100% 屏复测仍未保留整侧，见 `selection-dock-fast-idle.log` 和对应 PNG。跨屏像素一致的复测用在角点停留的手绘夹具，证据见 `selection-dock-both-actions-paced/` 和 `selection-dock-both-pixels.log`。高速丢点仍待归因。

26 项选区和提示专项测试、严格 Clippy、格式检查及 Slint 编译通过。

Windows Release 已链接，SHA256 为 `9AF8F06505D4E6501809A5AE3125FC8961F5B3B6ACCEE2810528A67CB00534EC`。默认可执行文件仍由运行中的实例持有，链接产物另存为 `target/screenshot-isolated-app/lexift-release-selection-hover.exe`。双屏鼠标操作与 PNG 输出由独立 Debug 夹具验证。

### 快速手绘加选的边缘绘制

用同一条密集轨迹分别记录 Windows 移动历史和画布收到的坐标。100% 屏的一个复现中，脚本发出的 57 个坐标均已到达系统位置，最新一批移动历史含全部 56 个按下后移动点。画布实际获得 36 个坐标，缺少开头 21 个移动点。另在 125% 屏复现因轮廓不完整而未能扩大成品。跳过重复前台激活的对照仍然丢点，未保留这项试验修改。见 `target/screenshot-isolated-app/selection-dock-history-probe/`、`selection-dock-motion-probe/` 和 `selection-dock-focus-candidate/`。

软件渲染器按每个 Path 的物理视口分配并绘制覆盖缓冲。旧边缘反馈为各透明度档使用全屏视口。现在按当前遮罩与显示器相交的整数像素范围限制视口，保留相同的透明度和路径规则。带负原点、跨裁切边且有部分覆盖率的测试，在 100%／125% 下对照旧全屏绘制，两屏软件渲染快照逐 RGBA 一致。

使用独立 Debug 夹具 `A90F630A5341357051FBB4EECF98265B7B0F065E468805884F46797B54A56FBB` 重跑同一密集轨迹。100%／125% 屏均输出 400×230。普通注入成品、逐点投递对照及修复前逐点投递的成品一共六份 PNG，逐 RGBA 一致。双屏另回归从自由手绘、多边形和多窗口工具条依次加选、减选、保存和悬停。首批鼠标消息的排队年龄，在 100% 屏失败的对照轮次测到 1844ms，在本轮对应的通过样本为 16ms。这是单轮队列时间，未用于推断端到端延迟或 P95。详见 `selection-dock-edge-bounds/`、`selection-dock-edge-reference/`、`selection-dock-edge-regression/` 与 `bounded-edge-pixel-compare.log`。

另将脚本的点间等待从 13ms 改为 4ms，双屏 PNG 仍与逐点投递对照逐 RGBA 一致。这里的等待是测试脚本的请求值。证据见 `selection-dock-edge-4ms/` 和 `bounded-edge-4ms-compare.log`。

128 项相关 UI 回归、严格 Clippy、格式检查、Slint 编译和局部布局预览通过。Windows Release 已链接，SHA256 为 `DC213F8BDB27E6F2988A333BE850B86DD8718ABDA27B300A4C178667DC5335F0`。默认路径仍由运行中的实例占用，链接产物另存为 `target/screenshot-isolated-app/lexift-release-edge-bounds.exe`。本次双屏鼠标操作、像素与队列时延证据来自独立 Debug 夹具。

### 长截图直接保存后的窗口交接

在 125% 屏用正在运行的 PixPin 3.6.6.0 和合成滚动源执行 Ctrl+S。保存预览出现后原范围、控制条和拼接预览已退出可见窗口列表。保存预览拥有前台时按 Escape 后，采集界面没有重新出现，剪贴板序列保持原样。此前 Lexift 100% 屏对照在同一阶段重新显示原控制条、拼接预览及范围，剩余采集会话挡住了紧接着的截图快捷键。见 `target/screenshot-isolated-app/reference-long-save-close/` 及 `lexift-long-save-confirmed-baseline.log`。参考探针未改动 PixPin 设置，初轮保留了通用窗口标题和范围误判导致的定位失败。

从长截图控制条直接保存时，保存预览接管已冻结的合成图。预览就绪后销毁采集窗口，关闭预览结束本次截图。文件夹选择取消和可重试的文件写入错误仍在同一预览内处理。预览准备失败或快速保存取消可继续使用冻结长图。单独进入长图编辑器后保存，仍沿用原编辑生命周期。

在 100%／125% 屏用独立 Debug 夹具 `49EC616215C1922C4A7720A35AC4ECDC46A565D42C7586891835832F23D33624` 完成六轮实测。两屏 Ctrl+S 后原工具条 HWND 销毁，Escape 结束保存并恢复合成源的焦点，下一次截图可以立即开始。两屏各取消一次原生文件夹选择后，仍能从同一预览选择目录并保存。两份 416×441 PNG 与独立冻结参考逐 RGBA 一致。另在两屏激活另一个合成窗口后，关闭后台保存预览，前台仍归该窗口。所有轮次剪贴板序列保持原样。见 `lexift-long-save-handoff.log`、`lexift-long-save-publish/`、`lexift-long-save-external.log`。

82 项 Core 截图和长截图回归、52 项 UI 回归、7 项 App 长截图回归、严格 Clippy 及格式检查通过。Core 测试区分采集中直接保存、预览准备失败和独立编辑器保存。

另在双屏用 E 进入独立长图编辑器，点击工具条的保存图标，按 Escape 关闭预览，两屏都保留了原编辑器 HWND。初轮键盘探针未打开保存预览，使用实际保存按钮复测。见 `lexift-long-editor-save-close-focused.log` 和 `lexift-long-editor-save-click.log`。

Windows Release 已链接，SHA256 为 `4EE4004795EDB49432DBD82FDD86AFB34316D9C449F55400B7E6DC5F2698CFDE`。默认路径由运行中的实例占用，新链接产物另存为 `target/screenshot-isolated-app/lexift-release-long-save-handoff.exe`。双屏原生操作使用独立 Debug 夹具。

### 独立长图编辑器的保存交接

在 PixPin 3.6.6.0 的 125% 屏实测，经 E 进入独立长图编辑器后，Ctrl+S 未打开预览，点击保存图标则打开。预览期间原编辑器和工具条不可见，Escape 后两者以原 HWND 和位置恢复。此前 Lexift 在预览期间仍显示两者。补测 100% 屏，PixPin 预览留在编辑器所在的副屏，原 Lexift 跳到主屏。对照见 `target/screenshot-isolated-app/reference-long-editor-save-click/`、`reference-long-editor-100-placement-repeat/` 和 `lexift-long-editor-save-click/`。

保存预览使用独立长图编辑器所在屏幕的工作区。确认显示后，Lexift 暂时隐藏仍属于该会话的长图编辑器和工具条。关闭预览时恢复原实例，预览仍持有前台时把焦点交回编辑器。继续保留预览时，包括取消文件夹选择或可重试的写入错误，原编辑器仍隐藏。保存成功销毁原窗口。

Windows 100%／125% 原生验证使用独立 Debug 夹具，SHA256 为 `099E036B1989DF7D7FA2D5EFF2C5BDE6E6A3348F8B746E32C89215C41D6F1588`。两屏均用真实保存图标打开预览，验证两个原 HWND 暂时不可见。Escape 后窗口在原位置恢复，编辑器取得焦点；从外部窗口关闭预览也恢复原 HWND，但保持外部前台。首轮外部关闭脚本在第二屏继续操作时，原编辑器依规则仍存活，直接启动新截图超时；第二屏改用独立夹具进程补测。证据见 `lexift-long-editor-save-restored/`、`lexift-long-editor-save-restored-external/` 和 `lexift-long-editor-save-restored-external-125/`。

两屏还分别取消一次原生文件夹选择，再从同一预览成功保存。两份 416×441 PNG 与冻结参考图逐 RGBA 一致，发布成功后原编辑器和工具条 HWND 已销毁。第一次保存夹具在等待文件夹对话框时超时，保留于 `lexift-long-editor-save-restored-publish/`，该样本的超时原因未确认。通过证据见 `lexift-long-editor-save-publish-geometry/` 和 `lexift-long-editor-save-publish-125/`。

52 项相关 UI 回归、Slint 编译、格式及严格 Clippy 通过。当前这项编辑器交接的原生记录来自独立 Debug 构建。

双屏同时回归长截图控制条直接保存。Ctrl+S 打开预览后采集窗口退役，Escape 回到合成源窗口。见 `lexift-direct-long-save-after-editor-change/`。

同屏定位修复后的 Debug 夹具 SHA256 为 `1DFB0133C69A4FC587E07FCC256268ADB433F48713B035E484EA6EC05B5DA832`。双屏以实际 HWND 的所属显示器验证保存预览和独立编辑器同屏，Escape 和外部关闭均恢复原位置。文件夹准备时立即发送 Escape 的探针曾超时，保留 `lexift-long-editor-save-monitor-publish-*/` 的失败样本。改用真实原生取消按钮后，两屏均取消、重新选目录并成功发布 416×441 PNG，与参考逐 RGBA 一致。见 `lexift-long-editor-save-monitor/`、`lexift-long-editor-save-monitor-external-*/` 和 `lexift-long-editor-save-monitor-native-cancel-*/`。未增加产品固定等待。54 项相关 UI 回归、Slint 编译、格式及严格 Clippy 通过。

100% 副屏补测参考实现的采集中 Ctrl+S，保存预览同样留在控制条所在屏幕。Lexift 也改用其所属控制条确定工作区。独立 Debug 夹具 `6BB3133DB456A1E18ACCD808195A9CB52D064501FBFE4F03CE5EA56539257A82` 在两屏通过 HWND 所属显示器检查。预览显示后原采集界面退出，Escape 返回合成源窗口。证据见 `reference-long-direct-100-placement/` 和 `lexift-direct-long-save-same-screen/`。

同一构建复测独立编辑器的 Escape 恢复。两屏分别验证从独立编辑器和采集中直接保存的原生目录取消、重试和发布，四份 416×441 PNG 与冻结参考逐 RGBA 一致。见 `lexift-editor-long-save-same-screen-final/`、`lexift-editor-long-save-same-screen-final-publish-*/` 和 `lexift-direct-long-save-same-screen-publish-*/`。

最终代码通过 65 项 Core 截图回归、25 项 App 截图回归、54 项 UI 回归、Slint 编译、格式和 UI 严格 Clippy。Windows Release 已完成链接，SHA256 为 `B1DB140D559C94D23541CC2D0FDFFD99855C5F0C538A63E2583246BEA5A9095E`。默认路径由运行中的 Lexift 占用，链接产物另存为 `target/screenshot-isolated-app/lexift-release-long-save-same-screen.exe`。本轮双屏原生验证使用独立 Debug 夹具。

### 绘制中直接保存

在 PixPin 3.6.6.0 的原有进程中，100%／125% 双屏实测画箭头时保持左键按下，Ctrl+S 已打开保存预览。125% 屏无已确认标注的 181×131 PNG 与冻结参考逐 RGB 一致。双屏先完成一支箭头，再持笔按 Ctrl+S 保存，两份实际 PNG 的变化范围均为 (30,29)–(132,97)，只覆盖已确认箭头。首轮副屏文件夹定位得到被 Qt 放大的 UI Automation 坐标，用 HWND 命中校验实际物理坐标后通过。见 `target/screenshot-interaction-rework/pixpin-rectangle-keys-held-annotation-save-*/`。

旧 Lexift 100%／125% 屏在同一操作中忽略 Ctrl+S。现沿用 Ctrl+C 的成品规则，处理这两种按键时立即撤销正在拖动的绘制草稿，再投递原有输出流程。保存预览接受后，晚到的左键释放不会提交那一笔。测试同时覆盖原位复制及已落点的多段线。118 项 UI 回归、严格 Clippy、Slint 编译和格式检查通过。

独立 Debug 夹具 `7A23066D5E77723BE8DB1D87FEAEB403D7D2B068332275E42095A64CC6DEDDB6` 在 100%／125% 屏分别验证矩形空文档、带已确认箭头的矩形、多边形、自由手绘、多窗口。共十份真实 PNG。两份空文档逐 RGBA 匹配冻结参考，其余八份逐 RGBA 匹配各自只绘制第一支箭头再普通保存的对照。十轮均检查保存预览就绪时左键仍按下，且剪贴板序列保持原样。见 `target/screenshot-isolated-app/held-save-final-*/`、`held-save-mode-final-*/` 和对应基线。

双屏追加用例在左键继续按住时按 Escape 关闭保存预览，之后松手并启动下一次截图。新框选宿主出现，原输出及剪贴板保持原样。见 `held-save-cancel-before-mouseup-*/`。

另把 Ctrl+S 按下和左键松开放入同一批原生事件。两屏实际保存的 PNG 与各自仅包含已确认箭头的对照逐 RGBA 一致。首轮脚本复用了不同的 ctypes 输入声明，导致写文件名时自测报错，修正参数声明的还原后重跑通过。见 `held-save-batched-release-final-*/`。

Windows Release 已完成链接，SHA256 为 `B342F7C5CE46C4B4EB58FD913878C8DCD544D1D4F63C6BF77E90AFAF67B815A6`。原默认路径由运行中的实例占用，新产物另存为 `target/screenshot-isolated-app/lexift-release-held-annotation-save.exe`。本节双屏原生验证来自独立 Debug 夹具。

### 绘制中直接贴图

PixPin 3.6.6.0 在 100%／125% 屏均于左键松开前响应 Ctrl+T。贴图保留已完成的箭头和当前正在画的箭头。125% 屏的抓取结果与先松手再贴图得到的实际图像逐 RGB 一致，另实测画笔、圆角矩形和 2px 的可见箭头。保存产物的对照只含此前已确认的箭头。证据见 `target/screenshot-interaction-rework/pixpin-rectangle-keys-held-annotation-pin-*/`。

早期对照用合成窗口占用剪贴板。一次释放锁后，参考程序仍重试并写入了合成图，覆盖原剪贴板内容。原值未备份，Windows 剪贴板历史关闭。后续参考探针等待所属写入退役再释放锁，Lexift 独立夹具的验证读取贴图窗口像素，保留剪贴板序列。

旧 Lexift 100% 屏忽略持笔 Ctrl+T。现按键时接受最后显示的箭头、画笔、矩形或椭圆草稿，并退役原拖动。晚到的移动和松手均不再编辑该笔画。原位复制、保存、多段线落点及忙碌屏蔽通过 UI 回归。包括两条新增用例在内，120 项 UI 回归、严格 Clippy、Slint 编译和格式检查通过。

独立 Debug 夹具 `4615A60514B180B103430F0C8A9DE9BA6AAACDAF0A4349EE7CE6F13AEEF41522` 在 100%／125% 两屏验证矩形、多边形、自由手绘及多窗口。八组持笔贴图的原生窗口采样与同屏正常松手后贴图逐 RGB 一致。每轮确认左键仍按下、移动指针后贴图位置不变及剪贴板序列不变。两屏另用 2px 箭头验证低于普通拖动确认门槛的可见草稿。100% 屏的普通贴图也出现已存在的显示缩放，本轮小箭头以同一屏的空白贴图为参考，按 HWND 的内容尺寸定位。异形首次脚本错误地等待模式提示成为前台，复测按所属 HWND 关闭可见提示。证据见 `target/screenshot-isolated-app/held-pin-native-rgb-comparison.json`、`held-pin-tiny-window-scale-*/`。

Windows Release 已完成链接，SHA256 为 `A6F25D1B32B76A2DC94F5B413E03D3731A34889E60FE04DB75997C0B86DF43B4`。默认路径由运行中的 Lexift 占用，产物另存为 `target/screenshot-isolated-app/lexift-release-held-annotation-pin.exe`。本节原生操作来自独立 Debug 夹具。

### 贴图首帧和跨屏的物理倍率

在 100% 副屏，旧版以矩形截图的 361×231 像素生成贴图时，内容窗首帧只有 286×183。125% 主屏同一夹具保持 361×231。初步修复首帧后又测出，未曾手动缩放的 100% 贴图移至 125% 屏时，内容窗扩大为 624×399。原始窗口矩形与 DPI 分别见 `target/screenshot-isolated-app/pin-physical-old-ready/` 和 `pin-physical-staged-cross/`。

准备期间保留所属成品的物理尺寸和内容位置，工作区适应从这份几何计算。在首帧前登记适应结果的物理倍率，随后的 DPI 交接据此恢复内容尺寸，边框继续按目标屏幕 DPI 计算。复用原窗口准备、资源预算和焦点规则。

独立 Debug 夹具 `FAF88FEC18C527FEEED85475F887EC36B04880355E6CDB99DA6F8DDCB890D399` 在 100%／125% 屏分别创建矩形、多边形、自由手绘、多窗口贴图，再用真实鼠标拖至另一块屏幕。八条路径按新贴图 HWND 验证首个可见尺寸及跨屏结果。矩形和多窗口为 361×231，多边形和自由手绘为 360×230。两屏的矩形内容逐 RGB 匹配冻结参考，异形按内部不透明区域逐像素核对。屏幕间移动前后尺寸一致，剪贴板序列保持原样。首轮探针曾把另一屏的旧 HWND 当成新实例，后改用本轮新建 HWND；拖动探针的局部变量遮蔽过夹具进程句柄，核对并关闭该夹具后重跑。见 `pin-physical-cross-confirmed-*/` 和 `pin-physical-dpi-comparison.json`。

140 项相关 UI 回归、严格 Clippy、Slint 编译和格式检查通过。新增用例模拟准备阶段窗口临时缩成 302×199，验证就绪后恢复请求的物理内容尺寸及外框。

Windows Release 完成链接，SHA256 为 `F53E62B8F542B7556E6BA37B4892E03884220F07CC4E18F58E116A7886D29BC6`。默认路径由运行中的 Lexift 占用，新链接的产物另存为 `target/screenshot-isolated-app/lexift-release-pin-physical-dpi.exe`。本节原生验证使用独立 Debug 夹具。

### 贴图的边缘位置与小尺寸

PixPin 3.6.6.0 在 100%／125% 两屏保留距左边缘或上边缘 2px 的选区内容位置，阴影允许越过边界。两屏的 5×7 和 9×11 选区均先显示尺寸警告，选择继续后保持原物理位置、尺寸及 RGB 像素。对照保存在 `target/screenshot-interaction-rework/pixpin-rectangle-keys-pin-geometry-*-probe2/` 和 `pixpin-rectangle-keys-pin-geometry-small-confirmed-*/`。

两屏的 23×80 和 80×23 均提示，24×80 和 80×24 均直接贴图，确认边界使用物理像素。点击警告的取消按钮后未创建贴图，再把指针移入原夹具时已无确认选区。警告带「记住我的选择，不再询问」，取证过程中未勾选，未验证其跨重启行为。证据见 `target/screenshot-interaction-rework/pixpin-rectangle-keys-pin-initial-threshold-*/` 和 `pixpin-rectangle-keys-pin-initial-small-cancel-move-*/`。

旧 Lexift 把边缘选区向内移动 14px 或 16px，并把 5px 或 9px 宽的小选区放大至 32px 或 40px。现在截图贴图以冻结成品的物理矩形定位，工作区约束作用于图片内容，容许阴影越边。小选区按原像素显示，过大的内容继续遵守原工作区和缓冲限制。尺寸警告在下文单独接入和验证。

独立 Debug 夹具 `F7FB15F4C1F0970EC199CC2FA3B837EAC3E4F2C3BBD5F715140873C759B8241E` 在双屏完成八轮原生验证。左边缘、上边缘、5×7 和 9×11 的内容矩形均与选区相同，实际画面逐 RGB 匹配冻结参考，剪贴板序列始终不变。前后证据分别在 `target/screenshot-isolated-app/pin-initial-before-*/` 和 `pin-initial-after-*/`。140 项 UI 回归、Slint 编译、严格 Clippy 及格式检查通过。

同一夹具另做八轮矩形、折线、自由手绘和多窗口贴图。两屏均检查首个可见内容尺寸，再用鼠标拖到另一屏复测尺寸和内容像素。证据见 `target/screenshot-isolated-app/pin-initial-regression-*/`。

Windows Release 完成链接，SHA256 为 `595D53AC55F46AC1627891703D5306081FB20F5EA2118F8557E17AEA7B4A07ED`。运行中的实例占用默认路径，Cargo 无法覆盖，产物另存为 `target/screenshot-isolated-app/lexift-release-pin-initial-edge.exe`。上述双屏原生结果来自独立 Debug 夹具。

### 小尺寸截图贴图确认

PixPin 3.6.6.0 的尺寸警告在两屏按 Enter 均直接创建 9×11 原尺寸贴图。鼠标取消后再移动指针，两屏的取样区已回到合成桌面，可见窗口列表没有截图画布。证据见 `target/screenshot-interaction-rework/pixpin-rectangle-keys-pin-initial-small-enter-*/` 和 `pixpin-rectangle-keys-pin-initial-small-cancel-move-*/`。参考程序的「记住我的选择」未勾选。

两屏按 Escape 都关闭警告且没有生成贴图。警告获得焦点时，Ctrl+W 保持窗口打开。第一次探针在副屏冻结宿主尚未接管坐标时提前拖动，按指针命中的窗口归属等待就绪后通过。原始取证见 `target/screenshot-interaction-rework/pixpin-rectangle-keys-pin-initial-key*-*/`。

Lexift 在 Core 按物理尺寸判断，矩形与遮罩输出在同一确认环节冻结请求。短边不足 24px 时，点击继续或 Enter 才创建贴图；取消、关闭或 Escape 结束本次截图。确认窗口沿用辅助窗口和捕获排除策略，只在原截图仍拥有前台时接管焦点。选择继续时可保存「不再询问」，后续请求只读取已成功保存的设置。十二语言文案与配置旧版本往返通过编译和检查。

Core 测试覆盖 23／24px 分界、重复输出、过期决策、冻结请求身份及取消退役。Windows 原生脚本读取真实 HWND、DPI、捕获排除和剪贴板序列。首轮脚本以 UI Automation 查按钮，没有读取到独立夹具的可访问树；随后按 Slint 检查过的按钮几何定位，并核对实际鼠标命中的窗口。证据留在 `target/screenshot-isolated-app/pin-size-warning-native-*/` 与 `pin-size-warning-final-*/`。

带标题关闭按钮的最终独立 Debug 夹具 SHA256 为 `CB0FCD1D3DFA977607779FA434E699712A75C859561377EA4BFD9BF9441DEF1F`。100%／125% 屏均复测关闭按钮、Enter、多边形、手绘和 24px 不提示。按 Ctrl+W 后警告保留；继续后的矩形 RGB 和异形内部采样逐像素匹配冻结参考，关闭无贴图或剪贴板写入。一次进程内在 100% 屏勾选后继续，在 125% 屏直接贴图。配置磁盘往返由 Config 测试覆盖。双屏 9×11 的 Ctrl+S 对照均直接打开保存预览，无贴图警告，分别见 `pin-size-warning-title-save/` 和 `target/screenshot-interaction-rework/pixpin-rectangle-keys-pin-initial-small-save-*/`。释放后的 HWND 与截图退役记录见 `target/screenshot-isolated-app/pin-size-warning-title-*/`。

475 项 Core、29 项 Config、136 项相关 UI 回归通过。最终确认窗口通过 Slint 1.19.1 编译与布局检查，Core／Config／UI／App 严格 Clippy 和格式检查通过。双屏原生验证使用独立 Debug 夹具。

最终 Windows Release 已链接，SHA256 为 `C616824F8ACF24C95B51BDFD7136A0E950D33487F8D3A304F47B477EC193B2FA`。默认路径被运行中的 Lexift 占用，Cargo 未能覆盖该路径，链接产物另存为 `target/screenshot-isolated-app/lexift-release-pin-size-close.exe`。

### 高频手绘与实时遮罩

在当前独立 Windows 夹具上，从真实异形工具条加选、减选再保存。双屏按 4ms 和 1ms 的请求间隔注入，相同模式的 400×230 PNG 逐 RGBA 一致。换用 72 个点的凹形首笔，在 100% 屏中一次 1ms 注入先于完整反馈呈现，成品尺寸仍为 355×220，边缘有 1,312 个 Alpha 与慢速对照不同。等两屏反馈实际呈现后复测，同一轨迹在 100%／125% 的快慢成品逐 RGBA 一致。证据见 `target/screenshot-isolated-app/selection-dock-current-fast-*/`、`freehand-nonconvex-current-*/` 和 `freehand-nonconvex-ready-*/`。

去掉脚本逐点延迟后，72 点在约 9ms 内送入，Windows 移动历史只保留时间戳相同的 64 点。Lexift 的该组 100% 屏未得到可确认轮廓；PixPin 3.6.6.0 在两屏也未打开保存预览。参考程序在实际约 122–124ms 的 1ms 注入中均打开了保存预览。此对照只观察窗口，没有写文件或剪贴板。原始结果见 `target/screenshot-interaction-rework/pixpin-rapid-freehand-*/`。

实时遮罩在每块显示器上只为受影响像素的包围盒绘制带孔路径，外围以四块互不重叠的矩形变暗。空选区只绘制统一底色。已确认遮罩、点列、路径算法和导出继续使用原有数据。在实际 Slint 软件渲染器上验证空遮罩、1×1、屏外遮罩及越过显示器边缘的多块遮罩，100%／125% 两屏逐 RGB 匹配原全屏路径。

仅收紧遮罩绘制范围的中间夹具 `12703367614B5256B635E29EB39AA58FCA44FC6B27AABDC680F4375554C0C180` 做了双屏各三轮凹形首笔对照。六份成品中五份逐 RGBA 相同，100% 屏第三份仍有 234 个不同 Alpha，位于首段附近。保留差异及原始事件时间于 `freehand-nonconvex-bounded-rapid-3/` 和 `freehand-nonconvex-bounded-comparison.json`。另发现一个旧界面测试仍把尺寸标签算作可操作控件，依照当前一排工具条和只读尺寸重新校验命中范围。

框选阶段的编辑器纹理预热现在只在空闲的普通矩形模式运行。切换模式、绘制或拖动时跳过尚未开始的预热，实际进入标注后再沿用隐藏准备。异形选区自己的尺寸、提示和反馈继续由当前画布绘制。

只调整预热的夹具在十轮中七份成品逐 RGBA 匹配慢速对照，另外三份差异仍只在 100% 屏。进一步把自动键盘焦点放到所有宿主真实呈现完整反馈之后，保留前台身份校验和主动点击入口，避免把快捷键交给仍在初始化的画布。由原宿主继续持有前台时，按下鼠标不再重复调用原生激活。中间焦点夹具十轮中的九份逐像素通过，100% 屏第三轮仍有 853 个不同 Alpha。两屏普通矩形箭头保存、按 R 立即进入上次区域、三种异形的真实加减及 PNG 保存均通过。证据见 `freehand-nonconvex-ready-final-comparison.json`、`freehand-nonconvex-activation-final-comparison.json`、`selection-dock-activation-final/` 和 `rectangle-activation-final/`。

独立重放同一组坐标，分别省略前十二点中的各种子集，再比较完整的 78,100 个 Alpha。所有已保存的异常图都能逐字节匹配省略最初 2、6、8 或 9 个连续采样点的结果。其余像素和已接纳点的平滑算法保持一致。合成曲线、匹配表和命中样本见 `target/screenshot-isolated-app/freehand-omission-model.rs`、`freehand-omission-matches.json` 和 `freehand-omission-model/`。

纯 Win32 夹具绕开 Slint，以相同轨迹采集鼠标按下、移动和松开消息及其移动历史。空闲时两屏都可以按现有规则恢复完整轨迹。在按下回调受控暂停 100ms 的对照中，第一批记录不再包含按下位置，按现有规则重放分别省略开头 9 点（100%）和 8 点（125%），与实际成品的已知差异一致。100ms 用于夹具制造队列阻塞，应用运行时无需等待。见 `native-first-motion-*/` 和 `analyze-native-first-motion.py`。

最终独立 Debug 夹具 `698FFDDCE67B82D6075FF2F60B5E95416FE83D02F9EF1610F427C10170CC75FE` 在并行编译条件下做了压力复测。十份凹形 PNG 中六份一致，四份仍有上述开头采样差异。真实工具条的加减／保存和普通矩形的箭头／R 在两屏均通过。压力证据保存在 `freehand-nonconvex-foreground-final-comparison.json`，不用于推断空闲时的复现频率。122 项 UI 回归、Slint 编译、UI／App 严格 Clippy 及格式检查通过。

Windows Release 完成链接，SHA256 为 `F915EBBF8CAE9B29AEB301384A919713EC905476FFA29D26E8574601CA5FD864`。默认路径被运行中的实例占用，Cargo 无法覆盖，新产物另存为 `target/screenshot-isolated-app/lexift-release-live-mask.exe`。原生测试使用上面的独立 Debug 夹具。

所有编译退出后，用同一最终夹具在 100%／125% 各重跑五轮 1ms 凹形首笔。十张 355×220 PNG 均与慢速对照逐 RGBA 一致。原始数据见 `freehand-nonconvex-idle-final-*/` 和 `freehand-nonconvex-idle-final-comparison.json`。并行编译造成窗口线程积压时仍观察到起笔丢点，压力限制保留。

#### 实时描边与重复激活

Windows 鼠标历史仅保留 64 个坐标。继续减少持笔期间的窗口线程工作。原生指针桥在目标窗口已同时拥有前台和键盘焦点时跳过重复激活，首次主动点击及从另一窗口返回仍走原有激活流程。[Windows 鼠标历史契约](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmousemovepointsex)

自由手绘的实时描边按轨迹在每块显示器上的包围盒绘制，并保留线接头与抗锯齿边距。原本的全屏路径会因线宽而再次缩放，沿用该缩放会使局部描边偏离鼠标轨迹。现在实时自由手绘使用原坐标比例。已确认的轮廓、遮罩和 PNG 成品沿用原有计算。用 Slint 软件渲染比较原比例全屏路径与局部路径，100%／125% 两档覆盖尖角、跨显示边缘、屏外轨迹，实际 RGB 逐像素一致。[Slint 路径坐标及比例](https://docs.slint.dev/latest/docs/slint/reference/elements/path/)

- 隔离 Debug 原生回归覆盖两块屏幕的多窗口、多边形和手绘，添加标注再减选后的六张 PNG 均与上一轮对照逐像素一致。矩形截图两屏均通过 `R` 重用和 361×231 PNG 核验。手绘过程中按 Escape 或右键取消的四次测试中，后续松手没有恢复已丢弃的轨迹。原生夹具核对了剪贴板序号不变。
- 每屏三轮、72 个采样点的单屏手绘输入，脚本逐点请求间隔 1ms，后台同时编译 Rust。六张 355×220 PNG 均与同一图形的慢速输入 RGBA 相同。编译负载调度并未固定，结果不能换算为前后成功率差值。原始对照保存在 `target/screenshot-isolated-app/freehand-nonconvex-outline-load-comparison.json`。
- 编译结束后的独立 Debug 夹具空闲复测中，六张单屏图有两张匹配慢速对照，三张有 853 个不同的 Alpha 像素，一张仅输出 92×16。此批结果保留在 `target/screenshot-isolated-app/freehand-nonconvex-outline-idle-comparison.json`，高频采样仍有实际失败。
- 另新增跨 100%／125% 接缝的连续双向笔画。快慢输入均输出 331×224，内部不透明像素均匹配冻结桌面，透明像素 RGBA 为零。快速输入在编译期间和空闲时分别有 1,224 和 317 个边缘 Alpha 不同。用同一物理点列按两块屏幕重放，慢速结果匹配完整 84 点，异常分别逐像素匹配省略最初 14 点和 10 点。证据见 `freehand-outline-seam-position-final/`、`freehand-outline-seam-idle-1/` 和 `model-freehand-seam.rs`。脚本第一版错误地用未过滤轨迹的包围盒断言成品尺寸，已改为关联冻结桌面像素与实际输出边缘，原始失败仍保留。
- UI 123 项通过。Platform 窗口输入相关测试 30 项通过，一项既有忽略。Slint 检查、格式、差异空白检查及 UI／Platform／App 严格 Clippy 通过。

Windows Release 链接产物的 SHA256 为 `947E37C5454BE7B11E27FE2F16A702CA1075F6874EB23CF5CAF36E895E1141A3`。运行中的 Lexift 锁住默认路径，Cargo 无法执行最终覆盖，已将同次链接产物保存为 `target/screenshot-isolated-app/lexift-release-live-outline-final.exe`。前述 Debug 原生夹具的 SHA256 为 `C7CCBAC0E5AEA69F4B54526DF76F4AE570ECA4FE00BFF35E48503B98AA2A33E9`。

以相同源码另构建隔离 Release 夹具，SHA256 为 `A7BCA3CDE334DACBB13C22AA1CBA22F6BAF57914100D473BD3A293B77049D502`。空闲时两屏各三次单屏快速手绘，六张 PNG 均与慢速对照逐 RGBA 一致。跨屏从左或从右起笔各做一次快慢配对，两个方向均逐 RGBA 一致。该跨屏矩阵两组快慢输入的首 500ms 原生消息队列最大等待均为 16ms。证据见 `freehand-nonconvex-outline-release-comparison.json` 和 `freehand-outline-seam-release-{a,b}/`。此矩阵使用合成源和空闲桌面，Release 并行编译压力及其他布局未在本次测量。

同一隔离 Release 通过双屏自由手绘、多边形和多窗口的「框选 → 图标工具条 → 箭头标注 → 减选 → 保存」六条路径。手绘和多边形均为 360×230，多窗口为 361×231，成品均逐 RGBA 匹配同输入的 `isolated-png-physical-units/` 对照。六次保存预览窗口的捕获排除值均为 17，剪贴板序号保持原样。证据见 `selection-dock-outline-release-final/`。

双屏另做六次在框选工具条直接加选、减选并保存，三种模式各自的双屏 PNG 逐 RGBA 相同。六次提示均在单排工具条外，加减按钮仍位于工具条，实际写出的孔洞为零 RGBA。早先 Debug 样本与本轮成品在手绘新增区域的边缘有 566 个 Alpha 像素差异。改用本轮同一脚本在 Debug 双屏复测手绘加减，得到的两张 PNG 均逐 RGBA 匹配 Release，因此不将早先样本差异归因于构建配置。证据见 `selection-dock-both-outline-release-final/` 和 `selection-dock-both-outline-debug-exact/`。

### 截图模式选择器的四张卡片

用隔离 Release 实测 `Ctrl+Shift+Tab`。逆向第一项为多窗口，指针移到多边形卡片时有悬停反馈，单击选中多边形，松开 Ctrl 后才进入多边形。调整前的原生画面中，四张卡片被标签的自然宽度挤成不同宽度，英文矩形显示为 `Rec…`，其他名称也被截断。基线画面保存在 `target/screenshot-isolated-app/mode-picker-reverse-release-2/96-picker/`。

模式选择器改为四张等宽卡片，标题使用对应语言的短名称。保留完整的无障碍名称、正反向顺序和鼠标确认规则。窄视口为标签换行预留高度，常规标注工具条仍居于原位。

Slint 软件渲染覆盖十二种语言、浅深主题、720／420 逻辑像素画布以及 100%／125% DPI。48 份截图检查了标签和换行，192 次组件点击检查了四个中心点均选择相应模式，以及四张卡片的高亮宽度一致。首次像素断言把图标覆盖的高亮像素减去了，改用高亮横向跨度后通过。证据见 `target/screenshot-isolated-app/mode-picker-renders/cards-all-locales.png`。Slint MCP 1.19.1 和仓库的 Slint 1.19.0 编译均通过。

Windows 隔离 Release `E7A0339EC065672FEB43B40499328F64A3442D81595A2490473A57868AFC4A33` 在 100%／125% 双屏通过反向选择多窗口、悬停并点击多边形、松开 Ctrl 确认、右键闭合和真实保存。两张 360×230 PNG 均与各自改前样本逐 RGBA 一致，剪贴板序号未变。首次新版脚本把探针放进了图标区，移到卡片顶部后复测通过。辅助技术读取在隔离环境未取得可用的 UIA 卡片树，完整名称保留于组件接线，原生验收使用真实输入和实际画面。启动中的常规实例锁住了 Cargo 默认输出路径，链接产物另存为 `target/screenshot-isolated-app/lexift-fixture-release-mode-picker.exe`。原生证据见 `mode-picker-reverse-{baseline,release-final,release-verified}/`。六项 UI 专项、严格 UI Clippy、格式检查和差异空白检查通过。

### 保持截图模式提示的原生模态输入

补查一条此前未测的输入顺序。打开「保持截图模式」提示后，先点击背后仍可见的保存预览，再按两次 Escape。PixPin 3.6.6.0 的提示仍持有前台，第一次 Escape 只关闭提示，第二次关闭预览并恢复原应用。改前 Lexift 在点击后让预览获得前台，预览本身屏蔽 Escape，于是提示和预览均未关闭。两次探查使用自有合成图，原始窗口状态记录见 `target/screenshot-isolated-app/save-mode-modal-pixpin/` 和 `save-mode-modal-base-polygon/96-polygon/focus.json`。

提示就绪后禁用所属保存预览的原生输入。确认、取消或退役时，先恢复同一个窗口实例的输入，再按现有前台身份规则交回焦点。独立于保存预览的模式提示沿用原交互。[Win32 模态父窗口的输入规则](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enablewindow)

隔离 Debug `31C4B95DFD13D308185FEA57AE443804B206548218878F5CD119591F8E9BCF68` 在 100%／125% 双屏分别实测自由手绘、多边形和多窗口。六轮均确认原框选 HWND 已销毁、保存预览在提示期间禁用、点击预览时提示仍持有前台、第一次 Escape 恢复预览输入、第二次 Escape 恢复原应用。双屏各一次将实际前台切到另一个合成源窗口，再向后台的提示与预览发送 `WM_CLOSE`，均保持该前台 HWND。两屏另实际打开原生目录窗口并保存 360×230 多边形 PNG，RGBA 与改前逐像素一致。所有用例剪贴板序号未变化。证据见 `save-mode-modal-fixed/`、`save-mode-modal-fixed-external/` 和 `mode-picker-modal-publish/`。

UI、Platform、App 严格 Clippy、格式和差异空白检查通过。正式 Windows Release 链接产物 SHA256 为 `2365BBA0B8EA540DE0DDD06903B00AF50174313E501B1829C6242072A63AA3D1`。运行中的 Lexift 占用默认路径，链接产物已另存为 `target/screenshot-isolated-app/lexift-release-modal-parent.exe`。窗口与像素的原生测试使用前述隔离夹具。

### 确认异形选区后的方向键

用合成纯色窗口在 100%／125% 屏测量同行的选区左右边缘和物理指针坐标。PixPin 3.6.6.0 对自由手绘、多边形及多窗口选区各测两次独立右方向键，均让两边右移 1px，宽度和指针位置不变。Ctrl／Shift 加右方向键只改变多窗口矩形右边，在手绘和多边形样本中不变。早期 125% 采样被放大镜覆盖，复测将指针移出采样位置。快速连续输入的总移动量与慢速单按不同，本轮未归因其计时规则。旧版 Lexift 的相同探针没有移动确认轮廓。原始记录见 `target/screenshot-isolated-app/shape-keys-pixpin-unit/` 和 `shape-keys-lexift/`。

确认后使用普通方向键移动当前轮廓，物理坐标与鼠标整体移动共用 Core 逻辑。Core 从当前确认范围依次执行按键事件，保留透明孔洞、边缘覆盖率和冻结底图。多窗口的矩形选区沿用 Ctrl 扩张、Shift 收缩对应边，显示器间隙保持透明。多窗口不规则遮罩的修饰键行为缺少参考，保持当前遮罩；普通方向键可移动它。选区移出原屏后，工具条交由仍包含选区的屏幕显示。绘制和加减草稿仍拥有自己的输入。

隔离 Debug 夹具 `E067EFD5278DCB477F612562525265163636B7D04C51DEE3F472213E18C94AA2` 两屏均跑通三种选区的上下左右、连续按键及 Ctrl／Shift。多窗口矩形 Ctrl＋右扩张 12 个物理像素，Shift＋右收回 12 个，左边不动。六次真实保存的 PNG 与各自未移动样本的 Alpha 逐像素一致，不透明采样匹配平移后的冻结源。一次跨屏用例从 125% 屏开始，以 40 次按键移至 100% 屏，23×132 PNG 取到相邻屏的冻结像素。剪贴板序号保持原样。首轮连续键探针读取了仍在追赶积压输入的旧画面，进一步等待实际呈现后，三种模式双屏每 12 次按键均平移 12px。证据见 `shape-keys-lexift-{fixed,final}/`、`shape-keyboard-save-{baseline,fixed}/`、`shape-keyboard-seam-fixed/`。

Core 截图相关 113 项测试通过。严格 Core／UI／App Clippy、Slint 编译、格式和差异空白检查通过。本轮覆盖框选画布的已确认选区。异形标注编辑中的方向键及参考程序的快速重复加速规则未在本轮对照。

另一次跨屏复测使用鼠标点击迁到 100% 屏上的保存按钮。确认命中相邻屏原生宿主，并再次得到同一 23×132 PNG。证据见 `shape-keyboard-seam-toolbar/`。

正式 Windows Release 链接产物 SHA256 为 `50064691B28433E6FFA29D660859927C2DB46B56ED5A014989E46274AFC06E85`。运行中实例占用默认输出文件，链接产物另存为 `target/screenshot-isolated-app/lexift-release-shape-keys.exe`。原生测试运行于隔离 Debug 夹具。

### 标注后的异形选区微调

PixPin 3.6.6.0 在 100% 屏实测自由手绘、多边形及多窗口。绘制并选中箭头时，方向键移动箭头，选区边缘不变。退出箭头工具后，按五次右方向键，两边均右移 5px，原屏幕坐标下的标注与底图逐 RGB 保持一致。探查使用合成窗口，未写剪贴板。见 `target/screenshot-isolated-app/shape-annotated-keys-pixpin{,-polygon,-windows}/`。旧版 Lexift 的手绘标注样本按 5 次右键和 3 次下键后，实际 PNG 与无按键样本逐 RGBA 相同，说明选区未移动。见 `shape-annotated-keys-{before,baseline}/`。

在标注编辑器的鼠标模式下按普通方向键，走现有选区移动的后台准备与安装流程。准备期间只保留一个累积目标。上一份范围确认后再准备累积位置，准备失败则丢弃该目标，保留最后一次已经安装的画面。箭头工具和其他绘图手势不会触发这个选区动作。

隔离 Debug 夹具 `1C7DF9EE4C9DDE28F25F055E23E1F6340A51D77E748F0D0D7F2CBFA90B489F01` 在 100%／125% 屏分别验证自由手绘、多边形和多窗口。先画箭头再回到鼠标模式，按五次右键、三次下键，实际写出六张 PNG。尺寸和完整 Alpha 匹配未移动样本，按 5×3 偏移对齐后的内部图块逐字节一致，确认既有箭头未随选区移动。两屏另对自由手绘以脚本每次按下或松开间隔 1ms 注入八键，分别完成六次和五次准备，最终 PNG 与同屏慢按结果逐 RGBA 一致。剪贴板序号全程保持原样。证据见 `shape-annotated-keys-fixed/` 和 `shape-annotated-keys-burst/`。

Core 截图回归 114 项通过，新测试覆盖目标合并、旧请求及准备失败。Core／UI／App 严格 Clippy、Slint 编译、格式检查与差异空白检查通过。本轮验证的是鼠标模式移动选区；参考中箭头工具激活时移动所选对象的行为单独记录。

改动前另在双屏保留已选中的箭头工具，按相同方向键后保存。两张手绘 PNG 都与各自未按键基线逐 RGBA 相同，确认当时尚未接入对象方向键移动。原始成品见 `target/screenshot-isolated-app/shape-annotated-keys-active-gap/`，修复及复测见下节。

Windows Release 已链接。运行中的 Lexift 占用默认路径，Cargo 的最终覆盖失败，同次链接产物另存为 `target/screenshot-isolated-app/lexift-release-annotated-mask-keys.exe`，SHA256 为 `F4C8F2F15B2CE2F0676F84E7A057D3EA850A43D02007B00F8E699C17C2E7B162`。本轮双屏像素验证使用上述隔离 Debug 夹具。

### 已选标注的方向键与撤销

继续用 PixPin 3.6.6.0 在 100% 屏核对多边形截图。选中刚绘制的箭头，按五次右键，选区两边不变，箭头右移。Ctrl+Z 一步撤销箭头，Ctrl+Y 恢复已经移动的箭头。另绘制两支箭头，撤销第二支，重新选中并移动第一支，现有重做仍可恢复第二支，并将第一支还原到该历史状态中的位置。原始像素和测量见 `target/screenshot-isolated-app/shape-object-keys-reference-{redo-y,branch}/`。

另分别按住 Ctrl、Shift、Ctrl＋Shift 后五次按右键，PixPin 每组都让箭头右移 5px，选区保持原位。见 `target/screenshot-isolated-app/shape-object-keys-reference-modifiers/`。

Lexift 的截图画布及工具条复用既有方向键入口。绘制工具中方向键移动选中的可编辑对象，Ctrl／Shift 不改变步长或选区。正在绘制、拖动、输入或使用模态窗口时不接纳。Core 移动当前对象几何和它的擦除覆盖，保留历史快照和对象 ID。鼠标模式继续使用原有选区移动规则。

隔离 Debug `B6FE4D93A664AB1870B36F834AE4A9565757A331116466F0C27928ABC230213A` 在 100%／125% 屏分别通过自由手绘、多边形、多窗口保存，共六张实际 PNG。五次右键、三次下键后，982 个箭头实色像素全部移动到预期位置。尺寸和完整 Alpha 与改前基线一致，背景采样与原选区一致。双屏另各保存一张撤销及重做后的多边形截图，撤销后无箭头像素，重做后的两张 PNG 与同屏移动结果逐 RGBA 一致。剪贴板序号保持原样。原生证据见 `target/screenshot-isolated-app/shape-object-keys-{fixed,undo,redo}/`。

多边形画布在两块屏上各有 886 个可见的箭头实色像素，移动前后逐位置对齐。固定时点取图的首两次探查读到了新反馈安装之前的冻结底图，保留原始记录。复测以画布像素已经呈现为通过条件，证据见 `target/screenshot-isolated-app/shape-object-keys-presented-confirmed/`。Core 标注回归 60 项、UI 截图键盘回归 19 项通过，严格 Clippy、Slint 编译、格式和差异空白检查通过。

更新后的隔离 Debug `E9CBC57C0E8ABFE340B5230319E0B696EB2EAD48C38AEF91A69781B4EDDE88C4` 在双屏用 Ctrl＋右四次、Shift＋下三次、Ctrl＋Shift＋右一次，验证画布移动和实际保存。两张成品均与同屏普通方向键移动 5×3px 的 PNG 逐 RGBA 一致。证据见 `target/screenshot-isolated-app/shape-object-keys-modifiers-confirmed/`。

同一夹具在双屏复测自由手绘和多窗口的普通方向键，四张 PNG 与上一构建的对应结果逐 RGBA 一致。六种屏幕及模式组合的差异像素均在箭头所在区域。见 `shape-object-keys-final-plain/` 与 `shape-object-keys-pixel-report.json`。

鼠标模式还有一处单独确认的差异。PixPin 在多窗口矩形画完箭头后回到鼠标模式，Ctrl＋右五次将选区右边界扩大 5px，Shift＋右五次收回，箭头所在区域像素不变。自由手绘的相同组合键不改变选区。改动前 Lexift 在 100%／125% 屏做多窗口矩形的扩张探针，实际 PNG 均为 361×231，逐 RGBA 等于未按键样本。证据见 `annotated-mask-mouse-reference-modifiers-{windows,freehand}/` 与 `annotated-mask-mouse-modifier-gap/`，实现和复测见下节。

最终 Windows Release 链接产物已另存为 `target/screenshot-isolated-app/lexift-release-object-modifiers.exe`，SHA256 为 `CAD6AEFB3032ECFBCFBDA9DC3C93364BE39E0613111238197E28FD0CC72C006B`。运行中的 Lexift 占用默认路径，Cargo 的最终覆盖失败。实际窗口与像素验证使用上述隔离 Debug。

### 标注后在鼠标模式调整多窗口矩形边缘

接续上述鼠标模式基线。在 PixPin 3.6.6.0 多窗口矩形中，先画箭头再切回鼠标模式，Ctrl＋右五次使右边界从 851 移到 856，左边界为 650。Shift＋右五次恢复边界，箭头所在区域的桌面像素全程一致。Lexift 改前两屏的实际 PNG 都保持 361×231。

标注宿主复用多窗口框选的全矩形覆盖校验和半开边扩缩规则。Core 根据冻结时的显示器布局更新边缘遮罩，并在候选准备期间合并一个最新键盘目标。App 继续从同一份冻结底图准备所需像素。候选失败保留最后确认画面。多边形、自由手绘及含孔的窗口选区继续保留自身遮罩。

在 100%／125% 屏运行隔离 Debug `BE41F3E311A97F38257AC7169607B2DE95C0DD80A1EC88A9012FEC88F4007628`。Ctrl＋右五次，两张实际 PNG 从 361×231 增至 366×231。旧范围逐 RGBA 匹配未扩张样本，新增五列匹配冻结底图。每次按下或松开间隔请求为 1ms 的快速测试中，Ctrl＋右五次接 Shift＋右五次，两屏各安装五个候选，最终成品逐 RGBA 恢复原尺寸。证据见 `target/screenshot-isolated-app/annotated-mask-mouse-resize-{fixed,burst}/`。

同一构建在双屏保存自由手绘、多边形及已减选出孔洞的多窗口选区各两张，核对 Ctrl＋右后原 RGBA、孔洞和箭头位置。六张成品与各自基线逐像素一致。十次保存的剪贴板序号保持原样。证据见 `target/screenshot-isolated-app/annotated-mask-mouse-resize-{contours,hole}/`。Core 截图回归 115 项、UI 截图键盘回归 19 项通过。Core／UI／App 严格 Clippy、Slint 编译和格式检查通过。跨显示器间隙由 Core 夹具核对，本轮双屏原生保存均在各自单屏内。

双屏另复测三种异形选区标注后的普通方向键平移。五次右键、三次下键后的六张实际 PNG 与先前同样操作的样本逐 RGBA 一致。证据见 `target/screenshot-isolated-app/annotated-mask-mouse-resize-plain-regression/`。

最终 Windows Release 链接产物另存为 `target/screenshot-isolated-app/lexift-release-annotated-mask-resize.exe`，SHA256 为 `DD53CF821186AA67201057D74572D925A007113646EC1D84AE5A47603E17DD0B`。运行中的 Lexift 占用默认路径，Cargo 的最终覆盖失败。双屏原生像素验证使用前述隔离 Debug 构建。

### 多窗口矩形滚轮扩缩

PixPin 3.6.6.0 在 100% 屏实测，标注前和画完箭头切回鼠标模式后，指针位于矩形内或外，向上滚动一档都使横向边界由 650–851 变为 649–852，向下还原。箭头区域维持原屏幕像素。自由手绘、多边形的相同滚轮输入不改变选区。原始边界读数见 `target/screenshot-isolated-app/shape-wheel-reference-*/` 和 `shape-wheel-before-annotation-reference-windows/`。

125% 屏在标注前也测得每条边移动 1 个物理像素。框外向上滚一档，横向由 650–851 变为 649–852，纵向由 400–541 变为 399–542。在框内再滚一档继续逐边移动，反向一档恢复上一尺寸。证据见 `shape-wheel-before-annotation-reference-125-windows/`。

选中箭头工具时，PixPin 滚轮保持选区边界，改变已选箭头的笔宽。独立记录的实色像素数由 249 增至 381，后续新截图沿用变化后的笔宽。探查结束恢复了参考程序的箭头预设，重新绘制后实色像素数再次为 249。该工具内行为与鼠标模式的选区扩缩分别验证，后续实现见下节。

改动前 Lexift 运行同一合成夹具，在标注后回到鼠标模式、框外滚一档所得实际 PNG 仍为 361×231，见 `window-mask-wheel-baseline/`。实现复用普通矩形的中心缩放计算。确认画布沿用 Core 的矩形覆盖约束，标注画布沿用已准备遮罩的版本交接。两处都按逻辑滚轮单位累计分档，再按物理像素调整边界。

隔离 Debug `CFC8732B07EAD33F9F2C608247208D6265AFFCEA9667FDD7C67DDDD3FE3FFBFA` 在 100%／125% 双屏实测。确认矩形后在框外发送两次半档，成品为 363×233，逐 RGBA 匹配冻结画面。画箭头后回到鼠标模式，在框外滚一档得到同一尺寸，原区域及箭头和未调整样本逐像素一致，新增四边匹配冻结底图。框内两次半档后反向一档，两屏实际 PNG 均恢复 361×231，与原样本逐 RGBA 一致。证据见 `window-mask-wheel-before-annotation/`、`window-mask-wheel-annotated-verified/`、`window-mask-wheel-restored/`。

同一构建在双屏复测自由手绘和多边形，鼠标模式下滚轮后的四张 PNG 与各自不滚动的基线逐 RGBA 一致。在上述十次有效保存中，剪贴板序号保持原样。实测选区位于各自单屏内。证据见 `window-mask-wheel-contours/`。

最初脚本清理时将窗口进程变量写成了参考图像，首张 PNG 的像素核验已通过，修正清理后重跑。随后副屏已经扩大到 363×233，但原区域在冻结时被 PixPin 的置顶窗口遮挡。原生命中查得该窗口属于 PixPin。将合成源移到无遮挡位置，启动前校验桌面像素实际匹配后重跑。副屏原结果保留在 `window-mask-wheel-annotated-final/`，遮挡定位见 `window-mask-wheel-source-probe/`。

Core 截图回归 115 项、UI 截图键盘 19 项、UI 框选回归 23 项通过。严格 Core／UI／App Clippy、Slint 编译和格式检查通过。Windows Release 链接产物另存为 `target/screenshot-isolated-app/lexift-release-window-wheel.exe`，SHA256 为 `B61AC3BDBFB3A932667FBFBFB11297273FBC161E1C3A54EF294B98C74C2AC119`。运行中的 Lexift 占用默认路径，Cargo 最终覆盖失败。双屏像素行为用前述隔离 Debug 构建实测。

### 选中箭头后的滚轮笔宽

PixPin 3.6.6.0 单档原生对照，箭头选中后在框内滚动，实色像素数从 249 变为 381，选区边界保持 650–851。撤销恢复原来的箭头，重做恢复加宽版本。滚轮改在框外时，多窗口矩形扩张一圈，箭头不变。右键清除箭头选择之后在框内滚轮，旧箭头像素保持，下一支箭头沿用加宽笔宽。证据见 `target/screenshot-isolated-app/shape-arrow-wheel-{single,history,default}-reference/`。

两次短间隔输入和三次连续输入的撤销结果有另一种表现。参考单次撤销分别移除箭头，重做恢复最后笔宽。当前未把这用作滚轮的分组规则。探查结束将参考工具的宽度恢复到 249 个实色像素的初始状态，见 `shape-arrow-wheel-{burst,settled}-reference/` 和相应预设核对。

Lexift 将框内滚轮交给箭头的既有参数事务。按物理单位步进，保留当前对象的端点和其他参数，已选对象可在同一标注历史中撤销和重做。只有默认参数变化时不新增文档历史。箭头笔宽作为当前进程的静态截图预设保留。多窗口矩形的框外滚轮继续通过选区遮罩事务扩缩。

隔离 Debug `DD6F5AA48E6047F0FC86723B9027D951326DD73C7D770D26F901E2F288641E89` 在双屏对照实际画布和 PNG。多窗口矩形的箭杆覆盖从 4.00 到约 5.00 物理像素，选区均为 361×231。最初用实色像素数量作画布通过条件，遗漏了新增的部分覆盖边缘而超时，改用同一列的覆盖率复验。证据见 `arrow-wheel-presented-coverage-{96,120}/`。

实际保存另验证多窗口箭头在 100% 屏返回原宽度、125% 屏重做后逐 RGBA 匹配加宽结果，以及 100% 屏关闭后重开截图继续沿用新笔宽。125% 屏在多窗口矩形外滚动，成品扩张为 363×233，原区域逐 RGBA 一致。100% 自由手绘先调默认再画箭头，125% 多边形调节已选箭头，均测得约 1.00 物理像素的箭杆增量。证据见 `target/screenshot-isolated-app/arrow-wheel-native-*/`。

当时在相邻滚轮输入间隔约 0.8 秒的探查中，观察到三档之后撤销一步回到两档时的覆盖率。Lexift 旧实现中，三档滚轮再撤销一次的实际 PNG 与滚两档的成品逐 RGBA 相同。证据见 `shape-arrow-wheel-spaced-reference/` 和 `arrow-wheel-spaced-{two,undo}/`。以下补验使用从鼠标松手和发出原生输入起计时的夹具，重新确定分组边界。

Core 标注测试 60 项、UI 截图键盘 20 项、UI 参数和面板 19 项通过。Slint 编译、严格 UI／App Clippy、格式和差异空白检查通过。Windows Release 链接产物另存为 `target/screenshot-isolated-app/lexift-release-arrow-wheel.exe`，SHA256 为 `09EC000B49891A43AE984F3C5B5A336D063DE462FC0889738943C7AD603BE15A`。运行中的 Lexift 占用默认路径，Cargo 的最终覆盖失败。双屏实测使用前述隔离 Debug 构建。

### 箭头滚轮的输入节流和撤销分组

PixPin 3.6.6.0 在 100% 屏的合成夹具上，画完箭头后 0.55–0.95 秒输入一档滚轮，撤销会移除箭头，重做恢复调整后的笔宽。间隔 1.00 或 1.30 秒时，撤销仅恢复原笔宽。延长绘制过程后仍从松手开始计时。首档已单独成组时，两档相隔 50–950ms 的样本均被接纳并共用一步撤销；35ms 和 43ms 的第二档被忽略，1000ms 的两档分别撤销。单个 60 或 240 单位的原生滚轮输入均只改变 1 个物理像素。探查后重新核对原预设已恢复到 249 个实色像素。原始证据位于 `target/screenshot-isolated-app/` 下的 `shape-arrow-wheel-timed-*/`、`shape-arrow-wheel-boundary-*/`、`shape-arrow-wheel-gap-*/` 和 `shape-arrow-wheel-packet-*/`。

Lexift 按每次已接纳输入的方向变化一个物理像素，同一目标忽略 50ms 内的后续输入。相邻调节间隔不到一秒时延续同一事务。创建后不到一秒开始调节时，由 Core 核对相邻历史只创建了该箭头且当前事务只修改其笔宽，通过后沿用创建步骤；期间插入其他编辑则保留独立撤销。其他参数控件保留自身分组。

100%／125% 双屏的隔离 Debug 原生复测各通过七轮。使用多窗口矩形标注的同一 361×231 合成夹具，经实际保存对话框取得 PNG。画完约 0.60 秒调宽后，撤销的成品逐 RGBA 等于未标注底图，重做恢复加宽的箭头。晚调的两个输入相隔约 0.65 秒时，一次撤销恢复原笔宽；间隔约 1.12 秒时，一次撤销保留首档。相隔约 26ms 的两次输入及单次 60／240 单位输入均只加宽一档。剪贴板序列始终不变。证据见 `target/screenshot-isolated-app/arrow-wheel-timing-native-*/`，隔离构建 SHA256 为 `A6ED91DDC500F64FAE464FB1BB6B0906797525524708A5BFD77BB02FD4ADBC01`。

Core 标注 61 项、UI 截图键盘 20 项、UI 参数事务 3 项、UI 参数与面板 19 项通过。Slint 编译、Core／UI／App 严格 Clippy、格式和差异空白检查通过。本轮双屏原生计时覆盖多窗口矩形，其他异形模式沿用同一参数事务，未重复执行计时矩阵。

Windows Release 已生成新的链接产物。运行中的 Lexift 占用默认可执行文件，Cargo 最后的路径替换返回 Windows 错误 5。将本次链接结果另存为 `target/screenshot-isolated-app/lexift-release-arrow-wheel-timing.exe`，SHA256 为 `3DAB77D65D25F8E22925AFF0544F10201366F8FA4623934ADBDB9D9EEB9F9724`。上述双屏操作使用隔离 Debug 构建。

### 矩形选区的滚轮输入和框外调整

PixPin 3.6.6.0 在 100% 屏的普通矩形和多窗口矩形使用同一规则。指针停在框外或框内，单次 60 或 240 单位的滚轮输入都只移动四边各 1 个物理像素。约 26ms 或 41ms 间隔的第二次输入被忽略，约 51ms、61ms 和 151ms 间隔均接纳两次输入。单次反向 240 输入只收回一圈。画完箭头且保持选中工具，框外滚动仍调整边缘，箭头所在区域逐 RGB 一致。折线和手绘的相同输入不移动轮廓。证据见 `target/screenshot-isolated-app/shape-selection-wheel-reference-*/`、`shape-selection-wheel-boundary-*/` 和 `shape-selection-wheel-annotated-*/` 的逐步画面及原生边界读数。

Lexift 改前的多窗口矩形为 361×231，框外发一个半档后仍为原尺寸。框内发双档或间隔约 25ms 的两次整档后均变为 365×235，按参考规则应为 363×233。普通矩形在宿主已就绪时发框外半档，仍保存为 361×231。改前 PNG 位于 `region-wheel-baseline-windows-*-96/` 和 `region-wheel-baseline-rectangle-half-out-96-ready/`。普通矩形的前三次脚本在画布交接完成前发出快捷键，未产生有效输出，已保留日志。修改后只使用每次有效输入的方向，并以 50ms 间隔限制快速重复。普通矩形的输入扩展至框外冻结画布。在箭头工具中，框内继续调整笔宽，框外调整选区。在多窗口模式中，标注前后仍使用同一确认遮罩和版本交接。

第一版在 100% 屏普通矩形通过六轮，但多窗口矩形的快速连滚仍得到 365×235。该轮日志中，两次截图事件的处理时刻相隔约 75ms。两次原生输入请求本来相隔约 25ms，处理第一档时的同步画面更新拉长了回调间隔。保留首轮 PNG 及日志于 `region-wheel-native-windows-burst-96/`。将 Windows 已入队的滚轮消息时间随现有指针桥转发，预确认多窗口画布以该时间区分两次输入。时间计数回绕有独立单元测试。普通框选候选切换、其他菜单和图片浏览的滚轮缩放均不从该时间推导步数。

最终隔离 Debug 在 100%／125% 屏共通过 16 轮原生保存，覆盖多窗口各六轮和普通矩形各两轮。初始 361×231，半档、双档和约 26ms 的快速连滚为 363×233，约 150ms 的两档为 365×235，反向双档为 359×229。各次与独立冻结底图逐 RGBA 对照；带箭头的四张成品在原区域逐 RGBA 保持一致，外扩四边逐 RGBA 匹配底图。最终版双屏再从多窗口框选进入标注，减选后发出框外半档，两张实际 PNG 的透明孔洞、箭头和原范围均逐 RGBA 匹配旧对照。用第一版隔离构建核对折线和手绘的八张实际 PNG，四组滚动和未滚动对照逐 RGBA 一致。所有上述脚本的剪贴板序号保持原样。样本见 `region-wheel-timed-*/`、`region-wheel-subtraction-final/`、`region-wheel-contour-*/` 和 `region-wheel-evidence-pixels.json`。最终隔离构建 SHA256 为 `F3A91C3534E1C89731334D0FFE331D0E8E720446076318D69D0FB8EC2A9627C8`。

最终 UI 滚轮输入 2 项、截图键盘 20 项、框选 23 项、Platform 滚轮 DPI 1 项通过。UI／App／Platform 严格 Clippy、Slint 编译、格式及空白差异检查通过。

参考程序另验证多窗口减选后的选区。孔洞像素由 `(51,85,119)` 变为遮罩后的 `(27,45,63)`，滚轮在框外和框内均未改变选区或孔洞。首次两轮点击的是旧布局坐标，未形成孔洞。根据实际按钮画面定位后完成对照，证据见 `shape-selection-wheel-subtraction-reference-verified/`，首次未命中产物也保留在同前缀目录。

最终构建在双屏补测更靠近间隔阈值的四轮原生保存。约 40ms 的两次输入均仅扩一圈，约 66ms 的两次输入均扩两圈。实际 PNG 逐 RGBA 匹配各自冻结底图，剪贴板序号保持原样。证据见 `region-wheel-boundary-windows-*/`。

Windows Release 完成本次链接。默认可执行文件由正在运行的 Lexift 占用，Cargo 最终替换返回 Windows 错误 5。新产物另存为 `target/screenshot-isolated-app/lexift-release-region-wheel-native-time.exe`，SHA256 为 `D7C3899C12A9A5C0209F83961A68C03E2588BB0A03DEF461CE9177C596BE35BD`。本轮双屏原生保存实测使用隔离 Debug，既有应用进程未重启。

### 拖动确认选区时直接保存

PixPin 3.6.6.0 在 100% 屏分别拖动确认后的普通矩形、多窗口矩形、多边形和自由手绘选区。鼠标左键保持按下，按 Ctrl+S 已出现保存预览。多窗口、多边形和手绘另在画完箭头并返回鼠标模式后重复，同样在松手前打开预览。该组以原生窗口和左键状态为判据，剪贴板序号保持原样。参考截图见 `target/screenshot-isolated-app/shape-selection-move-save-reference-*/` 和 `shape-selection-move-save-annotated-reference-*/`。改前 Lexift 在 100% 屏的普通矩形、多窗口确认画布和多边形标注画布均未打开预览，保留 `held-selection-save-old-*/` 的画面及日志。

确认画布上，Ctrl+S 将正在拖动的异形选区位移和保存一起交给 Core，按所属会话及模式版本核对，并禁止迟到的左键松开再次应用位移。标注画布在已准备的范围交接成功后再请求保存，沿用原本移动中复制的准备链路。普通矩形在按键时确认当前范围，再按一般保存流程冻结底图和标注。已有标注保持原物理位置。

最终隔离 Debug 在 100%／125% 屏各通过七条按住左键的原生保存路径，包含普通矩形和三种异形在框选或标注画布中的移动。先移动 43×29 个物理像素，按 Ctrl+S 后确认左键仍按下，再移动指针、松手并保存。十四张实际 PNG 与同屏同模式的先松手再保存成品逐 RGBA 一致。矩形另与独立冻结底图相应范围逐 RGBA 一致。标注成品和未画箭头的同范围相比，仅箭头所在区域的 RGB 有变化，Alpha 一致。100% 屏另将按键后的移动和松手紧接发送，五条竞争路径的 PNG 逐 RGBA 等于同屏基线，覆盖普通矩形、多窗口及多边形。剪贴板序号保持原样。证据见 `held-selection-save-*/` 和 `held-selection-save-pixels.json`。隔离构建 SHA256 为 `6394BFE51F0365EE15C705162F7AB1EC33C1B709ADEE3E5E9BA44D9ACAD7F619`。

Core 截图 115 项、UI 键盘 20 项、框选 23 项通过，覆盖旧会话、过期模式版本和重复输出的拦截。Core／UI／App 严格 Clippy、Slint 编译、格式和空白差异检查通过。

另单独对照多窗口确认画布的框外拖边。在 100% 屏，参考的新范围覆盖原框外探针点，按 Ctrl+S 后在松手前出现预览。Lexift 本轮构建同样显示扩张草稿，三个新增点匹配冻结底图，但在松手前未打开预览。该路径与从选区内部拖动有独立输入状态，证据见 `shape-selection-outer-save-reference-windows/` 和 `held-selection-outer-save-gap-windows-96/`。

Windows Release 完成本次链接，默认可执行文件因运行中的 Lexift 被占用，Cargo 最后的路径替换返回 Windows 错误 5。链接产物另存为 `target/screenshot-isolated-app/lexift-release-held-selection-save.exe`，SHA256 为 `DC555A07D0783E42764447ADCF87011600D7436461D06BB87611AF9F3F554E27`。双屏像素及输入测试使用隔离 Debug，既有进程未重启。

### 多窗口框外拖边时直接保存

PixPin 3.6.6.0 在 100% 屏从外侧拖动多窗口矩形，原框外像素由遮罩色变为冻结底图色。随后按 Ctrl+S，左键仍按下时出现保存预览。补测带孔洞的选区时，保存预览显示原外接尺寸 201×141，且保留孔洞。截图见 `target/screenshot-isolated-app/shape-selection-outer-save-reference-windows/` 和 `shape-selection-outer-hole-save-presented-reference-windows/`。

Lexift 复用框外松手的物理几何计算，Ctrl+S 将按键时的位置及保存请求一次交给 Core。Core 校验会话、模式版本、原范围和屏幕覆盖，再冻结成品。带孔洞时保存可见遮罩，普通松手仍还原为外接矩形。过期拖动、无有效覆盖及重复结束事件不能重新提交或误存上一范围。初次试验构建达成边缘和角点保存，但实际 PNG 的孔洞被补齐。该构建及 PNG 保留于 `held-edge-save-hole-96/`，后续按参考画面调整了遮罩交接。

最终隔离 Debug 在 100%／125% 屏各完成五次按住左键保存及一次松手后保存。向右扩张成品为 448×231，右上角为 448×277，越过对边折返为 25×231，左侧向内收缩为 298×231。带孔洞的两组 361×231 成品各有 8,217 个零 RGBA 像素，松手后同范围保存为完整不透明矩形。100% 屏另做两次把移鼠和松手紧跟在按键之后的竞争测试。十四张 PNG 均按独立冻结图和预期遮罩逐 RGBA 一致，剪贴板序号保持原样。见 `held-edge-save-final-*/` 和 `held-edge-save-final-pixels.json`。隔离构建 SHA256 为 `E7CEB424BE811BAEC9C2305864DED4DD1A24EFD4B608049C0352123B6388C3C0`。

Core 截图 115 项、UI 框选 23 项、UI 截图键盘 20 项通过。Core 夹具覆盖过期版本、旧范围、异屏间隙和带孔遮罩。Core／UI／App 严格 Clippy、Slint 编译、格式和差异空白检查通过。

同一最终构建另在双屏各保存一次已画箭头的多窗口选区。框外扩张后在松手前打开预览，448×231 的原选区逐 RGBA 等于已标注基线，新列逐 RGBA 等于冻结底图。证据见 `held-edge-save-final-annotated-right-*/`。

Windows Release 已链接。运行中的 Lexift 持有默认路径，Cargo 的最终替换得到 Windows 错误 5。新产物另存为 `target/screenshot-isolated-app/lexift-release-held-edge-save.exe`，SHA256 为 `F366740B8228BDEC8628CB638A9178C4AC8C90A5AD57E415FE65E9CDBE65CF4C`。双屏保存使用隔离 Debug，原有应用进程继续运行。

### 拖动确认选区时直接复制和贴图

PixPin 3.6.6.0 在 100% 屏的原生对照覆盖普通矩形、多窗口、多边形、自由手绘的选区移动。按住左键按 Ctrl+C，原截图在松手前退役。按 Ctrl+T，原截图退役并显示相应位置的新贴图。画完箭头返回鼠标模式的三种异形截图、从多窗口矩形框外拖边也复现贴图。多窗口带孔洞的贴图保留孔洞，用合成源窗口隐藏后的实际画面核对透明区域。参考测试用合成窗口持有系统剪贴板，剪贴板序号保持原样，复制路径只核对截图退役。证据见 `target/screenshot-isolated-app/shape-selection-{body,outer}-*reference*/`。

改前 Lexift 在多窗口框外 Ctrl+C、移动多边形 Ctrl+T、带标注多窗口框外 Ctrl+T、移动普通矩形 Ctrl+T 四条原生路径均保持原截图，没有贴图，证据见 `held-selection-output-baseline-*/`。现在确认画布复用保存时的按键快照请求，普通矩形和标注画布提交当前范围后共用复制、保存及贴图。继续按住或随后松手不再修改已提交的范围。

最终隔离 Debug 在 100%／125% 屏各跑十组复制与贴图，涵盖四种模式的整体移动、多窗口框外扩张、带标注移动和带孔洞状态。二十组的绝对物理范围与预乘 RGBA 逐字节相同，均匹配已确认的保存基线。四次把移动和松手紧跟在按键之后的竞争测试得到同一像素。贴图均在源截图的相应位置显示，测试隐藏合成源窗口后核对了实际呈现像素。带孔洞的输出保有 8,217 个全透明像素，双屏贴图可见孔洞。测试通过隔离假剪贴板读取送入写入接口的像素，贴图夹具启用「贴图并复制」以观察同一份成品。系统剪贴板序号保持原样。证据见 `held-selection-output-verified-*/` 和 `held-selection-output-verified-summary.json`。隔离构建 SHA256 为 `767AB95034E52BD00E0AB08FEF933FD0821E0C355577CDBC3F8AC018B32EACD4`。

首轮多边形比对直接拿预乘字节与 PNG 直通 Alpha 字节比较，出现边缘差异。按照 PNG 编码的相反换算恢复预乘颜色后，原失败夹具的字节差异为零；最终矩阵以统一像素格式重跑。另在 125% 屏重测带孔洞的框外 Ctrl+S，真实保存 PNG 逐 RGBA 匹配预期，见 `held-selection-copy-pin-save-regression-120/`。Core 截图 115 项、UI 框选 23 项、UI 截图键盘 22 项通过。严格 Clippy、Slint 编译、格式及差异空白检查通过。

Windows Release 已链接。运行中的 Lexift 持有默认路径，Cargo 的最终替换得到 Windows 错误 5。新产物另存为 `target/screenshot-isolated-app/lexift-release-held-output.exe`，SHA256 为 `8CCB235F1E29A8B7C007DA723F32B72DBAAA092028B5CD22309060CEE876937C`。双屏实测使用隔离 Debug，原有应用进程继续运行。

### 左键按住时按 Enter

PixPin 3.6.6.0 的 100% 屏原生对照覆盖四种已确认选区、画完箭头后回到鼠标模式的三种异形选区，以及多窗口框外拖边。八组均在左键松开前结束截图。普通矩形和多窗口首次拖框同样结束截图，自由手绘首次拖动仍可继续。箭头尚在绘制时也观测到截图结束。参考实验由合成源窗口持有剪贴板，因此此处的箭头实验仅能确定退出时机，无法判断复制成品是否包含本次箭头。见 `target/screenshot-isolated-app/shape-selection-held-enter-reference-*/`、`shape-selection-enter-initial-reference-*/` 和 `shape-selection-enter-annotation-drawing-reference/`。

Lexift 的 Enter 复制复用按键时确认范围的链路。首次矩形和多窗口拖框直接使用冻结像素，无需建立编辑器。Core 在首次普通矩形复制成功后记下本次选区，供下一次框选按 R 复用。多窗口仍保留上一条 R 记录。首次矩形复制沿用已启用的自动截图边框／阴影效果。绘制中的多边形仍可用 Enter 闭合，自由手绘仍由松手确认。

隔离 Debug 在 100%／125% 各完成十组复制。四组首次拖框直接进入输出，其余覆盖已确认的四种选区移动、已有标注的异形选区和多窗口框外扩张。全部校验输出的物理坐标、尺寸及预乘 RGBA。另有两组在按键后立即移鼠和松手，确认仍使用按键时的范围。双屏各补测首次自由手绘及多边形长按 Enter，均保留截图，下一次按键才复制确认选区。证据见 `held-enter-final-*/` 和 `held-enter-draft-*/`，测试读回隔离剪贴板接口的像素，系统剪贴板序号不变。隔离构建 SHA256 为 `C6B317885491537A72BABCAEE56BAC9631895F63CEA5E2774E569BC4DB496CFB`。

两屏还分别在首次矩形 Enter 复制后启动下一次截图，真按 R 进入编辑并复制，两个输出与原画面的物理范围及预乘 RGBA 逐字节一致。两屏各模拟普通矩形和多窗口写入失败，确认左键仍按住时已回到框选，剪贴板接口未发布成品。重新拖框后复制得到预期像素。见 `held-enter-reuse-*/` 与 `held-enter-retry-*/`。首轮连续复用基线测试进程时，第二个合成窗口未取得前台，后续逐用例启动隔离进程，原失败夹具保留于 `held-enter-baseline-confirmed-96/`。

PixPin 在 125% 屏的首次拖框表现与 100% 一致。待完成多段线只有一个或已有三个落点时，按 Enter 均退役截图。由于对照实验锁定了剪贴板，仍需取得成品以确认多段线跟随指针的预览段及当前箭头草稿如何处理。证据见 `shape-selection-enter-initial-reference-125-*/` 和 `shape-selection-enter-polyline-reference-window-*/`。17 条 PixPin 对照和 32 条 Lexift 结果汇总于 `held-enter-verification.json`。

Core 截图 116 项、App 截图 28 项、UI 键盘 23 项和框选 23 项通过。Core／UI／App 严格 Clippy、Slint 编译、格式和差异空白检查通过。Windows Release 已链接，Cargo 最终替换默认产物时遇到运行实例持有的文件锁。另存的新产物为 `target/screenshot-isolated-app/lexift-release-held-enter.exe`，SHA256 为 `0CBE660F9868A5044B41EB12FF2A2C5D4B56197C73ABD4C109515C4DE041983D`。双屏输入和像素验证使用隔离 Debug。

### 箭头及多段线草稿中的 Enter 复制

在 125% 屏使用 PixPin 3.6.6.0 的自动保存，将合成窗口的截取成品写成 PNG，同时由夹具持有剪贴板锁。五对 Enter／Ctrl+C 输出逐 RGBA 一致，均为 181×131。单落点及仅持笔箭头的成品等于冻结底图。三落点结果包含已确认线段，共改变 1,042 个像素，跟随指针的末段未入图。画完第一支箭头后持笔画第二支，在第二支未松手时复制与仅画第一支箭头后的成品一致，共改变 481 个像素。自动保存已恢复关闭，原剪贴板序号保持原样。证据见 `target/screenshot-isolated-app/shape-selection-enter-autosave-*/` 和 `enter-annotation-reference-pixels.json`。

Lexift 将 Enter 接到同一复制操作。当前按住的笔画在键盘处理时丢弃，随后松手不能补入成品。等待下一落点的多段线在冻结输出前完成已落下的点。此路径沿用窗口焦点、活动参数输入和录制状态检查。

改前隔离构建在 125% 屏忽略持笔箭头和三落点 Enter，见 `enter-annotation-baseline-verified-*/`。修正后在 100%／125% 屏各完成九组原生像素检查。普通矩形的单落点和持笔箭头等于冻结底图，多段线和已有箭头分别匹配本屏 Ctrl+C 基线。多边形编辑的持笔复制保留相同轮廓、已有标注和透明边缘。另覆盖按键后立即移动并松手，以及长按 Enter 仅提交一次。第一次 100% 轮次被本次打开的 PixPin 设置窗口遮挡，125% 的单落点首测未观察到所属画布接到按键。补验关闭设置窗口，核对前台画布后使用同一构建通过。证据见 `enter-annotation-native-evidence.json`、`enter-annotation-native-matrix.json` 和 `enter-annotation-native-retest.json`。隔离构建 SHA256 为 `0AD389ADA17F2CC5847F37F5E7DF848CB4038764A53BA2274CFD9424145800B2`。

UI 截图键盘 25 项、框选 23 项、严格 Clippy、Slint 编译、格式及差异空白检查通过。

Windows Release 已链接。运行实例锁定默认产物，Cargo 在最终替换时返回 Windows 错误 5。新产物另存为 `target/screenshot-isolated-app/lexift-release-enter-annotations.exe`，SHA256 为 `7D2FE2150AB1C3370B447440395EC30C65D7C63403E395DCE95FACB1DD36D667`。双屏输入和像素验证使用隔离 Debug。

另在 125% 屏观察到 Escape 的独立差异。PixPin 按 Escape 后保留画布和已完成的箭头，左键仍按住的第二支箭头从画面消失。三落点多段线的跟随段也收起，已落点的线段仍显示。相同的 Lexift 对照中，按键前后的取样区域逐像素一致。后续需检查松手及继续落点的行为。原生画面与窗口记录见 `shape-selection-escape-reference-*/` 和 `escape-annotation-baseline-*/`。

### 箭头及多段线草稿中的 Escape

PixPin 3.6.6.0 的 125% 原生对照覆盖两支箭头、一个多段线落点和三个多段线落点。按 Escape 丢弃第二支未松手的箭头，随后移动和松手均未改变画面。三个落点的多段线保留已落下的线段，移动指针时没有跟随段。重新落点从一条新线开始，取消该次单点草稿后可一次撤销原多段线。一个落点直接清空草稿。箭头和多段线两种路径中，在工具空闲时第二次独立按 Escape 都会结束截图。测试保持系统剪贴板序号，见 `target/screenshot-isolated-app/shape-escape-follow-*/` 和 `shape-escape-twice-*/`。

Lexift 在过往构建中按 Escape 未能收尾这些草稿，箭头与多段线的前后画面取样相同，完成箭头后单按 Escape 也仍留在画布。现在由所属静态截图窗口处理物理按键，未松手的笔画在按键时退役，多段线复用已落点提交。长按只执行一次，松开后重新按下才执行下一次操作。关闭时由原生交接检查发起应用和截图窗口的身份，在当前窗口仍拥有前台时归还焦点。

PixPin 的箭头及多段线在第二次 Escape 后均将前台归还合成源窗口，见 `shape-escape-focus-ready-*/`。Lexift 中间构建在 125% 屏会关闭截图，但两个再次按键用例均未恢复原窗口焦点。该构建的单点夹具另有一次在工具面板交接时未取得画布焦点。最终测试在工具面板准备完成后开始落点，不额外点击以夺回焦点。

最终隔离 Debug 在 100%／125% 两屏共通过 17 个原生用例。普通矩形和多边形中，丢弃草稿后的成品与仅有已确认内容的基线逐 RGBA 相同，且真实剪贴板序号保持原样。三点多段线的已落点部分可一次撤销，重新落点创建独立草稿。覆盖单点、长按及按键后立即移鼠和松手。两屏上箭头和多段线的四个再次按键用例均确认截图关闭并将前台归还合成源窗口。见 `escape-annotation-focus-matrix.json` 与 `escape-annotation-focus-*/`。隔离构建 SHA256 为 `C7D739CEC19B8256884C141F3CBDA881D6C652D959D56ABBC471A20B09FCE202`。

UI 截图键盘 27 项、框选 23 项通过，另跑 Escape 筛选的七项。严格 Clippy、Slint 编译、格式及差异空白检查通过。

Windows Release 已链接。在运行实例持有默认产物时，Cargo 最终替换返回 Windows 错误 5。新产物另存为 `target/screenshot-isolated-app/lexift-release-escape-focus.exe`，SHA256 为 `0149FE4F7EF450EA065C6A37FCDD9E7FE5C3854481D6CB298307A89FBFD6C5A8`。原生输入、像素和前台验证使用上述隔离 Debug。

### 快速保存时冻结当前范围

PixPin 3.6.6.0 在 100% 屏首次拖出普通矩形和多窗口矩形、拖动已确认的四种选区时，按 Ctrl+Shift+S 均在松手前写出 PNG。125% 屏对正在绘制的第二支箭头和已有三个落点的多段线快速保存，分别得到与预先确认的箭头和多段线基线一致的像素。参考测试锁定系统剪贴板，动作由实际新增的合成图 PNG 核验。证据见 `target/screenshot-isolated-app/quick-save-*-reference-*/` 和 `quick-save-reference-*/`。[PixPin 保存说明](https://pixpin.cn/docs/settings/save)

Lexift 的静态截图快捷键共用现有 PNG 快速保存。Core 冻结按键时的遮罩和已确认的命名前缀，App 沿用原生文件夹选择、配置保存、原子防覆盖和图片历史接线。异形输出保留原有遮罩和透明像素。首次普通矩形只有保存成功后才更新 R，多窗口及其他异形继续沿用已有 R 记录。

最终隔离 Debug 在 100%／125% 各通过 12 个实机用例。对实际落盘的 PNG 检查尺寸及 RGBA，覆盖首次拖框、四种移动中的选区、多窗口框外扩张、带孔洞的多窗口、已标注的异形选区、空闲多窗口、箭头草稿和多段线。两屏的孔洞各有 8,217 个全透明像素。首轮测试脚本因生成的 Python 缩进错误未能执行部分用例，修正脚本后用同一构建重跑，见 `quick-save-shapes-verified-matrix.json` 和 `quick-save-shapes-retest-matrix.json`。

125% 屏另外验证了目录缺失后保留遮罩并重试、首次选目录取消后重新选择，以及首次矩形保存成功后按 R 取回同一范围。仅存在一份符合预期的成品，系统剪贴板序号保持原样。见 `quick-save-directory-retry-120/`、`quick-save-folder-first-cancel-120/` 和 `quick-save-first-rectangle-r-120/`。隔离构建 SHA256 为 `E8A13FAC4CD060A91E1FE9F1FF72A0582DBE867011EE8F10463B7FEF2DA9BF5C`。

Core 截图 117 项、UI 键盘 28 项和框选 23 项通过。Core／UI／App 严格 Clippy、Slint 编译、格式及差异空白检查通过。

Windows Release 已链接。运行实例占用默认产物，Cargo 最终替换返回 Windows 错误 5。新产物另存为 `target/screenshot-isolated-app/lexift-release-quick-save-shapes.exe`，SHA256 为 `45B4F35BC8854FAAF8F31116537F4CC7580845D6E1FD249A8773052243919B39`。原生输入及文件像素验证使用上述隔离 Debug。

### 多边形的单击首点与双击末点

PixPin 3.6.6.0 在 100%／125% 屏的首次折线和减选草稿中，单击首点后仍有跟随指针的预览线。末点连续两次点击横纵各差 4 个物理像素时闭合，任一轴差 5 个像素时继续绘制。早期探针把有填充色的草稿误判为已闭合。改用两个指针位置采集同一区域，直接检查跟随线是否更新。两轮证据分别保留在 `target/screenshot-isolated-app/polygon-first-point-wide-pixpin-*`、`polygon-click-hover-pixpin-*` 及 `polygon-adjust-click-pixpin-*`。

改前隔离构建在两屏单击首点都提前闭合，5px 单轴偏移也会闭合。100% 屏横纵同差 4px 时反而不会闭合。现在首次闭合、框选阶段的加减和标注内的加减共用物理双击判定，仍读取系统双击时间。单击已存在的顶点继续保留草稿。另修正圆角滑杆渲染回归的过期点击坐标，实际控件继续在松手时提交变更。

首次选区和框选阶段的减选各做双屏六次原生输入，用隔离剪贴板回读成品，验证确认与复制的触发时机、物理尺寸、透明边缘和孔洞。标注内双屏各三次加选和减选使用实际保存流程，分别产出 418×230 和 360×230 PNG。加选区域有原始像素，减选孔洞为零 RGBA，原标注仍出现在孔洞内。系统剪贴板序号均保持原样。证据见 `polygon-click-enter-{baseline,fixed}-*`、`polygon-preeditor-adjust-final-*` 和 `polygon-annotated-{add,adjust}-final-*`。隔离 Debug 最终构建 SHA256 为 `632881F80F1D8F3BF565BECDD198157E138F92C81C31E0BBB35EA098C0036501`。未修改系统双击矩形，也未验证修改该矩形后的行为。

两屏的加选和减选成品中，单击首点后再确认与合规双击确认逐 RGBA 相同。超过双击范围时，新增的末点参与随后确认，局部像素随轮廓变化。独立比较结果见 `polygon-closure-pixel-comparison.json`。

Core 截图相关 125 项、UI 截图 152 项、框选 23 项、多边形专项 3 项及 Platform 指针监测 7 项通过。UI 截图筛选中原有 3 项按测试配置忽略。Platform 原有 1 项真实全局钩子自动化保持忽略。Slint 编译、严格 UI Clippy、格式及差异空白检查通过。

Windows Release 已链接。运行中的 Lexift 占用默认产物，Cargo 最终替换返回 Windows 错误 5，新产物另存为 `target/screenshot-isolated-app/lexift-release-polygon-clicks.exe`。SHA256 为 `E3401285EF9F199ED69369EF72FB76B7FD9049CC16F1479579252DD055F68275`。原生输入使用隔离 Debug。

### 顶点不足时的多边形双击

PixPin 3.6.6.0 在两屏从一个与两个顶点分别原地双击，草稿均保留，右键才清空。已有两个点时，双击的第二次点击若横纵各偏移 4 个物理像素，可以形成第三个点并立即闭合。这与原地双击区分开来。用同一组坐标快速保存的两张 PixPin PNG 均为 194×22，取证没有改写系统剪贴板。见 `target/screenshot-isolated-app/polygon-short-gesture-pixpin-*`、`polygon-short-jitter-state-pixpin-*` 和 `polygon-short-jitter-pixpin-png-*`。

旧版 Lexift 将双击直接当作右键结束，点数不足会清空草稿。现在 Core 单独处理双击，允许合法的第二次点击参与闭合。若额外点使边重叠或自交，使用最后一份仍可闭合的轮廓；原地双击不足三个点时保留草稿。首次框选及标注后的多边形加减使用同一 Core 判定。

首轮隔离 Debug `03C053A8BCB999FDFF32010AD6A06428716892E70220C86FAE4941BBE4DD8605` 双屏分别验证单点原地双击、两点原地双击和两点偏移闭合。仍保留的点可继续画成三角形并复制。偏移样本两屏输出均为 192×21，参考为 194×22。标注后再实测以双击第二点形成减选三角，写出的 360×230 PNG 有零 RGBA 孔洞。证据见 `polygon-short-gesture-{baseline,fixed}-*` 和 `polygon-short-adjust-verified-*`。

使用独立 Qt 对比两种圆角限制。分别对两侧截断切点时，像素存在差异。按较短相邻边限制同一个切线距离后，194×22 样本的 4,268 个 Alpha 逐字节一致，先前普通凸形及六点短边样本也保持一致。应用中还要保留物理取整后首列的零 RGBA，避免把 194×22 裁到 193×22。确认范围与着色遮罩分别保存，尺寸、拖动及输出使用确认范围，像素覆盖与点选仍使用遮罩。模型、原始结果及首轮差异见 `polygon-short-closing-{fit,fractional,models}.log`。

最终隔离 Debug `C7164A2DC3367E547F954BC68C7B9FAD4448EF951A262C16CBA46429C246B17A` 在双屏通过六次首次框选、两次标注减选、两次原生 PNG 保存。194×22 的隔离剪贴板和保存成品的完整 Alpha 均等于 PixPin 同屏 PNG，保存文件首列确认为零 RGBA，尺寸标签显示 194×22。双屏减选保留原 360×230 范围和透明孔洞，系统剪贴板序号始终保持原样。证据见 `polygon-short-radius-native-*`、`polygon-short-radius-adjust-*` 及 `polygon-short-radius-native-save-verified/`。

两屏各补测五次右方向键。左上角物理坐标右移 5px，194×22 的输出尺寸及 Alpha 保持一致，见 `polygon-short-radius-native-move/`。

两屏另开启「保留鼠标指针」后实际保存 PNG。与无指针版本相比，仅指针位置的局部 RGB 改变，Alpha 和透明首列逐字节一致。125% 初次探针按选区右边定位，误点了受到工作区夹紧的工具条，原超时保留。复测按工具条实际左边定位。证据见 `polygon-short-radius-native-cursor*/`。

Core 截图 126 项、UI 截图 152 项、App 截图 28 项通过，UI 原有 3 项忽略。Core／UI／App 严格 Clippy、Slint 编译、格式和差异空白检查通过。Windows Release 已链接，运行实例占用默认输出路径，Cargo 最终替换返回 Windows 错误 5。链接产物另存为 `target/screenshot-isolated-app/lexift-release-short-polygon-radius.exe`，SHA256 为 `C9DD92F4F8AC5EDAB140BE2EDF16BE3AC7EBA657EF5CDA064D8375D84953B2E4`。Release 编译时报告的一个未使用局部变量已清理，严格 Clippy 和双屏原生验证使用清理后的源码。

### 自交多边形与加减选

PixPin 3.6.6.0 在 100%／125% 两屏接受四点交叉的蝶形和五点交叉的星形。两屏快速保存分别为 233×177 和 214×182，星形中心全覆盖，因而应按非零环绕填充。相同的交叉蝶形在旧 Lexift 被拒掉一个顶点，两屏均误输出 227×166 的轮廓。实测使用合成源，两边均保持系统剪贴板序号。证据见 `target/screenshot-isolated-app/polygon-cross-self-pixpin-*`、`polygon-star-self-pixpin-*` 和 `polygon-crossed-baseline/`。

Core 接纳交叉边，选区位集、边缘覆盖和布尔轮廓统一使用非零环绕。点数和遮罩预算继续生效。无有效像素时保留草稿，重复点和相邻边折返继续按当前校验处理。首次框选、加减草稿和已有标注后的加减使用同一 Core 轮廓。

隔离 Debug `D119D9254A141E04861976BBFC1DD29AA644188016F662C114FE0D06EF1F687F` 的两屏八张真实 PNG 分别覆盖蝶形、星形、星形减选、星形加选，尺寸与对应 PixPin PNG 一致，全部 Alpha 逐字节相同。减选成品保留 200×140 和透明星形孔，加选得到 214×182。参考程序 125% 的第一次脚本误点工具，保留该次未形成有效加减的记录。复测根据实际按钮位置点击。证据见 `polygon-star-{add,remove}-pixpin-120-armed/`、`polygon-crossed-final-*`。

双屏各补验已有标注后的交叉减选。实际保存的 360×230 PNG 保留了标注，星形孔内未标注处为零 RGBA。见 `polygon-crossed-final-annotated-*`。Core 独立回归校验四种参考 Alpha 摘要，确认自交区域在输出及布尔加减中保持同一填充规则。

另用上一轮的末点偏移双击构造交叉收尾。双屏实际 PNG 均为 255×185，完整 Alpha 与 PixPin 同屏成品匹配，见 `polygon-cross-closure-pixpin-*` 及 `polygon-crossed-final-double/`。

单独对照了闭合前的随鼠标预览。PixPin 已在点下第三个顶点、移动指针时预览未闭合轮廓的选中像素。已进入临时轮廓的探针恢复源色 `(51,85,119)`，指针移走后回到蒙版色 `(27,45,63)`，两屏一致。Lexift 同一探针一直为蒙版色 `(31,53,74)`。这一差异属于绘制反馈。证据见 `polygon-draft-fill-pixpin-*` 和 `polygon-draft-fill-baseline/`。

Core 截图 128 项、UI 截图 152 项通过，UI 原有 3 项忽略。Core／UI／App 严格 Clippy、Slint 编译、格式和差异空白检查通过。Windows Release 已链接，运行实例占用默认输出路径，Cargo 最终替换返回 Windows 错误 5。链接产物另存为 `target/screenshot-isolated-app/lexift-release-crossed-polygon.exe`，SHA256 为 `B07F6FFFFDC1F161D3C4EF5BA35C20C357D7DCA130D30EDD0B0830D554C38E79`。双屏原生输入使用隔离 Debug。

### 多边形闭合前的实时填充

进一步确认 PixPin 3.6.6.0 在 100%／125% 屏落下两个点后即开始填充指针围出的三角。加选保留原范围并亮出新增处，减选将重叠处压暗。双屏已有标注的减选中，原标注像素在草稿预览时改为亮或暗的冻结桌面色。原始截图见 `target/screenshot-isolated-app/polygon-hover-{two,add,remove}-pixpin-*` 和 `polygon-draft-annotated-pixpin-*/`。

Core 为当前顶点和指针生成有界临时遮罩，使用与自由手绘及确认多边形相同的非零环绕。首次框选和框选加减复用已经合并更新的遮罩反馈。标注画布沿用冻结底图的轮廓预览，确认或取消后恢复成品合成。临时遮罩读取已确认范围，闭合前不进入历史或输出。

隔离 Debug `ED3361C49DB1AFA00F44B53CA6C00A3D2D34389B82FD34ED371CDC9285889278` 在双屏核对两点初选、加选、减选的实际亮暗变化。标注画布四次预览及右键取消也用实际像素核对，取消后恢复标注。125% 减选首轮在呈现前取样，复测后两处探针均与参考操作一致。初轮标注夹具在图形安装前取样，改为等待标注真实像素后再开始加减。未改写剪贴板。证据见 `polygon-live-preview-lexift-*` 和 `polygon-live-preview-annotated-presented-*`。

另外将两个顶点放在 100%／125% 屏的接缝两侧，移动指针使两侧探针分别由亮变暗、由暗变亮。六份确认后的实际 PNG 覆盖星形、加选和减选，尺寸及完整 Alpha 与同屏 PixPin 成品逐字节一致。见 `polygon-live-preview-native-seam/` 和 `polygon-live-preview-output-*`。

原生画面同时确认需要从指针画回首点，否则在已亮的确认区域内无法看见草稿的回边。首次框选和标注中的折线均显示完整回边，使用现有主色、加选色和减选色。最终隔离 Debug `751706BD36C6F261E6C5A4344BC1B4940649E2D1024EC6524A791307E47572EC` 的双屏复测检查三种回边颜色，以及标注内的填充、取消和恢复。Slint 1.19.1 组件检查通过，证据见 `polygon-live-complete-outline-*` 及 `polygon-live-complete-annotated-*`。

Core 截图 129 项、UI 截图 152 项、框选 23 项、App 截图输出 8 项通过。UI 原有 3 项忽略。Core／UI／App 严格 Clippy、格式与差异空白检查通过。Windows Release 已链接，运行实例占用默认输出路径，Cargo 最终替换返回 Windows 错误 5。链接产物另存为 `target/screenshot-isolated-app/lexift-release-polygon-live-complete.exe`，SHA256 为 `94303CAE908BD96DF33B0B240435A78CD110B7A1D6EE68A618170D1ED64441F6`。

无并行编译时，用 GDI 读取合成桌面的实际探针，并在两块屏各交替移动 20 次。隔离 Release `C857D3EE23B14D92E100FDAA6BC05CADC4D14DCAA9A09729BE9A30A0545B8B7D` 从输入到观测到填充变化的中位数／P95 分别为 34.9／40.5ms（100%）和 61.4／69.3ms（125%）。PixPin 同法为 34.9／41.9ms 和 35.1／42.4ms。时间包含探针采样开销，125% 的差值尚未归因。并行编译下隔离 Debug 的 P95 为 764.7／687.0ms，单列为压力证据。见 `polygon-live-preview-pixel-release.log`、`polygon-live-preview-pixel-pixpin-idle-*` 和 `polygon-live-preview-pixel-during-build.log`。

同一隔离 Release 两屏分别复测初选、加选、减选的描边和填充，并实际保存两张星形 PNG。两张成品均为 214×182，Alpha 与对应参考逐像素一致。见 `polygon-live-complete-release-outline-*` 和 `polygon-live-complete-release-save-star/`。

### 多边形预览的同帧更新

用一次 GDI 小区域取样同时读取回边和填充，避免分开读取两个像素带来的计时偏差。旧实现先在指针回调中更新整屏描边，再由 16ms 定时器单独提交填充。无并行编译的一轮基线在 100%／125% 屏各做 24 次，填充晚于回边的中位数分别为 15.5／22.8ms。相同的 125% 屏在另一轮基线填充 P95 为 63.3ms，说明尾延迟存在运行间变化。原始证据见 `target/screenshot-isolated-app/polygon-live-same-sample-before.log` 及 `polygon-live-same-sample-ab-a.log`。

多边形指针移动现在合并到下一次事件循环，按同一指针快照一次提交描边和填充。描边复用受限的物理像素视口，只覆盖轮廓附近。预览继续读取当前会话状态；确认、取消及跨屏路由保持原行为，自由手绘和多窗口的调度周期沿用既有规则。

隔离 Release `4D209DA6FF0C899BAF21615FD91025657AA9662FE7D2CEC0660A3F007D27D49A` 连续两轮、双屏共 96 次，回边和填充每次都在同一采样更新。两轮的填充 P95 为 30.0–34.4ms（100%）及 23.1–34.8ms（125%），同法基线分别为 37.4ms 和 91.5ms。时间包含输入、呈现和探针采样开销。见 `polygon-live-same-sample-ab-b*.log`。

隔离 Release 双屏实际保存星形、加选、减选共六张 PNG，尺寸及 Alpha 与对应 PixPin PNG 一致。跨 100%／125% 接缝的亮暗互换复测通过。Debug 双屏还检查了三种回边颜色和手绘持笔时的 Enter 输入。首次手绘脚本跨屏复用上轮的隔离剪贴板文件，125% 单独启动后通过。证据见 `polygon-frame-pair-release-output-*`、`polygon-frame-pair-release-seam/` 及 `polygon-frame-pair-freehand-*`。

UI 截图 152 项和框选 23 项通过，原有 3 项忽略。更新了框选回归所读的轮廓属性，并断言视口小于屏幕范围。严格 UI Clippy、Slint 1.19.1、格式和差异空白检查通过。隔离 Release 链接成功，运行中的常规实例仍占用默认输出文件，已将夹具另存为 `target/screenshot-isolated-app/lexift-fixture-release-polygon-frame-pair.exe`。

### 异形确认后的公共工具条

PixPin 3.6.6.0 的已确认多边形共用常规截图工具条，确认后没有继续编辑多边形的按钮。用 100%／125% 屏逐项对照 Backspace、Delete 和 Ctrl+Z，首次落点与闭合后的可见轮廓均无变化。Lexift 保留先前约定的 Backspace 撤点和重新打开轮廓。另在两屏对有减选孔洞的多窗口选区执行 Ctrl 和 Shift 分别搭配四个方向键，外接范围与孔洞像素均未变化，与此前 Lexift 的保留规则一致。参考截图和输入记录见 `target/screenshot-isolated-app/polygon-undo-keys-pixpin-96/`、`polygon-keys-toolbar-pixpin-120/` 和 `shape-hole-resize-keys-pixpin-*/`。

Lexift 收起确认后的手绘重画及多边形调整专用按钮，三种模式使用同一排输出和加减工具。重新选区由画布右键处理。无确认选区时，校验提示独立显示且不会创建可点击的输出工具条。多区域批量操作及专用的加减撤销仍使用各自的控件。

隔离 Windows Release `4A862FF7EF61C9E8F9EE92599883B9F6A1E14C89D21D3B2EDE797C5799EA5799` 在 100%／125% 两屏各验证自由手绘、多边形和多窗口，逐项点按同一工具条的加减按钮，检查工具提示的原生窗口确实位于工具条之外。六张实际 PNG 的尺寸为手绘 400×230、多边形 400×230、多窗口 401×231，各模式两屏逐 RGBA 一致，减选孔洞全零。100% 屏三种工具条实测连续显示跨度相差最多 2 个物理像素，125% 屏一致。两屏共四次验证手绘或多边形在确认范围内右键收起工具条，再次绘制后恢复。两次无效多边形只显示校验提示，修正后才显示工具条。

125% 屏首轮采到了 PixPin 遗留的置顶确认框，保留该 PNG 和原始日志。按实际 HWND 范围将合成源移动到无遮挡区域并检查输入像素后，三种模式全部重测通过。证据位于 `target/screenshot-isolated-app/common-contour-toolbar-{before,after,after-120-clean,verified}/`、`common-contour-invalid-native-final/` 和对应日志。Core 已编译截图回归 121 项、UI 截图 152 项和框选 23 项通过，UI 截图的 3 项沿用原配置忽略。通过严格 UI Clippy、Slint 1.19.1、格式及差异空白检查。Windows Release 已链接，运行中的常规实例锁住默认输出，已将链接产物复制为 `lexift-fixture-release-common-contour-toolbar.exe` 实测。

### 多边形撤点按键对齐

在旧 Lexift 隔离 Release 上补跑同一按键对照。两个 DPI 下，Backspace 在草稿阶段会移除最后一个点，闭合后会把确认范围重新打开。PixPin 3.6.6.0 双屏的草稿与闭合轮廓均无像素变化。另用四个顶点的减选草稿在两屏按 Backspace，像素保持一致，随后的右键仍可提交减选。证据见 `target/screenshot-isolated-app/polygon-undo-keys-lexift-before/`、`polygon-undo-keys-pixpin-96/`、`polygon-keys-toolbar-pixpin-120/` 和 `polygon-adjust-backspace-pixpin-*/`。

这一轮移除了原先的 Backspace 撤点及重新打开轮廓接线。闭合前按 Enter 确认，闭合后按 Enter 走复制，确认范围内右键可重新框选。UI 回归覆盖 Backspace、Delete、Ctrl+Z 经过两个阶段仍无动作，并检查随后 Enter 发出的命令。

最终隔离 Windows Release `6BC13BA1FE5F551CC7ED4B1216C8F3712474369EEA0D66FB17661FEC60079166` 在 100%／125% 屏分别验证落点、闭合和减选草稿。三个按键在六次操作中的可见轮廓均未改变。随后实际保存六张 PNG。同屏的落点后确认和先闭合样本逐 RGBA 一致，三种场景的成品也分别跨屏逐 RGBA 一致，减选孔洞中心全零。Core 截图 129 项、UI 截图 152 项通过，UI 原有 3 项忽略。Slint 1.19.1、格式及严格 Core／UI Clippy 通过。常规实例占用默认 Release 输出文件，已用同次链接产物的独立副本完成原生验证。见 `target/screenshot-isolated-app/polygon-undo-keys-lexift-after/` 及对应时序和像素日志。

双屏另对照了四种模式刚进入时的左下角。PixPin 的自由手绘和多边形都在一块面板中显示光标移动、截图记录、复用历史区域、显示光标及模式切换。多窗口还显示 Tab、L／G 和 Ctrl+T。当前 Lexift 在三种异形模式只显示 Ctrl+Tab 一行。已保留相同位置的实际截图，后续需按各模式核对按键是否真正可用，再更新单一提示面板的内容。见 `target/screenshot-isolated-app/shape-instruction-modes-pixpin-{0,2560}/` 和 `shape-instruction-modes-lexift-baseline/`。

### 按模式显示首次框选提示

矩形、多窗口、自由手绘、多边形在左下角各用一块提示，最后一行显示 Ctrl+Tab 和下一模式。四种模式都展示已接通的 WASD。矩形提示 Tab 切换检测及可用的 R，其他模式显示各自的点选、拖动或落点和闭合方式。截图历史导航、异形复用历史范围及首次框选的光标开关仍需核对接线，面板只列当前能执行的操作。四条新增文案同步十二语言，复用 Slint 现有提示组件和 Design Tokens。

PixPin 原生对照中，指针进入提示范围后，四种模式在两个 DPI 上都隐藏整块提示，移出后恢复。Lexift 的异形框选复用矩形提示的位置计算和避让状态。指针跨屏后使用物理实际所在的画布，旧画布的退出通知不会撤下新位置的提示。原生对照见 `target/screenshot-isolated-app/shape-instruction-hover-pixpin-{0,2560}/`。

参考手册将历史画面与选框范围分为两条操作：逗号／句号翻看截图画面，R／Shift+R 在历史区域间前后切换，在本次画面上重复截图。Lexift 当前的 R 复用单个确认区域，图片历史仍由独立窗口处理。见 [PixPin 基础截图](https://pixpin.cn/docs/screenshot/basics#截图历史)及[内置快捷键](https://pixpin.cn/docs/settings/built-in-shortcuts#选区与截图模式)。

首次框选的反引号也已实机对照。PixPin 两屏四种模式在任何选区确认前，按下反引号都会改变冻结时的指针位置像素，再按一次完全恢复。测量时真实指针已经移走，合成源和采样位置保持固定。Lexift 同机在四种模式确认前均未改变该位置像素，矩形确认后能实际切换，三种异形在本次确认后的键盘探针中未观察到变化。参考样本和本机构建证据见 `target/screenshot-isolated-app/shape-frozen-cursor-initial-pixpin-{0,2560}/` 与 `shape-frozen-cursor-initial-lexift/`。

最终隔离 Windows Release `7474D026EE2660ADE27E40166A3CDF6A72DCED8DE9C16DF135C576370FCE1B5E` 在 100%／125% 屏分别验收四种模式。每轮实际执行 WASD 得到四个单物理像素步进，并以画面采样核对一块面板、指针进入后收起、移开后恢复，以及跨屏后仅新屏显示。矩形、手绘、多边形和多窗口分别测得 6、4、5、4 行，本次矩形测试没有可复用区域。各模式键帽实测均为 RGB `(241,243,244)`，此前三种异形的 `(150,151,152)` 来自遮罩压暗。将提示移到遮罩之上后重建，通过相同八轮。初次跨屏检测脚本沿用起始屏 DPI，原失败截图保留，改为按实际采样屏 DPI 取点后通过。最终截图、时序和色值见 `target/screenshot-isolated-app/shape-instruction-modes-lexift-panel/` 与 `shape-instruction-panel-*.log`。

UI 截图回归 152 项通过，3 项沿用原忽略配置。严格 Clippy、Slint 1.19.1、十二语言编目校验、格式和差异空白检查通过。初次并行编译遭遇内存分配失败，改为逐个构建完成。运行中的常规实例占用默认 Release 输出文件，已使用同次链接产物的独立副本完成实机验证。

### 反引号切换冻结指针

在 PixPin 3.6.6.0 的 100%／125% 屏，四种模式首次框选时都能用反引号切换采集时的指针。另将确认范围移到指针之外再按键，两屏四种模式仍改变同一处冻结像素。未选区域的光标随桌面一起压暗，真实鼠标已移开，再按一次恢复采样区原像素。原始合成画面、物理坐标和对照见 `target/screenshot-isolated-app/shape-frozen-cursor-{initial,outside}-pixpin-{0,2560}/`。

Lexift 选择宿主通过同一条原生按键路由处理四种模式，过滤修饰键和按键重复。可见的冻结指针在选择蒙版下与桌面一起呈现，启用条件与确认范围分开。窗口初次显示时即使用相同会话的冻结指针。保存、复制和贴图继续在输出合成阶段按确认范围裁切。左下提示只在有可切换的冻结指针时显示反引号，复用既有十二语言文案。

首轮原生构建有按键事件，首次框选时的画面仍无指针变化。首帧准备完成后，选择宿主按原流程释放临时整屏缓冲，之后的切换无法再从这些缓冲计算指针预览。调整为在退役前生成每屏局部像素块，只保留指针覆盖区域；普通与多窗口底图各使用本身对应的块。UI 回归明确检查整屏缓冲已释放，再切换指针显示。首轮失败和定位截图见 `target/screenshot-isolated-app/shape-frozen-cursor-aligned-inside/`、`shape-frozen-cursor-aligned-diagnostic/` 及对应日志。

隔离 Release `3B74832DFE8DF24A05A38B7D637610848BEB0B306E980977FC8F749BDECE398D` 在双屏四种模式通过首次框选、修饰键及重复键过滤、正反向模式切换，以及确认范围内的指针切换。实存的每张 PNG 均只在原指针位置改变 124 个不透明像素。自由手绘、多边形和多窗口另在双屏验证了指针完全位于选区外时的预览和 PNG，导出像素无变化。矩形的第一轮外侧用例复现了编辑暗区缺少指针的问题。首轮截图与 PNG 保存在 `target/screenshot-isolated-app/shape-frozen-cursor-cache-inside/`、`shape-frozen-cursor-cache-outside-masks/` 和 `shape-frozen-cursor-cache-outside/`。

矩形确认后切换到独立编辑画布。其选区外由单独缓存的暗底图呈现，此前只把指针合入亮区。修复在暗底图的指针覆盖处先合成冻结指针，再使用同一压暗规则。新增断言验证暗区只改变指针占据的像素，关闭后完全恢复，文档合成缓存仍复用。UI 截图回归 152 项通过，3 项沿用既有忽略；指针局部缓存寿命测试、严格 UI Clippy、格式及差异空白检查通过。

最终隔离 Release `BE68E50DC48D1162D7D775D0B34322213543FDE9EF7E4A10AF80327755C8D5B4` 在双屏四种模式完成 8 次选区外切换及实际保存。8 张 PNG 都与无指针参考像素一致。此前同一构建的 125% 多窗口用例在固定等待结束时仍取得旧画面，保留原截图及日志。复测只发送一次原始按键，以有界方式观察呈现后的像素，完整矩阵通过。见 `target/screenshot-isolated-app/shape-frozen-cursor-dim-outside/` 及 `shape-frozen-cursor-dim-outside-presented/`。常规实例锁住了默认的 Release 输出路径，原生复测使用同次链接产物的独立副本。

同一构建补测双屏四种模式的选区内指针，8 张 PNG 均只在冻结指针处有 124 个不透明像素变化，剪贴板序号保持原样。第一次矩形取样仍是未完成交接的暗色画布，独立编辑画布日志显示该轮就绪耗时 557ms。复测在采样像素确认位置已经进入亮区后发送按键，应用无额外等待。证据见 `target/screenshot-isolated-app/shape-frozen-cursor-dim-inside-presented/` 和 `shape-frozen-cursor-dim-inside-confirmed/`。

### 截图历史与选框历史

PixPin 3.6.6.0 的原生输入对照覆盖 100%／125% 双屏及四种启动模式。按 R、R、Shift+R 可以回到读到的第一处区域；在最新区域继续按 Shift+R 保持该区域。记录中已有的不规则轮廓在四种启动模式均可复现。逗号切换后，合成前景替换为旧截图的桌面像素，句号回到实时采集的最前一项。另以尚未输出的矩形按 Escape 退出，两屏下下一次 R 均复用原来的记录。脚本只读取已有历史，不写剪贴板、不输出测试截图到 PixPin 历史。证据见 `target/screenshot-isolated-app/screenshot-history-reference-{96-a,120-a,boundaries-96,escape-96,escape-120}/`。官方手册亦分别说明两组快捷键。见 [基础截图](https://pixpin.cn/docs/screenshot/basics#截图历史)。

Lexift 矩形区域历史保留 100 个几何记录。同一物理布局下连续重复输出相同选区只保留一次；布局不匹配的记录可以跳过。首次 R 仍使用原有框选到编辑器的交接，后续正反向切换在当前画布替换物理范围，沿用本次冻结底图。截图会话分别持有导航位置，退出或取消不会添加记录。异形历史与旧底图导航仍单独验收。

125% 与 100% 的参考画面对照区分了实时桌面和旧桌面两种像素来源。另在 100% 屏增加已绘制箭头的探针。切换区域令箭头离开亮区，切回全屏选区时仍能看到原箭头。用逗号浏览历史图、再用句号回到当前桌面后，同一个箭头未再次出现在采样区。原图及按键记录见 `target/screenshot-isolated-app/screenshot-history-reference-annotations-96-d/`。Lexift 对照基线先保存两个已知矩形，再等待编辑画布拥有键盘焦点。首次 R 可进入最新区域，随后按 R 的更早区域探针超时，保留在 `rectangle-region-history-before-owned-96/`。

最终隔离 Release `8585066A2A5539A95E70402A354B349C22EC846E20A9023C5E4AB5762C215B1D` 在 100%／125% 两屏分别保存两个矩形，滚动合成源 100 个物理像素后重新截图，再以真实键盘逐步验证首次复用、切换更早和较新记录及两端边界。两屏最终各保存一张 171×124 PNG，按独立参考图逐 RGBA 匹配本次冻结的滚动画面，两张 PNG 逐 RGBA 一致。六次保存均确认辅助窗口捕获排除标记为 17。首轮 125% 脚本在旧框选宿主仍有焦点时发出了 Ctrl+S，未打开保存界面。保留原始日志，等待编辑画布拥有焦点后重新执行，无额外点击或重发。见 `target/screenshot-isolated-app/rectangle-region-history-{after-120,after-owned-96,after-owned-120}/`。原生使用独立 Release 副本，运行中的常规实例仍占用默认输出。

100% 屏补验先手动确认第三处区域，再按 Shift+R、R、R。首次 Shift+R 保持手动选区，随后两次 R 依次显示匹配的最新和更早记录。实测证据见 `target/screenshot-isolated-app/rectangle-region-history-manual-96/`。Core 截图回归 131 项、UI 截图回归 152 项通过，UI 原有 3 项忽略。Core／UI／App 严格 Clippy、Slint 编译、格式及差异空白检查通过。

### 复用异形区域

区域历史扩展为物理矩形或不可变遮罩，统一按成功输出顺序保存。硬边矩形、透明孔洞和曲线边缘各保留实际几何。Core 按物理布局匹配记录，最多保留 100 条，按保留容量对几何分配设 32 MiB 预算。切换异形时复用当前会话的冻结像素。首次复用异形由同一个选择宿主显示；编辑画布上的矩形与异形转换复用已有后台遮罩提交，准备失败保留原范围和历史位置。左下角在可用时显示既有十二语种的 R 提示。

旧构建对照分别在 100% 屏保存带斜边的多边形，在 125% 屏保存带减选孔洞的多窗口截图。两个原始 PNG 均有效，随后重新截图按 R 都无法召回该异形。前景图、原始输出和超时日志位于 `target/screenshot-isolated-app/shape-region-history-before-owned-polygon-96/` 与 `shape-region-history-before-hole-120/`。

首轮实现的 100% 屏三种异形及 125% 屏多边形完成来回切换和 PNG 验证。125% 屏自由手绘与多窗口在第一次 R 后跳到更早的矩形。应用日志显示只注入一次按键的测试收到两条区域请求，自由手绘两次请求间隔约 2.7ms。首次请求恢复遮罩，第二次请求随即选择矩形。移除 Slint 的重复按键线路，以所属窗口的原生事件处理 R／Shift+R；首次框选宿主持有按下状态直到松开或失焦。首轮原始日志和 PNG 仍保存于 `target/screenshot-isolated-app/shape-region-history-after-*/`。

双屏对照补验两条历史路径交错使用。在 PixPin 先按逗号打开旧画面，再按 R 可在该画面调整历史选区，旧画面的其他区域像素保持一致。之后按句号回到本次未选区的实时冻结画面，合成区与首次冻结的采样逐 RGB 一致。再按 R 从最新的区域记录开始。见 `target/screenshot-isolated-app/screenshot-history-reference-interleave-{96,120}/`。

最终隔离 Release `09044EDAE285550720239A42488231B16E461B7212DE5A333183EEEA798BEB64` 在 100%／125% 各完成多边形、手绘、多窗口三轮。第一次 R 按住并注入重复键，松手后才允许切换到更早区域。六轮都用两方向在矩形和异形间切换，并实际保存 PNG。多边形 213×138 和手绘 212×136 含半透明斜边，多窗口 217×140 含减选孔洞。每轮复用输出与原始遮罩逐 Alpha 一致；不透明 RGB 匹配滚动后的本次冻结画面，透明区的 RGBA 全零。125% 手绘另用两条异形记录在首次选择宿主内验证两个方向，画布未进入编辑。测试按键、原始截图和成品见 `target/screenshot-isolated-app/shape-region-history-verified-*/`。由于正在运行的程序锁住默认 Release 文件，原生实测使用独立链接产物。

同一构建回归纯矩形区域历史。两屏都通过首次 R、继续变更区域、Shift+R 和两端边界检查，保存的 171×124 PNG 与已知冻结图逐 RGBA 匹配。见 `target/screenshot-isolated-app/shape-region-history-rect-regression-{96,120}/`。Core 截图回归 132 项、UI 截图回归 152 项通过，UI 原有 3 项忽略。Core／UI／App 严格 Clippy、Slint 1.19.1 编译与提示渲染通过。

### 浏览历史冻结画面

按成功输出归档冻结桌面、窗口几何、指针及确认区域。应用共享持有原像素缓冲，最多保留 100 帧并按 512 MiB 计费；同一像素分配只计一次。左下角仍用一块指南面板，可用时增加逗号／句号提示。历史浏览通过会话和呈现请求隔离，切换期间暂停输入。旧画面可以重新选区和输出，实时功能由本次画面承接。

原生基线先保存矩形和带斜边的多边形，再滚动合成源两次。旧构建按逗号时未召回已保存的第一张历史画面，日志和源像素见 `target/screenshot-isolated-app/desktop-history-before-96/`。Slint 组件预览验证相关操作仍在同一块提示内，新增文案已更新十二语言。

首次新版原生对照在两屏都召回了旧多边形，但在历史画面按 R 时可用状态被旧窗口销毁流程清除。将该状态在建立新画布时交给四种截图模式，并在启动时将历史画面的候选限定为冻结窗口。原始失败见 `desktop-history-after-{96,120}/`。单独验证画面传递时，覆盖旧画面、较新画面、最早边界及返回本次冻结画面。浏览期间将合成源再移动 100px，返回画面仍保持第一次冻结的像素。从历史分别写出的矩形和多边形均与原 PNG 逐 RGBA 一致。见 `desktop-history-transport-96/`。

125% 屏追加多窗口历史及透明孔洞。旧构建恢复了源像素、尺寸标签和操作条，选区内仍被压暗。原生首帧交接阶段重绘的第一版在 125% 多窗口和手绘上仍有错位，100% 三种模式及 125% 多边形已完成 PNG 回归。进一步用相同选区右移再左移一像素，亮区立即恢复，导出 PNG 与历史记录的源 PNG 逐 RGBA 一致，问题集中在首次呈现遮罩。更新后的画布使用目标显示器的物理 DPI 生成范围和抗锯齿边缘，并在历史画面完成反馈后重绘最终遮罩。原始失败和定位采样见 `desktop-history-transport-windows-120/`、`desktop-history-dpi-*/`、`desktop-history-archived-window-probe-120/`。

最终隔离 Release `357DA3C7D8153E182D0365ECF1CDB86F83BB89D3A0798A5FBAB6840CBA5E3F9B` 在 100%／125% 两屏各通过多边形、手绘及多窗口各一轮，全部使用真实按键和保存。125% 的多窗口孔洞和手绘边缘首次出现即对齐，复测未移动选区。两屏均验证历史两端边界、在旧画面上用 R 切换选区，以及浏览期间合成源从 200px 滚到 300px 后用句号回到本次冻结的 200px 画面。每轮重存历史矩形（180×138）及异形，多边形（213×138）、手绘（212×136）、多窗口（217×140）的成品均与各自原 PNG 逐 RGBA 一致。原始 PNG、日志和脚本见 `target/screenshot-isolated-app/desktop-history-presented-{windows,freehand,polygon}-{96,120}/`、`desktop-history-presented-*.log` 和 `desktop-history-native.py`。默认 Release 路径由运行中的程序占用，本轮使用同次链接产物的隔离副本。

Core 截图回归通过 133 项，App 归档测试通过 1 项。最终两次遮罩呈现修改前，UI 截图回归通过 152 项、忽略 3 项。最终修改通过了 Core／UI／App 全目标严格 Clippy、Slint 编译和上述 Release 双屏原生复测。

### 从键盘直接选择标注工具

PixPin 3.6.6.0 在 100%／125% 屏使用真实 Shift+3 进入箭头工具，直接拖动即可画出箭头。对照资料见 [内置快捷键](https://pixpin.cn/docs/settings/built-in-shortcuts) 和 `target/screenshot-isolated-app/tool-shortcut-reference-normal-{96,120}/`。上轮 Lexift 隔离 Release 用自由手绘和多边形复现：确认选区后按同一组合，等待标注窗口超时。保留 `screenshot-tool-shortcuts-before-96/`、`screenshot-tool-shortcuts-before-polygon-96/` 和后者的原始日志。

Lexift 为十二个已有的标注工具接入 Shift 数字及两个符号键。确认异形选区后由原标注入口保留遮罩并选中工具；标注画布已经打开时使用既有工具变体切换。前台、菜单、拖动和文本编辑沿用原有输入判定。工具切换没有新增按钮或提示区域。

隔离 Release `B5B66331AADF6AF92F282D473BC11574331DC5ED9460994BF3B39864CEDD7916` 在两屏用快捷键完成矩形和三种异形的实际保存。异形成品还保留了减选孔洞及穿过孔洞的箭头。首轮与鼠标成品比较时，旧脚本按较宽的工具条定位，点中了相邻的荧光笔。改用本轮实际宽度命中箭头后，100% 多边形键盘与鼠标成品逐 RGBA 一致。原像素差异、修正夹具和结果分别见 `screenshot-tool-shortcuts-compare.log`、`screenshot-tool-shortcuts-correct-arrow-mouse/` 和 `screenshot-tool-shortcuts-correct-arrow-compare.log`。

同一构建还有两个呈现问题。首次框选时按 Shift+3 未激活工具，但松手时改变了定位器的颜色显示格式；取色区域原始差异见 `screenshot-tool-shortcuts-picker-before-order/`。组合键现在先经过定位器的修饰键跟踪，定位器据此区分单按 Shift 和工具组合键。进入异形标注时，工具虽然已生效，工具条仍可能显示该组默认图标。窗口隐藏准备时改为读取实际选择并安装图标。

最终隔离 Release `9F4CCD3455E46716B1C2FC4F6963615795F29B31BB4F623485C0E194DD51190A` 在 100% 和 125% 两屏各完成矩形、自由手绘、多边形和多窗口四种原生出图。异形确认后连续用快捷键切换工具、画出箭头、减选并保存，孔洞内无标注处为零 RGBA，穿过孔洞的箭头仍保留。最终 100% 多边形成品与正确选择箭头的鼠标样本逐 RGBA 一致。两屏工具条截图显示激活的箭头 SVG。首次框选时 Shift+3 前后取色区域逐 RGB 一致，单按 Shift 仍改变格式。见 `target/screenshot-isolated-app/screenshot-tool-shortcuts-toolbar-{picker,shapes}/`、同名日志及 `screenshot-tool-shortcuts-toolbar-compare.log`。

最终源码通过截图 UI 回归 153 项，3 项按原配置忽略；严格 UI Clippy、Slint 编译、格式与差异空白检查通过。原生复测使用同次链接的隔离 Release，系统中运行的实例继续持有默认输出路径。

### Alt+W 实时窗口贴图

旧隔离 Release 已显示首次框选画面并持有键盘焦点，按 Alt+W 后未出现实时贴图。首次脚本错误地等待另一屏的框选 HWND；按当前前台 HWND 识别框选宿主后重测并保留原始失败。见 `target/screenshot-isolated-app/window-pin-shortcut-before/`、`window-pin-shortcut-baseline-owned/`。

实现分为同一实时贴图流程中的整窗与局部。矩形和多窗口尚未确认选区时，以指针和冻结的顶层窗口顺序解析整窗。确认矩形、自由手绘、多边形和多窗口后，从确认范围取得外接矩形，并验证完整落在目标客户区。已有标注时快捷键直接捕获源窗口；「更多」菜单仍保留既有标注确认。启动失败各自回到首次框选或编辑画面，成功交接等待首帧实际呈现。参见[PixPin 原生入口对照](../planning/pixpin-shape-entry-research.md#窗口区域快捷键对照)。

隔离 Release `137E32DF5D85277BE2F4C5B04054B81E16EE87A5BFE517601BBB919B0370BAA1` 在 100%／125% 屏各完成九项原生验证。八项成功创建实时贴图，覆盖整窗、矩形、多窗口选前和选后、两种轮廓、已有标注及前后窗口重叠。源窗口关闭后保留最后画面，随后可以关闭普通贴图。其余两屏各一项在窗口失效后保留原框选宿主，并可用 Escape 退出。所有成功用例检测到了源窗实时像素变化，剪贴板序列保持不变。前后窗口重叠时捕获前方窗口。已有箭头的矩形通过 Alt+W 直接切至源窗画面，标注区域在贴图中匹配受控源色。

首轮 100% 手绘的脚本把指针采样的极值当作确认轮廓宽度，导致中心行覆盖检查提前失败。保留 `window-pin-shortcut-native-final/` 的原始图像和日志。复测区分轮廓平滑后的外接矩形和原始轨迹范围。源窗口最小化后，仍在两屏对手绘与多边形贴图的四角读到源色，证实斜边之外也属于实时矩形。证据见 `target/screenshot-isolated-app/window-pin-shortcut-native-verified/` 和同名日志。该构建中，未确认的自由手绘或多边形继续留在 Lexift 框选画面。参考程序在对应对照中结束了截图且未生成实时贴图。

Core 截图 133 项、实时贴图 4 项、Platform 窗口贴图 2 项、UI 截图 153 项通过；Platform 1 项与 UI 3 项沿用原有忽略配置。Core／Platform／UI／App 严格 Clippy、Slint 编译、格式和差异空白检查通过。默认 Release 路径由正在运行的实例占用，双屏验证使用独立链接产物。

### 未确认轮廓的 Alt+W 与截图标注历史

PixPin 3.6.6.0 在 100%／125% 两屏共八次以 `Alt+W` 退出未确认的轮廓，覆盖空白手绘、按住鼠标的手绘、空白多边形和已落点的未闭合多边形。没有生成贴图，剪贴板序列保持不变。旧 Lexift 隔离构建在两屏的空白手绘和多边形对照中均留在框选画面。Lexift 现在沿用原有截图取消流程，退役画布并丢弃已排队的草稿松手事件。确认轮廓仍可用 `Alt+W` 创建实时窗口贴图。

同一参考版本的矩形编辑里，`Ctrl+Z` 撤销最后一支箭头，`Ctrl+Y` 重做。再次撤销后按 `Ctrl+Shift+Z` 会清除剩下的箭头和两个历史分支；后续撤销、重做均无法找回旧笔迹。旧 Lexift 在相同操作中重做了第二支箭头。当前 Lexift 静态截图使用该按键重置标注历史和标注内容，保留确认选区与底图；重做图标提示显示 `Ctrl+Y`。文字编辑有焦点时仍由文字编辑器处理按键。参考及旧版证据见 `target/screenshot-isolated-app/` 下的 `window-pin-shortcut-draft-{reference,lexift-baseline}.log` 和 `screenshot-history-clear-{reference,lexift-baseline}.log`。

Core 全量 493 项、UI 截图回归 153 项通过，UI 截图 3 项沿用原忽略配置。Core／UI 严格 Clippy 与 Slint 编译通过。最终隔离 Release 链接产物的 SHA256 为 `6F75340888D9760F535179A8183E1676DA4AE967918D07501C6AD1913E859F78`。运行中的 Lexift 占用默认 Release 路径，原生脚本使用同次链接的独立文件。

系统更新前的原生用例在触发截图前受阻，合成源未取得前台。更新后使用相同 SHA256 构建复测。100%／125% 两屏共 12 项未确认轮廓及退出回归通过，覆盖松手事件已经排队的手绘草稿，验证画布销毁、前台归还和剪贴板序列。另做了 18 项窗口贴图回归，覆盖两种已确认的异形轮廓、矩形、多窗口及源窗失效。每屏八项成功呈现实时像素并冻结，另有一项在源窗失效后恢复框选。证据见 `window-pin-shortcut-{draft,confirmed}-resumed-native.log`。

同一构建在两屏各完成矩形和多边形的标注历史验证。实际画面显示清空后两支箭头均消失，撤销和重做不会找回旧笔迹，新画笔迹可撤销。两屏的矩形还验证了文字窗持有焦点时，`Ctrl+Shift+Z` 保留原标注和重做分支。首轮文字探针在冷字体目录仍准备时点击，未打开编辑器。复测在字体就绪后再点击并核对实际窗口焦点。证据见 `screenshot-history-clear-resumed-native.log`、`history-clear-font-ready.log` 及同名目录。所有脚本和原始日志保留在 `target/screenshot-isolated-app/`，重跑入口为 `replay-screenshot-keyboard-final.ps1`。

额外 UI 全量首测为 628 项通过、13 项忽略、2 项失败。旧画布用例在持有 Registry 可变借用时同步触发了 Escape 回调，已改为在借用结束后调用。提示用例原先要求面板高度固定增加 22px，已改为按宽度或高度验证布局扩展，并检查开始拖动后恢复原尺寸。首轮证据见 `screenshot-keyboard-ui-*-before.log`。全量重测首次链接与旧测试程序的诊断运行发生文件占用冲突，重试日志单独存为 `screenshot-keyboard-final-ui-all-relink.log`。

仅查询隐藏布局时，测试仍会读到上一次的条件行尺寸。按软件渲染器布局一帧后再查询，四种模式均通过，最终 UI 全量 630 项通过、13 项沿用原忽略配置。Windows 双屏另以同一 Release 验证矩形、手绘、多边形和多窗口共八轮。实际渲染的左下角各有一块连续提示，移入时收起，移出后原位恢复，WASD 各移动一个物理像素。证据见 `selection-help-resumed-native/`、`selection-help-resumed-native.log` 和 `selection-help-resumed-pixels-final.log`。

同一构建另核对手绘、多边形和多窗口确认后的六次悬停。实际工具条为一排图标，提示出现在工具条下方的独立窗口，未扩张工具条或改变画布前台。记录见 `selection-tooltip-resumed-native/` 及同名日志。Core／UI 严格 Clippy、格式和差异空白检查通过。

双屏三种异形各从同一排工具条实际完成加选、减选和 PNG 保存。每种模式两屏成品逐 RGBA 一致，减选孔洞为零 RGBA，新增区域匹配冻结底图。旧脚本按固定工具条宽度定位，点击到了相邻的绘图按钮。复测读取画面中的实际工具条左边界后定位，保留旧失败和新成品。见 `selection-dock-resumed-native.log`、`selection-dock-measured-retry/` 和 `selection-dock-measured-rgba.log`。

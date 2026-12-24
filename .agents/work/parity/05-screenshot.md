# 截图、异形选区与长截图

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 冻结底图与候选

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| S-01 | Alt+S 直接截图，标注工具条也可立即截图 | 保留独立快捷键与标注恢复 | 从无窗口、普通标注、折叠工具条、有编辑事务和贴图时分别进入。先收尾、排除辅助窗、同步桌面再冻结。已有桌面标注只合成一次，截图新文档独立。完成或取消后恢复原文档、参数、折叠与历史，进入鼠标操作，不凭空创建工具条 | `domain/screenshot.rs` `features/screenshot-hotkey.md` | [原生通过](../m10-results.md)、[原生通过](../m11-results.md)、待验 |
| S-02 | 截图菜单立即、3、5、10 秒延迟 | 保留非激活倒计时 | 开始前不查询或捕获。原应用可展开菜单、移动鼠标和切换前台。到期提示先退役再取当时桌面及指针，检查时间标记。取消不取图、不更新历史，重复请求不叠加。工具冲突给反馈 | `annotation/screenshot_delay.rs` `features/screenshot-delay.md` `releases/screenshot-delay.md` | [原生通过](../m10-results.md)、[原生通过](../m11-results.md)、待验 |
| S-03 | Alt+1 或标注工具条打开自定义截图 | 保留物理宽高、位置、锁比、交换、预设、延迟 | 立即、0.5、1、3、5、10、30、60 秒分别测。双固定直接确认。仅大小按光标屏放置并在过大时等比适配。仅位置可继续框选。开始才记住设置，取消还原，重启检查 | `annotation/screenshot_custom.rs` `windows/hotkey.rs` `features/screenshot-mode.md` | [原生通过](../m10-results.md)、待验 |
| S-04 | 保存物理区域预设，托盘和截图菜单可调用 | 保留基于屏幕布局的快捷复用 | 从已选区域创建、更新、重命名、删除，双击、Enter 和按钮调用，必须重新采集桌面。布局变化拒绝错位并可重新框选更新，负坐标和跨屏准确 | `domain/screenshot_presets.rs` `bridge/screenshot_presets.rs` `releases/screenshot-presets.md` | [原生通过](../m10-results.md)、待验 |
| S-05 | 命名参数预设与原区域预设、内置常用尺寸并存 | 保留共享管理和不同应用时机 | 添加名称和可选描述、编辑、复制、删除、确认重置、100 项边界、失效 ID。自定义截图可带延迟，尺寸面板仅填位置、宽高和锁比，保存预览仅用固定尺寸。管理器关闭回原草稿，应用前不改画面 | `annotation/screenshot_custom_presets.rs` `domain/screenshot_presets.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| S-06 | 冻结整个虚拟桌面，按屏呈现遮罩和反馈 | 保留物理像素坐标，平台采集与按需资源释放 | 生成不同 DPI 的标尺、负坐标、接缝和间隙，检查各屏真实首帧、顶部无白条、无预览控件混入。比较首开和重复 20 轮可交互时间。驱动重建、设备丢失、遮挡、权限失败时不提交黑图，能退出并恢复原界面 | `windows/screen_capture/capture.rs` `releases/screenshot-resource-lifecycle.md` `releases/screenshot-whitebar.md` `features/screen-interaction.md` | [原生通过](../m10-results.md)、待验 |
| S-07 | 默认自动识别窗口及内部元素，Tab 切为仅窗口，滚轮改变父子层级 | 保留按点异步查询，回退到整窗 | 有标题栏和阴影、嵌套同范围控件、最小化、隐藏、桌面、菜单、遮挡、无 UIA、超时逐例。最具体有效范围优先。同叶子保留层级，换元素重置。点击只消费已显示范围，迟到查询、跨屏离开、窗口或 PID 变化不改目标 | `domain/element_candidate.rs` `windows/screen_capture/elements.rs` `releases/screenshot-point-query-performance.md` `releases/screenshot-element-candidates.md` | [原生通过](../m10-results.md)、待验 |
| S-08 | 单击确认候选，拖动矩形，双击复制 | 保留抖动、单轴与手势优先级 | 按下后冻结候选，滚轮不改。两轴非零且至少一轴超过 2 物理像素才转自由拖框，包含首尾像素。折返至一行、一列、1×1 逐图解码。按系统双击间隔测试候选及已确认选区，不能和缩放或多边形闭合冲突 | `screen_interaction/selection.rs` `annotation/screenshot_click.rs` `releases/screenshot-window-candidates.md` | [原生通过](../m10-results.md)、待验 |
| S-09 | Ctrl+Tab 初选切模式，初次默认矩形，后续可记住偏好 | 保留四模式、反向与确认 | Ctrl 按住循环矩形、自由手绘、多边形、多窗口，Shift 反向，点击可高亮，松开生效，Esc 取消。切换清未闭合稿且底图不换，已确认后禁用。遮挡快照不可靠不进多窗口。保存预览或成功复制、贴图后可选下次模式及不再提示，写失败不改默认 | `annotation/screenshot_mode_offer.rs` `releases/screenshot-mode-switch.md` | [原生通过](../m10-results.md)、待验 |
| S-10 | 框选完成向编辑画布交接键盘和鼠标 | 保留一次性受控交接 | 拖选跨屏、点击候选、R 复用后立即按键。按松手屏或原键盘宿主选择，目标首帧准备后才退役原宿主。期间切到外部应用不抢回前台，旧激活回调无效，失败可主动点击继续 | `annotation/screenshot_focus.rs` `releases/screenshot-editor-focus.md` | [原生通过](../m10-results.md)、待验 |

## 精确选区与交互反馈

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| S-11 | 八向拖动、移动、鼠标与对象选择分离 | 保留光标与命中一致，拖动隐藏工具条 | Shift 限轴移动或调整成正方形，Alt 对称缩放，缩放中按住空格平移再松开续调。滚轮围绕中心各边 1 px。取消或丢捕获还原确认范围，工具条位置恢复，已有标注不随选区移动 | `domain/region_selection.rs` `releases/screenshot-region-adjustment.md` | [原生通过](../m10-results.md)、待验 |
| S-12 | 方向键微调，WASD 移真实指针，Ctrl+A 切换整屏 | 保留本地按键，不注册全局钩键 | 方向键移动 1 px，Shift 收对应边，Ctrl 扩对应边。多键、重复、边界、最小尺寸、失焦回滚。WASD 在拖动中也可微调 1 px。Ctrl+A 交替选择当前与全部显示器，长按不重复，进程内保留顺序。输入、菜单和拖动不误触键盘微调 | `annotation/screenshot_keyboard.rs` `screen_interaction/mod.rs` `releases/screenshot-keyboard-adjustment.md` | [原生通过](../m10-results.md)、待验 |
| S-13 | 尺寸标签跟随实际选区同帧更新，左下角操作提示按模式变化 | 保留单宿主与提示避让 | 跨屏快速拖动和缩放，逐帧对比边框和尺寸。标签优先上、左、右、下再内侧，旧帧不接受点击。提示靠近收起、离开恢复，菜单和文字输入期间隐藏。空格切工具条，控件与提示均不得入成品 | `screen_interaction/size_label.rs` `screen_interaction/screenshot_help.rs` `releases/screenshot-same-frame.md` `releases/screenshot-help.md` | [原生通过](../m10-results.md)、待验 |
| S-14 | 点击尺寸标签输入物理宽高和有符号 X／Y，固定两组字段可独立开关 | 保留编辑草稿与移动面板 | 默认选宽度，Tab 遍历，Enter 应用。空值、小数、零、溢出、负坐标、交换宽高均测。取消、外点、失焦或输出不误提交。标题拖动可跨屏，拖动中 Esc 恢复原位置，再按取消草稿。旧回调无效 | `annotation/screenshot_size_input.rs` `annotation/screenshot_size_drag.rs` `releases/screenshot-size-panel.md` `releases/screenshot-size-input.md` | [原生通过](../m10-results.md)、待验 |
| S-15 | 侧边按当前比例加锁，尺寸面板内联动及交换 | 保留比例与物理选区共同校验 | 拖四边固定对边，拖角固定对角，边界与半像素舍入无累计漂移。面板清空、非法值、同时改位置与大小、取消未提交比例。单边 Ctrl／Shift 微调与锁比拖动分别校验。侧边锁定仅限当前会话 | `domain/region_aspect.rs` `domain/region_selection.rs` `releases/screenshot-aspect-lock.md` | [原生通过](../m10-results.md)、待验 |
| S-16 | 15×9 像素取色网格、单按 Shift 切 RGB／HEX，P 切坐标基准 | 保留冻结原色与位置读取 | 跨屏采样缺失边格、负坐标、透明中心和预乘颜色。C 复制颜色，Alt+C 复制坐标，成功退出，失败保留，按住不重复。单 Alt 切辅助线，组合键不误触。颜色和坐标模式进程内保留，辅助线随会话结束 | `screen_interaction/pixel_picker.rs` `domain/pixel_sample.rs` `releases/screenshot-pixel-picker.md` | [原生通过](../m10-results.md)、待验 |
| S-17 | 矩形圆角、阴影、描边、自动应用及选色器 | 保留实际像素预览和持久化范围 | 滑动或左右键微调，Esc 收起，取消拖动回滚。圆角默认 0，上限 256 px 和短边一半，尺寸不变。阴影／描边强度至 50，四边等量外扩，尺寸标签仍显示原选区。色谱、亮度、六位 HEX、回车、取消、关闭效果及重启测试，PNG 透明与贴图一致 | `domain/screenshot_rounding.rs` `domain/screenshot_decoration.rs` `annotation/screenshot_style_color.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| S-18 | 冻结鼠标指针，反引号、更多菜单或异形按钮切换，默认关闭 | 保留独立图层 | 冻结时指针形状、热点和位置与受控桌面相符，移鼠标不改变。仅覆盖选中像素，新增标注在其上。刷新及倒计时使用新时刻，批量按区域分别裁切。取色、识别和马赛克不采样指针，输出及恢复历史含对应像素 | `domain/screenshot_cursor.rs` `windows/screen_capture/cursor.rs` `releases/screenshot-cursor.md` | [原生通过](../m10-results.md)、待验 |
| S-19 | 单击、F5 或按住刷新底图，保留编辑 | 保留整帧提交与失败回滚 | 双屏时钟夹具和贴图，按住后松开看最后完整画面。已标注层、比例、工具和撤销不变，旧桌面标注只合成一次。取色、OCR、效果、输出与新指针同一版本。更改物理布局或 DPI、单屏呈现失败、取消时不混帧，不更新历史或 R | `domain/screenshot_refresh.rs` `lexift-app/src/screenshot_refresh.rs` `releases/screenshot-refresh.md` | [原生通过](../m10-results.md)、[原生通过](../m11-results.md)、待验 |

## 异形与批量

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| S-20 | 多窗口按冻结时可见部分点选，也可拖框包含桌面 | 保留可见像素和遮挡可靠性检查 | 叠放不透明、半透明、完全遮挡窗口、附近与远处浮层。点击排除被挡部分，拖框保留实际覆盖像素。前后快照矛盾时拒绝不可靠合成。负坐标与屏间空隙按透明通道检验 | `domain/screenshot_windows.rs` `releases/screenshot-multi-window.md` | [实际失败](../style-save-results.md)、[自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[环境未覆盖](../style-save-results.md)、待验 |
| S-21 | 多边形单击顶点、双击末点、Enter 或右键闭合 | 保留非零环绕与可调折线圆角 | 未满三点、重复点、双击补末点、蝶形和星形测试。两点后预览，角半径 0 至 10 px 默认 5。核对星心、斜边抗锯齿及孔洞，改设置下次生效，未确认不得改变成品 | `domain/screenshot_polygon.rs` `domain/screenshot_area_raster.rs` `releases/screenshot-polygon.md` | [原生通过](../m10-results.md)、待验 |
| S-22 | 自由手绘按住描边、自动闭合、隐藏后可重绘 | 保留连续笔迹与外接矩形回退 | 交叉、重复绕行、快速采样和超限输入。右键中断可重画，松手确认。外接框外点击收起轮廓。重画前输出用外接矩形且不保留原孔洞。与多边形框外点击保留原状分别断言 | `domain/screenshot_freehand.rs` `releases/screenshot-freehand.md` `releases/screenshot-interaction-rework.md` | [原生通过](../m10-results.md)、待验 |
| S-23 | 加选、减选、预览、取消和重新框选 | 保留同一透明遮罩 | 多个不连通区域、嵌套孔洞、屏幕间隙、细边、连续加减，核对实际有效范围。落笔前取消、手绘中取消、折线不足三点、有效折线闭合、进入标注后调整分别回归。控制条和尺寸在调整时收起，恢复时不污染底图或已有标注 | `domain/screenshot_combine.rs` `domain/screenshot_outline.rs` `annotation/screenshot_mask_adjust.rs` `releases/screenshot-selection-combine.md` | [原生通过](../m10-results.md)、待验 |
| S-24 | 确认后拖动轮廓，方向键移动，框内右键重选 | 保留按模式命中和捕获恢复 | 透明孔洞内可拖动，图形随动但取样为新位置的冻结像素，标注保持桌面坐标。多窗口框外拖边角，分离块首次外侧松手还原外接矩形。多窗口矩形可键盘扩缩。取消、丢捕获及拖动中按输出键逐例测 | `domain/screenshot_windows.rs` `screen_interaction/selection.rs` `releases/screenshot-masked-annotation.md` | [原生通过](../m10-results.md)、待验 |
| S-25 | 异形确认后直接标注、识别、贴图和复制 | 保留共享覆盖率，明确命中与回退 | 实心部分中键贴图，孔洞不触发中键。外接矩形内双击可复制。逐像素比对可视选区、PNG、剪贴板与贴图透明边缘。标注只显示在范围内，调整保留历史。返回选区前确认清除。贴图首帧失败或复制失败可重试 | `domain/screenshot_mask.rs` `releases/screenshot-masked-copy.md` `releases/screenshot-masked-pin.md` | [原生通过](../m10-results.md)、待验 |
| S-26 | 多区域按创建顺序分别保存 PNG，允许重试未完成项目 | 保留与多窗口合图的差异 | 拖多个矩形、重叠选中最新、缩放移动、Delete 后重排。选择目录取消返回编辑，Enter 启动，全部来源同帧。部分成功后中断、重名和改目录重试无重复覆盖，每个成功项单独入历史，不改变单区 R | `domain/screenshot_multi.rs` `releases/screenshot-multi-region.md` | [原生通过](../m10-results.md)、待验 |

## 输出、恢复与文件

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| S-27 | Enter 或 Ctrl+C 复制，Ctrl+S 保存，Ctrl+Shift+S 快速保存，Ctrl+T 贴图，Shift+C 识别，L 长截图，G 录屏 | 保留共享入口与上下文判定 | 矩形及异形逐项测试画布和工具条焦点、重复键、边缘、正在调整时的范围快照。异形长截图和录屏取外接矩形。Ctrl+W 结束会话，Esc 按草稿、菜单和模式处理，不拦截外部应用 | `annotation/screenshot_keyboard.rs` `features/screenshot-mode.md` | [原生通过](../m10-results.md)、待验 |
| S-28 | 按住笔画或多段线待落点时输出 | 保留操作时刻的明确提交规则 | 普通未松手笔画用 Enter、复制和保存仅含已确认部分。Ctrl+T 使用已显示笔画。多段线只包含已落点线段。笔画右键提前完成，后续松手不重复。测试失败后可重试，取消不新增历史 | `annotation/screenshot_keyboard.rs` `releases/screenshot-masked-annotation.md` | [自动化通过](../m10-results.md)、[原生通过](../m10-results.md)、待验 |
| S-29 | 保存预览冻结成品，静态和长图共用 | 保留输出状态独立于编辑状态 | 预览可见后画布退役或隐藏。文件名换行、Enter 提交、目录浏览取消、同名二次明确替换、原子写失败和重试。宽高按像素或百分比、比例锁、复原及预设，换单位不漂移。关闭静态预览结束截图，从独立编辑器返回时恢复同一视口 | `annotation/screenshot_preview.rs` `bridge/screenshot_save_preview.rs` `ui/screenshot-save-preview.slint` | [原生通过](../m10-results.md)、[自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| S-30 | 常用保存路径标签与粘贴文件地址 | 保留目录与文件名分离及安全校验 | 新建、改名、切换、确认删除标签，重启后目录文件仍在。Ctrl+V、Shift+Insert 试单个文件、带引号路径、file URL、空格转义、无效盘、网络目标、编码斜线和普通文字。合法后缀同步格式，仅显式保存才写文件 | `domain/screenshot_save_paths.rs` `bridge/screenshot_save_preview.rs` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、[环境未覆盖](../style-save-results.md)、待验 |
| S-31 | PNG 和 JPEG，异形用透明 PNG | 保留无损和有损不同语义 | 独立解码核对尺寸、透明孔洞、直通 Alpha、半透明边缘和 JPEG 质量 95 白底。测试 JPG／JPEG 大小写、格式与后缀冲突、写入中断、同名竞争、取消以及 4000 万像素上限。历史保留压缩前可编辑资源 | `windows/annotation_save.rs` `features/image-save-formats.md` `releases/image-save-formats.md` | [原生通过](../m10-results.md)、[自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| S-32 | 快速保存 PNG、更改共用目录、可配置文件名前缀 | 保留静态、采集长图、长图编辑器统一目标 | 首次选择、再次免对话框、更改取消和重启复用。中文、内部点、空白、设备名、1 至 32 字符边界及非法字符校验。旧默认 Lexift 加时间戳，冲突从 -2 顺延不覆盖，普通保存和批量命名独立 | `domain/screenshot_save_name.rs` `releases/screenshot-save-prefix.md` `releases/quick-image-save.md` | [原生通过](../m10-results.md)、[自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md) |
| S-33 | 复制后自动保存、贴图并复制均默认关闭 | 保留可选副作用，独立报告部分失败 | 启用无目录时先选目录，取消保留旧值。复制成功后自动保存同图，故障不影响粘贴。队列满给明确反馈，退出取消待处理项。贴图已成但复制失败可从贴图重试。分别检查矩形、异形及长图，不凭复制图标判成功 | `lexift-app/src/screenshot_auto_save.rs` `releases/screenshot-auto-save.md` | [自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、待验 |
| S-34 | R／Shift+R 复用几何，逗号／句号浏览冻结画面 | 保留几何、整帧和可编辑图片历史各自边界 | 同一几何配不同色标时间帧，各自向前向后到边界。历史帧禁刷新、长截图、录屏和实时窗口贴图。切回本次画面清旧选区。对应容量、重启及失败规则见历史矩阵 | `lexift-app/src/screenshot_frame_history.rs` `releases/screenshot-region-history.md` | [原生通过](../m10-results.md)、[自动化通过](../style-save-results.md)、[原生通过](../style-save-results.md)、待验 |

## 长截图

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| S-35 | 长截图入口与启动偏好，采集前已有标注需确认 | 保留纵向、横向、等待和显式开始／停止模式 | 等待时 L 或开始采首帧，A 启动自动。拖手柄只改位置，跨屏保持物理尺寸，落入空隙还原。拖动 Esc 退出。新鲜首帧成功才清已确认的截图标注，失败保留旧编辑 | `domain/long_capture.rs` `annotation/screenshot_long.rs` `releases/screenshot-long-capture.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| S-36 | 实时观察底层应用，控制条、预览和遮罩不得入图 | 保留鼠标穿透和捕获排除 | 验证底层程序真实收到点击、拖动与滚轮。控制条在区外和不得不在区内时均测试，排除失败时拒绝污染输出。移动工具条不随进度重置，窄屏完整一排，失焦后快捷键归还源应用 | `windows/screen_capture/long_capture_native.rs` `releases/screenshot-long-redesign.md` `releases/screenshot-long-toolbar.md` | [实际失败](../scrolling-picture-results.md)、[原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| S-37 | 拼接沿单轴可从正文中间向两端扩展，首次拼接后锁定轴 | 保留已确认像素和双向预览 | 可编号行列夹具从中部下上、右左，再逆向返回，预览绿框跟随，尺寸不重复增加。验证接缝逐行逐列无漏重、边缘不偏色，显示器变化暂停。重复纹理、动态内容、无法唯一定位时不误拼，可输出最后确认部分 | `domain/long_capture.rs` `releases/long-capture-bidirectional.md` `releases/long-capture-horizontal.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| S-38 | 纵向固定页眉页脚、横向固定列独立保留 | 保留固定区与滚动正文分离 | 自制文档和表格两边固定标尺、中间连续编号。首尾固定区域各出现一次，变化或正文歧义不破坏已确认结果。长于屏幕时预览指示省略方向并跟随当前位置，无法定位隐藏绿框 | `releases/screenshot-long-fixed-bands.md` `releases/long-capture-horizontal-fixed-columns.md` `domain/long_capture.rs` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| S-39 | A 或按钮自动滚动，按真实目标退避和停止 | 保留逐步确认和手动续接 | 纵向向下、横向向右，5 秒内校验实际接收应用与鼠标，逻辑跨度分档，输入间隔至少 110 ms。暂时停顿后可继续，目标丢失、回到历史位置、匹配超时、用户移出再移回、切前台、暂停再继续均验证，不得对错误目标滚动 | `domain/long_capture/auto_scroll.rs` `windows/screen_capture/long_scroll.rs` `releases/long-capture-horizontal-auto-scroll.md` `releases/screenshot-long-auto-scroll.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| S-40 | J／K 裁上／下或左／右，可选自动回滚裁剪 | 保留菜单、键盘和持久化偏好 | 前后两端过量采集后回到已确认位置。自动滚动先停并结算，裁剪保留当前画面和固定区域，末端可继续拼接。位置歧义时拒绝裁剪。自动裁剪默认关闭，开启后重启复核 | `domain/long_capture/workflow.rs` `releases/screenshot-long-live-trim.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| S-41 | 暂停保留结果，L 清空后重新采集，可不再提醒 | 保留无损暂停与清空的区别 | 确认取消不丢进度，确认清空回等待态，原尺寸读数暂留，L 或 A 重启用新画面。不再提醒重启生效。关闭响应快捷键后控制条忽略含 Esc、Ctrl+W 在内的按键，鼠标仍可完成 | `annotation/screenshot_long.rs` `ui/long-capture-confirmation.slint` `features/screenshot-mode.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |
| S-42 | E 进入独立编辑器，Shift+C 识别整图，也能复制、保存、快存和贴图 | 保留共享快捷键和有界输出 | 独立解码每种成品，与完整编号图对照，OCR 必须覆盖首尾。预览失败和取消目录保留冻结结果供重试。更改目录后可继续手动采集。测试 3200 万像素、增长轴 32768 px、512 MiB 独立预算边界，达到限制后仍能完成已采部分 | `lexift-app/src/screenshot_long.rs` `domain/long_capture.rs` `features/screenshot-mode.md` | [原生通过](../scrolling-picture-results.md)、[自动化通过](../scrolling-picture-results.md)、待验 |

## 证据边界

旧版按点元素识别专项不是标签的同机实测。该轮三屏首开中位数／P95 为 316.21／329.29 ms，重复为 309.76／321.92 ms，未达到当时重复 250 ms 的目标。测量终点应包含整组桌面读回、交互反馈与实际可输入，不能仅凭内部派发时间。区域复用的后期代码支持异形，早期个别模式文档中“仅单区域”的说法应另行实测。保存预览的关闭语义以当前入口为单位复测，不能直接套用早期原生对话框取消规则。

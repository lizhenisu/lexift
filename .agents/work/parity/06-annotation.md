# 屏幕标注与共享文档

[总表及判定口径](README.md) · 每项均以独立候选包重新验证。

## 进入、交互与历史

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| A-01 | Alt+A 打开或退出标注，工具条可拖动、收起、展开 | 保留只在需要时创建，不强占源应用焦点 | 首次调出时继续移动鼠标。双屏负坐标和边缘拖动，Esc 在抓取中恢复起点，丢捕获保留当前位置。折叠只留拖动和展开，收起关闭参数层但不结束草稿，展开保留文档、参数与历史，新会话默认展开 | `annotation/toolbar_workflow.rs` `annotation/annotation-toolbar-preparation.md` `platform/mouse-input-isolation.md` | [原生通过](../m11-results.md)、待验 |
| A-02 | 工具分组、二级参数、三级选择和延时提示 | 重做为 GPUI Kit 有语义的菜单及按钮 | 首次展开、切换组、键盘导航、外点、Esc、底部翻转与窄屏滚动。图标有可访问名称，停留约一秒显示提示，移出、按下、滚动或关闭取消。禁用项不响应输入，提示不裁切、不抢焦点、不进入导出 | `annotation/tools.rs` `annotation/annotation-dropdown.md` `annotation/annotation-hints.md` `releases/annotation-menu-latency-2026-10-12.md` | [原生通过](../m11-results.md)、待验 |
| A-03 | 鼠标操作与绘制工具作用域不同 | 保留模式和每张画布的输入边界 | 桌面标注模式切换后下层夹具在笔迹和空白处实际收到点击、拖动及滚轮，回绘制后底层不收到。截图只动选区，贴图只穿透该目标，工具条可操作。切换清旧选择、控制点和参数目标，历史不丢 | `domain/annotation.rs` `annotation/canvas_input.rs` `releases/mouse-mode-validation.md` | [原生通过](../m11-results.md)、待验 |
| A-04 | 对应工具可命中对象、移动、八向变形或调节点并删除 | 保留命中顺序、物理坐标和操作光标 | 重叠、放大、跨屏、边角控制点、旋转后文字和擦除过的对象逐个命中。空白十字、内部四向、控制点方向正确，拖离目标维持当前光标。取消、丢捕获、换工具后旧松手不重提。同工具再点回鼠标模式 | `annotation/gesture.rs` `annotation/annotation-cursor.md` `domain/annotation.rs` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、待验 |
| A-05 | 静态截图内 Shift 加数字、减号、等号选工具 | 保留按物理键识别，合并菜单与快捷键命令 | Shift+1 至 0 依次为几何、折线、箭头、序号、铅笔、荧光笔、马赛克、文字、橡皮擦、聚光灯，减号水印、等号放大镜。已激活工具再次按键保持。确认异形后首按直接进入，文字输入与草稿不被劫持 | `annotation/screenshot_keyboard.rs` `releases/notes/release-notes-v0.0.1-rc.18.md` | [原生通过](../m11-results.md)、待验 |
| A-06 | 撤销、重做、删除和清空，静态截图有独立清空快捷键 | 保留每份文档独立的有界事务 | Ctrl+Z、Ctrl+Y 和按钮覆盖创建、样式、几何、编号、擦除、裁剪、方向、颜色与水印。相同值或取消保留重做，新提交清分支。Ctrl+Shift+Z 在静态截图清标注和两栈、保留底图选区，在其他编辑器重做。验证过期 ID 不复活、参数和按钮同步、输入框优先 | `domain/annotation/history_tests.rs` `annotation/annotation-history.md` `releases/annotation-redo.md` | [原生通过](../m11-results.md)、待验 |
| A-07 | 多工具共享数值、开关及颜色调整 | 保留一次连续调节一次撤销 | 点击、滑杆、直接输入、滚轮、Enter、失焦和取消逐种覆盖。无效数值、无效颜色保持旧值。HSV 色谱与亮度、带或不带井号的六位 HEX、灰阶往返同步。切页或换对象后旧菜单不可操作新目标，数值联动不回写旧草稿 | `annotation/parameter_transaction.rs` `annotation/annotation-numeric-ui.md` `annotation/annotation-color-picker.md` | [原生通过](../m11-results.md)、待验 |
| A-08 | 文字、水印、序号共用本机字体目录 | 保留按需后台加载与可见故障恢复 | 正常启动及只打开菜单不扫描，首用并发请求合并。加载中关闭、重开，失败显式重试，无默认家族时回退，长名称稳定排序且去重，选择不丢。渲染、导出字形一致，不为每次拖动扫描 | `annotation/font_service.rs` `annotation/font_workflow.rs` `annotation/annotation-fonts.md` `releases/annotation-font-background-2026-10-12.md` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、待验 |

## 图形、笔迹与效果

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| A-09 | 矩形、椭圆，边框或填充 | 保留宽度、虚实线、圆角及颜色 | 五种线型逐一预览导出，宽度 1 至 100、圆角 0 至 100，填充禁边宽、椭圆禁圆角。反向拖动、挪动、变形与跨屏后边界像素稳定，禁用项不误改其他参数 | `domain/annotation.rs` `ui/annotation.slint` | [原生通过](../m11-results.md)、[自动化通过](../m11-results.md)、[实际失败](../m11-results.md)、待验 |
| A-10 | 矩形、椭圆聚光灯 | 保留暗幕强度与可选边框 | 0 至 100% 强度，无边框、圆角矩形、椭圆、多对象重合和跨屏。孔内外实际像素和边缘平滑一致，编辑、撤销、导出无双重叠暗或残影 | `domain/annotation.rs` `annotation/annotation-numeric-ui.md` | [原生通过](../m11-results.md)、待验 |
| A-11 | 铅笔自由画和荧光笔线段、矩形 | 保留五种线型及半透明覆盖 | 高速曲线无断点、圆端和连续虚线。铅笔完成后不可选改，后调参数仅影响下一笔。荧光笔每对象按 77／255 合成，线段端点可调，矩形有八向和四角统一半径。交叠按对象核色，不暴露旧版不可用的正片叠底 | `annotation/drawing.rs` `annotation/path.rs` `annotation/annotation-brushes.md` | [原生通过](../m11-results.md)、待验 |
| A-12 | 直／曲线箭头，起终点与中间控制点 | 保留点击预览和拖动两种创建 | 按下后小位移、远离再返回、松手端点及点击二次确认逐测。端点包含无、开口箭、普通箭、实心箭、实心／空心圆、实心／空心菱形、横端。静态截图选中箭头滚轮调宽，连续不足一秒合并撤销，未选只改下次笔宽 | `domain/annotation.rs` `tests/interaction.rs` `annotation/screenshot_keyboard.rs` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、待验 |
| A-13 | 多段折线、多点曲线、端点和箭头开关 | 保留临时预览和已落点区分 | 首点、两点、重复点、交叉多段、Esc 结束、按住输出和取消。已落点线段可完成为一个可撤销对象，跟指针段不进入输出，拖节点后形状和命中同步 | `annotation/path.rs` `annotation/tests/interaction.rs` `features/screenshot-mode.md` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、待验 |
| A-14 | 放大镜选择采样区和展示区 | 保留形状、连接样式、缩放、阴影、抗锯齿及是否含标注 | 倍率 1 至 8、步长 0.01，检查居中不跳。矩形和椭圆、普通／点／框／无连接、局部擦除与两区异屏。底图变动时实时桌面更新，静态编辑器保持冻结取样，移动不递归采入自身或工具条 | `domain/annotation.rs` `annotation/mosaic_lens.rs` `windows/annotation_gpu/lens.rs` | [原生通过](../m11-results.md)、待验 |
| A-15 | 文字原位编辑、旋转、缩放和链接箭头 | 保留字号、字体、样式、底色、描边、连接与选择 | 中英混排、中文候选框、跨行选择、光标跟随、Ctrl+Enter 提交、Esc 丢草稿。粗斜体、描边宽 1 至 20、底色透明度／圆角／内边距、转动后拖动箭头和控制点、巨大字号裁切。旧文本目标删除后迟到编辑不复生。非整数比例下核对相邻物理落点的文字混色 | `domain/annotation.rs` `annotation/text_workflow.rs` `ui/annotation-text.slint` `tests/text_and_focus.rs` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、[实际失败](../scrolling-picture-results.md)、[原生通过](../scrolling-picture-results.md)、待验 |
| A-16 | 水印编辑、时间模板、平铺及指定位置 | 保留模板与应用时刻冻结值 | 测试 11 种时间预设、跨秒应用、取消和恢复。平铺、四角、上中、下中及中央，字体 5 至 144、颜色和透明度。进入菜单后 Esc 先关菜单，关闭后按原内容导出不随时间漂移 | `annotation/watermark.rs` `ui/annotation-text.slint` `domain/annotation.rs` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、待验 |
| A-17 | 序号按下即显、拖放、手选下一编号、局部增减 | 保留五种形状和五种编号格式 | 实心圆、白边圆、空心圆、纯数字、方形，数字、罗马、大小写字母、中文数字。Z 到 AA、多位不裁切，默认 1。创建拖动仅一次撤销，Esc 和丢捕获回滚编号，改已有项不重排后续 | `domain/annotation/sequence.rs` `annotation/annotation-sequence.md` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、待验 |
| A-18 | 序号说明、多行输入、连接箭头和引导线 | 保留说明独立样式和箭头控制 | 编辑、取消、空说明、手动颜色与继承色，字号比 60／80／100／125／150%，字形和描边。拖动说明整体移动，末端保持屏幕位置。弯曲和拉直控制点跨屏两侧都刷新，撤销还原 | `lexift-ui/src/annotation/sequence.rs` `annotation/annotation-sequence.md` `tests/text_and_focus.rs` | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、待验 |
| A-19 | 马赛克、模糊均有区域与圆形笔刷 | 保留实时桌面与冻结图片不同来源 | 底层标尺切色、滚动、窗口遮挡、工具条重叠、跨屏及设备失败。像素块和模糊强度可见变化。区域可修改，笔刷完成后仅可擦除或撤销。采集失败不静默输出未处理敏感区域，检查失败反馈与重试 | `domain/annotation/mosaic.rs` `annotation/mosaic_worker.rs` `windows/annotation_gpu/blur.rs` | [原生通过](../m11-results.md)、待验 |
| A-20 | 独立贴纸，方格玻璃和磨砂，区域或笔刷 | 保留不依赖底图的确定性纹理 | 固定种子重复导出一致，修改纹理大小、不透明度、圆角和笔刷直径。重叠笔段不重复叠加，区域变换纹理和擦除同步，笔刷不可选，采集不可用仍能使用，缓存上限可验证 | `domain/annotation/sticker.rs` `annotation/annotation-sticker.md` | [原生通过](../m11-results.md)、待验 |
| A-21 | 橡皮擦笔刷、矩形及清空 | 保留局部非破坏覆盖和本次矩形连续编辑 | 矩形松手立即有八个缩放点及四个圆角点，空白创建后移到已有对象。取消只回到本次调整前。重复空擦不记历史，下一次擦除固定上次结果。旧擦除不伤新对象，普通清空可撤销，放大镜部件、水印和笔迹单独检查 | `domain/annotation_erase.rs` `annotation/erase.rs` `annotation/rectangle-eraser-editing.md` `releases/rectangle-eraser-editing-2026-10-12.md` | [原生通过](../m11-results.md)、待验 |

## 输出与资源

| 编号 | 旧版行为或新增场景 | 对齐方式 | 复测步骤与通过条件 | 依据 | Next |
|---|---|---|---|---|---|
| A-22 | 普通桌面标注保存完整显示器画面 | 保留以主工具条中心所在显示器为准 | 物理分辨率含任务栏，按点击时冻结草稿、样式和 DPI，取随后的完整帧。独立解码 PNG／JPEG 对比全部效果、擦除和水印，排除控制点、光标与浮层。取消和失败不改撤销栈，导出后原编辑继续，外部前台不被夺回 | `lexift-app/src/annotation_export.rs` `annotation/export_render.rs` `annotation/annotation-download.md` | [原生通过](../m11-results.md)、待验 |
| A-23 | 动态画布、连续笔迹与高成本效果共存 | 验证 GPUI 呈现边界，仅按实测瓶颈引入原生表面 | 编号帧背景和连续笔迹，测输入到可见像素、帧间隔与 P95、漏帧、过期显示、GPU 和内存。换屏、缩放、驱动恢复、反复关闭。必要时分开看绘制、桌面合成及捕获延迟。一个绘制区域只有一个呈现方 | `windows/annotation_gpu/scheduler.rs` `windows/annotation_gpu/recovery.rs` `refactoring/annotation-refactor.md` 计划 | [自动化通过](../m11-results.md)、[原生通过](../m11-results.md)、[实际失败](../m11-results.md)、待验 |

## 证据边界

旧版的“鼠标模式可编辑任意对象”在后续版本已撤回。旧版穿透证据中，部分测试只在 Debug 做过，新版必须以 Release 下层输入计数和独立画面为准。历史 GPU 给出的捕获或内部提交间隔不等于实际显示延迟。

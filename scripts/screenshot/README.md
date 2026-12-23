# 双屏物理截图与实际输出

使用与[框选翻译](../recognition/README.md)相同的本地 OCR 归档与 `freeze.exe`。桌面操作仅可串行，来源必须是双屏合成窗口。主程序禁止读取其它窗口。需要 100% 和 125% 两屏左右相邻。

```powershell
cargo build --release -p lexift-next --bin lexift-next --features native-tests --locked
$binary='target/release/lexift-next.exe'
$packages='target/m9/ocr/<校验批次>/packages'
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Check
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language zh
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language en
```

原生热键、窗口布局、UIA 控件、按键鼠标、手势、聚焦和多屏交接使用实际 Windows 会话。脚本断言截图成品在系统剪贴板和原生保存窗口之前分流到测试目录的 PNG，再由 GDI+ 独立解码，OCR 复制目标对比合成原文摘要。未验证真实图片粘贴、系统保存对话框、其它屏幕排列或其它图形驱动。证据保留在 `target/m10/screen/<UTC>`。

## 专项

`All` 覆盖常用截图、帧、贴图、键盘、数值编辑、自定义与区域预设。另分别附加参数重跑以下独立场景。每次独立启动，固定检查 Alt+Space、Alt+1、Alt+A、Alt+S、Alt+T、Alt+X 的可用性。所有脚本只允许作用于测试程序的自有控件和指定夹具。

- `-Suite Folder` 初始无快速保存目录，取消后再选择、换屏复用。文件夹选择只读隔离的标记文件。
- `-Suite Offer` 开启异形提示。分别检查 Esc、WM_CLOSE、预览内选择、成功复制与下次模式。配置检查独立于窗口退役。
- `-Suite Delay` 覆盖取消、3 秒、半秒。`-Suite AllDelays` 包含八档真实定时、前台保护和变色复核。
- `-Suite Masks` 在确认手绘图形后减选、加选、拖动和方向键平移，逐点检查透明孔洞、分离块和抗锯齿。`-Suite Cursor` 验证捕获指针和下次默认关闭。
- `-Suite Batch` 测试多区域重叠删除、跨屏、取消、第二个写入失败和中途停止。切换目标目录后只重试剩余项。`-Suite Hold` 检查按住时持续刷新、松手后冻结及短按一次刷新。
- `-Suite InkDesktop` 检查 Alt+A 被动打开、绘制拦截、真实底层窗口在笔迹处收到点击拖动和滚轮、折叠状态、桌面笔迹进入新截图、F5 及撤销历史。夹具只统计自己两个色卡客户区收到的鼠标消息，不记录键盘、指针坐标或其他程序信息。
- `-Suite InkDelay` 从标注工具条测试取消、3、5、10 秒，`-Suite InkSave` 在普通保存预览中取消、重开和生成整屏 PNG。使用前以 `pwsh -NoProfile -File scripts/ocr/freeze.ps1` 重建支持计数的同版源夹具。启用 `recording-images` 测试构建时附加 `-SceneProof`，读取被排除的工具条自身 GPU 画面。绘制层和桌面不参与此读回，成品另行解码。
- `-Suite InkGrip` 从折叠拖柄开始，检查窗口原生移动、Esc 取消、双向跨屏与重新展开。`-Suite InkText` 将 Unicode 草稿的整屏保存和提交后的屏幕选区逐像素比较，不代表输入法组合。`-Suite InkSeam` 双向横跨不同 DPI 的边界绘制，校验两侧与边界像素。
- `-Suite InkBindings` 在已确认的静态选区检查顶行 12 个 Shift 组合和再次按键行为，避开源夹具文字框后核对整张 PNG。`-Suite InkFocus` 检查水印和数值输入退回后的 Enter。`-Suite InkFields` 检查错误数值和颜色、修正、撤销重做以及实际笔宽。
- `-Suite InkSpot` 检查多聚光灯共用强度与各自边框和圆角。`-Suite InkPaint` 检查荧光笔交叠与铅笔线型。`-Suite InkErase` 检查按住取消、笔刷、矩形移动与新画笔。
- `-Suite InkHistory` 从桌面标注打开图片历史，检查前后台切换、窗口复用和原笔迹撤销。
- `-Suite InkKeys` 只开隔离设置，暂时占用可用的 Alt+F8，检查 Esc、快捷键冲突、只读锁回退、重试、进程重启与恢复默认键。使用前确保没有其他前台测试。
- `-Suite Targets` 及 `-Suite WindowMode` 需事先构建 [desktop_probe](../desktop-capture/run.ps1)。只对自有的嵌套窗口和原生按钮验证元素层级、仅窗口、模式切换，以及遮罩的像素范围。
- `-Suite Loop -Cycles 60 -MeasureIdle` 在每块屏幕反复创建和关闭，保留空闲后一次首次恢复耗时。

原生通过的具体场景、未覆盖项及首次失败记录见 [M10 报告](../../.agents/work/m10-results.md)。

### 截图识别

单独运行 `-Suite Text` 复核两屏矩形选区识别、结果被动展示、键盘选择、复制和返回焦点。先通过 `pwsh -NoProfile -File scripts/ocr/freeze.ps1` 重建合成色卡，再运行 `-Suite OcrMask`。后者用 `--ocr-window-source` 创建普通顶层窗口，仍仅允许夹具进程参与捕获。依次对多边形、手绘和窗口选区挖孔、识别空白、补回源文字、添加实心遮挡、直接复制与打开结果，最后确认焦点、尺寸和撤销栈。两组的复制均采用测试配置里的校验摘要，禁止将其作为系统剪贴板读写通过的证据。

### 标注成品专项

下列组合分别使用单独的 `-Suite` 值。每次仅运行一组，在每屏上使用受控色卡，按 `-Language` 分开验证。只对测试配置目录内的图片或摘要做检查。各组的样本、失效复现和未测范围参见 [M11 记录](../../.agents/work/m11-results.md)。

- `InkTips` 在起点和终点分别检查九种符号的唯一性、线条中心、轮廓和空心部分。用 `InkArrow` 检查单击预览、滚轮分组与拖动各控制点。用 `InkPolyline` 检查多点、退格、完成、调整节点和排除预览段。
- `InkLens` 检查独立来源与展示区、形状、连接、倍率和标注开关。用 `InkMosaic` 检查区域和笔刷的马赛克、模糊及处理范围外对照。用 `InkTexture` 检查方格玻璃、磨砂和重复输出。

- `InkHeld` 在画笔仍按下时发出 Enter、复制、另存、快存、贴图或结束手势。可用 `-During` 单列一种动作。仅在自有顶层测试窗口且没有操作者按键时调用按住辅助方法。核对每次请求时第一笔始终保留。Enter、复制、另存和快存排除仍在绘制的第二笔。贴图和右键完成包含第二笔，右键完成后还须能按两步撤销和重做。最终输出由独立像素断言检查。
- `InkFamilies` 核对文字、序号和水印独立的字体选择、异步扫描和重开。`InkWatermark` 检查平铺、单点位置、时间、取消与撤销。`InkNumbers` 检查五组外观和编号、续号与重新编号。
- `InkCaption` 在序号中编辑混合文字和换行，检查焦点、取消、重入、颜色、引导线及实际成品。默认等待首行和换行逐项可见。附加 `-Burst` 时取消中间的查询和等待，控件值完全匹配后仍要检查导出图片中的跨行高度。用 `-ReverseDisplays` 调换主副屏次序。复现输入顺序问题时针对每种语言独立重复。
- `InkOrder` 每屏 12 次，在连续 Unicode 输入后紧跟 Enter、Backspace 或 Ctrl+A，检查同一受控编辑框的最终值、Esc 取消及关窗成品中没有残留文字。两种顺序测试只保留长度、匹配结果和换行位置。真实组合输入走 [IME 脚本](../appearance/ime.ps1) 单独核验。

### 光标命中与可见笔迹

- `InkPointer` 逐点验证系统实际使用的标准光标句柄。首次移动后停住等三次读数，随后检查矩形八个控制点、内部、外部、拖动和按 Esc 取消后再松开。保存取消后的隔离合成图片并检查填充范围。
- `InkCadence` 在四个独立高度按目标 120 Hz 发送水平移动。每次确认窗口、位置、焦点和修饰键。只在夹具选区内采样一行，保留时间、可见点序号和计数。屏幕采样有自身延迟，也会合并连续的帧。不要把观察间隔当作交换链提交间隔，或把多点同时出现视作硬件丢帧。
- 两个场景均在各自进程内运行双屏。先用 `-Language zh`，再用 `-Language en -ReverseDisplays`。提前记录受控宿主的 SHA256。每轮目录内同时保留应用直接输出的 `*-output-raw.png` 和 GDI+ 读回的 `*-output.png`。原始输出和受控场景全部留在 `target/`。
- 用 `python -I -B scripts/screenshot/test_ink.py -v` 校验分析器和 FFmpeg 依赖。再以 `python -I -B scripts/screenshot/verify_ink.py --sha256 <预先核对的摘要> <目录时间戳> ...` 复算时钟、采样序列、光标和像素。校验器只接受 `target/m10/screen/` 下的受控成功记录。FFmpeg 从标准输入独立读两份 PNG 并逐像素比对。缺少原件、顺序错位、读数回退、透明孔洞、断线或取消残留都视为失败。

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

#### 异形截图的识别输入与取消恢复

`-MaskAudit` 在 `OcrMask` 原有直接复制、查看、手动复制和撤销流程中增加检查。使用同一份 `native-tests` 构建和新鲜隔离身份。二进制文件须在 `target` 下，不能是构建缓存的硬链接。每条命令串行执行，自动使用独立的时间戳目录。

```powershell
python -I -B scripts/screenshot/check-mask.py --check
python -I -B scripts/screenshot/pair_image.py --check
foreach ($lang in 'zh','en') {
    pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language $lang -Suite OcrMask -MaskAudit
    pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language $lang -Suite OcrMask -MaskPair
}
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language zh -Suite OcrMask -MaskRetire
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $binary -Archives $packages -Language en -Suite OcrMask -MaskRetire -ClosePending -ReverseDisplays
```

- 每种语言各有 42 份观察记录。每个 DPI 下分别检查斜边多边形、手绘和普通窗口模式。先在色卡文字四周多减去 28 个物理像素，再只向外补回 15 个像素。核对挖空、补回、按 Esc 取消、直接复制失败、重试成功、被动查看和撤销标注。
- 识别模块在真正的检测输入处按顺序计算 RGB 摘要，包含竖屏切片的重叠行。测试程序另按选区覆盖范围重建 Alpha 平面，核对与模型入口一致。离线校验器在文字完全挖空时，用固定色卡和 Alpha 逐像素计算白底 RGB 并比较完整摘要。另查多边形斜边正中半覆盖的像素、窗口模式的每个物理端点和补回后仍存在的透明环。补回后的无标注输入是同一轮取消、故障、重试、查看和撤销的基准。
- 取消测试只延后真实模型已成功识别的结果，最长 15 秒。收到取消信号后仍返回该结果，观察同一个截图窗口、标注、未授权复制和过期结果窗口。故障测试只独占本次隔离目录中的 `capture-text.tmp`，核对失败提示、零写入，以及释放文件后无需重新选区就能复制成功。
- `-MaskAudit` 和 `-MaskRetire` 首先复制一张 245 × 117 的合成小图。核对每次操作前的选区、冻结帧、图片历史数量和图片记录身份，再用 R 恢复原尺寸，确认图片历史只有原记录。测试不访问系统剪贴板。每块色卡上限为 8,388,608 像素，单次最多记录 16 段检测摘要输入。
- `-MaskRetire` 只测第一次识别。默认在 125% 屏上按 Esc，`-ReverseDisplays` 改从 100% 屏启动。`-ClosePending` 改为关闭本应用的辅助截图窗。之后不重试识别，核对本进程发出的 120 秒空闲释放标记和释放前后资源计数。此项只证明程序执行了释放请求，完整内存趋势需另测。
- `-MaskPair` 在同一选区中点选两张不同的普通顶层色卡。先挖空第一张文字并确认无文字反馈，再加入另一张卡，核对唯一一次新复制的文字摘要。第二张也挖空后必须再次没有文字。最后单独按 Enter 输出图片并反方向重做。独立解码每个 RGBA 像素，检查两块底色、两个孔洞、未覆盖区域以及双向一致性。此处查看成品的透明像素，只有 `-MaskAudit` 检验模型入口的白底合成。整个外接框每轴最多 8192 像素，合计不超过 16,777,216 像素。

`--check` 只运行内存对照。Windows 验证退出后自动离线核对。若停在 `mask-replay`，可用 `--measure` 查看具体判据。正式复核完整结果须使用 `--verify`，其中时间戳取自 `target/m10/screen/<UTC>`。

```powershell
python -I -B scripts/screenshot/check-mask.py --verify '<UTC>' (Get-FileHash -LiteralPath $binary).Hash
# 双窗口批次使用单独的像素复核命令
python -I -B scripts/screenshot/pair_image.py --verify '<PairUTC>' (Get-FileHash -LiteralPath $binary).Hash
```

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
- 当前 `InkCadence` 还记录每次采样的七个时刻，依次为等待开始、等待结束、输入前保护检查完成、移动返回、读取像素前的遮挡检查结束、读回并刷新完成、颜色扫描完成。记录只含时钟和可见进度。使用 `verify_ink.py --timing --sha256 <摘要> <时间编号> ...` 强制要求完整分段。所有采样都与已发送移动、首次可见序号及时间交叉验证，包括没有新增像素及最后一次移动后的采样。等待超时量只计算进入等待后额外消耗的时间，不重复计算前次读回。耗时含测试线程被调度出去的时间。旧记录缺少分段时仍可用原命令复核。
- 两个场景均在各自进程内运行双屏。先用 `-Language zh`，再用 `-Language en -ReverseDisplays`。提前记录受控宿主的 SHA256。每轮目录内同时保留应用直接输出的 `*-output-raw.png` 和 GDI+ 读回的 `*-output.png`。原始输出和受控场景全部留在 `target/`。
- 用 `python -I -B scripts/screenshot/test_ink.py -v` 校验分析器和 FFmpeg 依赖。再以 `python -I -B scripts/screenshot/verify_ink.py --sha256 <预先核对的摘要> <目录时间戳> ...` 复算时钟、采样序列、光标和像素。校验器只接受 `target/m10/screen/` 下的受控成功记录。FFmpeg 从标准输入独立读两份 PNG 并逐像素比对。缺少原件、顺序错位、读数回退、透明孔洞、断线或取消残留都视为失败。

### 说明文字和输入次序的原始图片复核

使用本机 Python 的 NumPy 和 FFmpeg。实机部分必须串行操作本轮专用程序及合成窗口。每个场景先用简中再用英语，分别调换主副屏次序。示例中的 `$exe` 是核过 SHA256 的 native-tests 宿主，`$archives` 是本工作树内的受控资源，最后两个标识来自各轮证据目录。

~~~powershell
python -I -B scripts/screenshot/test_caption.py
$sha = (Get-FileHash -LiteralPath $exe).Hash
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $exe -Archives $archives -Language zh -Suite InkCaption -Burst
pwsh -NoProfile -File scripts/screenshot/run.ps1 -Binary $exe -Archives $archives -Language en -Suite InkOrder -ReverseDisplays
python -I -B scripts/screenshot/verify_caption.py $sha $captionStamp $orderStamp
~~~

`InkCaption`、`InkOrder`、`InkPointer` 和 `InkCadence` 都保存原始 PNG 及 GDI+ 读回图。校验配置、真实原件哈希和新文件身份，检查图像结构、像素、操作顺序与显示器。序号说明另查编辑器换行位置、两行填色、白描边、移动后的蓝色序号、下引导线和旧位置的残留。取消文字时逐像素检查整张底图。光标和连续笔迹调用原有检查器复核动作、输入和呈现时间。只有输入次序样本，不能替代真实中文输入法测试。

这四种场景都从 Alt+S 进入。仅当 Alt+A 确实由外部程序持有时，可用 `-BusyAnnotation` 在独立临时配置里将标注改绑至空闲的 Alt+F7。测试前、运行中、输出前及退出后均检查外部占用，没有向该按键发送输入。该组不计入默认快捷键验收。

### 字体检索、组合标注和水印

- 先运行 `python -I -B scripts/screenshot/test_font_docs.py`。真实验证使用 `pwsh -NoProfile -File scripts/screenshot/font-docs.ps1 -Binary <隔离验证宿主> -Sha256 <事前核实的摘要> -Dpi 96 -Language en`。依次跑 96 和 120 DPI、`en` 和 `zh`。只在 Alt+A 已被其他程序占用时加 `-BusyAnnotation`，Alt+1 与 Alt+A 都已占用时用 `-BusyBindings`。两种模式都只在本次受控配置里将标注映射为 Alt+F7。不发送外部已占用的按键。
- 使用专属合成来源和隔离复制通道。屏幕底部 605 × 335 的区域必须是已知底色。用 `-Untouched` 可单独检查打开字体框后无修改回车的效果。完整运行检查三类字体的初始值、筛选、无匹配、翻页、选择、放弃、跨语言和再次打开，记录输入框、选区尺寸与工具条的相对位置。实看 `field-*.png`、`empty-*.png` 及原图。
- 运行 `python -I -B scripts/screenshot/font_docs.py --measure <时间编号> <事前核实的摘要>` 独立复算 `target/m11/font-docs/` 中的受控记录。用 FFmpeg 独立解码九张 PNG，对照文字、序号和水印三个色带的像素变化，检查仅一个工具改变时其余图层未变、重开和重置、另一块屏幕的历史副本以及同一字体中英文别名的逐像素一致性。水印按非背景像素检查相对完整显示器的中心与边距，容差 1 px。顶部和角落的固定位置及跨屏裁剪由 Rust 像素回归单列。

### 水印的实际位置与时间

用 `run.ps1 -Suite InkWatermark` 各跑一次双语双屏，用 `-ReverseDisplays` 调换首屏。Alt+A 被外部占用时，本组和 `InkFamilies` 同样可用 `-BusyAnnotation` 切换本次临时配置。先核对宿主 SHA256，使用测试归档和受控的整屏窗口。每屏保留无标注参照、平铺、七种固定位置、一次真实模板、一次字面量参照，共 11 个原始 PNG，均在 `target/m10/screen/` 下。每次复制前后核对来源和输出身份，使用独立的测试出口。

- `python -I -B scripts/screenshot/test_watermarks.py` 验证错误边距、缺字、错误时间、未跨秒、越界和无效测量。
- `python -I -B scripts/screenshot/watermarks.py <时间编号> <事前核实的摘要>` 独立校验。检查 CRC、完整压缩流和 FFmpeg 解码。七种固定位置与未标注底图逐行比较，定位所有变化的像素，检查边距、中心和各处字形的一致性。平铺从九个分区分别取样。
- 真实点击 11 种时间预设，在同一文档确认。控制器用应用前后同一秒的毫秒区间限制预期结果。跨秒后再改字体、大小、颜色、透明度和位置。第二份文档用系统日期生成相同内容的字面量，另带 9 行毫秒参照。等宽字形与整数行距用于逐行比较。毫秒按各列独立解析，必须与应用时间相符。只把合成时间和画面保存在本地证据区。若应用确认恰跨两秒，保留该组为无法比较的记录，重新运行完整用例。

### 中文组字与超长草稿

在上述受控测试窗口内使用 `InkIme` 和 `InkLimit`，分别跑简体中文与英语，第二遍加 `-ReverseDisplays` 交换屏幕次序。有外部程序占用 Alt+A 时先验证 Alt+F7 可用，再传 `-BusyAnnotation`。只用专用测试镜像、事前核实的二进制摘要、已验证的测试归档和空的本次配置。实际输入和成品解码串行执行。

- `InkIme` 先在同屏受控 Win32 EDIT 上获取拼音输入法的真实行为，再在标注输入框核对 Esc、Enter、Ctrl+Enter 与第二行空格选词。检查候选窗相对位置和焦点。只保存几何、动作和合成成品。直接 Unicode 对照的编辑器截图在没有候选窗时采集。无法出现候选窗时保留一轮环境记录，不更改系统输入设置。
- `InkLimit` 用 UIA ValuePattern 将 65536 和 65537 字节的固定字符串一次写入本次测试进程中有焦点的字段。检查精确回读、完成按钮、错误提示位置、Ctrl+Enter 保留草稿、Esc 取消、撤销状态和缩短后的鼠标提交。与独立键盘提交的同内容成品逐像素比较。耗时从调用开始到值回读成功，不包含后续控件布局或显示延迟，也不访问系统剪贴板。
- 运行 `python -I -B scripts/screenshot/test_ime.py` 检查离线负控。使用 `python -I -B scripts/screenshot/verify_ime.py <程序 SHA256> <时间编号> ...` 独立复算对应批次的证据。检查启动参数、对照组、显示器顺序、输入状态、间距、PNG 和独立解码像素。不同界面语言允许选择不同的默认字体，在每组相同语言和 DPI 内比较。

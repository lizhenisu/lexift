# 图片编辑、贴图与管理窗口原生矩阵

在未锁屏、空闲的 Windows 会话中，使用 PowerShell 7.4 或以上版本。测试机需要有 96 和 120 DPI 显示器、Python 3、空闲的 Alt+Space。先运行离线检查，再使用当前工作树生成的、启用了 native-tests 的 Release 可执行文件。脚本使用独占桌面，不能与其他交互测试并行。

    pwsh -NoProfile -File scripts/picture-ui/run.ps1 -Check
    pwsh -NoProfile -File scripts/picture-ui/run.ps1 -Binary target/m10/lexift-next-native.exe -Deep

默认组合为简中、英语和两块屏幕，共 12 个独立进程。每个进程使用一次性受控测试配置和自己生成的输入。可在 PowerShell 中用以下命令复测特定组合。

    & ./scripts/picture-ui/run.ps1 -Binary target/m10/lexift-next-native.exe -Cases editor -Dpi 120 -Languages zh -Deep
    & ./scripts/picture-ui/run.ps1 -Binary target/m10/lexift-next-native.exe -Cases pin,text,policy -Dpi 96 -Languages en

## 边界和证据

- 每次运行在 target/m12/ui 下建立唯一目录。session.json 记录二进制摘要，profiles.jsonl 将本轮对应到 target/m3/profiles 的合成配置，checks.jsonl 记录检查与受控输出，result.json 记录状态或首个失败断言位置。保留失败试次，不覆盖它们。
- 启动前验证目标文件在工作树 target 内，拒绝重解析点。加上专用 --test-profile，核对 ready 文件匹配新 PID 后才寻址窗口。退出仅用自有测试进程的面板。异常清理仅针对测试创建的进程实例。桌面坐标和鼠标位置在 finally 恢复。
- 不查询或写入用户的剪贴板、文件、历史或设置。文中“复制”在应用内执行完整渲染或文字选区提取，使用受控文件或固定内容判定替代系统剪贴板。选择文件和原生文件覆盖的系统交互须单独验收。
- UIA 和按键、鼠标均限制在自有测试进程和合成前台夹具。截图前后验证客户区、排除遮挡并为透明区域垫入中性背景。未捕获桌面其余内容。失败时不写 UIA 的任何正文、用户路径或异常详情。
- 离线 -Check 检查脚本依赖和独立 PNG 解码器的正负样本。它不产生真实桌面、DPI 或像素上屏证据。

## 主要断言

| 模块 | 受控操作和结果 |
| --- | --- |
| 编辑器 | 任务栏窗口角色、最小化恢复、小窗控件位置、标题栏热区、物理尺寸、缩放、旋转、撤销重做、裁剪取消、等比尺寸联动、覆盖取消、另存、绘制、关闭提示与保留编辑 |
| 文件 | 独立 zlib 解码器检查整张 RGBA、CRC、像素位置、半透明度和透明孔。JPEG 经 GDI+ 复核格式、尺寸、白底合成和五组色块。-Deep 额外应用鼠标裁剪与画笔，另存后逐像素比对源矩形和笔迹覆盖范围。最终确认输入文件未改变 |
| 图片贴图 | 辅助窗不抢焦点、物理拖动、二级菜单返回、缩放、方向、转换时复用同一 HWND、完整像素复制、关闭及恢复 |
| 图片策略 | `-Cases policy` 检查 4 条阴影边带的像素渐变、所有权、置顶与显隐，确认外沿与内容不重叠。六种倍率、锁定、五档透明度、完整源复制、穿透后底层测试窗口的左右键、拖动和滚轮、恢复及销毁 |
| 文字贴图 | 真实鼠标拖选片段、全选、Ctrl+C 与合成标记，包含原始 CRLF、空格和表情字符。切换置顶和在管理窗口中关闭 |
| 管理与定位 | 精确命令选中、列表项、空格隐藏、按钮还原、定位边框不夺焦点并自动消失、逐项关闭、Esc 退出 |

## 实时贴图和大图

```powershell
cargo build --locked --release -j 2 -p lexift-live-pin --features native-tests --example probe
# Cargo 输出可能是硬链接。请将新构建复制到 target 下的独立新文件。
$probe="target/m12/live-$([Guid]::NewGuid().ToString('N')).exe"
Copy-Item -LiteralPath target/release/examples/probe.exe -Destination $probe
& ./scripts/picture-ui/stream.ps1 -Binary $probe -Loops 10
& ./scripts/picture-ui/stream.ps1 -Binary $probe -LifecycleOnly
$appCopy="target/m12/host-$([Guid]::NewGuid().ToString('N')).exe"
Copy-Item -LiteralPath target/release/lexift-next.exe -Destination $appCopy
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 96,120
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Cases large -Dpi 120 -Deep
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Cases policy,reopen,across -Dpi 96,120
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Cases cycles -Dpi 96 -Cycles 100 -Settle
```

实时贴图要求先按[受控桌面文档](../desktop-capture/source.ps1)的路径编译普通顶层窗口夹具 `desktop_probe.exe`。应用内测试从原截屏入口启动，分客户区和整窗。源窗口换色后必须看到新帧，再分别主动冻结或关闭源。确认 HWND 沿用，并在 GDI+ 解码最终 PNG 后核对原分辨率和最后呈现的颜色。

`stream.ps1` 只对指定测试进程自己启动的编号色块窗口采集。DPI 96 使用 1900×1020，DPI 120 使用 1920×1080。默认两屏、无遮挡和全遮挡共 40 轮，每组至少 4.5 秒。检查从 WGC 到工作进程交付的变化帧数，最低门槛 27 fps。此速率不等于 GPUI 实际上屏率。工具不接收外部 HWND 或源 PID。`-LifecycleOnly` 另用同一程序创建 800 × 500 的小窗口，逐次在改动之前重验 HWND 及 PID，检查最小化、恢复、缩小越界、还原、双向跨 DPI、关闭。每次恢复以收到首个符合原始标记和当前尺寸的帧为准。

`-Cases large` 使用逐行压缩的四色夹具，默认六种尺寸，从 1 MP 至 40 MP 及两种 600 px 宽的长图。窗口首次适应和 1:1 画面都必须含四色，导出后使用 GDI+ 解码，600 × 32768 由 WIC 解码，与独立合成器的完整 RGBA SHA256 比较，并检查全部边角和中心接缝的 16 个像素。`-Deep` 额外测试半尺寸、还原和 40 MP 半尺寸的预算拦截。资源取样分打开、发布、关窗，GPU 计数仅按当前受控 PID 查询。每次使用全新的进程和合成配置。

单独 CPU 对照使用 `measure.ps1`。先执行 [独立图片验证](../picture/check.ps1)构建 `picture_fixtures`。复制到本工作树下未占用的 `target/m12/picture-fixtures-release.exe`。运行 `-Check` 获取 SHA256 并与基线比对，之后以 `-Sha256` 提供预期值。默认每个尺寸 5 轮，每轮独立进程。脚本不打开窗口、不触碰剪贴板、不调用 Cargo。认定 40 MP 半尺寸被预算拒绝时，仅说明保留原始内容并触发容量保护，不记作半尺寸计算完成。

`-Cases geometry`、`alpha`、`through` 可分别复测完整策略中的几何、透明度、穿透分支。各自保留原始失败。`across` 以同一受控窗口进行真实跨显示器拖动，逐次检查捕获归属和松开后状态。`cycles` 核对一次完整恢复及再次关闭，每轮校验贴图、菜单及阴影 HWND 销毁。`reopen` 不装入预填历史，先保存非等比成品，再分别打开历史编辑器和贴图，区别原始可编辑文档和实存像素。

在 `target/m12` 保留多个 CPU 对照二进制时，`measure.ps1 -Sample picture-fixtures-<构建标识>.exe -Sha256 <摘要> -Loops 5 -StressHalf` 会在完整流程后另起进程验证 40 MP 纯算法缩小，逐像素检查千万个输出像素。此项不经过文档预算预检，和编辑器交互结果分开记录。

`-Cases stack` 从合成文字来源建立 20 张贴图，核对第 21 张被拒绝与旧窗口保留，再混入一张新图片检验批量显隐、管理顺序及退出。`-Cases through -ExpectThroughTip` 还核对开启穿透后的提示、焦点保护及自然消失。穿透测试发送鼠标事件前，必须确认前台、命中目标均为受控接收窗口，并且接收窗口位于测试贴图正下方。跨 DPI 拖动前复核点击归属，移动前重验捕获者。

`-Cases appearance` 依次检查六种强调色和系统模式。在每个受控窗口读取“保存”按钮的原生范围，按浅色或深色目标核对预设颜色，保存实际客户区。系统模式仅确认出现两种对应值之一，不据此认定跟随主题变化已验收。

## 容量、输入及窗口协作

各场使用采集打开之前已记录 SHA256 的独立宿主，控制串行。以下是可分别选用的命令。

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases bytes,stack
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases gesture,viewport,cropPin,colors,navigation
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Cases managed,closeLive,shutdown
```

- `bytes` 从面板合成来源读取 2,048 行中英混合文字，每行包含 CRLF。Ctrl+A 和 Ctrl+C 后只在原始 UTF-8 与独立计算的固定摘要完全相符时建立空标记。另用多 1 字节的合成选区验证拒绝、原贴图仍在、提示明确。检查实际标题拖动和滚轮。与 `stack` 的数量上限分开。管理列表定位到最后一张图片，再切回文字，确认七个整行、选中身份和逐项显隐。
- `gesture` 检查一档、四分之一档、固定鼠标锚点。调整阴影、倍率及锁后从另一个 DPI 的工作区发出恢复，复核原工作区、物理位置和最终 RGBA。`viewport` 使用 3000 × 1600 的独立四色夹具，检查 200% 普通贴图受预算限制，编辑放大超过 1000% 时 HWND 大小不变。平移、取消裁剪后读取四色交界，最终复制仍核对全部 480 万像素。
- `cropPin` 复核编辑中的 Shift+F10、右键定位、菜单导航和 Esc，检查裁左边后原窗口左上不动，保存文件逐像素匹配对应原图，再扩回整图并撤销重做。`colors` 复核旋转、两轴翻转、锁定后的调色和恢复。亮度、对比度各九档均读取真实屏幕色块与透明度，最终组合成品逐像素比对独立 PNG 解码结果。
- `navigation` 复核独立编辑器的菜单键、Shift+F10、右键选中颜色、范围上下限、跨屏后倍率、撤销和输出。与贴图编辑区的精度边界分开判定。
- 实时窗口的 `managed` 保持管理器打开直至合成源结束并自动冻结，检查同一行和同一原生窗口。`closeLive` 检查关闭确认取消与确认关闭，`shutdown` 在仍采集时退出。后两种都要求合成源仍能独立响应下一次换帧。仅测试进程可关闭自己启动的探针。

`-Cases inkPin,inkScale` 比较原始尺寸及文档实际缩放到 274 × 164 后的同一条 144 px 画笔轨迹。编辑中直接保存并读回每个 RGBA 像素。记录改变位置、红色覆盖量及笔画中段的有效厚度。隐藏再恢复标注时核对真实客户区。原始尺寸另验证隐藏后的复制等于未标注原图。最后关闭、恢复，确认原窗口已销毁，新一张仍有可见标注且从空撤销栈开始。

`-Cases exif` 使用 GDI+ 生成 320 × 192 四色 JPEG，在 APP1 中写入八种 EXIF 方向之一，文件名沿用有意不匹配的合成 PNG 路径。先由 GDI+ 确认每个原始标签。每个方向单独启动编辑器，在确认输出 PNG 后逐像素反推原图坐标，与独立 JPEG 解码结果比较。Alpha 必须全不透明，单个 RGB 通道误差上限为 8。

`inkScale` 的无笔迹底图及 `-Cases enlarge` 的 560 × 336 成品另由 Python 计算完整 RGBA。参考算法只在夹具的常色区边界分段积分。缩小时取目标像素在原图中的映射面积，放大时取目标中心周围一原图像素宽的面积，边缘采用最近像素。先预乘、聚合并按半值进位，再转为直通颜色。尺寸变化与笔画覆盖分别计分。

## 非整数缩放后的参数与文字

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh,en -Dpi 96,120 -Cases inkCustom,inkRetained
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh,en -Dpi 96,120 -Cases glyph,glyphTurn
```

- `inkCustom` 在贴图的画笔工具输入 9 px，再把文档从 400 × 240 调为 274 × 164。新笔迹中段 121 列按最终像素测宽，同时核对显隐、还原和原图内容。
- `inkRetained` 先在独立图片上画一个 12 px 宽的矩形，再做相同的缩小操作。旧边框应缩至约 8.22 px。选中已有边框，直接确认标为 8 的整数输入。两份输出逐像素对照，下一次撤销必须直接回到 400 × 240，重做恢复小图。
- `glyph` 与 `glyphTurn` 分别在原始文档、缩小后右转的文档中输入相同的中英混合样本。先与解析计算的空白底图逐像素对照，检查文字覆盖及位置，再双击重开文字框，测量输入框锚点并比较撤销和重做后的每个像素。输入由受控 Unicode 事件产生，不能计入系统输入法组词验收。

`glyphIme`、`glyphImeTurn` 和 `glyphPinIme` 分别检查原图、缩小旋转及贴图编辑时的系统中文输入。使用 `-Cases glyphIme,glyphImeTurn,glyphPinIme` 时只向已核验进程、焦点和输入框的测试编辑器发送拼音按键。测试窗口的键盘语言必须已是简体中文。测试不切换布局，不读取其他窗口或候选内容。仅在空格提交的合成目标和后续数字完全一致后截取自有窗口并核对结果。若语言不符或环境无法提供当前输入模式，保留失败阶段，不能计为系统输入法通过。

笔画的颜色门槛仅记录可见实色部分。新笔迹另在原图透明孔内，对 42 列分别积分 Alpha，检查与预设宽度相差不超过 0.45 px。文字在固定纯蓝色块内，逐像素用红通道复原覆盖比例，再独立预测绿色和蓝色通道。各通道量化误差及重采样后误差需在 2.1 以内，红色峰值至少 210。常规和输入法两种文字的 96 DPI 未变换样本对应完整像素面积约 274 和 292。缩小后旋转、不同 DPI 和主题均沿用各自未变换基准，允许面积误差 5%。

### 默认标注工具条

输入前，用受控窗口的已知绿色右下角确认源图物理边界，先在画布内确定位置再平移到屏幕坐标。相对来源左上角固定点击 (26, 32)。记录 `-source.png` 的 SHA256、实际位置及与原屏幕坐标取整方式的差值。独立检查器用 FFmpeg 解码该客户区并核对右边和底边两侧，拒绝偏移、越界、遮挡和缺少选中状态的回执。缺少来源图的早期运行保留其当时的验证结果，不能证明此项通过。

文字提交后，在居中、原始物理倍率的受控画面检查默认工具条。对照 400 × 240 原图和 164 × 274 旋转图，测量工具条到图片底部和状态栏的物理间距。底边内侧的 32 × 2 绿色区必须完整，外侧 32 × 2 区不得延续绿色。这一约束适用于能容纳图片与两行工具条的初始视口。用户拖动或放大后可自由叠放。

顶栏铅笔和工具条文字按钮须同时报告选中。使用[选中图标检查](../appearance/Pixels.cs)，把内区每个像素投影到已知选中背景色与强调色之间。三通道误差均须在 3 以内，至少一半像素为背景，最深笔画覆盖率达到 90%，覆盖率达到一半的像素数至少等于 20 乘以缩放倍数的平方。这样可核验抗锯齿边缘、主题和实际笔画。用 `pwsh -NoProfile -File scripts/appearance/check.ps1` 在内存中检验细笔画、空白、整块填充、过浅和单点色差，再运行下面的原生路径。

### 隔离测试机

原生测试构建使用编译工作树中的合成配置。把同一文件复制至已审查的离线测试机时，[配置定位](../../crates/app/src/entry/fixture.rs)以该测试副本对应的 `target` 目录为准。这条路径限于独立图片和图片贴图的测试启动。运行映像位于 `target/m10/`，进程工作目录须为 `target/m12/ui/` 的本轮直接子目录，配置须已存在于同一棵目录下的 `target/m3/profiles/`。检查配置名中的语言、DPI 和随机标识，拒绝重解析点、外部工作目录、真实剪贴板、选区来源、OCR 档案及翻译端口。其他原生测试仍使用原工作树。正式构建没有该入口。

只能在允许回滚的专机中使用合成样本。检查应用、脚本和独立解码器的 SHA256。运行时禁止抓取整个桌面。只保留通过来源检查的客户区截图、四个合成 PNG 和不含正文的核验回执。实际输入目标与候选消失的验证仍按上节执行，不能以设置的界面语言推定当前输入法。

## 文档实际像素尺寸

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases dimensions
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases dimensionPaste
```

`dimensions` 检查宽高输入框的键盘顺序和联动、负数和中英文小数拒绝、容量提示、弹层拖动及 Esc 回滚、失焦保留、原始比例、取消不清重做、再次确认同值不写撤销。1 × 1 的最终 PNG 与原图各区域预乘面积积分得到的独立参考逐通道核对。

`dimensionPaste` 仅用于已确认包含合成尺寸来源的 `native-tests` 镜像。每次只向该进程已聚焦的宽度输入框发送粘贴指令。来源由本组隔离证据目录的固定标记决定，既不读取系统剪贴板，也不把任意文本作为模拟载荷。检查多行文本不会被拼成一个数字、小数不被截断、来源版本变化后拒绝、取消后的延迟回执不能修改新表单、全角整数可输入。最终缩小图按 274 × 164 完整解码，回退后原图仍为 400 × 240。

`-Cases siblings,recoverFault` 仅用已包含测试故障接口的受控构建。创建相同来源的两张图片，分别在不同 DPI 工作区保留缩放、锁定、透明度、方向、阴影、置顶与穿透。先在管理器隐藏第一张，再只恢复该张的输入，确保未显示，另一张原状保留。关闭和恢复后校验图像与原有 HWND 的销毁。`recoverFault` 在两张图都穿透时模拟第一笔恢复操作失败，验证第二张已恢复、第一张仍可重试。

### 贴图和独立编辑器文字识别

使用本工作树启用 `native-tests` 的 Release 镜像。传入 `-Archives` 的本地目录必须在 `target/m9` 下，内容为已准备好的两份 OCR 资源包。脚本先比对两份清单的整包长度与 SHA256，再按清单中的固定文件名把基础包解至独立测试目录并逐个检查。没有安装程序，也不会写系统剪贴板。每组均在受控前台串行执行。

```powershell
& ./scripts/picture-ui/run.ps1 -Check -Cases ocrEditor,ocrPin -Archives $archives
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases ocrEditor,ocrPin,ocrInput -Archives $archives
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases ocrPair,ocrView,ocrLines,ocrExit -Archives $archives
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases ocrBlank,ocrMissing,ocrFault -Archives $archives
```

- `ocrEditor` 检查裁剪草稿互斥、Esc、识别中浏览、工具恢复、已确认尺寸、撤销重做、识别中关闭。缩小后的 PNG 由 GDI+ 独立解码，与添加笔画后的推理输入逐通道比对。
- `ocrPin` 用非对称色块标记方向。点击翻转和旋转、改变透明度及缩放后检查原尺寸输入。锁定后检查调色可用，并与独立灰度公式逐像素比对。进入编辑后核对裁剪范围和笔迹排除。文字复制成功和图片复制成功的提示分别验证。
- `ocrInput` 在文字输入或笔宽输入尚未按确定时触发识别，随后检查图片导出保留实际文字和指定的笔宽。文字识别只用确认的底图。
- `ocrPair` 切换两块屏幕上的两个 HWND，验证忙碌菜单、迟到结果、另一来源替换和显式取消。`ocrView` 检查单独查看时无自动写入，关闭贴图后仍可在结果窗口显式复制。
- `ocrLines` 先用真实模型识别英文和简体中文各一行的受控贴图。关闭贴图后，逐次核对全选、正反向键盘跨行和从第二行向上拖选的四次复制。复制只进入受控摘要文件，保留换行与多字节字符的精确边界。
- `ocrExit` 保留用户隐藏的一张、鼠标穿透的一张和识别中的一张图片贴图。识别仍在等待时使用命令面板退出，验证三个本体和阴影均已销毁，隔离复制接收器未写入。
- `ocrBlank` 使用空白图，`ocrMissing` 使用无模型的新配置，`ocrFault` 仅占用隔离复制接收器的临时文件。三者均校验各自提示、焦点和未写入。

测试构建仅在已核对的专用配置中读取 `picture-ocr-delay`。设置为 `hold` 或 `browse` 时，工作线程在推理前最多分段等待 1600 或 4200 ms，取消即时生效。每个进入等待的任务向 `picture-ocr-ready` 追加一个计数字节。每个已生成输入且有结果回调的任务向 `picture-ocr.jsonl` 追加尺寸、RGBA SHA256 与复制成败，直接复制另核对 `capture-text.sha256`。正文不写入记录。等待时间不用于性能对比。

### 大图分项计时与关闭取消

自第 40 轮后使用包含图片计时特性的 `native-tests` 宿主。以下脚本的每个尺寸独立启动进程，计时样本应避开其他构建和录屏测试。

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases large -Deep -Timing
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases large -Deep -Timing
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases renderCancel -Sizes 1000x1000,5000x4000
```

`-Timing` 在隔离配置中写入固定标记。原有适应、100%、完整 PNG 解码和半尺寸流程继续执行。1:1 画面下额外验证滚轮、拖动、快速连续缩放 24 次、恢复适应的键盘操作及最后的四色象限。额外采样按每个请求从进入调度、工作线程开始和结束、主线程安装、界面构建到下一帧通知依次记录。下一帧通知只表示 GPUI 的进度，桌面实际显示另用 DWM 同步与自有 HWND 像素读回验证。UIA 时间含脚本传输和查询。工作集、句柄、线程、专用显存和共享显存按阶段取样，不能把样本最大值当作进程全程 GPU 峰值。

`renderCancel` 另起进程，在第一笔文档变换的工作线程中注入可取消的等待，检查界面显示忙碌后立即关闭。仅当 HWND 销毁、等待已开始、工作线程确认取消、未安装旧帧且最终计数器释放时才通过。该组用于检验关窗和取消，不能当作图像算法耗时。

计时收集器只在带标记的构建中启用，每窗最多 512 个事件，任何溢出均使本项失败。释放最后一份任务引用后一次性写入专用配置下的 `picture-times.tsv`，验证脚本再汇总至 `timings.jsonl`。只保存固定事件名称、递增编号与时差，不保存窗口句柄、图片、识别文本或路径。

### 文字片段复制失败与重试

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases textRetry
```

鼠标拖选第一行部分文字后，脚本仅在本次隔离目录预先占用片段结果标记。Ctrl+C 必须显示失败，原窗口与焦点保留，原标记不可覆盖。再次核实同一文件身份并将标记保存在证据目录内，直接按 Ctrl+C，不重新选择。须得到片段成功标记，再用 Ctrl+A 和 Ctrl+C 产生包含首尾空格、中英文、表情和 CRLF 的全量标记。右键菜单出现后第一次 Esc 仅关闭菜单，第二次 Esc 要真正销毁贴图 HWND。本场只验证受控接收器失败以及界面恢复，不代表占用系统剪贴板或监听历史的原生验证。

### 文字贴图调整尺寸与复制取消

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases textEdges,textLink
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases textClose,textBlur
```

- `textEdges` 从八个方向逐次拖动已聚焦窗口，核对每个物理边界变化值，再缩到 276 × 140 个逻辑像素的最小尺寸。复制全文、提示及关闭仍应可操作。
- `textLink` 限定本轮隔离配置中的固定标记。输入是一行含首尾空格的 456 字节合成链接，只显示和复制，不打开。逐行扫描已核验客户区的文字覆盖带，复制后与独立构造的未换行原文摘要对照。
- `textClose` 和 `textBlur` 在后台已收到文字后增加一段可取消等待，先检查忙碌提示和重复复制受限，再关闭原窗或把前台还给脚本专有窗口。关闭时须收到视图释放信号并确认原窗口销毁。失焦时须取消本次发布、恢复复制按钮、保留失焦状态。任一分支产生片段或全文成功标记都判失败。

### 实时贴图的来源、拒绝与最后呈现

整窗来源 `frame`、`multiHover` 与 `multiSelected` 的原始帧包含系统绘制的控件。新版[整窗检查](live-child.ps1)先核实受控程序、同一窗口线程、固定父子关系、位置及无遮挡状态，仅在内存中保留 500 × 250 子窗口组的真实 RGB 参考。使用 GDI+ 解码冻结后的原尺寸 PNG 后，编号区和纯色区照常逐点核对，[控件区](ChildFrame.cs)另行逐点核对全部颜色通道和不透明度。`exact` 仍指编号和背景，`os_child` 是控件区域大小，`child_exact` 是实际匹配数。窗口被挡或有像素差异即失败。旧记录缺少 `child_exact`，不能倒推该区域通过。运行 `live.ps1 -Check` 验证正反行距、通道、透明度、首末像素及截断反例，此命令不触发真实捕获。

```powershell
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language en -Dpi 96 -Cases freePending,polygonPending,polygonDraft,lostBeforeStart
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Cases multiHover,multiSelected,menu,marked,duplicate,hidden
```

- 自由手绘尚未落笔、多边形尚未落笔或只放两个点时按 Alt+W，应退出截图、释放两扇框选窗并把前台还给原合成源。单独移除最初的合成来源时应保留当前选区、给出反馈并允许回退重选。
- `multiHover` 在多窗口模式直接取悬停顶层窗口，`multiSelected` 先确认合成窗口的完整选区。两者均要求还原整窗物理尺寸并独立解码其中 171,000 个编号文档像素。另检查已有标注时取消保留、再次确认以及更多菜单的双语入口。
- `duplicate` 保留正在更新的第一张实时贴图。发起第二次窗口采集时第一张临时隐藏，拒绝第二张后退出框选。第一张须按原身份恢复，仍可冻结并产生正确图片。
- `hidden` 在首次换帧后用 36 个屏幕样本核对已显示的编号，再拖动、缩小至 50% 并隐藏。源窗口在隐藏期间换成其他编号，再结束源进程。管理窗口须显示已冻结的普通图片，原窗仍保持用户隐藏。重新显示后核对原位置、倍率、四条阴影、置顶和 HWND。此时完整 PNG 仍要匹配隐藏之前的 171,000 个像素。

大图压力中的恢复适应另检查实际四个象限内的像素分布、整幅覆盖率和在当前客户区独立计算的适应比例。需重新取样的尺寸应至少有一笔视口请求经过工作线程、安装、界面构建和下一帧通知。

`live.ps1 -Cases edge,polygon,freehand` 补充窗口来源的物理边界。先沿两屏相接的一侧选到客户区边缘，用 Ctrl 和方向键向另一屏多选 1 px，须明确拒绝，再用 Shift 和同一方向键收回一像素，以同一选区成功创建。多边形切去一角，自由手绘减掉一个孔。两者的实时内容均取未遮罩的完整外接矩形。独立核对标尺、纹理及背景全部四个通道。整窗对照只排除系统绘制的 500 × 250 子控件区域，记录实际检查像素数。

`live.ps1 -Cases coexist` 在一屏保留用户隐藏的实时贴图，另一屏从普通框选建立新的静态贴图，验证后者不会继承先前的隐藏状态。再统一显隐、关闭普通图，让实时图因来源退出冻结。恢复上次关闭的普通图时须保留它原有的位置和全部 109,200 个显示像素，不能用刚冻结的画面替代。

### 大图计时的离线复核

```powershell
python -I -B scripts/picture-ui/performance.py --check
$sha=(Get-FileHash -LiteralPath $appCopy).Hash
python -I -B scripts/picture-ui/performance.py $sha $largeStamp $cancelStamp
```

每个时间戳必须是 `target/m12/ui` 下的受控测试目录名。只接收同一镜像的独立 `large -Deep -Timing` 或 `renderCancel` 结果，最多 32 组。离线脚本逐项核对原始计时顺序、对应阶段之差、最后引用和事件上限、稳定四象限和独立计算的完整 RGBA 摘要。缺失显存样本输出 null，不转换为 0。每项时间输出样本个数、中位数及按最近秩计算的 P95。进程打开至 UIA 就绪、工作线程、GPUI 下一帧、屏幕读回分别保留，注入取消不会混入性能统计。

### 缩放锚点与跨显示器平移

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases center -Sizes 600x16000,600x32768
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases center -Sizes 5000x4000,8000x5000
```

`center` 用独立四象限图案复核从适应窗口切到 100% 后的物理像素位置。在自有窗口读取中间两条色带的转折点，分别与 UIA 画布中心及拖动 53 × −31 px 后的预期坐标比较。每轴允许 1 个物理像素的离散误差。缩放与拖动完成后再改变客户区大小，并在 96 和 120 DPI 显示器间往返。每次都要保留倍率、拖动偏移和撤销栈。最后用 Ctrl+0 重验适应，核对原文件摘要。设备只有一种 DPI 时不能据此认定跨屏验收通过。

### 管理列表与深色实时贴图

```powershell
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 96 -Theme dark -Cases hidden,marked,coexist
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases stack
```

`live.ps1` 默认浅色，可通过 `-Theme dark` 或 `-Theme system` 调整专用测试配置。混合普通图和实时图时，初次与冻结后各打开一次管理器，分别核对第一行和最后一行的边距。内容刚好容纳时，按 End 只应切换选中项。21 行的 `stack` 要求在首末页、恢复显示以及上移时均保留 7 个完整条目并检查顶部和底部间距。每次都以实际管理器的 DPI 核验。

### 半尺寸直接输出校验

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases halfOutput
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases halfOutput
```

此组与 `large -Deep -Timing` 分离。每次启动仅发布一次复制结果。先对原图执行半尺寸变换，确认后由真实复制路径导出 PNG，独立解码并逐通道核对完整 RGBA 摘要。每个 2 × 2 的原图块处于同一象限，参考图由目标宽高和四种原色单独计算。经过预算检查拒绝 40 MP 变换时，须复制且独立验证未变化的 40 MP 原图。关闭前撤销有效变换，再核对输入文件摘要。

`performance.py` 的 `runs` 保留每个独立进程的记录，`groups` 按场景、语言、DPI 和原图尺寸分别汇总各次启动，输出真实样本数、中位数和最近秩 P95。需要比较缩小本身时用 `edits.half.calculate`，撤销的对应值取 `edits.undo.calculate`。两次变换有各自的排队、计算、安装、绘制及下一帧时间。界面端的 `measures.half` 和 `measures.half_readback` 包含自动化按键及查询成本，不可与纯计算耗时混用。`renderCancel` 按独立场景统计。

### 复制等待、取消、重试与进程退出

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases copyExit,copyClose,previewExit,copyRetry
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases copyConflict,copyCancel,copyTimeout
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases copyCycles -Cycles 4
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases copyCycles -Cycles 100 -Settle
```

各场景从新的测试配置启动。多项参数在 PowerShell 中用调用运算符 `&` 传数组。第 45 轮提供原等待流程的对照，单项运行可保留每项首败。第 46 轮起验证后台交接和贴图取消菜单。只使用 `native-tests` 构建。图像接收器限制在专属目录，等待标记须为 `picture-copy-delay` 且正文为 `hold`。标记存在时，渲染完成的复制先写入就绪信号，再等到取消或者超出 360 个 10 ms 检查周期。真实等待还包含系统调度成本。此处不使用系统剪贴板。

- `copyExit` 同时保留一张隐藏、一张穿透和一张普通贴图。第三张复制等待中，按 Alt+Space 并退出，逐一核对 15 个窗口和线程取消信号。只等到接收器超时才显示面板判失败。另用 `previewExit` 保持同样的三张贴图和一扇保存预览，直接从面板退出。
- `copyClose` 关闭第三张，核对另两张的状态，确认没有迟到的图片、临时文件和提示，再恢复、旋转并独立解码新图。核对退出后所有旧、新 HWND 的归属。
- `copyRetry` 在图片编辑器中取消复制并立即再请求，英语用 Esc，中文用鼠标。要求旧任务响应取消，新任务产出一张完全一致的 PNG。等待时再次按 Ctrl+C 不得形成额外输出。
- `copyConflict` 先独占接收器的文件名，检查竞争写入没有覆盖占位字节，错误提示指向复制流程。撤掉占位后直接点击重试，核对焦点、撤销栈以及全部 RGBA 像素。
- `copyCancel` 和 `copyTimeout` 检查被动贴图的等待提示与两项菜单。取消后不得通知。超时后原菜单须自行关闭，失败通知不抢焦点。两条路径均从原窗口重新发起复制并检查成品。
- `copyCycles` 在复制中从菜单关闭再恢复，记录两扇菜单、四条阴影和主贴图每轮的退役结果。下一轮使用已验证的独立信号，防止重复消费旧信号。还检查临时图像和迟到消息，并记录句柄、线程、工作集和私有字节。`-Settle` 会再取两个空闲样本。

### 忙碌时批量显隐

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases copyVisibility
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases copyVisibility
```

先隐藏一张图片，再新建一张穿透和一张普通图片。等第三张的复制到达测试接收器，并显示等待提示后，用面板请求批量显隐。此时必须拒绝，保留原图位置、穿透和全部 15 个 HWND，不得把命令延至复制结束。检查双语失败提示和焦点，取消复制后再次检查窗口身份。只有手动重试才隐藏其余贴图和四周的阴影。第 46 轮用于对照，后续修复版检查控制器的整组预检。

### 图片历史复制后按 Enter

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases historyEnter
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases historyTab
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 120 -Cases historyFault
```

每组用独立配置打开一张 400 × 240 的带透明像素图片，复制成功后关闭原编辑器。第一次打开图片历史时没有记录种子，必须只有刚才导入的这一项。此后创建 `history-fixture` 标记，仅供 `native-tests` 本地文件接收器使用。图片历史中点击复制后不再点击或激活窗口，按 Enter 应在同一行打开新编辑器。结束后复核原窗口、原条目及独占文件回执。两次输出均由独立解码器检查整图像素。绝不写系统剪贴板。

- `historyTab` 在点击复制前先按 Tab 到删除按钮，检查焦点交接时 Enter 不会删除当前条目或重复复制。
- `historyFault` 第一次点击复制时暂不启用文件接收器。原条目和焦点须保留，明确显示错误。在该窗口再次点击即可恢复，随后仍按 Enter 重新编辑。这是受控接收器不可用的验证，不能据此推断系统剪贴板被占用时的实际行为。

### 保留贴图与选区复用

```powershell
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language en -Dpi 96 -Cases reusePins -Retained 10
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Theme dark -Cases reuseMenu
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Cases reuseManager
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language en -Dpi 96 -Theme dark -Cases reuseHistory
```

沿用双显示器合成源。首次截图选择 450 × 380 物理像素并按 Ctrl+T 贴图，之后每轮都给原始窗口绘制不同编号的图案。在原焦点上按 Alt+S，全程不激活截图宿主，不点击画布。Ctrl+R 应保持初始选择，随后单按 R 应恢复相同几何。按 Ctrl+C 将输出写入隔离接收器。GDI+ 独立解码 171000 个像素，逐个核对位置及最新编号。每次还检查所有原贴图和四条阴影在截图期间隐藏、完成后保持同一窗口、关闭时正常销毁。

- `reusePins` 保留已有被动贴图，每次复用后再贴一张。最多保留十张，不主动切回合成源。
- `reuseMenu` 从有焦点的贴图菜单按 Alt+S。菜单仅由原合成源持有前台时对实际命中的自有贴图右键唤起。
- `reuseManager` 从管理器按 Enter 定位，然后在高亮仍存在时按 Alt+S。管理器与高亮应一同退出。
- `reuseHistory` 从有焦点的图片历史按 Alt+S，旧历史窗口自行退役后仍应完成本次截图请求。

`handoff.jsonl` 只记本次受控手势期间的相对时间、角色、可见数量和退役标记。它是离散观察，不能还原两次观察之间的短暂状态。仅检查本测试进程与双屏夹具中的窗口。

### 成功输出与图片历史来源

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases historyClipboard
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases historyClipboard
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 120 -Cases historyOrigin
```

`historyClipboard` 的英文路径直接启动测试贴图，简中路径通过热键面板选择贴图命令。输入来自隔离配置中的合成 PNG。首帧显示后必须已有一条导入历史，没有额外输出。旋转但尚未发布时历史保留原图，随后复制成功应原位更新。关闭原贴图后，历史直接复制仍须保留完整尺寸、方向和透明通道。

`historyOrigin` 先打开后直接关闭，不应产生历史。两次从面板打开同一路径，第一次复制，第二次旋转另存。检查两次独立的来源编号，按下键选中较早一项后再次复制，核对选中来源随成功时间移至首位，另一项和原文件保持不变。所有输出均在专属配置内由独立 PNG 解码器逐像素核验。

### 历史画面与实时操作

```powershell
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language en -Dpi 96 -Cases reuseFrame
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Theme dark -Cases reuseFrame
```

首张底图的正文编号为 149。贴图后改为 274，再截屏并用逗号返回旧帧。F5、L、G、Alt+W 均须停留在原帧，提示先按句号返回。逐次按 Esc 只退提示，不得发起录制、实时贴图或滚动。复制旧帧后重新进入，通过逗号和句号切回本次画面，确认选区已清除，再用 R 恢复几何。两张输出各核对全部 171000 个像素。此场景只发出旧帧里的快捷键，不启动实际录制。

### 图片导入失败反馈与恢复

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases importInvalid
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases importBusy
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 120 -Cases importEmpty
```

每组使用新建测试目录。只核对自有提示、焦点、编辑器身份和受控输入的摘要。无图、格式错误和操作冲突需要各自明确的反馈。流程会在提示消失后从同一进程重新发出命令并检查内容。重试成功不能抵消错误提示不准确的首败。

- `importInvalid` 构造缺少像素块的 16 字节 PNG 文件头。测试结束仍在同一目录保留坏样本。换入受控有效图后重新打开。
- `importBusy` 保留已放大的编辑器并尝试生成贴图。核对原编辑器与倍率，关闭原编辑器后再试。
- `importEmpty` 仅适用于含 `picture-fault=empty-clipboard` 测试分支的镜像。在无图片的合成返回值上验证提示，不尝试读取或清空真实剪贴板。移除标记后应能从受控图贴出。第 48 轮没有这个标记，不运行该项。

### 六张贴图与挂起操作共存退出

```powershell
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language en -Dpi 96 -Cases mixedCopy
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Theme dark -Cases mixedEdit
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 96 -Cases mixedPreview
```

一屏实际启动实时贴图，另一屏通过连续截图创建四张不同大小的普通图，另保留文字图。复核每次截图时现有图暂时隐藏、原先用户隐藏的图始终不变。最后检查一张仍穿透、一张仍可直接交互、实时图和文字图继续存在。末张分别以普通状态复制、以编辑状态复制或以编辑状态打开保存预览。复制需获得受控接收器的等待回执。

保持上述操作，按 Alt+Space 选择退出。检查正常退出码、两项快捷键释放、历任图片及阴影和对话框身份、后台复制取消信号、未出现临时文件。退出后原始合成源仍须接受一次独立绘制请求。记录区分进入编辑时先行释放的边带与退出时仍存活的窗口。此项不操作 Explorer 通知区域。

### 图片识别的焦点切换与取消后重试

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases ocrFocus,ocrMenuClose -Archives $archives
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases ocrPair,ocrFault -Archives $archives
```

这组沿用本地已校验的 OCR 测试资源、448 × 256 合成字模和独立 GDI+ 对照。每次任务都要等到受控的识别开始回执，再改变状态。测试配置只记录像素与文本摘要，不读取或写入真实剪贴板。

- `ocrFocus` 在贴图识别等待时切到同一宿主的快捷面板。原请求应放弃写入，不能关闭面板或抢走键盘。关闭面板后立即重试，检查唯一一份正确的复制结果。配合 `ocrPair` 验证打开请求者自己的临时菜单时，识别仍可正常完成。
- `ocrMenuClose` 从识别中的贴图菜单选择关闭，复核原窗口和菜单均已退役。在同一进程中新建贴图并再次识别，旧回调不得影响新任务。
- `ocrFault` 保留首次复制失败的回执。先验证专属接收器中的阻塞文件及其内容，将其移到同一测试目录中单独留存，再在原编辑器重试。两次识别均核对输入像素，最终只应有一份文本摘要。

### 标注栏打开图片和贴图

```powershell
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language en -Dpi 96 -Cases annotationPin
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Theme dark -Cases annotationPin
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Theme dark -Cases annotationEdit
& ./scripts/picture-ui/live.ps1 -Binary $appCopy -Language zh -Dpi 120 -Theme dark -Cases annotationEmpty
```

这组使用 `freeze.exe --ocr-source` 的双屏合成窗口，需空闲的 Alt+A。首次准备方式见 [屏幕标注脚本](../screenshot/README.md)。`--test-ocr-source` 只绑定这些自有窗口。图片来源是 `p` 前缀的本次专属配置，剪贴板输入输出均为该配置内的受控样本。

标注栏画一笔后，从「打开图片」导入 400 × 240 透明图，跨屏旋转、取消关闭并检查撤销重做，再放弃编辑。此时图片历史应为空。选中矩形工具后用「从剪贴板贴图」触发无图片提示，验证原工具仍可用。移走本次的失败标记后，从矩形工具重试。首帧须保留焦点和四条阴影，进入指针模式即可直接右键打开菜单。取消菜单后历史只能新增一条导入记录。

分别核对三次打开历史后原标注图层的身份和一笔撤销重做。关闭标注栏后，贴图应继续存在。独立解码器逐像素核对原图、首帧历史复制和贴图菜单复制。测试镜像用固定文件替代文件选择器，本场景的取消发生在编辑器关闭确认中。

`annotationEdit` 在保留原笔画时直接贴图、右键进入编辑，再回到被动状态。两组分别在文件编辑器与贴图编辑期间复核原工具条和两块全屏图层是否仍然存活、是否暂停显示、撤销按钮是否还可命中。结束后复核原标注撤销重做、贴图窗口身份和前台归属。

`annotationEmpty` 由仍在使用矩形工具的原绘图面直接贴出空样本。要求不改变工具、焦点和撤销栈，出现无图提示且不更新历史。随后从同一工具重试，验证新贴图可立即右键操作。

### 导入时切换前台

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases importFocus
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases importFocus
```

使用 8000 × 5000 四色 PNG，通过快捷面板发起打开。只在测试进程已读取至少一个输入文件大小的字节、私有内存增加 112 MiB、工作集增加 12 MiB 且原受控键盘目标重新拥有焦点后，才激活本脚本创建的另一个窗口。记录子进程累计读取量和内存计数，不读取其内存内容。

只有切换时私有字节增量仍不低于 112 MiB、工作集及其峰值的增量均低于 122 MiB、此后工作集峰值相对基线至少增加 132 MiB 且比切换时的峰值至少多 24 MiB，才计入载入过程中失焦的实测。这是进程级时序证据，不给出解码器内部阶段。若本机过早完成载入或取不到计数，记为环境未覆盖。新前台应保持，旧请求不得打开编辑器或生成图片历史。随后在同一进程重试，确认显示四个色块、像素尺寸和新建的撤销栈，关闭后原文件与历史仍未变化。

### 保存预览完成前切换应用

[保存前台验证](save-focus.ps1)在独立合成配置中让图片渲染任务短暂停留，最长 400 次、每次 10 ms。只有测试构建读取本次配置里的指令。正常发行包应通过诊断标识扫描。

    & ./scripts/picture-ui/run.ps1 -Binary $appCopy -Cases saveFocusEditor,saveFocusPin,saveFocusEdit,saveFocusCancel -Languages en,zh -Dpi 96,120

- `saveFocusEditor` 从独立编辑器按 Ctrl+S，`saveFocusPin` 使用普通贴图右键菜单，`saveFocusEdit` 在贴图编辑中按 Shift+F10。挂起后点按另一块屏幕上本次控制器创建的窗口。放行后核对前台、保存窗和输出。没有第二种 DPI 则记录环境未覆盖。
- `saveFocusCancel` 在独立编辑器发起另存为，按 Esc 撤销挂起的请求，核对任务收到取消。每组检查首次未输出的历史和旋转状态，再用原窗口重试。核对新文件 96,000 个像素、源文件未变、首次成功后只有一个来源，编辑态贴图仍在原窗口。
- 不打开系统文件选择器，不调用系统剪贴板，不将窗口标题、用户路径或图片内容写入记录。快速保存不经过这个预览，另按长图和截图快存脚本复验。

### 图片编辑全链撤销和重做

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en -Dpi 96 -Cases sequence
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages zh -Dpi 120 -Cases sequence
```

在同一图片内依次画 12 像素矩形、从左缘裁掉约 80 像素、右旋、反色并缩至一半。按相反顺序撤销五次，再逐次重做。最后在现有旋转及倍率下点选同一对象。每次均核对撤销和重做状态，取 16 份隔离接收器的 PNG。复制不能改变历史、输出选择框或覆盖原稿。

GDI+ 读取首张标注，独立脚本检查矩形四条边的中心线、限定笔画范围和范围外全部原像素。以已核实的第一笔为参照，依据裁剪读数计算各阶段的像素映射。缩小时按面积分别累加预乘颜色和 Alpha。逐行解压、还原滤波并核对全部 PNG 通道，包含透明孔。离线 `--check` 同时用画笔外的单点偏差和末帧颜色错误检查检测能力。

### 与旧版对照原图复制

`-Cases sourcePin,sourceEditor` 使用上述受控原图和私有接收器。分别检查右键菜单的键盘选择和 Ctrl+C，核对复制前后窗口、焦点、像素、撤销栈及关闭后的句柄销毁。全组合与[旧版实机输出配对](../coexist/images.md)。

### 贴图编辑、隐藏与裁剪

```powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases pinSequence
```

仅限指定的 `native-tests` 宿主和全新合成色卡。贴图进入编辑后，用两次空格切换选择与矩形。画 12 像素宽的矩形，把左缘向右裁入约 120 像素，让裁剪边界穿过两条横边。用 Shift+F10 菜单隐藏标注，在同一窗口复制并保存，再恢复标注、两次撤销、两次重做。结束编辑后关闭并通过恢复命令重开，检查新窗口和空撤销栈。

十次输出中只有保存写入测试文件，其余九次走专用复制接收器。检查每步的编辑状态、焦点及撤销重做，原图始终不变。用上面的独立矩形参照生成裁剪后有标注与无标注两种结果。逐通道核对含透明孔的全部像素，恢复后的输出必须与关闭前一致。检查实际客户区矩形上边的控制点在裁剪时消失，底边附近的绿色图块不被工具栏遮挡。`sequence.py --check` 另用三种边界宽度下的六个可见性反例验证检查器。

## 桌面标注期间的导入失败

[真实桌面验收](live.ps1)的 `annotationReveal` 在验证宿主的私有测试目录申请首次贴图显示失败。与 `annotationEmpty` 的无图分支分开运行，后续都使用同一身份移走故障标记并重试。检查真实前台、提示文案、画布与工具条的 HWND、撤销重做、右键菜单、历史行数、中心命中和受控复制输出。允许用 `-AnnotationShortcut Alt+F7` 在本次配置重映射启动按键，默认仍用 Alt+A。只在验证进程启动前可用、启动后已注册的条件下按下对应键，退出后再次核对。

## 工作进程退出与再次取景

使用同一版的 Release 原生测试宿主及 `desktop_probe`。先核对构建和摘要。每组单独运行，确认没有人在操作，Alt+Space、Alt+S、Alt+W 可用。测试只在独立配置和合成窗口中操作，使用受控复制出口，保持原有剪贴板不变。

- `pwsh -NoProfile -File scripts/picture-ui/live.ps1 -Binary <验证宿主> -Language en -Dpi 96 -Theme dark -Cases mixedDrain -Settle` 在同一进程关闭贴图后观测 5 秒和 62 秒，再打开新取景，等待像素刷新并退出。去掉 `-Settle` 仍会检查关闭和再次取景。
- `-Cases mixedTrayEdit` 和 `-Cases mixedTrayPreview` 在处理中使用通知区图标退出。英语用键盘，简中用鼠标。必须能核验系统托盘、真实图标、17 行双语菜单、目标窗口和进程。无需打开其他托盘项。测试独立存放单链接的屏幕源副本，只有本轮已核实的两个源窗口可以移到底层。
- 用 `python -I -B scripts/picture-ui/retirement.py <时间编号> <验证宿主SHA256>` 复核 `target/m12/live-ui/` 中的进程回执、控件事件、取消、窗口退役和计数器。先跑 `python -I -B scripts/picture-ui/test_retirement.py` 可离线验证解析器。每个托盘用例各跑 `zh` 和 `en` 的 96、120 DPI，清退用例也应调换缩放与主题。
- GPU 对象计数按目标 PID 归属，并分别记录宿主、WGC 子进程、观察者及来源。进程句柄保留到验证结束。PDH 无实例和有实例但读数为零分开记录。应答超时、被迫关闭 Job、活动源不再更新、退出前未取得正常退出回执都视为失败。程序退出后的计数与应用驻留期间的开销分开报告。

连续重开使用单一 `mixedDrain` 用例和单屏，附加 `-ReopenCount 40 -Settle`。保留初始和最后一个采集进程的句柄，中间每个都单独核验后释放。每次新开应取得另一进程和新鲜回执。仅将验证身份内上一份零长度的关闭回执按本轮顺序改名，保留首次失败的原件。不要外部清除标记或复用测试目录。两次驻留观测分别在首次混合清空后和重开后最后一次清空时启动。每次在 5、62 和 68 秒读取应用、来源、观察者的进程 CPU 累计时间、线程、句柄、窗口、工作集、私有内存以及 GPU 计数。核验器的 `idle_delta` 给出第二次减去第一次的 68 秒差值。单次运行结果只作同机趋势对照。

### 图片和贴图的文字回归

使用同一专用测试程序和独立合成目录执行下面的用例。图形、贴图以及输入法用例会占用前台。每次核对程序的事前摘要、测试输入、屏幕顺序和原应用均已退出。仅在专用测试窗口内输入。检查器拒绝读取非合成配置及外部路径。

~~~powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 120,96 -Cases glyphDefault,glyphPinDefault,glyph,glyphPin,glyphLimit,glyphLimitTurn,glyphPinLimit,glyphTurn
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 120,96 -Cases glyphIme,glyphImeTurn,glyphPinIme
python -I -B scripts/picture-ui/test_verify_glyph.py
python -I -B scripts/picture-ui/verify_glyph.py $trustedSha $stamp
~~~

- 各组先核对当前界面的默认字体。简体中文为微软雅黑，英语为 Segoe UI。`glyphDefault` 与 `glyphPinDefault` 保持各自的默认字体，其他对照使用同一微软雅黑字体，便于用固定的墨迹面积和通道误差验证。需要两种字体均已安装。换用其他平台时须重建相应证据。
- `glyphLimit`、`glyphLimitTurn` 和 `glyphPinLimit` 在未变换、缩小右转及贴图编辑状态下分别通过自有窗口的 UIA 输入固定边界值。核对焦点、错误与按钮的间距、Ctrl+Enter、取消、全选修复、鼠标完成及二次打开后的锚点。贴图第一次正常保存，第二次另存为新文件。另检查退出编辑时仍为同一被动窗口。
- 每组在本机的 `glyph.jsonl` 记录受控配置编号、字体、输入方式和四个 PNG 的 SHA256。复核用例仅接受完整通过的批次。可同时指定最多 12 轮不同的时间编号。核对源图、无标注底图、实际保存和重做输出的 PNG 数据并由 FFmpeg 独立解码。重建已知色块和变换，检查文字覆盖面积、颜色、锚点、组字或超限记录，再比较相同条件下不同入口的完整像素。
